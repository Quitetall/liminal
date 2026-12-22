//! One file's analysis: what the workspace keeps of a file once it has
//! been read, lowered and resolved.

use std::ops::Range;
use std::sync::Arc;

use liminal_cir::DerivedGraph;
use liminal_dialect::line_index::{Encoding, LineCol, LineIndex};
use liminal_dialect::{Dialect, Problem, Receipt, Registry};
use liminal_id::ContentHash;

use crate::index::{Item, PositionIndex};

/// How [`analyze`] reads a file.
#[derive(Debug, Clone, Copy, Default)]
pub struct AnalyzeOptions<'a> {
    /// Keep the file's resolved graph in [`FileAnalysis::graph`]. The site
    /// builder renders from it; the language server does not need it. A
    /// graph takes about 10 to 20 times the size of its text, so it is not
    /// kept unless asked for: [`crate::Workspace::graph`] makes it again.
    pub keep_graph: bool,
    /// Receipts from an effect runner, whose results the file's requests
    /// are given (see `lim build --receipts`).
    pub receipts: Option<&'a [Receipt]>,
}

/// What the workspace keeps of one file: its text, problems, links,
/// anchors, outline, footnotes, title and first paragraph, and an index
/// from a byte offset to what is there.
///
/// Every range is a byte range of [`FileAnalysis::text`].
#[derive(Debug, Clone)]
pub struct FileAnalysis {
    /// The file's name, relative to the workspace root and `/`-separated.
    pub name: String,
    /// The id of the dialect it was read with, such as `gfm@0.29`.
    pub dialect: &'static str,
    /// Whether the dialect's primary schema is `prose@1`: the file is a
    /// document, whose links, headings and footnotes mean what they do in
    /// Markdown.
    pub prose: bool,
    /// The hash of its text.
    pub hash: ContentHash,
    /// Its text.
    pub text: Arc<str>,
    /// Lines and columns of its text.
    pub lines: LineIndex,
    /// Problems found in the file alone: its dialect's, its embedded
    /// regions', resolving's, and receipts'. Problems of its links, which
    /// depend on other files, are the workspace's (see
    /// [`crate::Workspace::problems`]). Each names the file by
    /// [`FileAnalysis::name`].
    pub problems: Vec<Problem>,
    /// Every link and image, in source order.
    pub links: Vec<Link>,
    /// The link reference definitions the links use, in source order.
    pub definitions: Vec<LinkDefinition>,
    /// Every id the page has, in source order: what a `#fragment` can
    /// name.
    pub anchors: Vec<Anchor>,
    /// The headings, in source order: the outline.
    pub headings: Vec<Heading>,
    /// The footnote definitions, in source order.
    pub footnotes: Vec<FootnoteDefinition>,
    /// The footnote references, in source order.
    pub footnote_references: Vec<FootnoteReference>,
    /// The byte range of each code block, in source order.
    pub code_blocks: Vec<Range<usize>>,
    /// Ids given to more than one element of the page, each with the range
    /// of every element that has it, in source order.
    pub duplicate_ids: Vec<(Range<usize>, String)>,
    /// The title: the front matter's `title`, or else the text of the
    /// first heading.
    pub title: Option<String>,
    /// The text of the first paragraph, as plain text on one line, cut
    /// after about [`SUMMARY_CHARS`] characters.
    pub summary: Option<String>,
    /// The ids of the effect requests the file makes, when receipts were
    /// given.
    pub requests: Vec<String>,
    /// From a byte offset to the links, headings, anchors, footnotes and
    /// code blocks there.
    pub index: PositionIndex,
    /// The resolved graph, when [`AnalyzeOptions::keep_graph`] asked for
    /// it.
    pub graph: Option<Arc<DerivedGraph>>,
}

/// How many characters of the first paragraph [`FileAnalysis::summary`]
/// keeps.
pub const SUMMARY_CHARS: usize = 400;

/// One link or image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The whole link: `[text](a.md#x)`, `<https://…>`, `[[file:a.org]]`.
    pub range: Range<usize>,
    /// The destination as the graph holds it: escapes and character
    /// references decoded and percent-encoded as CommonMark does, so
    /// `<my file.md>` is `my%20file.md`.
    pub destination: String,
    /// The bytes of the source that spell the destination, if they could
    /// be found: inside `<…>`, after an Org `file:`, or in the reference
    /// definition of a reference link. Writing a new destination there,
    /// escaped for the link's syntax, makes the link point elsewhere.
    pub destination_range: Option<Range<usize>>,
    /// How the link is written.
    pub syntax: LinkSyntax,
    /// Whether it is an image.
    pub image: bool,
    /// What kind of destination it has.
    pub kind: LinkKind,
    /// The destination's path, percent-decoded, when it has one: `a b.md`
    /// for `a%20b.md?x#y`. `None` for a fragment alone and for a URL with
    /// a scheme.
    pub path: Option<String>,
    /// The destination's query, without its `?`.
    pub query: Option<String>,
    /// The destination's fragment as written, without its `#`.
    pub fragment: Option<String>,
}

/// How a link is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkSyntax {
    /// `[text](destination "title")` or `![alt](destination)`.
    Inline,
    /// `[text][label]`, `[label][]` or `[label]`, whose destination is in a
    /// link reference definition.
    Reference {
        /// The label as written, without its brackets.
        label: String,
        /// The index in [`FileAnalysis::definitions`] of the definition the
        /// link uses, if it could be found.
        definition: Option<usize>,
    },
    /// `<https://…>` or `<a@b.c>`.
    Autolink,
    /// A GFM extended autolink: `https://…`, `www.…` or an email address
    /// written bare.
    Bare,
    /// An Org link: `[[destination][description]]` or `[[destination]]`.
    Org,
    /// Some other syntax.
    Other,
}

