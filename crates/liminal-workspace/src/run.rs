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
//! It also writes which request the block was last run for, to
//! `.liminal/receipts/blocks/HASH.json`, named by the hash of the page's
//! name and the block's ([`LastRun`]), so a block whose code changed since
//! is found [`RunState::Stale`], and shows its old output marked so.
//!
//! Receipts are read by those two names alone, as pages ask for them, and
//! held to what a run keeps: they are files anyone who can write to the
//! workspace can make.
//!
//! A block is named by its id (`{#tally}`), or else by its place among the
//! page's blocks marked `run`: `1`, `2` and so on.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Mutex};

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cir::view::NodeRef;
use liminal_dialect::html::{Rendered, escape_html};
use liminal_dialect::line_index::{Encoding, LineIndex};
use liminal_dialect::{Code, HirValue, Problem, author};
use liminal_effect::{CONTRACT_VERSION, Declared, Receipt, Receipts, Request, Status};
use liminal_prose::kinds::CODE_BLOCK;
use serde_json::{Value, json};

use crate::anchors::node_range;
use crate::config::MAX_RUN_OUTPUT;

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
    /// Whether another block marked `run` on the page has its name, as
    /// when two have one id, or an id of digits alone is a block's place.
    /// Such a block's last run is not looked up, nor kept.
    pub shared: bool,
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

    /// Why its last run could not start, if its receipt says so.
    #[must_use]
    pub fn not_run_because(&self) -> Option<&str> {
        match &self.state {
            RunState::Ran(receipt) | RunState::Stale(receipt)
                if receipt.status == Status::Failed =>
            {
                Some(
                    receipt
                        .output
                        .get("reason")?
                        .as_str()
                        .unwrap_or("it did not start"),
                )
            }
            _ => None,
        }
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

/// The receipts of runs in a workspace's [`RECEIPTS`] directory, read as
/// blocks ask for them: the receipt of a request by its id, and the request
/// a block was last run for by its place. The directory is never listed,
/// so the work of reading it is bounded by the blocks of the pages read,
/// whatever else is in it.
///
/// What is read is kept, so a page analysed again reads nothing again; a
/// workspace whose receipts change makes a new one (see
/// [`crate::Workspace::set_runs`]).
#[derive(Debug, Default)]
pub struct RunReceipts {
    /// The receipts directory, if receipts are read from one.
    dir: Option<Utf8PathBuf>,
    /// Whether the directory is there: then a block with no receipt is a
    /// problem, as a request with none is when receipts are given.
    present: bool,
    /// Receipts read or given, by request id; `None` for one with none.
    receipts: Mutex<HashMap<String, Option<Arc<Receipt>>>>,
    /// The request each block was last run for, by file and block.
    last: Mutex<HashMap<(String, String), Option<String>>>,
}

/// The file and block a run's receipt says it was made for.
fn made_for(receipt: &Receipt) -> Option<(String, String)> {
    let field = |key: &str| receipt.output.get(key)?.as_str().map(str::to_owned);
    Some((field("file")?, field("block")?))
}

/// Whether `id` could be a request id: 64 lower-case hex digits.
fn is_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The directory of the files that say which request each block was last
/// run for, under [`RECEIPTS`].
pub const LAST_RUNS: &str = "blocks";

/// Whether `name`, a file's name relative to a workspace root and
/// `/`-separated, is that of a file `lim run` writes under [`RECEIPTS`]: a
/// receipt, or what a block was last run for.
#[must_use]
pub fn is_receipt(name: &str) -> bool {
    let Some(rest) = name
        .strip_prefix(RECEIPTS)
        .and_then(|rest| rest.strip_prefix('/'))
    else {
        return false;
    };
    let rest = rest
        .strip_prefix(LAST_RUNS)
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(rest);
    rest.strip_suffix(".json").is_some_and(is_id)
}

/// The receipt file of the request `id` under the workspace root `root`.
#[must_use]
pub fn receipt_path(root: &Utf8Path, id: &str) -> Utf8PathBuf {
    crate::config::under(root, RECEIPTS).join(format!("{id}.json"))
}

/// The file that says which request the block `block` of the page `file`
/// was last run for, under the workspace root `root`: named by the hash of
/// the two.
#[must_use]
pub fn last_run_path(root: &Utf8Path, file: &str, block: &str) -> Utf8PathBuf {
    crate::config::under(root, RECEIPTS)
        .join(LAST_RUNS)
        .join(format!("{}.json", place_hash(file, block)))
}

/// The hash a block's place is known by.
fn place_hash(file: &str, block: &str) -> String {
    let mut place = String::with_capacity(file.len() + block.len() + 1);
    place.push_str(file);
    place.push('#');
    place.push_str(block);
    liminal_id::ContentHash::of(place.as_bytes()).to_hex()
}

/// What a file of [`LAST_RUNS`] holds: the block and the request it was
/// last run for.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LastRun {
    /// The page, from the workspace root.
    pub file: String,
    /// The block's name.
    pub block: String,
    /// The request it was last run for.
    pub request: String,
}

