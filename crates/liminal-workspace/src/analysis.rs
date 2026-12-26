//! One file's analysis: what the workspace keeps of a file once it has
//! been read, lowered and resolved.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use liminal_cir::view::{GraphView, NodeRef};
use liminal_cir::{DerivedGraph, ResolveDiagnosticCode};
use liminal_dialect::html::{Links, Page, Rendered, SiteOptions, render_into};
use liminal_dialect::line_index::{Encoding, LineCol, LineIndex};
use liminal_dialect::{Code, Dialect, Problem, Receipt, Registry, pipeline};
use liminal_hir::reserved;
use liminal_id::{ContentHash, NodeId};

use crate::element::{Element, ElementKind, QueryBlock};
use crate::index::{Item, PositionIndex};
use crate::run::{RunBlock, RunReceipts};
use crate::syntax;
use crate::target::{has_scheme, is_org_search, percent_decode};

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
    /// The receipts of `lim run`, whose output the file's code blocks
    /// marked `run` show (see [`crate::run`]). `None` is a workspace with
    /// no receipts directory.
    pub runs: Option<&'a RunReceipts>,
    /// What of the page to render.
    pub render: Render,
    /// Read a data file (one whose dialect writes the `data@1` schema)
    /// longer than this many bytes only for its problems: it is parsed for
    /// its diagnostics, but its graph is its document alone, not a node for
    /// each value (see [`liminal_dialect::pipeline::lower_bare`]), and it
    /// is not kept. Data has no other problem. `None` reads every data file
    /// whole; `lim check` gives [`DATA_DETAIL_BYTES`].
    pub bare_data_over: Option<usize>,
    /// The CSL-JSON files `[cite] bibliography` lists, by name: each is a
    /// bibliography whose items are works (see [`FileAnalysis::works`]).
    pub bibliographies: &'a [String],
}

/// The longest data file `lim check` reads whole: a longer one is read only
/// for its diagnostics (see [`AnalyzeOptions::bare_data_over`]).
pub const DATA_DETAIL_BYTES: usize = 256 << 10;

/// What [`analyze`] renders of a page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Render {
    /// Nothing: no body, and none of the problems only rendering finds.
    #[default]
    Nothing,
    /// The problems rendering as `lim build` does, with these site
    /// options, finds, such as TeX that cannot be shown as math, but no
    /// body: a page that cannot have one is not rendered (see
    /// [`liminal_dialect::html::may_warn`]). For `lim check`.
    Problems(SiteOptions),
    /// The body, as `lim build` renders it with heading ids and these site
    /// options, into [`FileAnalysis::body`], with its problems.
    Body(SiteOptions),
}

/// A page's body as the site renders it, with its links as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Body {
    /// The HTML.
    pub html: String,
    /// Where each link's destination is written in [`Body::html`], with
    /// the index of the link in [`FileAnalysis::links`], in order: a site
    /// builder writes the destination a link resolves to there.
    pub hrefs: Vec<(Range<usize>, usize)>,
    /// Where each `lim-query` block whose query parses is written in
    /// [`Body::html`], as a code block, with its index in
    /// [`FileAnalysis::query_blocks`], in order: a site builder writes the
    /// query's results there.
    pub queries: Vec<(Range<usize>, usize)>,
    /// Where each citation is written in [`Body::html`], as written, with
    /// its index in [`FileAnalysis::citations`], in order: a site builder
    /// writes it there formatted in a CSL style.
    pub citations: Vec<(Range<usize>, usize)>,
    /// Where the div whose id is `refs` is written in [`Body::html`], if
    /// the page has one ([`FileAnalysis::refs`]): a site builder writes
    /// the page's bibliography at its end.
    pub refs: Option<Range<usize>>,
}

