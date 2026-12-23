//! `liminal.run`: `lim run` for a page, as a child process, when the client
//! asks for it with `workspace/executeCommand`. Nothing else in the server
//! runs a code block: it only reads the output `lim run` keeps.
//!
//! The run goes on a thread of its own, and the request is answered when
//! it ends, so the server answers other requests meanwhile. A run still
//! going when the server stops is killed, and with it every block it
//! started (`lim run` puts each in a process group that dies with it).

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::str::FromStr;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::Duration;

use liminal_workspace::{Encoding, RunBlock, RunState};
use lsp_server::{ErrorCode, RequestId};
use lsp_types::Uri;
use serde_json::{Value, json};

use crate::convert;
use crate::server::{Event, Failure, failure};

/// The most bytes of what `lim run` writes on standard error that are read.
const READ_LIMIT: u64 = 1 << 20;

/// How often a running `lim run` is looked at.
const POLL: Duration = Duration::from_millis(20);

/// A run that ended.
#[derive(Debug)]
pub(crate) struct RunDone {
    /// The request to answer.
    pub(crate) id: RequestId,
    /// The folder's index.
    pub(crate) folder: usize,
    /// The page, from the folder's root.
    pub(crate) name: String,
    /// `lim run`'s exit status, or why it did not end by itself.
    pub(crate) status: Result<i32, String>,
    /// What it wrote on standard error: JSON lines.
    pub(crate) messages: Vec<Value>,
}

/// The runs going on, by a number of their own.
#[derive(Debug, Default)]
pub(crate) struct Runs {
    children: Arc<Mutex<HashMap<u64, Child>>>,
    next: u64,
}

/// What a run is of.
pub(crate) struct Asked<'a> {
    /// The `lim` executable.
    pub(crate) lim: &'a Path,
    /// The folder's root, where output is kept.
    pub(crate) root: &'a Path,
    /// The page.
    pub(crate) file: PathBuf,
    /// The blocks to run, by name; none runs them all.
    pub(crate) blocks: Vec<String>,
}