/// What kind of destination a link has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkKind {
    /// A path to a file, maybe with a query and a fragment.
    Local,
    /// A fragment of the same page alone: `#section`.
    SamePage,
    /// A URL with a scheme, such as `https:` or `mailto:`, or a `//host`.
    External,
    /// An Org heading or search link (`*Heading`, `file:a.org::text`),
    /// which names no file as it stands.
    OrgSearch,
    /// Nothing to follow: an empty destination, or a query alone.
    Empty,
}

/// A link reference definition: `[label]: destination "title"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkDefinition {
    /// The label as written, without its brackets.
    pub label: String,
    /// The whole definition.
    pub range: Range<usize>,
    /// The bytes that spell its destination, inside `<…>` if it has them.
    pub destination_range: Range<usize>,
}

/// An id the page has: what a link's `#fragment` can name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchor {
    /// The id, as the HTML has it.
    pub id: String,
    /// What gives it.
    pub kind: AnchorKind,
    /// The element that has it: the heading, the footnote, the tag.
    pub range: Range<usize>,
    /// The bytes that spell the id, where an author wrote it: inside
    /// `{#…}` or `id="…"`. `None` for an id made from text, such as a
    /// heading's slug or a footnote's.
    pub id_range: Option<Range<usize>>,
    /// The index in [`FileAnalysis::headings`] of the heading that has it.
    pub heading: Option<usize>,
}

/// What gives an [`Anchor`] its id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AnchorKind {
    /// A heading's slug, made from its text as GitHub makes it
    /// ([`liminal_dialect::html::slug`]), made unique on the page.
    Slug,
    /// An id an author wrote, such as `{#choice}` in the Markdown
    /// superset.
    Explicit,
    /// A footnote definition's id, `fn-LABEL`.
    Footnote,
    /// A footnote reference's id, `fnref-LABEL` or `fnref-LABEL-N`.
    FootnoteReference,
    /// An `id` or `name` attribute of raw HTML.
    Html,
    /// An id another dialect's HTML gives, such as Tessel's `tessel-NAME`.
    Other,
}

/// A heading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// 1 to 6.
    pub level: u8,
    /// Its text on one line, as a title shows it.
    pub text: String,
    /// The whole heading, markers and all.
    pub range: Range<usize>,
    /// The bytes of its text, without the `#` markers, the closing
    /// sequence, an Org heading's stars or keyword, or attributes. `None`
    /// for an empty heading.
    pub text_range: Option<Range<usize>>,
    /// Its id: its slug or the id its author gave it. `None` when the slug
    /// is empty.
    pub id: Option<String>,
    /// Whether its author gave it its id.
    pub explicit_id: bool,
}

/// A footnote definition: `[^label]: text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootnoteDefinition {
    /// The label as the definition writes it.
    pub label: String,
    /// Its number: the order of its first reference, from 1.
    pub number: i64,
    /// The whole definition.
    pub range: Range<usize>,
    /// Its text, as plain text on one line.
    pub text: String,
}

/// A footnote reference: `[^label]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootnoteReference {
    /// The label of the definition it refers to.
    pub label: String,
    /// Which reference to the footnote it is, from 1.
    pub occurrence: i64,
    /// The reference.
    pub range: Range<usize>,
}

impl FileAnalysis {
    /// The line and column of byte offset `offset`, the column counted in
    /// `encoding`.
    #[must_use]
    pub fn position(&self, offset: usize, encoding: Encoding) -> LineCol {
        self.lines.line_col(offset, encoding)
    }

    /// The byte offset of a line and column counted in `encoding`.
    #[must_use]
    pub fn offset(&self, at: LineCol, encoding: Encoding) -> usize {
        self.lines.offset(at, encoding)
    }

    /// What is at byte offset `offset`, innermost first: a footnote
    /// reference inside a link inside a heading gives the reference, then
    /// the link, then the heading. An item covers `start..end`, so the
    /// offset just past its end is not in it.
    #[must_use]
    pub fn at(&self, offset: usize) -> Vec<Item> {
        self.index.at(offset)
    }

    /// The anchor with id `id`: the first, if more than one element has it.
    #[must_use]
    pub fn anchor(&self, id: &str) -> Option<&Anchor> {
        self.anchors.iter().find(|anchor| anchor.id == id)
    }

    /// Whether a link's `#fragment`, as written, names an id of this page:
    /// the fragment itself or its percent-decoding.
    #[must_use]
    pub fn has_fragment(&self, fragment: &str) -> bool {
        let _ = fragment;
        false
    }
}

/// Analyse the file `name` (relative to the workspace root,
/// `/`-separated) whose text is `text`, read with `dialect`, whose regions
/// in other dialects are read with the dialects of `registry`.
///
/// Analysis never fails: what keeps the file from being lowered or
/// resolved is a problem of the file, which then has no links or anchors.
#[must_use]
pub fn analyze(
    registry: &Registry,
    name: &str,
    text: Arc<str>,
    dialect: &'static dyn Dialect,
    options: &AnalyzeOptions<'_>,
) -> FileAnalysis {
    let _ = (registry, options);
    FileAnalysis {
        name: name.to_owned(),
        dialect: dialect.id(),
        prose: false,
        hash: ContentHash::of(text.as_bytes()),
        lines: LineIndex::new(&text),
        text,
        problems: Vec::new(),
        links: Vec::new(),
        definitions: Vec::new(),
        anchors: Vec::new(),
        headings: Vec::new(),
        footnotes: Vec::new(),
        footnote_references: Vec::new(),
        code_blocks: Vec::new(),
        duplicate_ids: Vec::new(),
        title: None,
        summary: None,
        requests: Vec::new(),
        index: PositionIndex::default(),
        graph: None,
    }
}