/// A node shared across pages that the page holds, such as a chess
/// position: one node, by id, in every page that has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedNode {
    /// Its id.
    pub id: NodeId,
    /// Its `id` attribute, if it has one, as the site lists it.
    pub name: Option<String>,
    /// Its kind.
    pub kind: String,
    /// The hash of its payload: pages that hold it with different payloads
    /// disagree.
    pub payload: ContentHash,
    /// Whether the document holds it directly, not inside another node:
    /// the site lists only those.
    pub top: bool,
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
    /// How long it took to analyse: to read, resolve and render it.
    pub elapsed: std::time::Duration,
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
    /// The footnote definitions written in a GFM page that nothing refers
    /// to, in source order: GFM leaves them out of the page, so they are
    /// not among [`FileAnalysis::footnotes`]. Found in the text outside
    /// code, each with `number` 0 and its first line as its text.
    pub unused_footnotes: Vec<FootnoteDefinition>,
    /// The footnote references, in source order.
    pub footnote_references: Vec<FootnoteReference>,
    /// The works the page cites, each cite of each citation, in source
    /// order.
    pub cites: Vec<Cite>,
    /// The citations the page shows, in the order Pandoc reads them, which
    /// a citation style numbers and disambiguates them in: those in the
    /// text in source order, with a footnote's where the text first refers
    /// to it, and then those of footnotes the text does not refer to.
    pub citations: Vec<Citation>,
    /// The first div whose id is `refs` (`::: {#refs}`), where the page's
    /// bibliography goes, as in Pandoc.
    pub refs: Option<Range<usize>>,
    /// Whether the file is a bibliography: a BibTeX file, or a CSL-JSON
    /// file `[cite] bibliography` lists (see
    /// [`AnalyzeOptions::bibliographies`]).
    pub bibliography: bool,
    /// The works a bibliography gives, in source order, each as a CSL
    /// item: a BibTeX file's entries, as Pandoc converts them, and a
    /// CSL-JSON file's items.
    pub works: Vec<liminal_cite::Item>,
    /// The classes the author gave the page's nodes (`{.name}` in gfmx),
    /// each once, in order of first use.
    pub classes: Vec<String>,
    /// What a query can find on the page: every heading, every GFM task
    /// list item and every node an author gave an id, class or attribute,
    /// by where each starts.
    pub elements: Vec<Element>,
    /// The `lim-query` blocks, in source order.
    pub query_blocks: Vec<QueryBlock>,
    /// The code blocks marked `run`, in source order, each with what the
    /// receipts of `lim run` say of it.
    pub run_blocks: Vec<RunBlock>,
    /// The byte range of each code block, in source order.
    pub code_blocks: Vec<Range<usize>>,
    /// Ids given to more than one element of the page, each with the range
    /// of every element that has it, in source order.
    pub duplicate_ids: Vec<(Range<usize>, String)>,
    /// The title: the front matter's `title`, or else an Org document's
    /// `#+TITLE:`, or else the text of the first heading, or else what a
    /// document of data gives itself: the `Event` its PGN games share, or
    /// for one game `White – Black`, or the string a JSON object's `title`
    /// member holds.
    pub title: Option<String>,
    /// The text of the first paragraph, as plain text on one line, cut
    /// after about [`SUMMARY_CHARS`] characters.
    pub summary: Option<String>,
    /// What the front matter says about the page beyond its title.
    pub front: FrontMatter,
    /// The ids of the effect requests the file makes, when receipts were
    /// given.
    pub requests: Vec<String>,
    /// From a byte offset to the links, headings, anchors, footnotes and
    /// code blocks there.
    pub index: PositionIndex,
    /// The resolved graph, when [`AnalyzeOptions::keep_graph`] asked for
    /// it.
    pub graph: Option<Arc<DerivedGraph>>,
    /// The body as the site renders it, when [`AnalyzeOptions::render`]
    /// asked for it ([`Render::Body`]).
    pub body: Option<Arc<Body>>,
    /// The nodes shared across pages that the page holds: those it holds
    /// directly, in order, then the others, by id.
    pub shared: Vec<SharedNode>,
    /// What the file defines and where it uses each name, if it is in a
    /// language a grammar defines.
    pub code: Option<crate::Code>,
    /// The anchors' indices, sorted by id.
    by_id: Vec<u32>,
}

/// What a page's front matter says about it for a site, each value as
/// written: a YAML string, or the text of another scalar, such as `true`.
/// The site reads them; a page without front matter has none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FrontMatter {
    /// `description`: a sentence about the page.
    pub description: Option<String>,
    /// `date`: when it was written, such as `2026-12-22`.
    pub date: Option<String>,
    /// `order`: where navigation lists it among its directory's pages.
    pub order: Option<String>,
    /// `draft`: whether it is left out of the site.
    pub draft: Option<String>,
    /// `toc`: whether it shows a table of contents.
    pub toc: Option<String>,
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
    /// A URL in raw HTML: the value of an `href`, `src` or `poster`
    /// attribute, which is the link's range. A rename does not change it.
    Html,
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

/// A work a page cites: `@knuth84` in a citation, `[see @knuth84, p. 3]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cite {
    /// The work's key in a bibliography.
    pub key: String,
    /// The cite: its prefix, key and suffix.
    pub range: Range<usize>,
    /// Its key as written, `@` and all: `@knuth84`, `@{Knuth and Plass}`.
    /// The whole cite if the key cannot be found in it.
    pub key_range: Range<usize>,
    /// The text written before the key, such as `see`, as written.
    pub prefix: String,
    /// The text written after the key, such as `, p. 3`, as written.
    pub suffix: String,
    /// Written `-@key`: the author is left out, for a work whose author
    /// the text around it names.
    pub suppress_author: bool,
}

