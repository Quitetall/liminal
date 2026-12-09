//! `lim effects`: the work a document calls for, as request files for a
//! runner, and a small direct runner for trying the contract without one.
//!
//! The direct runner is deliberately plain: one request at a time, no cache,
//! no scheduling, no containment. Those are a real runner's job (BLUT's).

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use camino::Utf8Path;
use liminal_effect::{CONTRACT_VERSION, Receipt, Receipts, Request, Requests, Status};
use serde_json::{Value, json};

use crate::compile::{choose_dialect, dialects};

/// The effect requests of the file at `path`, without duplicates.
///
/// # Errors
///
/// Fails if the file cannot be read, is not UTF-8, or no dialect claims it.
pub fn requests_for(path: &Utf8Path, dialect: Option<&str>) -> Result<Requests> {
    let registry = dialects();
    let chosen = choose_dialect(&registry, path, dialect)?;
    let source = std::fs::read_to_string(path).with_context(|| format!("read {path}"))?;
    let mut seen = std::collections::HashSet::new();
    let requests = chosen
        .parse(&source)
        .requests(&|name, text| registry.requests_embedded(name, text))
        .into_iter()
        .filter(|request| seen.insert(request.id.clone()))
        .collect();
    Ok(Requests {
        version: CONTRACT_VERSION,
        requests,
    })
}

/// A UCI chess engine running as a child process.
struct Engine {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    name: String,
}

const ENGINE_TIMEOUT: Duration = Duration::from_mins(1);

impl Engine {
    fn start(program: &str) -> Result<Self> {
        let mut child = Command::new(program)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("start the chess engine `{program}`"))?;
        let stdin = child.stdin.take().context("engine has no stdin")?;
        let stdout = child.stdout.take().context("engine has no stdout")?;
        let (sender, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let mut engine = Self {
            child,
            stdin,
            lines,
            name: program.to_owned(),
        };
        engine.send("uci")?;
        for line in engine.until("uciok")? {
            if let Some(name) = line.strip_prefix("id name ") {
                name.trim().clone_into(&mut engine.name);
            }
        }
        engine.send("setoption name Threads value 1")?;
        engine.send("setoption name Hash value 16")?;
        engine.send("isready")?;
        engine.until("readyok")?;
        Ok(engine)
    }

    fn send(&mut self, line: &str) -> Result<()> {
        writeln!(self.stdin, "{line}").context("write to the chess engine")?;
        self.stdin.flush().context("write to the chess engine")
    }

    /// Lines up to and including the first that starts with `prefix`.
    fn until(&mut self, prefix: &str) -> Result<Vec<String>> {
        let mut seen = Vec::new();
        loop {
            let line = self
                .lines
                .recv_timeout(ENGINE_TIMEOUT)
                .with_context(|| format!("the chess engine did not answer `{prefix}`"))?;
            let done = line.starts_with(prefix);
            seen.push(line);
            if done {
                return Ok(seen);
            }
        }
    }

    fn evaluate(&mut self, fen: &str, depth: u64) -> Result<Value> {
        self.send("ucinewgame")?;
        self.send("isready")?;
        self.until("readyok")?;
        self.send(&format!("position fen {fen}"))?;
        self.send(&format!("go depth {depth}"))?;
        let lines = self.until("bestmove")?;
        let mut score = Value::Null;
        let mut reached = 0;
        let mut line_of_play: Vec<&str> = Vec::new();
        for line in &lines {
            let words: Vec<&str> = line.split_ascii_whitespace().collect();
            if words.first() != Some(&"info") {
                continue;
            }
            let after = |key: &str| {
                words
                    .iter()
                    .position(|w| *w == key)
                    .map(|i| &words[i + 1..])
            };
            let Some([unit @ ("cp" | "mate"), value, ..]) = after("score") else {
                continue;
            };
            let Ok(value) = value.parse::<i64>() else {
                continue;
            };
            score = json!({ *unit: value });
            if let Some([depth, ..]) = after("depth") {
                reached = depth.parse().unwrap_or(reached);
            }
            line_of_play = after("pv").map(<[&str]>::to_vec).unwrap_or_default();
        }
        let best = lines
            .last()
            .and_then(|line| line.split_ascii_whitespace().nth(1))
            .filter(|best| *best != "(none)");
        Ok(json!({
            "score": score,
            "pov": "side-to-move",
            "depth": reached,
            "best": best,
            "pv": line_of_play,
            "engine": self.name,
        }))
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.send("quit");
        let _ = self.child.wait();
    }
}

/// Do the requests directly, one at a time. `engine` is the UCI chess
/// engine program for `chess.eval` requests; it is started only if needed.
///
/// # Errors
///
/// Fails if the engine cannot be started or stops answering.
pub fn run_directly(requests: &[Request], engine: &str) -> Result<Receipts> {
    let mut running: Option<Engine> = None;
    let mut receipts = Vec::with_capacity(requests.len());
    for request in requests {
        let failed = |why: String| Receipt {
            request: request.id.clone(),
            status: Status::Failed,
            output: json!({ "reason": why }),
            runner: "lim".to_owned(),
        };
        if request.kind != "chess.eval" {
            receipts.push(failed(format!(
                "the direct runner does not do `{}`",
                request.kind
            )));
            continue;
        }
        let (Some(fen), Some(depth)) = (
            request.input.get("fen").and_then(Value::as_str),
            request.input.get("depth").and_then(Value::as_u64),
        ) else {
            receipts.push(failed("the request needs `fen` and `depth`".to_owned()));
            continue;
        };
        if fen.contains(['\n', '\r']) || depth > 64 {
            bail!("refusing request {}: bad `fen` or `depth`", request.id);
        }
        let engine = match &mut running {
            Some(engine) => engine,
            slot @ None => slot.insert(Engine::start(engine)?),
        };
        let output = engine.evaluate(fen, depth)?;
        receipts.push(Receipt {
            request: request.id.clone(),
            status: Status::Ok,
            runner: format!("{} via lim", engine.name),
            output,
        });
    }
    Ok(Receipts {
        version: CONTRACT_VERSION,
        receipts,
    })
}