impl Runs {
    /// Start `lim run` as `asked` says, for the request `id` about the page
    /// `name` of folder `folder`; `events` hears when it ends.
    pub(crate) fn start(
        &mut self,
        asked: &Asked<'_>,
        (id, folder, name): (RequestId, usize, String),
        events: mpsc::Sender<Event>,
    ) -> Result<(), String> {
        let mut command = Command::new(asked.lim);
        command
            .arg("run")
            .arg(&asked.file)
            .arg("--root")
            .arg(asked.root)
            .args(["--message-format", "json", "--color", "never"]);
        // `--block=NAME`, so that a name that starts with `-` is a name.
        for block in &asked.blocks {
            command.arg(format!("--block={block}"));
        }
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("cannot start {}: {error}", asked.lim.display()))?;
        let stderr = child.stderr.take();
        self.next += 1;
        let key = self.next;
        lock(&self.children).insert(key, child);
        let children = Arc::clone(&self.children);
        let spawned = std::thread::Builder::new()
            .name("lim-lsp-run".to_owned())
            .spawn(move || {
                let reader = stderr.map(|pipe| {
                    std::thread::spawn(move || {
                        let mut text = String::new();
                        let _ = pipe.take(READ_LIMIT).read_to_string(&mut text);
                        text
                    })
                });
                let status = wait(&children, key);
                let text = reader
                    .and_then(|reader| reader.join().ok())
                    .unwrap_or_default();
                let messages = text
                    .lines()
                    .filter_map(|line| serde_json::from_str(line).ok())
                    .collect();
                let _ = events.send(Event::Ran(Box::new(RunDone {
                    id,
                    folder,
                    name,
                    status,
                    messages,
                })));
            });
        if let Err(error) = spawned {
            if let Some(mut child) = lock(&self.children).remove(&key) {
                let _ = child.kill();
                let _ = child.wait();
            }
            return Err(format!("cannot wait for lim run: {error}"));
        }
        Ok(())
    }

    /// Kill every run going on.
    pub(crate) fn stop_all(&self) {
        let stopped: Vec<Child> = lock(&self.children)
            .drain()
            .map(|(_, child)| child)
            .collect();
        for mut child in stopped {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Lock `mutex`, even one a panic left locked.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Wait for the run `key` of `children` to end: its exit status, or why it
/// has none.
fn wait(children: &Mutex<HashMap<u64, Child>>, key: u64) -> Result<i32, String> {
    loop {
        {
            let mut running = lock(children);
            let Some(child) = running.get_mut(&key) else {
                return Err("it was stopped".to_owned());
            };
            match child.try_wait() {
                Ok(Some(status)) => {
                    running.remove(&key);
                    return status
                        .code()
                        .ok_or_else(|| "it was ended by a signal".to_owned());
                }
                Ok(None) => {}
                Err(error) => {
                    running.remove(&key);
                    return Err(error.to_string());
                }
            }
        }
        std::thread::sleep(POLL);
    }
}

impl crate::server::Server {
    /// Start `liminal.run` for the request `id`, whose `params` are those of
    /// `workspace/executeCommand`: one argument, the page's URI, or
    /// `{"uri": ..., "block": ...}`, where `block` is a name or a list of
    /// names. The request is answered when the run ends ([`Self::ran`]).
    ///
    /// The page is run as it is on disk, so a buffer with changes not yet
    /// saved is refused: its output would be of other code.
    pub(crate) fn start_run(&mut self, id: RequestId, params: &Value) -> Result<(), Failure> {
        const USAGE: &str = "liminal.run takes one argument: {\"uri\": \"file:///...\", \
                             \"block\": \"name\"}, the block left out to run them all";
        let argument = params
            .get("arguments")
            .and_then(Value::as_array)
            .and_then(|arguments| arguments.first());
        let (uri, block) = match argument {
            Some(Value::String(uri)) => (uri.as_str(), None),
            Some(Value::Object(fields)) => (
                fields
                    .get("uri")
                    .and_then(Value::as_str)
                    .ok_or_else(|| failure(ErrorCode::InvalidParams, USAGE))?,
                fields.get("block"),
            ),
            _ => return Err(failure(ErrorCode::InvalidParams, USAGE)),
        };
        let blocks: Vec<String> = match block {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::String(name)) => vec![name.clone()],
            Some(Value::Array(names)) => names
                .iter()
                .map(|name| name.as_str().map(str::to_owned))
                .collect::<Option<_>>()
                .ok_or_else(|| failure(ErrorCode::InvalidParams, USAGE))?,
            Some(_) => return Err(failure(ErrorCode::InvalidParams, USAGE)),
        };
        let uri = Uri::from_str(uri).map_err(|_| failure(ErrorCode::InvalidParams, USAGE))?;
        let Some((index, name)) = self.locate(&uri) else {
            return Err(failure(
                ErrorCode::RequestFailed,
                "the page is in no workspace folder",
            ));
        };
        let Some(root) = self.folder(index).map(|folder| folder.root.clone()) else {
            return Err(failure(
                ErrorCode::RequestFailed,
                "the page's folder is gone",
            ));
        };
        let file = name
            .split('/')
            .fold(root.clone(), |path, part| path.join(part));
        if let Some(document) = self.documents.get(&(index, name.clone()))
            && !on_disk(&file, &document.text)
        {
            return Err(failure(
                ErrorCode::RequestFailed,
                format!("save {name} first: lim run runs the page as it is on disk"),
            ));
        }
        let lim = self.config.lim.clone();
        let asked = Asked {
            lim: &lim,
            root: &root,
            file,
            blocks,
        };
        let events = self.events.clone();
        self.runs
            .start(&asked, (id, index, name), events)
            .map_err(|why| failure(ErrorCode::RequestFailed, why))
    }

    /// A run ended: read the output it kept, show it, and answer the
    /// request with `lim run`'s exit status and messages, or why it
    /// failed.
    pub(crate) fn ran(&mut self, done: RunDone) {
        self.sync(done.folder, &[liminal_workspace::run::RECEIPTS.to_owned()]);
        let error = done
            .messages
            .iter()
            .find(|message| message.get("type").and_then(Value::as_str) == Some("error"))
            .and_then(|message| message.get("message").and_then(Value::as_str));
        let answer = match (&done.status, error) {
            (_, Some(error)) => Err(failure(
                ErrorCode::RequestFailed,
                format!("lim run: {error}"),
            )),
            (Ok(status), None) => Ok(json!({ "status": status, "messages": done.messages })),
            (Err(why), None) => Err(failure(
                ErrorCode::RequestFailed,
                format!("lim run {}: {why}", done.name),
            )),
        };
        self.respond(lsp_server::Response {
            id: done.id,
            response_result: answer,
        });
    }

    /// A lens over each block marked `run` that `lim run` can run, whose
    /// command runs it. Showing lenses runs nothing.
    pub(crate) fn code_lenses(&self, params: &lsp_types::CodeLensParams) -> Value {
        let uri = &params.text_document.uri;
        let Some((index, name)) = self.locate(uri) else {
            return Value::Null;
        };
        let Some(file) = self
            .folder(index)
            .and_then(|folder| folder.loaded.workspace.file(&name))
        else {
            return Value::Null;
        };
        let lenses: Vec<Value> = file
            .run_blocks
            .iter()
            .filter(|block| block.runs_as().is_some() && !block.shared)
            .map(|block| {
                let title = match &block.state {
                    RunState::NotRun | RunState::Unsupported => "Run".to_owned(),
                    RunState::Stale(_) => "Run again (out of date)".to_owned(),
                    RunState::Ran(_) => "Run again".to_owned(),
                };
                let line = file.lines.line_col(block.range.start, Encoding::Utf8).line;
                let start = file
                    .lines
                    .line(line)
                    .map_or(block.range.start, |line| line.start);
                json!({
                    "range": convert::range(&file.lines, &(start..start), self.caps.encoding),
                    "command": {
                        "title": format!("{title}: {}", block.name),
                        "command": "liminal.run",
                        "arguments": [{ "uri": uri.as_str(), "block": block.name }],
                    },
                })
            })
            .collect();
        Value::Array(lenses)
    }
}

/// Whether the file at `path` holds `text`, reading no more of it than
/// that. Text without a final line ending matches a file with one after
/// it: an editor may send its text so and write the file with one, as
/// Neovim does with 'fixeol'.
fn on_disk(path: &Path, text: &str) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut bytes = Vec::with_capacity(text.len() + 2);
    let limit = u64::try_from(text.len()).map_or(u64::MAX, |length| length.saturating_add(3));
    if file.take(limit).read_to_end(&mut bytes).is_err() {
        return false;
    }
    match bytes.strip_prefix(text.as_bytes()) {
        Some([]) => true,
        Some(b"\n" | b"\r\n") => !text.ends_with('\n'),
        _ => false,
    }
}