/// A citation the page shows: `[see @knuth84, p. 3; -@sicp]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Citation {
    /// The citation.
    pub range: Range<usize>,
    /// Its cites: these of [`FileAnalysis::cites`], in order.
    pub cites: Range<usize>,
    /// The footnote it is in, by its index in [`FileAnalysis::footnotes`];
    /// `None` for a citation in the text.
    pub footnote: Option<usize>,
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
        self.anchor_for(fragment).is_some()
    }

    /// An anchor a `#fragment` that matches nothing was likely meant to
    /// name: one whose id is the same but for case and `.`s, which GitHub
    /// drops from heading ids (`#Setup`, `#version-0.1` for `version-01`).
    #[must_use]
    pub fn near_fragment(&self, fragment: &str) -> Option<&Anchor> {
        let loose = |id: &str| -> String {
            id.chars()
                .filter(|&c| c != '.')
                .flat_map(char::to_lowercase)
                .collect()
        };
        let decoded = percent_decode(fragment).unwrap_or_else(|| fragment.to_owned());
        let wanted = loose(&decoded);
        if wanted.is_empty() {
            return None;
        }
        self.anchors
            .iter()
            .find(|anchor| loose(&anchor.id) == wanted)
    }

    /// Whether the text writes `{#fragment}` (or `{#fragment ` with more
    /// after it) but the dialect read gives no such id: GFM, which does
    /// not read the superset's attributes.
    #[must_use]
    pub fn writes_unread_id(&self, fragment: &str) -> bool {
        self.dialect.starts_with("gfm@")
            && [format!("{{#{fragment}}}"), format!("{{#{fragment} ")]
                .iter()
                .any(|written| self.text.contains(written.as_str()))
    }

    /// The anchor a link's `#fragment`, as written, names: the one whose
    /// id is the fragment, or else its percent-decoding.
    #[must_use]
    pub fn anchor_for(&self, fragment: &str) -> Option<&Anchor> {
        let find = |id: &str| {
            let at = self
                .by_id
                .partition_point(|&at| self.anchors[at as usize].id.as_str() < id);
            self.by_id
                .get(at)
                .map(|&at| &self.anchors[at as usize])
                .filter(|anchor| anchor.id == id)
        };
        find(fragment).or_else(|| {
            percent_decode(fragment)
                .filter(|decoded| decoded != fragment)
                .and_then(|decoded| find(&decoded))
        })
    }

    /// The set of anchor ids.
    pub(crate) fn anchor_ids(&self) -> impl Iterator<Item = &str> {
        self.by_id
            .iter()
            .map(|&at| self.anchors[at as usize].id.as_str())
    }
}

/// The footnote definitions written in `text` outside code that are not
/// among those `walked` found, which GFM leaves out of the page; none for
/// another dialect.
fn unused_footnotes(
    dialect: &dyn Dialect,
    text: &str,
    walked: &crate::anchors::Walked,
) -> Vec<FootnoteDefinition> {
    if !dialect.id().starts_with("gfm") || !text.contains("[^") {
        return Vec::new();
    }
    let mut skip: Vec<Range<usize>> = walked
        .code_blocks
        .iter()
        .chain(&walked.opaque)
        .cloned()
        .collect();
    skip.sort_by_key(|range| (range.start, range.end));
    syntax::footnote_definitions(text, &skip)
        .into_iter()
        .filter(|(label, _, _)| !walked.footnotes.iter().any(|used| used.label == *label))
        .map(|(label, range, text)| FootnoteDefinition {
            label,
            number: 0,
            range,
            text,
        })
        .collect()
}

/// The body of a page as rendered, with each link's `href` tied to the
/// link of `links` it was written from (through `html_hrefs` for raw HTML
/// not written as spelled), and each query block of `blocks` rendered to
/// the block.
fn body(
    rendered: Rendered,
    links: &[Link],
    html_hrefs: &[(Range<usize>, Range<usize>)],
    blocks: &[QueryBlock],
    cited: &Cited<'_>,
) -> Arc<Body> {
    let at: std::collections::HashMap<(usize, usize), usize> = links
        .iter()
        .enumerate()
        .map(|(at, link)| ((link.range.start, link.range.end), at))
        .collect();
    let spelled: std::collections::HashMap<(usize, usize), &Range<usize>> = html_hrefs
        .iter()
        .map(|(noted, place)| ((noted.start, noted.end), place))
        .collect();
    let hrefs = rendered
        .hrefs
        .into_iter()
        .filter_map(|(html, source)| {
            let source = spelled
                .get(&(source.start, source.end))
                .map_or(source, |place| (*place).clone());
            Some((html, *at.get(&(source.start, source.end))?))
        })
        .collect();
    let citation_at: HashMap<(usize, usize), usize> = cited
        .citations
        .iter()
        .enumerate()
        .map(|(at, citation)| ((citation.range.start, citation.range.end), at))
        .collect();
    let mut queries: Vec<(Range<usize>, usize)> = Vec::new();
    let mut citations: Vec<(Range<usize>, usize)> = Vec::new();
    let mut refs = None;
    for (html, source) in rendered.marked {
        if let Some(at) = blocks.iter().position(|block| block.range == source) {
            queries.push((html, at));
        } else if let Some(&at) = citation_at.get(&(source.start, source.end)) {
            citations.push((html, at));
        } else if cited.refs == Some(&source) {
            refs = Some(html);
        }
    }
    queries.sort_by_key(|(html, _)| html.start);
    citations.sort_by_key(|(html, _)| html.start);
    Arc::new(Body {
        html: rendered.html,
        hrefs,
        queries,
        citations,
        refs,
    })
}

