//! `lim effects`: the work a document calls for, as request files for a
//! runner, and a small direct runner for trying the contract without one.
//!
//! The direct runner is deliberately plain: one request at a time, no cache,
//! no scheduling, no containment. Those are a real runner's job (BLUT's).

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use camino::Utf8Path;
use liminal_effect::{CONTRACT_VERSION, Receipt, Receipts, Request, Requests, Status};
use serde_json::{Value, json};

use crate::compile::choose_dialect;

/// The effect requests of the file at `path`, without duplicates.
///
/// # Errors
///
/// Fails if the file cannot be read, is not UTF-8, or no dialect claims it.
pub fn requests_for(path: &Utf8Path, dialect: Option<&str>) -> Result<Requests> {
    let (registry, _) = crate::compile::dialects_near(path);
    let chosen = choose_dialect(&registry, path, dialect)?;
    let source = crate::source::read(path)?;
    let mut seen = std::collections::HashSet::new();
    let mut requests: Vec<Request> = chosen
        .parse(&source)
        .requests(&|name, text| registry.requests_embedded(name, text))
        .into_iter()
        .filter(|request| seen.insert(request.id.clone()))
        .collect();
    let name = crate::source::name(Utf8Path::new("."), path);
    if let Some(program) = crate::program::request_for(&registry, chosen, &name, &source)? {
        requests.push(program);
    }
    Ok(Requests {
        version: CONTRACT_VERSION,
        requests,
    })
}

/// A process group that is killed when this is dropped and also when `lim`
/// dies without dropping it, as on Ctrl-C or `kill -9`.
///
/// Its leader is a shell that reads a pipe only `lim` holds. However `lim`
/// ends, the pipe closes, and the shell kills its own group. The engine joins
/// the group as it starts, so there is no moment when it is outside it, and
/// the group's number cannot be reused while the leader is there. The
/// standard library cannot signal a group, and unsafe code is forbidden here,
/// so a shell is needed for that in any case.
#[cfg(unix)]
pub(crate) struct Group {
    leader: Child,
}

#[cfg(unix)]
impl Group {
    pub(crate) fn start() -> std::io::Result<Self> {
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "read -r line; kill -s KILL 0"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // A group of its own: a terminal's Ctrl-C must not reach the shell
        // before it has done its work.
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        Ok(Self {
            leader: command.spawn()?,
        })
    }

    /// Have `command` start in this group.
    pub(crate) fn admit(&self, command: &mut Command) {
        if let Ok(id) = i32::try_from(self.leader.id()) {
            std::os::unix::process::CommandExt::process_group(command, id);
        }
    }
}

#[cfg(unix)]
impl Drop for Group {
    fn drop(&mut self) {
        drop(self.leader.stdin.take());
        let _ = self.leader.wait();
    }
}

/// A UCI chess engine running as a child process.
struct Engine {
    child: Child,
    /// The engine and what it starts. `None` if there is no shell to lead it;
    /// the engine is then in the group of `lim`, where Ctrl-C reaches it.
    #[cfg(unix)]
    group: Option<Group>,
    /// `None` once it is closed, when the engine is stopped.
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    name: String,
    /// How long to wait for each answer.
    timeout: Duration,
}

/// How long the engine may take to answer.
const ENGINE_TIMEOUT: Duration = Duration::from_mins(1);

/// How long a stopped engine may take to exit before it is killed.
const ENGINE_EXIT: Duration = Duration::from_secs(2);

