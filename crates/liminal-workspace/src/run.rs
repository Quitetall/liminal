//! Code blocks that keep their output: the blocks a page marks `run`, the
//! receipts `lim run` keeps for them, and what a page shows under each.
//!
//! A fenced code block whose info string says `run` after its language,
//! such as ```` ```python run ```` or ```` ```sh run {#tally} ````, asks
//! to be run. Nothing here runs anything: reading, checking and building a
//! page only look its output up. `lim run` runs blocks, and so does an
//! editor's `liminal.run` command, when someone asks.
//!
//! Running a block is a piece of work in the effect contract
//! (`liminal_effect`): a [`Request`] of kind [`KIND`] whose input is the
//! block's language, the program that runs it ([`Language::runner`]) and its
//! code, so its id is the hash of exactly what decides the output. `lim run`
//! writes the [`Receipt`] to `.liminal/receipts/ID.json` under the
//! workspace root ([`RECEIPTS`]): a receipts file holding that one receipt.
//! Its output names the file and the block it was run for, so a block
//! whose code changed since is found [`RunState::Stale`], and shows its old
//! output marked so.
//!
//! A block is named by its id (`{#tally}`), or else by its place among the
//! page's blocks marked `run`: `1`, `2` and so on.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cir::view::NodeRef;
use liminal_dialect::html::{Rendered, escape_html};
use liminal_dialect::line_index::{Encoding, LineIndex};
use liminal_dialect::{Code, HirValue, Problem, author};
use liminal_effect::{CONTRACT_VERSION, Declared, Receipt, Receipts, Request, Status};
use liminal_prose::kinds::CODE_BLOCK;
use serde_json::{Value, json};

use crate::anchors::node_range;

/// The kind of request that runs a code block.
pub const KIND: &str = "code.run";

/// The kind of result a run is: the block's output.
pub const RESULT_KIND: &str = "code.output";

/// The relation from a block's output to the block.
pub const RELATION: &str = "code.output-of";

/// Where the receipts of runs are kept, from the workspace root.
pub const RECEIPTS: &str = ".liminal/receipts";

/// The largest receipt file read, in bytes. `[run] max_output` keeps a
/// receipt's output far below it.
pub const MAX_RECEIPT_BYTES: u64 = 16 << 20;

/// A language `lim run` runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    /// `sh`, `shell`: the system's shell.
    Sh,
    /// `bash`.
    Bash,
    /// `python`, `python3`, `py`: Python 3.
    Python,
    /// `c`: compiled with `cc`, then run.
    C,
    /// `rust`, `rs`: compiled with `rustc`, then run.
    Rust,
    /// `lean`, `lean4`: run with `lean --run`.
    Lean,
    /// `tessel`: translated to C by Liminal, compiled with `cc`, then run.
    Tessel,
}

impl Language {
    /// Every language, in the order the guide lists them.
    pub const ALL: [Self; 7] = [
        Self::Sh,
        Self::Bash,
        Self::Python,
        Self::C,
        Self::Rust,
        Self::Lean,
        Self::Tessel,
    ];

    /// The language an info string's first word names, in any case, with or
    /// without a `language-` prefix.
    #[must_use]
    pub fn of_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        let name = name.strip_prefix("language-").unwrap_or(&name);
        Some(match name {
            "sh" | "shell" => Self::Sh,
            "bash" => Self::Bash,
            "python" | "python3" | "py" => Self::Python,
            "c" => Self::C,
            "rust" | "rs" => Self::Rust,
            "lean" | "lean4" => Self::Lean,
            "tessel" => Self::Tessel,
            _ => return None,
        })
    }

    /// The language's own name, as receipts and messages give it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Sh => "sh",
            Self::Bash => "bash",
            Self::Python => "python",
            Self::C => "c",
            Self::Rust => "rust",
            Self::Lean => "lean",
            Self::Tessel => "tessel",
        }
    }

    /// What runs a block of the language, as a request names it: part of
    /// what decides the output, so a change to how `lim run` runs a
    /// language changes this, and the receipts made before no longer
    /// answer. It names programs, not their versions: telling the version
    /// would mean running them while reading.
    #[must_use]
    pub fn runner(self) -> &'static str {
        match self {
            Self::Sh => "sh FILE",
            Self::Bash => "bash FILE",
            Self::Python => "python3 FILE",
            Self::C => "cc -O2 -std=gnu11, then the program",
            Self::Rust => "rustc --edition 2024 -O, then the program",
            Self::Lean => "lean --run FILE",
            Self::Tessel => "tessel to C, cc -O2 -std=gnu11, then the program",
        }
    }
}