/// A page's citations and the div its bibliography goes in.
struct Cited<'a> {
    citations: &'a [Citation],
    refs: Option<&'a Range<usize>>,
}

/// `citations`, in source order, in the order Pandoc reads them (see
/// [`FileAnalysis::citations`]): a footnote's citations where the text
/// first refers to it by one of `references`, and those of a footnote of
/// `footnotes` the text does not refer to (a footnote referred to only
/// from another, or a page's that does not need its footnotes referred
/// to) after the rest, in the footnotes' order.
fn reading_order(
    citations: Vec<Citation>,
    footnotes: &[FootnoteDefinition],
    references: &[FootnoteReference],
) -> Vec<Citation> {
    if citations.iter().all(|citation| citation.footnote.is_none()) {
        return citations;
    }
    let in_a_footnote = |at: usize| footnotes.iter().any(|note| note.range.contains(&at));
    // Where the text first refers to each footnote.
    let mut first: BTreeMap<usize, usize> = BTreeMap::new();
    for reference in references {
        if in_a_footnote(reference.range.start) {
            continue;
        }
        if let Some(note) = footnotes
            .iter()
            .position(|note| note.label == reference.label)
        {
            first
                .entry(note)
                .and_modify(|at| *at = (*at).min(reference.range.start))
                .or_insert(reference.range.start);
        }
    }
    // Each citation's place: where it is in the text, or where its
    // footnote is referred to, or after the text, by footnote; then its
    // order among those at the place.
    let mut placed: Vec<((usize, usize, usize), Citation)> = citations
        .into_iter()
        .enumerate()
        .map(|(order, citation)| {
            let (at, note) = match citation.footnote {
                None => (citation.range.start, 0),
                Some(note) => first.get(&note).map_or((usize::MAX, note), |&at| (at, 0)),
            };
            ((at, note, order), citation)
        })
        .collect();
    placed.sort_by_key(|(place, _)| *place);
    placed.into_iter().map(|(_, citation)| citation).collect()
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
    let _reading = crate::reading::reading(name);
    let started = std::time::Instant::now();
    let mut analysis = analyze_untimed(registry, name, text, dialect, options);
    analysis.elapsed = started.elapsed();
    analysis
}

