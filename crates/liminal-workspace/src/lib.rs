//! An incremental, in-memory model of a directory of documents, for the
//! site builder (`lim build`, `lim check`, `lim serve`) and the language
//! server (`lim lsp`).
//!
//! Two layers:
//!
//! 1. **One file.** [`analyze`] reads a file through its dialect, resolves
//!    it to a graph and keeps what questions about it need: its problems,
//!    its links (with the byte range of each destination, so a rename can
//!    rewrite it), every id the page will have ([`Anchor`]s: heading slugs
//!    exactly as the site renderer makes them, ids an author wrote,
//!    footnotes' ids and `id`/`name` attributes of raw HTML), its outline,
//!    its footnotes, its title and first paragraph, the [`Element`]s a
//!    [`Query`] finds (headings, tasks and nodes an author gave an id, class
//!    or attribute), its `lim-query` blocks, its code blocks marked `run`
//!    with what their receipts say ([`run`]), and a [`PositionIndex`] from
//!    a byte offset to what is there.
//! 2. **Every file.** A [`Workspace`] holds the analyses of every page of a
//!    directory and the names of its other files (assets), and answers
//!    across files: where each link points ([`Target`]), every problem,
//!    backlinks and references, rename edits for headings, ids and files,
//!    and completion and hover data, and the problems of nodes whose
//!    attributes do not say what `[classes]` declares (see
//!    [`config::ClassDecl`]). [`Workspace::update`],
//!    [`Workspace::remove`] and [`Workspace::add_asset`] analyse only the
//!    file named; the tables across files are recomputed from the
//!    analyses, and [`Changed`] says what changed, so the site builder can
//!    render again only the pages affected.
//!
//! Positions are byte ranges into a file's text. [`FileAnalysis::lines`]
//! turns an offset into a line and column in UTF-8, UTF-16 or characters
//! and back (see [`LineIndex`]), so an editor gets the encoding it asks
//! for. The crate knows nothing of the Language Server Protocol.
//!
//! What the analysis does not see:
//!
//! - links written as raw HTML (`<a href="…">`, `<img src="…">`): their
//!   ids count as anchors, their destinations are not followed;
//! - a link destination spelled across a block quote's or list item's
//!   line prefixes, or with a character reference standing for its `#`:
//!   the link is followed, but its [`Link::destination_range`] is `None`,
//!   and a rename leaves it as it is and lists it as skipped;
//! - Org heading and search links (`[[*Heading]]`, `[[file:a.org::x]]`),
//!   which the site does not resolve either (see [`Target::OrgSearch`]).
//!
//! [`load`] reads a directory as `lim build` does, with its settings
//! ([`config`]): which files are pages, which are copied as they are, and
//! which are left out (see [`walk`]).

mod analysis;
mod anchors;
mod cited;
pub mod code;
pub mod config;
mod element;
pub mod glob;
mod index;
pub mod interop;
mod load;
pub mod near;
pub mod query;
pub mod reading;
mod rename;
pub mod run;
mod syntax;
mod target;
mod text;
pub mod walk;
mod workspace;

use std::fmt;

use liminal_dialect::Problem;

/// Problems that stopped a command, such as settings that cannot be read
/// or two sources that would write the same file of a site. `lim` prints
/// each and exits 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problems(pub Vec<Problem>);

impl From<Problem> for Problems {
    fn from(problem: Problem) -> Self {
        Self(vec![problem])
    }
}

/// Each problem as people read it, one after another: its first line (see
/// [`Problem`]'s `Display`), then, if it has help, `  help: …`.
impl fmt::Display for Problems {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (at, problem) in self.0.iter().enumerate() {
            if at > 0 {
                f.write_str("\n")?;
            }
            write!(f, "{problem}")?;
            if let Some(help) = &problem.help {
                write!(f, "\n  help: {help}")?;
            }
        }
        Ok(())
    }
}

impl std::error::Error for Problems {}

pub use analysis::{
    AnalyzeOptions, Anchor, AnchorKind, Body, Citation, Cite, DATA_DETAIL_BYTES, FileAnalysis,
    FootnoteDefinition, FootnoteReference, FrontMatter, Heading, Link, LinkDefinition, LinkKind,
    LinkSyntax, Render, SUMMARY_CHARS, SharedNode, analyze,
};
pub use cited::{format_citations, format_pages};
pub use code::{Code, CodeKind, CodeSymbol, CodeUse};
pub use element::{Element, ElementKind, QueryBlock, TEXT_CHARS};
pub use index::{Item, PositionIndex};
pub use liminal_dialect::line_index::{Encoding, LineCol, LineIndex};
pub use load::{
    ENTRIES_PER_FILE, LoadOptions, Loaded, MAX_PAGE_BYTES, Markdown, Reading, Rules, add_languages,
    dialects, dialects_for, load, load_with, read_inside,
};
pub use query::{Match, Query, QueryError};
pub use rename::{Edits, Rename, RenameError, TextEdit};
pub use run::{RunBlock, RunReceipts, RunState};
pub use target::{Target, Via, percent_decode};
pub use workspace::{
    Analyzer, Changed, Location, PathCompletion, Reference, Summary, Work, Workspace,
    WorkspaceOptions,
};