/// What a code block's info string and the author's attributes say about
/// running it: its language as written and the id it is given, if it is
/// marked `run`.
///
/// The language is the info string's first word, or, when the info string
/// is only an attribute block (`{.python .run}`), the first class other
/// than `run`. The block is marked by a later word `run`, or a class
/// `run`. The id is the author's (`{#tally}`), from the attributes the
/// Markdown superset gives the block or from an attribute block in the
/// info string, as GitHub Flavored Markdown keeps it.
fn marked(
    info: &str,
    author_id: Option<&str>,
    classes: &[String],
) -> Option<(String, Option<String>)> {
    let (head, braces) = match info.find('{') {
        Some(at) => {
            let inside = &info[at + 1..];
            (&info[..at], inside.split('}').next().unwrap_or(inside))
        }
        None => (info, ""),
    };
    let mut written_id = None;
    let mut written_classes = Vec::new();
    for token in braces.split_ascii_whitespace() {
        if let Some(id) = token.strip_prefix('#').filter(|id| !id.is_empty()) {
            written_id = Some(id);
        } else if let Some(class) = token.strip_prefix('.').filter(|c| !c.is_empty()) {
            written_classes.push(class);
        }
    }
    let all_classes = || {
        classes
            .iter()
            .map(String::as_str)
            .chain(written_classes.iter().copied())
    };
    let mut words = head.split_ascii_whitespace();
    let language = match words.next() {
        Some(first) => first.to_owned(),
        None => all_classes().find(|class| *class != "run")?.to_owned(),
    };
    if language == "lim-query" {
        return None;
    }
    let run = words.any(|word| word == "run") || all_classes().any(|class| class == "run");
    if !run {
        return None;
    }
    let id = author_id
        .filter(|id| !id.is_empty())
        .or(written_id)
        .map(str::to_owned);
    Some((language, id))
}

/// What is known of a block's output.
#[derive(Debug, Clone, PartialEq)]
pub enum RunState {
    /// `lim run` cannot run the block's language.
    Unsupported,
    /// No receipt answers the block.
    NotRun,
    /// The receipt for the block's code as it is.
    Ran(Arc<Receipt>),
    /// No receipt for the block's code as it is, but one for the block as
    /// it was: its output is out of date.
    Stale(Arc<Receipt>),
}

impl RunState {
    /// The receipt, fresh or stale, if there is one.
    #[must_use]
    pub fn receipt(&self) -> Option<&Receipt> {
        match self {
            Self::Ran(receipt) | Self::Stale(receipt) => Some(receipt),
            Self::Unsupported | Self::NotRun => None,
        }
    }
}

/// A code block marked `run`.
#[derive(Debug, Clone, PartialEq)]
pub struct RunBlock {
    /// The code block's bytes.
    pub range: Range<usize>,
    /// Its name: its id, or else its place among the page's blocks marked
    /// `run`, from 1.
    pub name: String,
    /// The id its author gave it.
    pub id: Option<String>,
    /// Its language as written, such as `python` or `py`.
    pub language: String,
    /// The work of running it, if `lim run` can.
    pub request: Option<Request>,
    /// What is known of its output.
    pub state: RunState,
}

impl RunBlock {
    /// The language `lim run` runs it as, if it can.
    #[must_use]
    pub fn runs_as(&self) -> Option<Language> {
        Language::of_name(&self.language)
    }

    /// Its code, if `lim run` can run it.
    #[must_use]
    pub fn code(&self) -> Option<&str> {
        self.request.as_ref()?.input.get("code")?.as_str()
    }
}

/// The request to run `code`, written in `language`, the block `block` of
/// the page `file`.
#[must_use]
pub fn request(file: &str, block: &str, language: Language, code: &str) -> Request {
    Request::new(
        KIND,
        format!("code.block:{file}#{block}"),
        json!({
            "language": language.name(),
            "runner": language.runner(),
            "code": code,
        }),
        Declared {
            determinism: "Nondeterministic".to_owned(),
            effect: "AtMostOnce".to_owned(),
            partiality: "ExplicitGaps".to_owned(),
        },
        RESULT_KIND,
        RELATION,
    )
}