/// [`analyze`], but for [`FileAnalysis::elapsed`].
#[allow(clippy::too_many_lines)]
fn analyze_untimed(
    registry: &Registry,
    name: &str,
    text: Arc<str>,
    dialect: &'static dyn Dialect,
    options: &AnalyzeOptions<'_>,
) -> FileAnalysis {
    let lines = LineIndex::new(&text);
    let hash = ContentHash::of(text.as_bytes());
    let mut problems = Vec::new();
    let mut requests = Vec::new();
    let bare = options
        .bare_data_over
        .is_some_and(|limit| text.len() > limit)
        && registry
            .primary_schema(dialect)
            .is_some_and(|schema| schema.id == liminal_data::DATA.id);
    let graph = resolve_file(
        registry,
        name,
        &text,
        hash,
        dialect,
        options.receipts,
        bare,
        &lines,
        &mut problems,
        &mut requests,
    );
    let mut walked = crate::anchors::Walked::default();
    let mut rendered = None;
    let mut shared = Vec::new();
    let mut run_blocks = Vec::new();
    if let Some(graph) = &graph {
        match GraphView::new(graph) {
            Ok(view) => {
                if let Some(document) = view.document_at(name) {
                    walked = crate::anchors::walk(registry, &text, document);
                    walked.citations = reading_order(
                        std::mem::take(&mut walked.citations),
                        &walked.footnotes,
                        &walked.footnote_references,
                    );
                    query_problems(name, &walked.query_blocks, &lines, &mut problems);
                    if crate::run::may_hold_runs(&text) {
                        run_blocks = runs_of(document, name, options.runs, &lines, &mut problems);
                    }
                    let marked = Marked {
                        queries: &walked.query_blocks,
                        runs: &run_blocks,
                        cited: Cited {
                            citations: &walked.citations,
                            refs: walked.refs.as_ref(),
                        },
                    };
                    let render = |site, problems: &mut Vec<Problem>| {
                        render_body(registry, name, document, site, &marked, &lines, problems)
                    };
                    match options.render {
                        Render::Nothing => {}
                        Render::Problems(site) => {
                            if liminal_dialect::html::may_warn(registry, document) {
                                render(site, &mut problems);
                            }
                        }
                        Render::Body(site) => rendered = Some(render(site, &mut problems)),
                    }
                    shared = shared_nodes(graph, &view, document);
                }
            }
            Err(error) => problems.push(
                Problem::new(
                    Code::Parse,
                    format!("the graph of {name} cannot be read: {error}"),
                )
                .in_file(name),
            ),
        }
    }
    let org = dialect.id().split('@').next() == Some("org");
    let (found_links, definitions) = find_links(&text, org, &walked);
    let body = rendered.map(|rendered| {
        let cited = Cited {
            citations: &walked.citations,
            refs: walked.refs.as_ref(),
        };
        body(
            rendered,
            &found_links,
            &walked.html_hrefs,
            &walked.query_blocks,
            &cited,
        )
    });
    let prose = registry
        .primary_schema(dialect)
        .is_some_and(|schema| schema.id == liminal_prose::PROSE.id);
    let code = crate::Code::of(dialect, &text);
    let (bibliography, works) = works_of(
        name,
        dialect,
        &text,
        &walked.elements,
        options,
        &lines,
        &mut problems,
    );
    let mut analysis = FileAnalysis {
        // Before the walk's parts are moved in.
        unused_footnotes: unused_footnotes(dialect, &text, &walked),
        name: name.to_owned(),
        elapsed: std::time::Duration::ZERO,
        dialect: dialect.id(),
        prose,
        hash,
        lines,
        problems,
        links: found_links,
        definitions,
        anchors: walked.anchors,
        headings: walked.headings,
        footnotes: walked.footnotes,
        footnote_references: walked.footnote_references,
        cites: walked.cites,
        citations: walked.citations,
        refs: walked.refs,
        bibliography,
        works,
        code_blocks: walked.code_blocks,
        duplicate_ids: walked.duplicate_ids,
        classes: walked.classes,
        elements: walked.elements,
        query_blocks: walked.query_blocks,
        run_blocks,
        title: walked.title,
        summary: walked.summary,
        front: walked.front,
        requests,
        index: PositionIndex::default(),
        graph: graph.filter(|_| options.keep_graph && !bare).map(Arc::new),
        body,
        shared,
        code,
        by_id: Vec::new(),
        text,
    };
    analysis.index = index(&analysis);
    let mut by_id: Vec<u32> = (0..analysis.anchors.len())
        .map(|at| u32::try_from(at).unwrap_or(u32::MAX))
        .collect();
    by_id.sort_by(|&a, &b| {
        analysis.anchors[a as usize]
            .id
            .cmp(&analysis.anchors[b as usize].id)
    });
    analysis.by_id = by_id;
    analysis
}

/// Whether the file `name`, read with `dialect`, is a bibliography, and
/// the works it gives: each entry of a BibTeX file, whose `elements` are
/// its entries, and each item of a CSL-JSON file `options` lists, whose
/// problems are added to `problems`.
fn works_of(
    name: &str,
    dialect: &'static dyn Dialect,
    text: &str,
    elements: &[Element],
    options: &AnalyzeOptions<'_>,
    lines: &LineIndex,
    problems: &mut Vec<Problem>,
) -> (bool, Vec<liminal_cite::Item>) {
    if dialect.id() == liminal_grammar::bibtex().id() {
        let works = elements
            .iter()
            .filter(|element| element.kind == ElementKind::Record)
            .filter_map(|element| {
                let key = element.id.as_deref()?;
                let kind = element.classes.first().map_or("misc", String::as_str);
                Some(liminal_cite::Item {
                    key: key.to_owned(),
                    range: element.range.clone(),
                    csl: liminal_cite::bibtex::item(kind, key, &element.attributes),
                })
            })
            .collect();
        return (true, works);
    }
    if dialect.id() != liminal_data::Json.id()
        || !options.bibliographies.iter().any(|listed| listed == name)
    {
        return (false, Vec::new());
    }
    let (works, unread) = liminal_cite::csljson::items(text);
    problems.extend(unread.into_iter().map(|unread| {
        Problem::new(Code::NotABibliography, unread.message)
            .in_file(name)
            .at(unread.range, lines)
    }));
    (true, works)
}

/// The problem of each query block of `blocks` whose query does not parse,
/// in the file `name`, whose lines are `lines`, added to `problems`.
fn query_problems(
    name: &str,
    blocks: &[QueryBlock],
    lines: &LineIndex,
    problems: &mut Vec<Problem>,
) {
    for block in blocks {
        let Err(error) = &block.query else {
            continue;
        };
        // At the bytes of the query it is about, when the query's text can
        // be found in the file; else at the block's first line.
        let range = if let Some(start) = block.text_start {
            start + error.at.start..start + error.at.end
        } else {
            let line = lines.line_col(block.range.start, Encoding::Utf8).line;
            lines
                .line(line)
                .map_or(block.range.clone(), |range| block.range.start..range.end)
        };
        problems.push(
            Problem::new(
                Code::MalformedQuery,
                format!(
                    "the query of this lim-query block does not parse: {}; the block is shown \
                     as code",
                    error.message
                ),
            )
            .in_file(name)
            .at(range, lines)
            .with_help(error.hint.clone()),
        );
    }
}

