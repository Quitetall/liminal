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
//!    its footnotes, its title and first paragraph, and a
//!    [`PositionIndex`] from a byte offset to what is there.
//! 2. **Every file.** A [`Workspace`] holds the analyses of every page of a
//!    directory and the names of its other files (assets), and answers
//!    across files: where each link points ([`Target`]), every problem,
//!    backlinks and references, rename edits for headings, ids and files,
//!    and completion and hover data. [`Workspace::update`],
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

mod analysis;
mod anchors;
mod index;
mod rename;
mod syntax;
mod target;
mod text;
mod workspace;

pub use analysis::{
    AnalyzeOptions, Anchor, AnchorKind, FileAnalysis, FootnoteDefinition, FootnoteReference,
    Heading, Link, LinkDefinition, LinkKind, LinkSyntax, SUMMARY_CHARS, analyze,
};
pub use index::{Item, PositionIndex};
pub use liminal_dialect::line_index::{Encoding, LineCol, LineIndex};
pub use rename::{Edits, Rename, RenameError, TextEdit};
pub use target::{Target, Via, percent_decode};
pub use workspace::{
    Changed, Location, PathCompletion, Reference, Summary, Workspace, WorkspaceOptions,
};
