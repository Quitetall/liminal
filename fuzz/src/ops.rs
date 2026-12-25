//! The `workspace_ops` target's input: a run of operations on a workspace,
//! each a line that starts with `\x01`, with what follows it, up to the
//! next such line, as its text.
//!
//! ```text
//! \x01u notes/a.md      update the page notes/a.md to the text below
//! # A
//! [b](b.md)
//! \x01r notes/a.md      remove a page or asset
//! \x01a img/x.png       add an asset
//! \x01x drafts          leave a file or directory out
//! \x01m a.md docs/b.md  move a file, with the edits a rename makes
//! \x01h a.md 0          rename heading 0 of a.md to the first line below
//! \x01i a.md x          rename the written id #x of a.md to the first line below
//! \x01q a.md 12         ask what the language server asks at byte 12
//! ```
//!
//! Names are made root-relative and `/`-separated: empty, `.` and `..`
//! parts are dropped, as a caller of the workspace gives them. Markdown is
//! read as GFM, or as the superset, `gfmx@1`, when the text before the
//! first operation is `gfmx` (see [`superset`]).

/// One operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// Add or change a page.
    Update(String, String),
    /// Remove a page or asset.
    Remove(String),
    /// Add an asset.
    Asset(String),
    /// Leave a file or directory out.
    Exclude(String),
    /// Move a file.
    Move(String, String),
    /// Rename a heading, by its index, to the text.
    Heading(String, usize, String),
    /// Rename a written id to the text.
    Anchor(String, String, String),
    /// Ask about a place in a file.
    Query(String, usize),
}

/// The most operations read from one input.
const MAX_OPS: usize = 64;

/// A name as the workspace takes it, or `None` if nothing is left.
fn name(raw: &str) -> Option<String> {
    let parts: Vec<&str> = raw
        .split(['/', '\\'])
        .filter(|part| !part.is_empty() && *part != "." && *part != "..")
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Whether `text` reads Markdown as the superset: its text before the
/// first operation is `gfmx`.
#[must_use]
pub fn superset(text: &str) -> bool {
    text.split('\x01')
        .next()
        .is_some_and(|head| head.trim() == "gfmx")
}

/// The operations of `text`.
pub fn parse(text: &str) -> Vec<Op> {
    let mut ops = Vec::new();
    for chunk in text.split('\x01').skip(1) {
        if ops.len() == MAX_OPS {
            break;
        }
        let (line, body) = chunk.split_once('\n').unwrap_or((chunk, ""));
        let first = body.lines().next().unwrap_or("").to_owned();
        let mut words = line.split(' ').filter(|word| !word.is_empty());
        let (Some(op), Some(file)) = (words.next(), words.next().and_then(name)) else {
            continue;
        };
        let arg = words.next();
        let op = match op {
            "u" => Op::Update(file, body.to_owned()),
            "r" => Op::Remove(file),
            "a" => Op::Asset(file),
            "x" => Op::Exclude(file),
            "m" => match arg.and_then(name) {
                Some(to) => Op::Move(file, to),
                None => continue,
            },
            "h" => Op::Heading(file, arg.and_then(|n| n.parse().ok()).unwrap_or(0), first),
            "i" => match arg {
                Some(id) => Op::Anchor(file, id.to_owned(), first),
                None => continue,
            },
            "q" => Op::Query(file, arg.and_then(|n| n.parse().ok()).unwrap_or(0)),
            _ => continue,
        };
        ops.push(op);
    }
    ops
}