/// The largest file of [`LAST_RUNS`] read, in bytes.
const MAX_LAST_RUN_BYTES: u64 = 64 << 10;

/// The most bytes of a receipt's `reason` kept: it is said in one line.
const MAX_REASON_BYTES: usize = 1 << 10;

/// Whether `path` is a directory itself, not a symbolic link to one.
fn real_dir(path: &Utf8Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

/// The bytes of the regular file `path`, if it is one of at most `cap`
/// bytes: not a symbolic link, and on Unix the file looked at is the one
/// opened.
fn read_regular(path: &Utf8Path, cap: u64) -> Option<Vec<u8>> {
    let before = std::fs::symlink_metadata(path).ok()?;
    if !before.is_file() || before.len() > cap {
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
    crate::load::read_capped(file, cap, before.len()).ok()?
}

/// `text` cut to at most `cap` bytes, at a character boundary, with a note
/// that it was.
fn clamp(text: &mut String, cap: usize) {
    if text.len() <= cap {
        return;
    }
    let mut at = cap;
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    text.truncate(at);
    text.push_str("\n[cut]");
}

/// Hold `receipt`'s output to what a run may keep: each of standard output
/// and standard error to [`MAX_RUN_OUTPUT`] bytes, and why it failed to
/// [`MAX_REASON_BYTES`]. A receipt is a file anyone who can write to the
/// workspace can make.
fn clamp_output(receipt: &mut Receipt) {
    let Value::Object(output) = &mut receipt.output else {
        return;
    };
    let max_output = usize::try_from(MAX_RUN_OUTPUT).unwrap_or(usize::MAX);
    for (key, cap) in [
        ("stdout", max_output),
        ("stderr", max_output),
        ("reason", MAX_REASON_BYTES),
    ] {
        if let Some(Value::String(text)) = output.get_mut(key) {
            clamp(text, cap);
        }
    }
}

/// The receipt in the file `path`, made for the request `id`: a receipts
/// file of [`CONTRACT_VERSION`] whose first receipt answers `id`, its
/// output held to what a run may keep. `None` if it is not a regular file,
/// is larger than [`MAX_RECEIPT_BYTES`], or does not say that.
fn read_receipt(path: &Utf8Path, id: &str) -> Option<Receipt> {
    let bytes = read_regular(path, MAX_RECEIPT_BYTES)?;
    let receipts: Receipts = serde_json::from_slice(&bytes).ok()?;
    if receipts.version != CONTRACT_VERSION {
        return None;
    }
    let mut receipt = receipts
        .receipts
        .into_iter()
        .next()
        .filter(|receipt| receipt.request == id)?;
    clamp_output(&mut receipt);
    Some(receipt)
}

/// Lock `mutex`, even one a panic left locked: what it holds is a cache.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl RunReceipts {
    /// The receipts under the workspace root `root`, read as asked for. A
    /// directory that is not there, or is reached through a symbolic link,
    /// holds none; so does a file that is a symbolic link, is not of its
    /// name's request or block, or cannot be read.
    #[must_use]
    pub fn open(root: &Utf8Path) -> Self {
        let dir = crate::config::under(root, RECEIPTS);
        let parent = crate::config::under(root, ".liminal");
        if !real_dir(&parent) || !real_dir(&dir) {
            return Self::default();
        }
        Self {
            dir: Some(dir),
            present: true,
            ..Self::default()
        }
    }

    /// The receipts `receipts`, as if read from a directory that is there:
    /// each is the last run of the block its output names. Of two for one
    /// request, or for one block, the first is kept.
    #[must_use]
    pub fn from_receipts(receipts: impl IntoIterator<Item = Receipt>) -> Self {
        let mut by_request = HashMap::new();
        let mut last = HashMap::new();
        for mut receipt in receipts {
            if by_request.contains_key(&receipt.request) {
                continue;
            }
            clamp_output(&mut receipt);
            if let Some(block) = made_for(&receipt) {
                last.entry(block)
                    .or_insert_with(|| Some(receipt.request.clone()));
            }
            by_request.insert(receipt.request.clone(), Some(Arc::new(receipt)));
        }
        Self {
            dir: None,
            present: true,
            receipts: Mutex::new(by_request),
            last: Mutex::new(last),
        }
    }

    /// Whether the receipts directory is there.
    #[must_use]
    pub fn is_present(&self) -> bool {
        self.present
    }

    /// The receipt for the request `id`, read the first time it is asked
    /// for.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<Arc<Receipt>> {
        if let Some(known) = lock(&self.receipts).get(id) {
            return known.clone();
        }
        let read = self
            .dir
            .as_ref()
            .filter(|_| is_id(id))
            .and_then(|dir| read_receipt(&dir.join(format!("{id}.json")), id))
            .map(Arc::new);
        lock(&self.receipts).insert(id.to_owned(), read.clone());
        read
    }

    /// The request the block `block` of the page `file` was last run for,
    /// read the first time it is asked for.
    #[must_use]
    pub fn last_run(&self, file: &str, block: &str) -> Option<String> {
        let key = (file.to_owned(), block.to_owned());
        if let Some(known) = lock(&self.last).get(&key) {
            return known.clone();
        }
        let read = self.dir.as_ref().and_then(|dir| {
            let path = dir
                .join(LAST_RUNS)
                .join(format!("{}.json", place_hash(file, block)));
            let bytes = read_regular(&path, MAX_LAST_RUN_BYTES)?;
            let last: LastRun = serde_json::from_slice(&bytes).ok()?;
            (last.file == file && last.block == block && is_id(&last.request))
                .then_some(last.request)
        });
        lock(&self.last).insert(key, read.clone());
        read
    }

    /// What is known of the output of `request`, made for the block
    /// `block` of `file`: its receipt, or else the one of the request the
    /// block was last run for.
    fn state(&self, request: &Request, file: &str, block: &str) -> RunState {
        if let Some(receipt) = self.get(&request.id) {
            return RunState::Ran(receipt);
        }
        match self.last_run(file, block).and_then(|last| self.get(&last)) {
            Some(receipt) => RunState::Stale(receipt),
            None => RunState::NotRun,
        }
    }
}