/// The code blocks marked `run` of `document`, the file `name` whose lines
/// are `lines`, with what `runs` say of each, their problems added to
/// `problems`.
fn runs_of(
    document: NodeRef<'_>,
    name: &str,
    runs: Option<&RunReceipts>,
    lines: &LineIndex,
    problems: &mut Vec<Problem>,
) -> Vec<RunBlock> {
    let none = RunReceipts::default();
    let runs = runs.unwrap_or(&none);
    let blocks = crate::run::blocks(document, name, runs);
    problems.extend(crate::run::problems(
        name,
        &blocks,
        lines,
        runs.is_present(),
    ));
    blocks
}

/// What a page's body is rendered with something of its own for: query
/// blocks, whose results a site writes in their place; blocks marked
/// `run`, whose output goes after them; and citations, which a site
/// formats, with the div the bibliography goes in.
struct Marked<'a> {
    queries: &'a [QueryBlock],
    runs: &'a [RunBlock],
    cited: Cited<'a>,
}

/// The page of `document`, rendered for a site with `site`, noting where
/// each query block of `marked` whose query parses is written, with the
/// output of each of its blocks marked `run` after the block, its
/// warnings added to `problems` in the file `name`, whose lines are
/// `lines`.
fn render_body(
    registry: &Registry,
    name: &str,
    document: NodeRef<'_>,
    site: SiteOptions,
    marked: &Marked<'_>,
    lines: &LineIndex,
    problems: &mut Vec<Problem>,
) -> Rendered {
    let marks = marked
        .queries
        .iter()
        .filter(|block| block.query.is_ok())
        .map(|block| block.range.clone())
        .chain(marked.runs.iter().map(|block| block.range.clone()))
        .collect();
    let citations = marked
        .cited
        .citations
        .iter()
        .map(|citation| citation.range.clone())
        .collect();
    let refs = marked.cited.refs.cloned().into_iter().collect();
    let mut page = Page::new(registry, Links::Verbatim)
        .with_heading_ids()
        .with_site(site)
        .with_marks(marks)
        .with_marks_of(liminal_prose::kinds::CITATION, citations)
        .with_marks_of(liminal_prose::kinds::DIV, refs);
    render_into(document, &mut page);
    let mut rendered = page.finish();
    crate::run::insert_outputs(&mut rendered, marked.runs);
    for (range, code, why) in &rendered.warnings {
        problems.push(
            Problem::new(*code, why.clone())
                .in_file(name)
                .at(range.clone(), lines),
        );
    }
    rendered
}

/// The shared nodes of `graph`, whose view is `view`, that the page
/// `document` holds: those it holds directly in its order, then the others
/// by id.
fn shared_nodes(
    graph: &DerivedGraph,
    view: &GraphView<'_>,
    document: NodeRef<'_>,
) -> Vec<SharedNode> {
    let make = |node: NodeRef<'_>, top: bool| SharedNode {
        id: node.id(),
        name: node.str_attr("id").map(str::to_owned),
        kind: node.kind().to_owned(),
        payload: ContentHash::of(b""),
        top,
    };
    let mut shared: Vec<SharedNode> = document
        .children()
        .filter(|node| node.is_shared())
        .map(|node| make(node, true))
        .collect();
    let top: HashSet<NodeId> = shared.iter().map(|node| node.id).collect();
    let mut nested: Vec<SharedNode> = view
        .nodes()
        .filter(|node| node.is_shared() && !top.contains(&node.id()))
        .map(|node| make(node, false))
        .collect();
    nested.sort_by_key(|node| node.id);
    shared.append(&mut nested);
    if shared.is_empty() {
        return shared;
    }
    let ids: HashSet<NodeId> = shared.iter().map(|node| node.id).collect();
    let payloads: std::collections::HashMap<NodeId, ContentHash> = graph
        .nodes
        .iter()
        .filter(|node| ids.contains(&node.id))
        .map(|node| {
            let hash = match &node.payload {
                liminal_graph::PayloadRef::None => ContentHash::of(b""),
                liminal_graph::PayloadRef::Text(text) => ContentHash::of(text.as_bytes()),
                liminal_graph::PayloadRef::Bytes(bytes) => ContentHash::of(bytes),
                liminal_graph::PayloadRef::Object(hash) => *hash,
            };
            (node.id, hash)
        })
        .collect();
    for node in &mut shared {
        if let Some(hash) = payloads.get(&node.id) {
            node.payload = *hash;
        }
    }
    shared
}

