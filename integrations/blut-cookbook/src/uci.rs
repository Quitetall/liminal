//! `uci_eval`: evaluate one chess position with a UCI engine.
//!
//! The search is one thread, a 16 MB hash table cleared before the search,
//! and a fixed depth, so the same engine binary gives the same answer for
//! the same position. The engine is `stockfish` on `PATH`, or the program
//! named by `BLUT_LIMINAL_UCI_ENGINE`.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::time::Duration;

use async_trait::async_trait;
use blut::framework::stage::StageExecutionBoundary;
use blut::framework::{Artifact, ContentHash, Resource, Stage, StageContext, StageError};
use serde::{Deserialize, Serialize};

/// The environment variable naming the engine program.
pub const ENGINE_VAR: &str = "BLUT_LIMINAL_UCI_ENGINE";

/// How long the engine may stay silent before the stage fails.
const SILENCE_LIMIT: Duration = Duration::from_secs(120);

/// The deepest search a request may ask for.
pub const MAX_DEPTH: u32 = 64;

/// One request from Liminal's plan file.
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UciEvalArgs {
    /// The position, as FEN.
    pub fen: String,
    /// Search depth in plies.
    pub depth: u32,
    /// The id of Liminal's request, returned in the receipt.
    pub request: String,
}

/// An engine's evaluation of one position.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evaluation {
    /// The request this answers.
    pub request: String,
    /// The score in centipawns, from the side to move's point of view.
    /// Typed fields, not free JSON: BLUT stores artifacts as bincode, which
    /// cannot decode a `serde_json::Value`.
    pub cp: Option<i64>,
    /// Moves to mate, from the side to move's point of view: positive when it
    /// mates, negative when it is mated, 0 when it is already mated.
    pub mate: Option<i64>,
    /// Always `side-to-move`.
    pub pov: String,
    /// The depth the engine reported.
    pub depth: u32,
    /// The best move in UCI notation, or `None` when there is no legal move.
    pub best: Option<String>,
    /// The principal variation.
    pub pv: Vec<String>,
    /// The engine's own name, such as `Stockfish 19`.
    pub engine: String,
}

impl Evaluation {
    /// The score as Liminal's receipts write it: `{"cp": n}`, `{"mate": n}`,
    /// or `null`.
    #[must_use]
    pub fn score(&self) -> serde_json::Value {
        match (self.cp, self.mate) {
            (_, Some(mate)) => serde_json::json!({ "mate": mate }),
            (Some(cp), None) => serde_json::json!({ "cp": cp }),
            (None, None) => serde_json::Value::Null,
        }
    }
}

impl Artifact for Evaluation {
    const KIND: &'static str = "liminal.chess.evaluation";
    const SCHEMA: u32 = 1;
    const INLINE: bool = true;

    fn content_hash(&self) -> ContentHash {
        ContentHash::of_bytes(&serde_json::to_vec(self).unwrap_or_default())
    }

    fn primary_path(&self) -> &Path {
        Path::new(".")
    }
}

/// The `uci_eval` stage.
pub struct UciEval;

#[async_trait]
impl Stage for UciEval {
    const NAME: &'static str = "uci_eval";
    const SCHEMA: u32 = 1;
    const RESOURCES: &'static [Resource] = &[Resource::Cpu];
    const DETERMINISTIC: bool = true;
    const EXECUTION_BOUNDARY: StageExecutionBoundary = StageExecutionBoundary::Subprocess;
    type Input = ();
    type Output = Evaluation;
    type Args = UciEvalArgs;

    async fn run(
        &self,
        _ctx: &StageContext,
        _input: (),
        args: &UciEvalArgs,
    ) -> Result<Evaluation, StageError> {
        if args.fen.contains(['\n', '\r']) || args.fen.split_whitespace().count() != 6 {
            return Err(StageError::BadInput(format!("not a FEN: {:?}", args.fen)));
        }
        if args.depth == 0 || args.depth > MAX_DEPTH {
            return Err(StageError::BadInput(format!(
                "depth {} is outside 1..={MAX_DEPTH}",
                args.depth
            )));
        }
        let engine = std::env::var(ENGINE_VAR).unwrap_or_else(|_| "stockfish".to_owned());
        let args = args.clone();
        tokio::task::spawn_blocking(move || evaluate(&engine, &args))
            .await
            .map_err(|error| StageError::Backend(error.into()))?
            .map_err(StageError::Backend)
    }
}

/// Run the engine on one position.
///
/// # Errors
///
/// Fails if the engine cannot be started, stops answering, or exits.
pub fn evaluate(engine: &str, args: &UciEvalArgs) -> anyhow::Result<Evaluation> {
    use anyhow::Context as _;
    let mut child = Command::new(engine)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("start the chess engine `{engine}`"))?;
    let mut stdin = child.stdin.take().context("the engine has no stdin")?;
    let stdout = child.stdout.take().context("the engine has no stdout")?;
    let (sender, lines) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    let mut send = |line: &str| -> anyhow::Result<()> {
        writeln!(stdin, "{line}")?;
        stdin.flush()?;
        Ok(())
    };
    let until = |prefix: &str| -> anyhow::Result<Vec<String>> {
        let mut seen = Vec::new();
        loop {
            let line = lines
                .recv_timeout(SILENCE_LIMIT)
                .with_context(|| format!("the engine did not answer `{prefix}`"))?;
            let done = line.starts_with(prefix);
            seen.push(line);
            if done {
                return Ok(seen);
            }
        }
    };

    send("uci")?;
    let mut name = engine.to_owned();
    for line in until("uciok")? {
        if let Some(found) = line.strip_prefix("id name ") {
            found.trim().clone_into(&mut name);
        }
    }
    send("setoption name Threads value 1")?;
    send("setoption name Hash value 16")?;
    send("ucinewgame")?;
    send("isready")?;
    until("readyok")?;
    send(&format!("position fen {}", args.fen))?;
    send(&format!("go depth {}", args.depth))?;
    let output = until("bestmove")?;
    let _ = send("quit");
    let _ = child.wait();

    let mut evaluation = Evaluation {
        request: args.request.clone(),
        cp: None,
        mate: None,
        pov: "side-to-move".to_owned(),
        depth: 0,
        best: None,
        pv: Vec::new(),
        engine: name,
    };
    for line in &output {
        let words: Vec<&str> = line.split_ascii_whitespace().collect();
        if words.first() != Some(&"info") {
            continue;
        }
        let after = |key: &str| words.iter().position(|w| *w == key).map(|i| &words[i + 1..]);
        let Some([unit @ ("cp" | "mate"), value, ..]) = after("score") else {
            continue;
        };
        let Ok(value) = value.parse::<i64>() else {
            continue;
        };
        (evaluation.cp, evaluation.mate) = if *unit == "cp" {
            (Some(value), None)
        } else {
            (None, Some(value))
        };
        if let Some([depth, ..]) = after("depth") {
            evaluation.depth = depth.parse().unwrap_or(evaluation.depth);
        }
        evaluation.pv = after("pv")
            .map(|moves| moves.iter().map(|m| (*m).to_owned()).collect())
            .unwrap_or_default();
    }
    evaluation.best = output
        .last()
        .and_then(|line| line.split_ascii_whitespace().nth(1))
        .filter(|best| *best != "(none)")
        .map(str::to_owned);
    Ok(evaluation)
}