/// Whether `text` may hold a block marked `run`: whether a line that may
/// open a fenced code block or an Org source block says `run`. Pages that
/// do not are not walked for them, and `lim compile` writes their HTML a
/// part at a time.
#[must_use]
pub fn may_hold_runs(text: &str) -> bool {
    text.lines().any(|line| {
        let opens = line.contains("```")
            || line.contains("~~~")
            || line.to_ascii_lowercase().contains("#+begin_src");
        opens
            && line
                .split(|c: char| c.is_whitespace() || c == '{' || c == '}')
                .any(|word| word == "run" || word == ".run")
    })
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
            shared: false,
        });
    }
    let mut named: HashMap<&str, usize> = HashMap::new();
    for block in &found {
        *named.entry(block.name.as_str()).or_default() += 1;
    }
    let shared: Vec<bool> = found
        .iter()
        .map(|block| {
            named
                .get(block.name.as_str())
                .is_some_and(|count| *count > 1)
        })
        .collect();
    for (block, shared) in found.iter_mut().zip(shared) {
        block.shared = shared;
        if shared && matches!(block.state, RunState::Stale(_)) {
            block.state = RunState::NotRun;
        }
    }
    // A block's last output that is another block's output as it is now
    // is that block's, not this one's: as when a block was put before
    // blocks named by their place.
    let current: std::collections::HashSet<&str> = found
        .iter()
        .filter_map(|block| Some(block.request.as_ref()?.id.as_str()))
        .collect();
    let taken: Vec<bool> = found
        .iter()
        .map(|block| {
            matches!(&block.state, RunState::Stale(receipt) if current.contains(receipt.request.as_str()))
        })
        .collect();
    for (block, taken) in found.iter_mut().zip(taken) {
        if taken {
            block.state = RunState::NotRun;
        }
    }
    found
}