/// The receipts of runs in a workspace's [`RECEIPTS`] directory, by request
/// and by the block each was made for.
#[derive(Debug, Clone, Default)]
pub struct RunReceipts {
    /// Whether the directory is there: then a block with no receipt is a
    /// problem, as a request with none is when receipts are given.
    present: bool,
    by_request: HashMap<String, Arc<Receipt>>,
    /// By file and block name, in the order of their request ids.
    by_block: HashMap<(String, String), Vec<Arc<Receipt>>>,
}

/// The file and block a run's receipt says it was made for.
fn made_for(receipt: &Receipt) -> Option<(String, String)> {
    let field = |key: &str| receipt.output.get(key)?.as_str().map(str::to_owned);
    Some((field("file")?, field("block")?))
}

/// Whether `name` is a receipt file's name: a request id (64 lower-case hex
/// digits) and `.json`.
fn receipt_file_name(name: &str) -> Option<&str> {
    let id = name.strip_suffix(".json")?;
    (id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    .then_some(id)
}

/// Whether `name`, a file's name relative to a workspace root and
/// `/`-separated, is that of a receipt file of [`RECEIPTS`].
#[must_use]
pub fn is_receipt(name: &str) -> bool {
    name.strip_prefix(RECEIPTS)
        .and_then(|rest| rest.strip_prefix('/'))
        .and_then(receipt_file_name)
        .is_some()
}

/// The receipt file of the request `id` under the workspace root `root`.
#[must_use]
pub fn receipt_path(root: &Utf8Path, id: &str) -> Utf8PathBuf {
    crate::config::under(root, RECEIPTS).join(format!("{id}.json"))
}

/// Whether `path` is a directory itself, not a symbolic link to one.
fn real_dir(path: &Utf8Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

/// The receipt in the file `path`, made for the request `id`: a receipts
/// file of [`CONTRACT_VERSION`] whose first receipt answers `id`. `None` if
/// it is not a regular file, is larger than [`MAX_RECEIPT_BYTES`], or does
/// not say that.
fn read_receipt(path: &Utf8Path, id: &str) -> Option<Receipt> {
    let before = std::fs::symlink_metadata(path).ok()?;
    if !before.is_file() || before.len() > MAX_RECEIPT_BYTES {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let opened = file.metadata().ok()?;
        if (opened.dev(), opened.ino()) != (before.dev(), before.ino()) {
            return None;
        }
    }
    let bytes = crate::load::read_capped(file, MAX_RECEIPT_BYTES, before.len()).ok()??;
    let receipts: Receipts = serde_json::from_slice(&bytes).ok()?;
    if receipts.version != CONTRACT_VERSION {
        return None;
    }
    receipts
        .receipts
        .into_iter()
        .next()
        .filter(|receipt| receipt.request == id)
}

impl RunReceipts {
    /// The receipts under the workspace root `root`. A directory that is
    /// not there, or is reached through a symbolic link, holds none; so
    /// does a file that is not a receipt file of its name (see
    /// [`receipt_path`]), and one that cannot be read.
    #[must_use]
    pub fn read(root: &Utf8Path) -> Self {
        let dir = crate::config::under(root, RECEIPTS);
        let parent = crate::config::under(root, ".liminal");
        if !real_dir(&parent) || !real_dir(&dir) {
            return Self::default();
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return Self::default();
        };
        let mut names: Vec<String> = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| receipt_file_name(name).is_some())
            .collect();
        names.sort();
        let receipts = names.iter().filter_map(|name| {
            let id = receipt_file_name(name)?;
            read_receipt(&dir.join(name), id)
        });
        let mut found = Self::from_receipts(receipts);
        found.present = true;
        found
    }

    /// The receipts `receipts`, as if read from a directory that is there.
    /// Of two for one request, the first is kept.
    #[must_use]
    pub fn from_receipts(receipts: impl IntoIterator<Item = Receipt>) -> Self {
        let mut found = Self {
            present: true,
            ..Self::default()
        };
        for receipt in receipts {
            if found.by_request.contains_key(&receipt.request) {
                continue;
            }
            let receipt = Arc::new(receipt);
            if let Some(block) = made_for(&receipt) {
                found
                    .by_block
                    .entry(block)
                    .or_default()
                    .push(Arc::clone(&receipt));
            }
            found.by_request.insert(receipt.request.clone(), receipt);
        }
        for receipts in found.by_block.values_mut() {
            receipts.sort_by(|a, b| a.request.cmp(&b.request));
        }
        found
    }

    /// Whether the receipts directory is there.
    #[must_use]
    pub fn is_present(&self) -> bool {
        self.present
    }

    /// How many receipts there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.by_request.len()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_request.is_empty()
    }

    /// The receipt for the request `id`.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Arc<Receipt>> {
        self.by_request.get(id)
    }

    /// The receipts made for the block `block` of the page `file`, in the
    /// order of their request ids.
    #[must_use]
    pub fn of_block(&self, file: &str, block: &str) -> &[Arc<Receipt>] {
        self.by_block
            .get(&(file.to_owned(), block.to_owned()))
            .map_or(&[], Vec::as_slice)
    }

    /// What is known of the output of `request`, made for the block
    /// `block` of `file`: its receipt, or else one for the block as it was.
    fn state(&self, request: &Request, file: &str, block: &str) -> RunState {
        if let Some(receipt) = self.get(&request.id) {
            return RunState::Ran(Arc::clone(receipt));
        }
        match self.of_block(file, block).first() {
            Some(receipt) => RunState::Stale(Arc::clone(receipt)),
            None => RunState::NotRun,
        }
    }
}