impl Engine {
    fn start(program: &str, timeout: Duration) -> Result<Self> {
        let mut command = Command::new(program);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(unix)]
        let group = Group::start().ok();
        #[cfg(unix)]
        if let Some(group) = &group {
            group.admit(&mut command);
        }
        let mut child = command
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
            #[cfg(unix)]
            group,
            stdin: Some(stdin),
            lines,
            name: program.to_owned(),
            timeout,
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
        let stdin = self.stdin.as_mut().context("the chess engine is stopped")?;
        let written = writeln!(stdin, "{line}").and_then(|()| stdin.flush());
        match written {
            Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => bail!(
                "the chess engine `{}` exited before it was sent `{line}`; is it a UCI engine?",
                self.name
            ),
            written => {
                written.with_context(|| format!("write to the chess engine `{}`", self.name))
            }
        }
    }

    /// Lines up to and including the first that starts with `prefix`.
    fn until(&mut self, prefix: &str) -> Result<Vec<String>> {
        let mut seen = Vec::new();
        loop {
            let line = match self.lines.recv_timeout(self.timeout) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => bail!(
                    "the chess engine `{}` did not answer `{prefix}` within {} s; \
                     is it a UCI engine?",
                    self.name,
                    self.timeout.as_secs_f64()
                ),
                Err(RecvTimeoutError::Disconnected) => bail!(
                    "the chess engine `{}` exited without answering `{prefix}`; \
                     is it a UCI engine?",
                    self.name
                ),
            };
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
            line_of_play = after("pv").map_or_default(<[&str]>::to_vec);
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
    /// Ask the engine to quit and close its input, and give it a moment to
    /// exit. Then kill what is left: the engine and, on Unix, the processes
    /// it started. Either way it is reaped, and this never waits long.
    fn drop(&mut self) {
        let _ = self.send("quit");
        drop(self.stdin.take());
        let deadline = Instant::now() + ENGINE_EXIT;
        while Instant::now() < deadline && matches!(self.child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(10));
        }
        #[cfg(unix)]
        drop(self.group.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Do the requests directly, one at a time. `engine` is the UCI chess
/// engine program for `chess.eval` requests; it is started only if needed.
/// Programs (`program.build`) are built into the directory `out`, and only
/// when it is given: building runs compilers on the code in the request,
/// so it is never done for a requests file unless asked for.
///
/// # Errors
///
/// Fails if the engine cannot be started or stops answering.
pub fn run_directly(
    requests: &[Request],
    engine: &str,
    out: Option<&Utf8Path>,
) -> Result<Receipts> {
    run_with(requests, engine, out, ENGINE_TIMEOUT)
}

/// As [`run_directly`], waiting at most `timeout` for each answer.
fn run_with(
    requests: &[Request],
    engine: &str,
    out: Option<&Utf8Path>,
    timeout: Duration,
) -> Result<Receipts> {
    let mut running: Option<Engine> = None;
    let mut receipts = Vec::with_capacity(requests.len());
    for request in requests {
        let failed = |why: String| Receipt {
            request: request.id.clone(),
            status: Status::Failed,
            output: json!({ "reason": why }),
            runner: "lim".to_owned(),
        };
        if request.kind == crate::program::PROGRAM_BUILD {
            receipts.push(match out {
                Some(out) => crate::program::build(request, out),
                None => failed(
                    "programs are built only when asked for: `lim make`, or \
                     `lim effects run --build-programs DIR`"
                        .to_owned(),
                ),
            });
            continue;
        }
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
            slot @ None => slot.insert(Engine::start(engine, timeout)?),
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// A request for one position.
    fn requests() -> Vec<Request> {
        let dir = Utf8Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/chess");
        let requests = requests_for(&dir.join("positions.fen"), None).expect("requests");
        requests.requests.into_iter().take(1).collect()
    }

    /// `run_with` on another thread; its error, or a panic if it does not
    /// return within `limit`.
    fn error_within(engine: &str, limit: Duration) -> String {
        let requests = requests();
        assert_eq!(requests.len(), 1);
        let engine = engine.to_owned();
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let result = run_with(&requests, &engine, None, Duration::from_millis(500));
            let _ = sender.send(result.map(|_| ()).map_err(|error| format!("{error:#}")));
        });
        receiver
            .recv_timeout(limit)
            .expect("the runner returns")
            .expect_err("the engine does not answer")
    }

    #[test]
    fn an_engine_that_never_answers_is_an_error_not_a_hang() {
        let error = error_within("cat", Duration::from_secs(20));
        assert_eq!(
            error,
            "the chess engine `cat` did not answer `uciok` within 0.5 s; is it a UCI engine?"
        );
    }

    /// Write an executable script at `path`. The text goes to a second
    /// file, and `cp` writes the script, so this process never holds the
    /// script open for writing: a child another test thread forked at that
    /// moment would inherit it, and running the script would fail with
    /// "Text file busy" (ETXTBSY) until that child execs.
    fn write_script(path: &std::path::Path, text: &str) {
        let draft = path.with_extension("draft");
        std::fs::write(&draft, text).unwrap();
        let copied = Command::new("cp").arg(&draft).arg(path).status().unwrap();
        assert!(copied.success());
        std::fs::remove_file(&draft).unwrap();
        std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
    }

    #[test]
    fn an_engine_that_stops_answering_is_an_error_not_a_hang() {
        let dir = std::env::temp_dir().join(format!("lim-silent-engine-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("engine.sh");
        write_script(&script, "#!/bin/sh\nread x\necho uciok\nexec sleep 1000\n");
        let error = error_within(script.to_str().unwrap(), Duration::from_secs(20));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(error.contains("did not answer `readyok`"), "{error}");
    }

    /// A wrapper script's own engine is stopped with the script: the child
    /// says which process it is, and it must be gone once the runner gives
    /// up.
    #[test]
    fn what_a_stopped_engine_started_is_stopped_too() {
        let dir = std::env::temp_dir().join(format!("lim-wrapped-engine-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("engine.sh");
        let pid = dir.join("pid");
        write_script(
            &script,
            &format!(
                "#!/bin/sh\nsleep 1000 &\necho $! > '{}'\nwait\n",
                pid.display()
            ),
        );
        let error = error_within(script.to_str().unwrap(), Duration::from_mins(1));
        assert!(error.contains("did not answer `uciok`"), "{error}");
        let child = std::fs::read_to_string(&pid).unwrap();
        // Killed, it is gone or waits to be reaped by whoever adopted it.
        // The signal is sent before the runner returns but acts after.
        let mut state = String::new();
        for _ in 0..500 {
            let ps = Command::new("ps")
                .args(["-o", "stat=", "-p", child.trim()])
                .output()
                .unwrap();
            state = String::from_utf8_lossy(&ps.stdout).trim().to_owned();
            if state.is_empty() || state.starts_with('Z') {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(state.is_empty() || state.starts_with('Z'), "{state}");
    }

    #[test]
    fn an_engine_that_exits_says_so() {
        let error = error_within("true", Duration::from_secs(20));
        // Whether it exits before or after `uci` is written is a race.
        assert!(
            error.starts_with("the chess engine `true` exited ")
                && error.ends_with("; is it a UCI engine?"),
            "{error}"
        );
    }
}