/// The problems of `blocks`, the blocks of the page `file`, whose lines are
/// `lines`, each at its block's first line: a block named as one before
/// it; a block `lim run` cannot run;
/// one whose receipt says it could not be run; one whose code changed
/// since it was run; and, when the receipts directory is there
/// (`present`), one not run yet.
#[must_use]
pub fn problems(file: &str, blocks: &[RunBlock], lines: &LineIndex, present: bool) -> Vec<Problem> {
    let mut found = Vec::new();
    let mut first: HashMap<&str, usize> = HashMap::new();
    for block in blocks {
        let line = lines.line_col(block.range.start, Encoding::Utf8).line;
        let before = *first.entry(block.name.as_str()).or_insert(line);
        if block.shared && before != line {
            let says = format!(
                "another block marked run, at line {}, is named `{}` too",
                before + 1,
                block.name
            );
            let range = lines.line(line).map_or(block.range.clone(), |line| {
                block.range.start..line.end.max(block.range.start)
            });
            found.push(
                Problem::new(Code::SharedRunName, says)
                    .in_file(file)
                    .at(range, lines),
            );
        }
    }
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
        // `--block` refuses a name another block has too.
        let then = |run: &str| {
            if block.shared {
                run.to_owned()
            } else {
                format!("{run}; `--block {}` runs this one alone", block.name)
            }
        };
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
                .with_help(then("run it with `lim run`")),
            ),
            RunState::Stale(_) => found.push(
                at(
                    Code::StaleRun,
                    "this block changed since it was run; the output shown is from before"
                        .to_owned(),
                )
                .with_help(then("run it again with `lim run`")),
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
                    .with_help(then("fix that, then run it again with `lim run`")),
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
            notes.push(if text_field(receipt, "stage") == "compile" {
                format!("Did not compile: exit status {exit}.")
            } else {
                format!("Exit status {exit}.")
            });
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

/// The most bytes of output HTML a page shows, all its blocks together.
/// What `lim run` keeps of a block is far less, but a receipt is a file
/// anyone who can write to the workspace can make.
pub const MAX_PAGE_OUTPUT: usize = 4 << 20;

/// What a page shows in place of output past [`MAX_PAGE_OUTPUT`].
const PAST_BUDGET: &str = "<div class=\"liminal-run\">\n<p class=\"liminal-run-status\">\
    Output not shown: this page already shows as much output as a page may.</p>\n</div>";

/// Write the output of each of `blocks` into `rendered`, after the block,
/// which the page was asked to mark (see
/// `liminal_dialect::html::Page::with_marks`). The places in the HTML
/// that `rendered` notes after each output move with what follows them.
pub fn insert_outputs(rendered: &mut Rendered, blocks: &[RunBlock]) {
    let by_range: HashMap<(usize, usize), &RunBlock> = blocks
        .iter()
        .map(|block| ((block.range.start, block.range.end), block))
        .collect();
    let mut marked: Vec<(usize, &RunBlock)> = rendered
        .marked
        .iter()
        .filter_map(|(html, source)| Some((html.end, *by_range.get(&(source.start, source.end))?)))
        .collect();
    marked.sort_by_key(|(at, _)| *at);
    let mut budget = MAX_PAGE_OUTPUT;
    let mut inserts: Vec<(usize, String)> = Vec::new();
    for (at, block) in marked {
        // Escaping never makes text shorter, so output whose text alone is
        // past what is left is not rendered at all.
        let output = if raw_len(block) <= budget {
            match output_html(block) {
                None => continue,
                Some(output) => Some(output).filter(|output| output.len() <= budget),
            }
        } else {
            None
        };
        // On a line of its own.
        let after_line = rendered
            .html
            .get(..at)
            .is_none_or(|before| before.ends_with('\n'));
        let mut text = String::from(if after_line { "" } else { "\n" });
        if let Some(output) = output {
            budget -= output.len();
            text.push_str(&output);
            text.push('\n');
            inserts.push((at, text));
        } else {
            // The rest of the page's blocks show nothing.
            text.push_str(PAST_BUDGET);
            text.push('\n');
            inserts.push((at, text));
            break;
        }
    }
    if inserts.is_empty() {
        return;
    }
    let old = std::mem::take(&mut rendered.html);
    let added: usize = inserts.iter().map(|(_, text)| text.len()).sum();
    let mut html = String::with_capacity(old.len() + added);
    let mut last = 0;
    // How far the text after each insertion point moves.
    let mut moved = Vec::with_capacity(inserts.len());
    let mut total = 0;
    for (at, text) in &inserts {
        html.push_str(&old[last..*at]);
        html.push_str(text);
        last = *at;
        total += text.len();
        moved.push(total);
    }
    html.push_str(&old[last..]);
    rendered.html = html;
    // A place at or after an insertion moves past it; the end of what was
    // marked, where its output goes, stays.
    let before = |at: usize, inclusive: bool| -> usize {
        let count = inserts.partition_point(
            |(point, _)| {
                if inclusive { *point <= at } else { *point < at }
            },
        );
        count.checked_sub(1).map_or(0, |last| moved[last])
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

/// The bytes of text a block's output shows before it is escaped.
fn raw_len(block: &RunBlock) -> usize {
    block.state.receipt().map_or(0, |receipt| {
        ["stdout", "stderr", "reason"]
            .iter()
            .map(|key| text_field(receipt, key).len())
            .sum()
    })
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
    fn pages_that_may_hold_blocks_to_run() {
        for text in [
            "```python run\nx\n```\n",
            "  - ~~~ sh {.run}\n",
            "#+BEGIN_SRC sh run\n",
            "``` {.python .run #x}\n",
        ] {
            assert!(may_hold_runs(text), "{text}");
        }
        for text in ["We run.\n", "```python\nrun\n```\n", "```running\n"] {
            assert!(!may_hold_runs(text), "{text}");
        }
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
        assert!(is_receipt(&format!(".liminal/receipts/blocks/{id}.json")));
        assert!(!is_receipt(&format!(".liminal/receipts/x/{id}.json")));
        assert!(!is_receipt(".liminal/receipts/abc.json"));
        assert!(!is_receipt(&format!("notes/{id}.json")));
        assert_eq!(
            receipt_path(Utf8Path::new("."), &id),
            Utf8PathBuf::from(format!(".liminal/receipts/{id}.json"))
        );
        let last = last_run_path(Utf8Path::new("."), "a.md", "1");
        // Names are `/`-separated, as a walk of the workspace gives them.
        let name = last.as_str().replace('\\', "/");
        assert!(is_receipt(name.trim_start_matches("./")), "{last}");
        assert_ne!(last, last_run_path(Utf8Path::new("."), "a.md", "2"));
    }

    #[test]
    fn a_hand_made_receipt_is_held_to_what_a_run_keeps() {
        let request = request("a.md", "1", Language::Sh, "x");
        let big = "é".repeat(usize::try_from(MAX_RUN_OUTPUT).unwrap());
        let receipts = RunReceipts::from_receipts([receipt(
            &request,
            Status::Failed,
            json!({ "stdout": big, "stderr": "short", "reason": big }),
        )]);
        let held = receipts.get(&request.id).unwrap();
        let stdout = held.output["stdout"].as_str().unwrap();
        assert!(stdout.len() <= usize::try_from(MAX_RUN_OUTPUT).unwrap() + 8);
        assert!(stdout.ends_with("\n[cut]"));
        assert_eq!(held.output["stderr"], "short");
        assert!(held.output["reason"].as_str().unwrap().len() <= MAX_REASON_BYTES + 8);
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
            shared: false,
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
            shared: false,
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

    #[test]
    fn a_page_shows_only_so_much_output() {
        // Each output is 1 MiB of `<`, 4 MiB once escaped: the first fits
        // the page's budget, the rest are left out with a note.
        let blocks: Vec<RunBlock> = (0..3)
            .map(|at| {
                let request = request("a.md", &at.to_string(), Language::Sh, &at.to_string());
                let output = json!({ "stdout": "<".repeat((1 << 20) - 64), "exit": 0 });
                RunBlock {
                    range: at * 10..at * 10 + 5,
                    name: at.to_string(),
                    id: None,
                    language: "sh".to_owned(),
                    request: Some(request.clone()),
                    state: RunState::Ran(Arc::new(receipt(&request, Status::Ok, output))),
                    shared: false,
                }
            })
            .collect();
        let mut rendered = Rendered {
            html: "<pre>0</pre><pre>1</pre><pre>2</pre>".to_owned(),
            unrendered: std::collections::BTreeSet::new(),
            duplicate_ids: std::collections::BTreeSet::new(),
            hrefs: Vec::new(),
            warnings: Vec::new(),
            marked: vec![(0..12, 0..5), (12..24, 10..15), (24..36, 20..25)],
        };
        insert_outputs(&mut rendered, &blocks);
        assert!(rendered.html.len() <= MAX_PAGE_OUTPUT + 1024);
        assert_eq!(rendered.html.matches("Output not shown").count(), 1);
        assert_eq!(
            rendered
                .html
                .matches("<pre class=\"liminal-run-stdout\">")
                .count(),
            1
        );
    }

    #[test]
    fn many_blocks_past_the_budget_are_not_rendered() {
        // 20000 blocks, each 4 KiB of `<`: about 250 fit, one note says the
        // rest are left out, and the rest show nothing.
        let shared = Arc::new(receipt(
            &request("a.md", "1", Language::Sh, "x"),
            Status::Ok,
            json!({ "stdout": "<".repeat(4096), "exit": 0 }),
        ));
        let count = 20_000;
        let blocks: Vec<RunBlock> = (0..count)
            .map(|at| RunBlock {
                range: at * 10..at * 10 + 5,
                name: at.to_string(),
                id: None,
                language: "sh".to_owned(),
                request: None,
                state: RunState::Ran(Arc::clone(&shared)),
                shared: false,
            })
            .collect();
        let mut html = String::new();
        let mut marked = Vec::new();
        for at in 0..count {
            let start = html.len();
            html.push_str("<pre>x</pre>");
            marked.push((start..html.len(), at * 10..at * 10 + 5));
        }
        let mut rendered = Rendered {
            html,
            unrendered: std::collections::BTreeSet::new(),
            duplicate_ids: std::collections::BTreeSet::new(),
            hrefs: Vec::new(),
            warnings: Vec::new(),
            marked,
        };
        let started = std::time::Instant::now();
        insert_outputs(&mut rendered, &blocks);
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        let shown = rendered.html.matches("liminal-run-stdout").count();
        assert!((200..300).contains(&shown), "{shown}");
        assert_eq!(rendered.html.matches("Output not shown").count(), 1);
        assert!(rendered.html.len() <= MAX_PAGE_OUTPUT + count * 12 + 1024);
        // Every block is still where its mark says.
        for (html, _) in &rendered.marked {
            assert_eq!(&rendered.html[html.clone()], "<pre>x</pre>");
        }
    }
}