/// The index of an analysis's items. A heading's or footnote's anchor is
/// found as the heading or the footnote.
fn index(analysis: &FileAnalysis) -> PositionIndex {
    let mut items = Vec::new();
    items.extend(
        analysis
            .links
            .iter()
            .enumerate()
            .map(|(at, link)| (link.range.clone(), Item::Link(at))),
    );
    items.extend(
        analysis
            .definitions
            .iter()
            .enumerate()
            .map(|(at, definition)| (definition.range.clone(), Item::LinkDefinition(at))),
    );
    items.extend(
        analysis
            .headings
            .iter()
            .enumerate()
            .map(|(at, heading)| (heading.range.clone(), Item::Heading(at))),
    );
    items.extend(
        analysis
            .anchors
            .iter()
            .enumerate()
            .filter(|(_, anchor)| {
                anchor.heading.is_none()
                    && matches!(
                        anchor.kind,
                        AnchorKind::Explicit | AnchorKind::Html | AnchorKind::Other
                    )
            })
            .map(|(at, anchor)| {
                (
                    anchor.id_range.clone().unwrap_or(anchor.range.clone()),
                    Item::Anchor(at),
                )
            }),
    );
    items.extend(
        analysis
            .footnotes
            .iter()
            .enumerate()
            .map(|(at, footnote)| (footnote.range.clone(), Item::FootnoteDefinition(at))),
    );
    items.extend(
        analysis
            .footnote_references
            .iter()
            .enumerate()
            .map(|(at, reference)| (reference.range.clone(), Item::FootnoteReference(at))),
    );
    items.extend(
        analysis
            .cites
            .iter()
            .enumerate()
            .map(|(at, cite)| (cite.key_range.clone(), Item::Cite(at))),
    );
    items.extend(
        analysis
            .code_blocks
            .iter()
            .enumerate()
            .map(|(at, range)| (range.clone(), Item::CodeBlock(at))),
    );
    PositionIndex::new(items)
}

/// The kind, path, query and fragment of a destination written in a file
/// (`org` when it is an Org file).
fn split(
    destination: &str,
    org: bool,
) -> (LinkKind, Option<String>, Option<String>, Option<String>) {
    if org && is_org_search(destination) {
        return (LinkKind::OrgSearch, None, None, None);
    }
    let (before, fragment) = match destination.split_once('#') {
        Some((before, fragment)) => (before, Some(fragment.to_owned())),
        None => (destination, None),
    };
    let (path, query) = match before.split_once('?') {
        Some((path, query)) => (path, Some(query.to_owned())),
        None => (before, None),
    };
    if has_scheme(destination) || destination.starts_with("//") {
        return (LinkKind::External, None, query, fragment);
    }
    if path.is_empty() {
        let kind = if destination.starts_with('#') {
            LinkKind::SamePage
        } else {
            LinkKind::Empty
        };
        return (kind, None, query, fragment);
    }
    let path = percent_decode(path).unwrap_or_else(|| path.to_owned());
    (LinkKind::Local, Some(path), query, fragment)
}

/// The links of a walked document, with where each destination is
/// spelled, and the reference definitions they use.
fn find_links(
    text: &str,
    org: bool,
    walked: &crate::anchors::Walked,
) -> (Vec<Link>, Vec<LinkDefinition>) {
    let mut links = Vec::with_capacity(walked.links.len());
    let mut definitions: Vec<LinkDefinition> = Vec::new();
    let mut found: Option<Vec<(String, LinkDefinition)>> = None;
    for (range, destination, image, html) in &walked.links {
        let source = text.get(range.clone()).unwrap_or("");
        let mut spelling = if *html {
            // Its range is its value's, and that is not changed in place.
            syntax::Spelling {
                syntax: LinkSyntax::Html,
                destination_range: None,
            }
        } else if source.starts_with("[[") {
            syntax::org(text, range.clone(), destination)
        } else {
            syntax::markdown(text, range.clone(), destination)
        };
        if let LinkSyntax::Reference { label, definition } = &mut spelling.syntax {
            let all = found.get_or_insert_with(|| {
                let mut skip: Vec<Range<usize>> = walked
                    .code_blocks
                    .iter()
                    .chain(&walked.opaque)
                    .cloned()
                    .collect();
                skip.sort_by_key(|range| (range.start, range.end));
                syntax::definitions(text, &skip)
            });
            let wanted = syntax::normalize_label(label);
            if let Some((_, used)) = all.iter().find(|(label, _)| *label == wanted)
                && syntax::spells(&text[used.destination_range.clone()], destination)
            {
                let at = definitions
                    .iter()
                    .position(|known| known.range == used.range)
                    .unwrap_or_else(|| {
                        definitions.push(used.clone());
                        definitions.len() - 1
                    });
                *definition = Some(at);
                spelling.destination_range = Some(used.destination_range.clone());
            }
        }
        let (kind, path, query, fragment) = split(destination, org);
        links.push(Link {
            range: range.clone(),
            destination: destination.clone(),
            destination_range: spelling.destination_range,
            syntax: spelling.syntax,
            image: *image,
            kind,
            path,
            query,
            fragment,
        });
    }
    let mut order: Vec<usize> = (0..definitions.len()).collect();
    order.sort_by_key(|&at| definitions[at].range.start);
    if order.iter().enumerate().any(|(i, &at)| i != at) {
        let mut moved = vec![0; definitions.len()];
        for (new, &old) in order.iter().enumerate() {
            moved[old] = new;
        }
        for link in &mut links {
            if let LinkSyntax::Reference {
                definition: Some(at),
                ..
            } = &mut link.syntax
            {
                *at = moved[*at];
            }
        }
        let mut sorted: Vec<Option<LinkDefinition>> = definitions.into_iter().map(Some).collect();
        definitions = order.iter().filter_map(|&at| sorted[at].take()).collect();
    }
    (links, definitions)
}