/// `word` as a shell reads it back: as it is if that is safe, else in
/// single quotes.
fn shell_word(word: &str) -> String {
    let plain = |c: char| {
        c.is_ascii_alphanumeric() || matches!(c, '.' | '/' | '-' | '_' | '+' | ':' | '@' | ',')
    };
    if !word.is_empty() && word.chars().all(plain) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// The most bytes of each stream a hover shows.
const HOVER_BYTES: usize = 8 << 10;

/// The length of the longest run of backticks in `text`.
fn longest_backticks(text: &str) -> usize {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    longest
}

/// `text`, which has no line break, as a Markdown code span that no
/// backtick in it can close.
fn code_span(text: &str) -> String {
    let fence = "`".repeat(longest_backticks(text) + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{text}{pad}{fence}")
}

/// `text` in a fenced block that no line of it can close.
fn fenced(text: &str) -> String {
    let fence = "`".repeat((longest_backticks(text) + 1).max(3));
    let mut shown = text;
    let mut cut = "";
    if shown.len() > HOVER_BYTES {
        let mut at = HOVER_BYTES;
        while !shown.is_char_boundary(at) {
            at -= 1;
        }
        shown = &shown[..at];
        cut = "\n…";
    }
    let newline = if shown.ends_with('\n') { "" } else { "\n" };
    format!("{fence}text\n{shown}{cut}{newline}{fence}\n")
}

/// What a hover over `block` of the page `name`, by path from its
/// folder, says: the output `lim run` kept for it, or that it has none and
/// how to run it. `None` for a block `lim run` cannot run.
pub(crate) fn hover_text(block: &RunBlock, name: &str) -> Option<String> {
    let receipt = match &block.state {
        RunState::Unsupported => return None,
        RunState::NotRun => {
            // A name with a control character is left out: a code span
            // cannot hold a line break, and a paste could split there.
            if name.chars().chain(block.name.chars()).any(char::is_control) {
                return Some("Not run yet. `lim run` runs it.".to_owned());
            }
            let page = shell_word(name);
            // `--block` refuses a name another block has too.
            return Some(if block.shared {
                format!(
                    "Not run yet. Run the page with {}.",
                    code_span(&format!("lim run {page}"))
                )
            } else {
                format!(
                    "Not run yet. Run it with {}.",
                    code_span(&format!(
                        "lim run {page} --block {}",
                        shell_word(&block.name)
                    ))
                )
            });
        }
        RunState::Ran(receipt) | RunState::Stale(receipt) => receipt,
    };
    let field = |key: &str| {
        receipt
            .output
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
    };
    let mut text = String::from("**Output**");
    if matches!(block.state, RunState::Stale(_)) {
        text.push_str(", out of date: the code changed since it ran");
    }
    text.push_str("\n\n");
    if let Some(reason) = block.not_run_because() {
        text.push_str("Not run: ");
        text.push_str(&crate::navigation::escape(reason));
        text.push('\n');
        return Some(text);
    }
    if !field("stdout").is_empty() {
        text.push_str(&fenced(field("stdout")));
    }
    if !field("stderr").is_empty() {
        text.push_str("\nStandard error:\n\n");
        text.push_str(&fenced(field("stderr")));
    }
    let number = |key: &str| receipt.output.get(key).and_then(Value::as_i64);
    if receipt.output.get("timed_out") == Some(&Value::Bool(true)) {
        text.push_str("\nStopped: it took too long.\n");
    } else if let Some(exit) = number("exit").filter(|exit| *exit != 0) {
        let _ = write!(text, "\nExit status {exit}.\n");
    } else if field("stdout").is_empty() && field("stderr").is_empty() {
        text.push_str("Nothing printed.\n");
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::code_span;

    #[test]
    fn a_code_span_cannot_be_closed_by_what_it_holds() {
        assert_eq!(code_span("lim run a.md"), "`lim run a.md`");
        assert_eq!(code_span("lim run 'a`b.md'"), "``lim run 'a`b.md'``");
        assert_eq!(code_span("lim run 'x``y'"), "```lim run 'x``y'```");
        assert_eq!(code_span("`a"), "`` `a ``");
    }
}