/// Whether `text` may hold a block marked `run`: whether it says `run` at
/// all. Pages that do not are not walked for them.
#[must_use]
pub fn may_hold_runs(text: &str) -> bool {
    text.contains("run")
}

/// The code blocks marked `run` in `document`, the page `file`, in source
/// order, each with what `receipts` hold for it. Shared nodes, and what
/// code blocks hold, are not looked into.
#[must_use]
pub fn blocks(document: NodeRef<'_>, file: &str, receipts: &RunReceipts) -> Vec<RunBlock> {
    let mut found = Vec::new();
    let mut stack: Vec<NodeRef<'_>> = document.children().rev().collect();
    while let Some(node) = stack.pop() {
        if node.is_shared() {
            continue;
        }
        if !node.is(CODE_BLOCK) {
            stack.extend(node.children().rev());
            continue;
        }
        let info = node.str_attr("info").unwrap_or("");
        let classes: Vec<String> = match node.attr(author::CLASS) {
            Some(HirValue::List(values)) => values
                .iter()
                .filter_map(|value| match value {
                    HirValue::String(class) => Some(class.clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        let Some((language, id)) = marked(info, node.str_attr(author::ID), &classes) else {
            continue;
        };
        let name = id.clone().unwrap_or_else(|| (found.len() + 1).to_string());
        let code = node.own_literal().unwrap_or("");
        let request = Language::of_name(&language).map(|runs| request(file, &name, runs, code));
        let state = request.as_ref().map_or(RunState::Unsupported, |request| {
            receipts.state(request, file, &name)
        });
        found.push(RunBlock {
            range: node_range(node),
            name,
            id,
            language,
            request,
            state,
        });
    }
    found
}

/// The problems of `blocks`, the blocks of the page `file`, whose lines are
/// `lines`, each at its block's first line: a block `lim run` cannot run;
/// one whose receipt says it could not be run; one whose code changed
/// since it was run; and, when the receipts directory is there
/// (`present`), one not run yet.
#[must_use]
pub fn problems(file: &str, blocks: &[RunBlock], lines: &LineIndex, present: bool) -> Vec<Problem> {
    let mut found = Vec::new();
    for block in blocks {
        let line = lines.line_col(block.range.start, Encoding::Utf8).line;
        let range = lines.line(line).map_or(block.range.clone(), |line| {
            block.range.start..line.end.max(block.range.start)
        });
        let at = |code: Code, says: String| {
            Problem::new(code, says)
                .in_file(file)
                .at(range.clone(), lines)
        };
        let alone = format!("`--block {}` runs this one alone", block.name);
        match &block.state {
            RunState::Unsupported => {
                let says = if block.language.is_empty() {
                    "a block with no language cannot be run; it is shown as code".to_owned()
                } else {
                    format!(
                        "`{}` blocks cannot be run, so this one is shown as code",
                        block.language
                    )
                };
                found.push(at(Code::UnrunnableBlock, says));
            }
            RunState::NotRun if present => found.push(
                at(
                    Code::NoReceipt,
                    "this block has not been run yet".to_owned(),
                )
                .with_help(format!("run it with `lim run`; {alone}")),
            ),
            RunState::Stale(_) => found.push(
                at(
                    Code::StaleRun,
                    "this block changed since it was run; the output shown is from before"
                        .to_owned(),
                )
                .with_help(format!("run it again with `lim run`; {alone}")),
            ),
            RunState::Ran(receipt) if receipt.status == Status::Failed => {
                let why = receipt
                    .output
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("the receipt does not say why");
                found.push(
                    at(
                        Code::FailedReceipt,
                        format!("this block could not be run: {why}"),
                    )
                    .with_help(format!(
                        "fix that, then run it again with `lim run`; {alone}"
                    )),
                );
            }
            RunState::NotRun | RunState::Ran(_) => {}
        }
    }
    found
}

/// A field of a run's output that is a string.
fn text_field<'r>(receipt: &'r Receipt, key: &str) -> &'r str {
    receipt
        .output
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// Write `text`, a stream of a run's output, as a `<pre>` of class `class`.
fn stream(out: &mut String, class: &str, text: &str) {
    if text.is_empty() {
        return;
    }
    out.push_str("<pre class=\"");
    out.push_str(class);
    out.push_str("\"><samp>");
    escape_html(text, out);
    out.push_str("</samp></pre>\n");
}

/// The HTML a page shows under `block`: its output, with what went wrong
/// and whether it is out of date. `None` for a block not run, and for one
/// that ran, printed nothing and exited 0.
#[must_use]
pub fn output_html(block: &RunBlock) -> Option<String> {
    let (receipt, stale) = match &block.state {
        RunState::Ran(receipt) => (receipt, false),
        RunState::Stale(receipt) => (receipt, true),
        RunState::Unsupported | RunState::NotRun => return None,
    };
    let mut notes: Vec<String> = Vec::new();
    if stale {
        notes.push("Out of date: the code changed since this ran.".to_owned());
    }
    let mut body = String::new();
    if receipt.status == Status::Failed {
        let why = text_field(receipt, "reason");
        let mut said = String::from("Not run");
        if !why.is_empty() {
            said.push_str(": ");
            said.push_str(why);
        }
        said.push('.');
        notes.push(said);
    } else {
        stream(
            &mut body,
            "liminal-run-stdout",
            text_field(receipt, "stdout"),
        );
        stream(
            &mut body,
            "liminal-run-stderr",
            text_field(receipt, "stderr"),
        );
        let number = |key: &str| receipt.output.get(key).and_then(Value::as_i64);
        if receipt.output.get("timed_out").and_then(Value::as_bool) == Some(true) {
            notes.push(match number("timeout") {
                Some(seconds) => format!("Stopped after {seconds} s."),
                None => "Stopped: it took too long.".to_owned(),
            });
        } else if let Some(signal) = number("signal") {
            notes.push(format!("Ended by signal {signal}."));
        } else if let Some(exit) = number("exit").filter(|exit| *exit != 0) {
            notes.push(format!("Exit status {exit}."));
        }
    }
    if body.is_empty() && notes.is_empty() {
        return None;
    }
    let mut out = String::from("<div class=\"liminal-run");
    if stale {
        out.push_str(" liminal-run-stale");
    }
    out.push_str("\">\n");
    out.push_str(&body);
    for note in notes {
        out.push_str("<p class=\"liminal-run-status\">");
        escape_html(&note, &mut out);
        out.push_str("</p>\n");
    }
    out.push_str("</div>");
    Some(out)
}

/// Write the output of each of `blocks` into `rendered`, after the block,
/// which the page was asked to mark (see
/// `liminal_dialect::html::Page::with_marks`). The places in the HTML
/// that `rendered` notes after each output move with what follows them.
pub fn insert_outputs(rendered: &mut Rendered, blocks: &[RunBlock]) {
    let mut inserts: Vec<(usize, String)> = rendered
        .marked
        .iter()
        .filter_map(|(html, source)| {
            let block = blocks.iter().find(|block| block.range == *source)?;
            let mut text = String::from("\n");
            text.push_str(&output_html(block)?);
            Some((html.end, text))
        })
        .collect();
    if inserts.is_empty() {
        return;
    }
    inserts.sort_by_key(|(at, _)| *at);
    let old = std::mem::take(&mut rendered.html);
    let added: usize = inserts.iter().map(|(_, text)| text.len()).sum();
    let mut html = String::with_capacity(old.len() + added);
    let mut last = 0;
    for (at, text) in &inserts {
        html.push_str(&old[last..*at]);
        html.push_str(text);
        last = *at;
    }
    html.push_str(&old[last..]);
    rendered.html = html;
    // A place at or after an insertion moves past it; the end of what was
    // marked, where its output goes, stays.
    let before = |at: usize, inclusive: bool| -> usize {
        inserts
            .iter()
            .take_while(|(point, _)| if inclusive { *point <= at } else { *point < at })
            .map(|(_, text)| text.len())
            .sum()
    };
    let shift = |range: &mut Range<usize>| {
        let start = range.start + before(range.start, true);
        let end = range.end + before(range.end, false);
        *range = start..end.max(start);
    };
    for (range, _) in &mut rendered.hrefs {
        shift(range);
    }
    for (range, _) in &mut rendered.marked {
        shift(range);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks(info: &str) -> Option<(String, Option<String>)> {
        marked(info, None, &[])
    }

    #[test]
    fn info_strings_mark_blocks_to_run() {
        assert_eq!(marks("python run"), Some(("python".to_owned(), None)));
        assert_eq!(
            marks("sh run {#tally}"),
            Some(("sh".to_owned(), Some("tally".to_owned())))
        );
        assert_eq!(
            marks("sh {#tally .run}"),
            Some(("sh".to_owned(), Some("tally".to_owned())))
        );
        assert_eq!(
            marks("{.python .run #x}"),
            Some(("python".to_owned(), Some("x".to_owned())))
        );
        assert_eq!(
            marks("sh run :results output"),
            Some(("sh".to_owned(), None))
        );
        assert_eq!(marks("ruby run"), Some(("ruby".to_owned(), None)));
        for not in [
            "python",
            "run",
            "",
            "python title=run.py",
            "lim-query run",
            "{.run}",
        ] {
            assert_eq!(marks(not), None, "{not}");
        }
        // The superset's attributes.
        assert_eq!(
            marked("", Some("x"), &["python".to_owned(), "run".to_owned()]),
            Some(("python".to_owned(), Some("x".to_owned())))
        );
        assert_eq!(
            marked("sh run", Some("y"), &[]),
            Some(("sh".to_owned(), Some("y".to_owned())))
        );
    }

    #[test]
    fn languages_by_name() {
        assert_eq!(Language::of_name("Python"), Some(Language::Python));
        assert_eq!(Language::of_name("language-rs"), Some(Language::Rust));
        assert_eq!(Language::of_name("lean4"), Some(Language::Lean));
        assert_eq!(Language::of_name("ruby"), None);
        for language in Language::ALL {
            assert_eq!(Language::of_name(language.name()), Some(language));
        }
    }

    #[test]
    fn a_request_is_keyed_by_what_decides_the_output() {
        let a = request("a.md", "1", Language::Python, "print(1)\n");
        let moved = request("b/c.md", "tally", Language::Python, "print(1)\n");
        assert_eq!(a.id, moved.id, "the place does not decide the output");
        assert_ne!(a.subject, moved.subject);
        assert_ne!(
            a.id,
            request("a.md", "1", Language::Python, "print(2)\n").id
        );
        assert_ne!(a.id, request("a.md", "1", Language::Sh, "print(1)\n").id);
        assert_eq!(a.kind, KIND);
        assert_eq!(a.id.len(), 64);
    }

    #[test]
    fn receipt_file_names() {
        let id = "0123456789abcdef".repeat(4);
        assert!(is_receipt(&format!(".liminal/receipts/{id}.json")));
        assert!(!is_receipt(&format!(
            ".liminal/receipts/{}.json",
            id.to_uppercase()
        )));
        assert!(!is_receipt(&format!(".liminal/receipts/x/{id}.json")));
        assert!(!is_receipt(".liminal/receipts/abc.json"));
        assert!(!is_receipt(&format!("notes/{id}.json")));
        assert_eq!(
            receipt_path(Utf8Path::new("."), &id),
            Utf8PathBuf::from(format!(".liminal/receipts/{id}.json"))
        );
    }

    fn receipt(request: &Request, status: Status, output: Value) -> Receipt {
        Receipt {
            request: request.id.clone(),
            status,
            output,
            runner: "test".to_owned(),
        }
    }

    #[test]
    fn a_block_is_fresh_stale_or_not_run() {
        let old = request("a.md", "t", Language::Sh, "echo 1\n");
        let new = request("a.md", "t", Language::Sh, "echo 2\n");
        let receipts = RunReceipts::from_receipts([receipt(
            &old,
            Status::Ok,
            json!({ "file": "a.md", "block": "t", "stdout": "1\n", "stderr": "", "exit": 0 }),
        )]);
        assert!(matches!(
            receipts.state(&old, "a.md", "t"),
            RunState::Ran(_)
        ));
        assert!(matches!(
            receipts.state(&new, "a.md", "t"),
            RunState::Stale(_)
        ));
        assert_eq!(receipts.state(&new, "a.md", "u"), RunState::NotRun);
        // The same code elsewhere has the same output.
        assert!(matches!(
            receipts.state(&old, "b.md", "1"),
            RunState::Ran(_)
        ));
    }

    #[test]
    fn output_is_escaped_and_says_what_went_wrong() {
        let request = request("a.md", "1", Language::Sh, "x");
        let block = |state| RunBlock {
            range: 0..1,
            name: "1".to_owned(),
            id: None,
            language: "sh".to_owned(),
            request: Some(request.clone()),
            state,
        };
        let ran = |output: Value| {
            output_html(&block(RunState::Ran(Arc::new(receipt(
                &request,
                Status::Ok,
                output,
            )))))
        };
        assert_eq!(
            ran(json!({ "stdout": "<b>\n", "stderr": "warn\n", "exit": 2 })).unwrap(),
            "<div class=\"liminal-run\">\n\
             <pre class=\"liminal-run-stdout\"><samp>&lt;b&gt;\n</samp></pre>\n\
             <pre class=\"liminal-run-stderr\"><samp>warn\n</samp></pre>\n\
             <p class=\"liminal-run-status\">Exit status 2.</p>\n</div>"
        );
        assert_eq!(ran(json!({ "stdout": "", "stderr": "", "exit": 0 })), None);
        assert!(
            ran(json!({ "stdout": "", "timed_out": true, "timeout": 3, "exit": null }))
                .unwrap()
                .contains("Stopped after 3 s.")
        );
        let stale = output_html(&block(RunState::Stale(Arc::new(receipt(
            &request,
            Status::Ok,
            json!({ "stdout": "", "exit": 0 }),
        )))))
        .unwrap();
        assert!(stale.starts_with("<div class=\"liminal-run liminal-run-stale\">"));
        assert!(stale.contains("Out of date"));
        let failed = output_html(&block(RunState::Ran(Arc::new(receipt(
            &request,
            Status::Failed,
            json!({ "reason": "python3 is not installed" }),
        )))))
        .unwrap();
        assert!(
            failed.contains("Not run: python3 is not installed."),
            "{failed}"
        );
        assert_eq!(output_html(&block(RunState::NotRun)), None);
    }

    #[test]
    fn outputs_go_after_their_blocks_and_move_what_follows() {
        let request = request("a.md", "1", Language::Sh, "x");
        let block = RunBlock {
            range: 10..20,
            name: "1".to_owned(),
            id: None,
            language: "sh".to_owned(),
            request: Some(request.clone()),
            state: RunState::Ran(Arc::new(receipt(
                &request,
                Status::Ok,
                json!({ "stdout": "hi\n", "exit": 0 }),
            ))),
        };
        let html = "<pre>x</pre>\n<a href=\"b\">b</a>\n";
        let mut rendered = Rendered {
            html: html.to_owned(),
            unrendered: std::collections::BTreeSet::new(),
            duplicate_ids: std::collections::BTreeSet::new(),
            hrefs: vec![(22..23, 30..31)],
            warnings: Vec::new(),
            marked: vec![(0..12, 10..20)],
        };
        insert_outputs(&mut rendered, &[block]);
        assert!(rendered.html.starts_with(
            "<pre>x</pre>\n<div class=\"liminal-run\">\n<pre class=\"liminal-run-stdout\">"
        ));
        assert_eq!(&rendered.html[rendered.marked[0].0.clone()], "<pre>x</pre>");
        assert_eq!(&rendered.html[rendered.hrefs[0].0.clone()], "b");
    }
}