/// Lower and resolve one file against the basis of its own source, as
/// `lim build` resolves each page, with its problems.
#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_file(
    registry: &Registry,
    name: &str,
    text: &str,
    hash: ContentHash,
    dialect: &'static dyn Dialect,
    receipts: Option<&[Receipt]>,
    bare: bool,
    lines: &LineIndex,
    problems: &mut Vec<Problem>,
    requests: &mut Vec<String>,
) -> Option<DerivedGraph> {
    let parsed = dialect.parse(text);
    let asked = receipts.map(|_| {
        let mut seen = HashSet::new();
        parsed
            .requests(&|name, text| registry.requests_embedded(name, text))
            .into_iter()
            .filter(|request| seen.insert(request.id.clone()))
            .collect::<Vec<_>>()
    });
    if let Some(asked) = &asked {
        requests.extend(asked.iter().map(|request| request.id.clone()));
    }
    let answered = asked.as_deref().zip(receipts);
    let lowered = if bare {
        pipeline::lower_bare(parsed, name, text)
    } else {
        pipeline::lower_parsed(registry, parsed, name, text, answered)
    };
    let lowered = match lowered {
        Ok(lowered) => lowered,
        Err(error) => {
            problems.push(
                Problem::new(Code::Parse, format!("{name} cannot be lowered: {error}"))
                    .in_file(name),
            );
            return None;
        }
    };
    let pipeline::Lowered {
        parsed,
        hir,
        diagnostics,
        effects,
    } = lowered;
    drop(parsed);
    problems.extend(
        diagnostics
            .iter()
            .map(|diagnostic| Problem::of_diagnostic(name, lines, diagnostic)),
    );
    if let Some(outcome) = effects {
        problems.extend(receipt_problems(name, &outcome));
    }
    let basis = pipeline::workspace_basis([(name, hash)]);
    let resolved = match pipeline::resolve(dialect, name, &hir, &basis) {
        Ok(resolved) => resolved,
        Err(error) => {
            problems.push(
                Problem::new(Code::Parse, format!("{name} cannot be resolved: {error}"))
                    .in_file(name),
            );
            return None;
        }
    };
    // An author's id given twice is reported with the place of each
    // element that has it (see `FileAnalysis::duplicate_ids`), unless the
    // elements are shared nodes.
    let shared = |subject: Option<liminal_hir::HirId>| {
        subject
            .and_then(|id| {
                hir.items
                    .binary_search_by_key(&id, |item| item.id)
                    .ok()
                    .map(|at| &hir.items[at])
            })
            .is_some_and(|item| {
                matches!(
                    item.attributes.get(reserved::SHARED),
                    Some(liminal_hir::HirValue::Bool(true))
                )
            })
    };
    problems.extend(
        resolved
            .diagnostics
            .iter()
            .filter(|diagnostic| {
                diagnostic.code != ResolveDiagnosticCode::DuplicateExplicitId
                    || shared(diagnostic.subject)
            })
            .map(|diagnostic| Problem::of_resolving(name, lines, diagnostic)),
    );
    Some(resolved.graph)
}

/// The receipts of `outcome` that could not be used, counted, as problems
/// of the file `name`, as `lim build` counts them.
fn receipt_problems(name: &str, outcome: &liminal_effect::Attached) -> Vec<Problem> {
    [
        (
            Code::NoReceipt,
            outcome.missing,
            "requests with no receipt yet",
        ),
        (
            Code::FailedReceipt,
            outcome.failed,
            "receipts that report a failure",
        ),
        (
            Code::ConflictingReceipts,
            outcome.conflicting,
            "receipts not used, because an earlier one answers the same request differently",
        ),
    ]
    .into_iter()
    .filter(|&(_, count, _)| count > 0)
    .map(|(code, count, what)| Problem::new(code, format!("{what}: {count}")).in_file(name))
    .collect()
}
