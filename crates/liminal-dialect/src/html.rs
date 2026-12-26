//! HTML from the graph.
//!
//! A [`Page`] walks a document's nodes and hands each to the HTML backend of
//! the schema that declares its kind. Text is escaped by the page itself.
//! A region written in another dialect, such as a `pgn` block in Markdown,
//! is rendered by the guest dialect's own backend.
//!
//! A page made [`Page::with_heading_ids`] gives its headings ids, as GitHub
//! does: each heading's [`slug`], made unique on the page. A page made
//! [`Page::with_site`] is a page of a built site, and its backends write
//! what the [`SiteOptions`] turn on: highlighted code, MathML, heading
//! anchors and the like. Without them a page writes what `lim compile`
//! writes.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use liminal_cir::view::NodeRef;
use liminal_hir::reserved;

use crate::Registry;
use crate::limits::MAX_DEPTH;
use crate::schema::{Role, Schema};

/// Renders the kinds of one schema as HTML.
pub trait HtmlBackend: Sync {
    /// Render one node, usually by writing tags around
    /// [`Page::children`].
    fn node(&self, node: NodeRef<'_>, page: &mut Page<'_>);

    /// Render a run of nodes as a whole document of this schema, or as a
    /// region embedded in another document.
    fn region(&self, nodes: &[NodeRef<'_>], page: &mut Page<'_>) {
        self.more(nodes, page);
    }

    /// Go on with a region that [`HtmlBackend::region`] started: the nodes
    /// after the ones it was given. A region given in two runs, the first
    /// to `region` and the second to `more`, must be written as it is when
    /// `region` is given all of it.
    fn more(&self, nodes: &[NodeRef<'_>], page: &mut Page<'_>) {
        for node in nodes {
            page.node(*node);
        }
    }

    /// The ids this backend gives elements of a document whose top-level
    /// nodes are `nodes`, other than headings' slugs: a footnote's, or an
    /// id an author wrote, each as many times as it is given. On a page
    /// with heading ids, [`render_into`] keeps them from every heading.
    fn ids(&self, nodes: &[NodeRef<'_>], page: &Page<'_>) -> Vec<String> {
        let _ = (nodes, page);
        Vec::new()
    }

    /// For a long node at the top of a document, a writer that renders it
    /// from parts holding some of its children each, if the backend has one
    /// for the node's kind. It must write what [`HtmlBackend::more`] writes
    /// for the node whole.
    fn pieces(&self, node: NodeRef<'_>) -> Option<Box<dyn Pieces>> {
        let _ = node;
        None
    }

    /// Whether rendering `node` itself, not its children, may give a
    /// warning ([`Page::warn`]). A page none of whose nodes may is not
    /// rendered when only its problems are wanted (see [`may_warn`]), so a
    /// backend that says `false` must never warn of such a node. It may say
    /// `true` of a node it then renders with no warning. The default is
    /// `true`.
    fn may_warn(&self, node: NodeRef<'_>) -> bool {
        let _ = node;
        true
    }
}

/// Writes one node from parts of it: each call to [`Pieces::piece`] has the
/// node with the next run of its children, then [`Pieces::finish`] ends it.
/// Either returns `false` when what was written so far cannot stand: the
/// writer has taken it off the page, and wants every piece again from the
/// first.
pub trait Pieces {
    /// Write the next run of children.
    fn piece(&mut self, node: NodeRef<'_>, page: &mut Page<'_>) -> bool;

    /// End the node after its last piece.
    fn finish(&mut self, page: &mut Page<'_>) -> bool;
}

/// How link destinations are written.
#[derive(Debug, Clone, Copy)]
pub enum Links<'a> {
    /// As the author wrote them.
    Verbatim,
    /// As relative URLs between the pages of a site. A link that has a
    /// `liminal.links-to` relation points at the target page's `.html`.
    Site {
        /// This page's output path, relative to the site root.
        page: &'a str,
        /// The pages not at [`page_path`] of their source, by source path:
        /// when two sources would share a page, all but one keep their
        /// extension (`report.json.html`).
        renamed: &'a BTreeMap<String, String>,
    },
}

/// What a page of a built site writes beyond what `lim compile` writes.
/// Every option is off by default, and a page with them all off writes the
/// bytes `lim compile` writes; `lim build` turns them all on
/// ([`SiteOptions::ALL`]). Backends read them from [`Page::site`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
#[allow(clippy::struct_excessive_bools)] // independent switches, each read on its own
pub struct SiteOptions {
    /// A code block in a language the highlighter knows is highlighted,
    /// with classes that the site's stylesheet colours.
    pub highlight: bool,
    /// A code block whose info string names a file (`rust title=main.rs`)
    /// is shown in a figure with the name as its caption.
    pub code_captions: bool,
    /// TeX math is written as MathML.
    pub math: bool,
    /// A heading with an id is followed by a link to itself.
    pub heading_anchors: bool,
    /// A table is wrapped in a `<div>` that scrolls sideways.
    pub table_scroll: bool,
    /// An image loads lazily and decodes asynchronously.
    pub lazy_images: bool,
    /// A symbol a browser may draw as a colour emoji, such as a footnote's
    /// back link `↩`, is followed by U+FE0E, which asks for it as text.
    pub text_symbols: bool,
    /// A short code span or table cell with no space in it that a browser
    /// could break at a hyphen or slash, such as `--shelf` or
    /// `2026-12-28`, has the class [`NOWRAP`] (see [`keep_together`]).
    pub nowrap: bool,
    /// What a screen reader would read without a name is named: a task's
    /// box by the task's text (`aria-label`), and what a page shows as
    /// pills, such as an Org heading's tags, by a label only a screen
    /// reader reads, of the class [`SCREEN_READER`].
    pub labels: bool,
}

impl SiteOptions {
    /// Every option on.
    pub const ALL: Self = Self {
        highlight: true,
        code_captions: true,
        math: true,
        heading_anchors: true,
        table_scroll: true,
        lazy_images: true,
        text_symbols: true,
        nowrap: true,
        labels: true,
    };
}

/// The class of an element a site keeps on one line (see
/// [`SiteOptions::nowrap`]).
pub const NOWRAP: &str = "liminal-nowrap";

/// The class of a label a site shows only to a screen reader (see
/// [`SiteOptions::labels`]).
pub const SCREEN_READER: &str = "liminal-sr";

/// The most characters a code span or table cell may have to be kept on
/// one line.
const NOWRAP_CHARS: usize = 24;

/// Whether `text` is kept on one line on a site page (see
/// [`SiteOptions::nowrap`]): it is at most 24 characters with no white
/// space, and holds a hyphen, dash or slash, after which a browser may
/// break a line, as it may in `--shelf`, `2026-12-28` or `a/b`.
#[must_use]
pub fn keep_together(text: &str) -> bool {
    !text.is_empty()
        && text.chars().count() <= NOWRAP_CHARS
        && !text.chars().any(char::is_whitespace)
        && text.contains(['-', '/', '\u{2010}', '\u{2013}'])
}

/// The result of rendering a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    /// The HTML.
    pub html: String,
    /// Kinds no schema renders; their children were rendered in their place.
    pub unrendered: BTreeSet<String>,
    /// On a page with heading ids, the ids other than headings' slugs
    /// (see [`HtmlBackend::ids`]) that are given to more than one element,
    /// such as an author's `{#x}` written twice.
    pub duplicate_ids: BTreeSet<String>,
    /// Each link destination written with [`Page::push_href`]: the bytes of
    /// [`Rendered::html`] it was written to, and the bytes of the source the
    /// link was read from (`0..0` if it has no provenance). A site builder
    /// that resolves links itself writes its own destinations there.
    pub hrefs: Vec<(std::ops::Range<usize>, std::ops::Range<usize>)>,
    /// What a backend could not render as it was written, such as TeX that
    /// does not parse: the bytes of the source of the node (`0..0` if it
    /// has no provenance), the problem's code, and why. A site builder
    /// reports each.
    pub warnings: Vec<(std::ops::Range<usize>, crate::Code, String)>,
    /// Each node asked for with [`Page::with_marks`] or
    /// [`Page::with_marks_of`] that was rendered, in the order its HTML
    /// ends: the bytes of [`Rendered::html`] it was written to, from its
    /// first tag (a line ending before it is not part of it), and the bytes
    /// of the source it was read from. A site builder that writes something
    /// else in a node's place, such as a query's results, finds it there.
    pub marked: Vec<(std::ops::Range<usize>, std::ops::Range<usize>)>,
}

/// HTML being written for one document.
pub struct Page<'a> {
    /// The HTML so far.
    pub out: String,
    registry: &'a Registry,
    links: Links<'a>,
    once: BTreeSet<&'static str>,
    depth: usize,
    unrendered: BTreeSet<String>,
    /// With heading ids on, every id given so far, each with the number of
    /// times a heading has asked for it as its slug and found it taken.
    heading_ids: Option<BTreeMap<String, u32>>,
    duplicate_ids: BTreeSet<String>,
    site: SiteOptions,
    hrefs: Vec<(std::ops::Range<usize>, std::ops::Range<usize>)>,
    warnings: Vec<(std::ops::Range<usize>, crate::Code, String)>,
    /// The source ranges of the nodes whose HTML to note, sorted, each
    /// with the kind of node it is for, or `None` for the outermost node
    /// of any kind (see [`Page::with_marks`] and [`Page::with_marks_of`]).
    marks: Vec<(std::ops::Range<usize>, Option<&'static str>)>,
    /// Whether a node marked with [`Page::with_marks`] is being rendered:
    /// nodes inside it are not marked so again.
    marking: bool,
    marked: Vec<(std::ops::Range<usize>, std::ops::Range<usize>)>,
}

impl std::fmt::Debug for Page<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Page")
            .field("out", &self.out.len())
            .field("links", &self.links)
            .field("depth", &self.depth)
            .field("heading_ids", &self.heading_ids.is_some())
            .field("site", &self.site)
            .finish_non_exhaustive()
    }
}

/// Append `s` to `out` with `&`, `<`, `>` and `"` escaped. U+0000, the
/// other C0 controls but tab, line feed and carriage return, and DEL may not
/// appear in HTML text; each is written as U+FFFD, as CommonMark writes
/// U+0000.
pub fn escape_html(s: &str, out: &mut String) {
    let mut run = 0;
    for (i, b) in s.bytes().enumerate() {
        // A control is one byte in UTF-8, never part of a longer character.
        let rep = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            b'\t' | b'\n' | b'\r' => continue,
            0x00..=0x1f | 0x7f => "\u{fffd}",
            _ => continue,
        };
        out.push_str(&s[run..i]);
        out.push_str(rep);
        run = i + 1;
    }
    out.push_str(&s[run..]);
}

/// Append a link destination to `out` for use in an attribute. As
/// [`escape_html`], and `'` is escaped too.
pub fn escape_href(s: &str, out: &mut String) {
    for (i, part) in s.split('\'').enumerate() {
        if i > 0 {
            out.push_str("&#x27;");
        }
        escape_html(part, out);
    }
}

/// Percent-encode a link destination as CommonMark and cmark-gfm do: every
/// byte other than an ASCII letter or digit or one of
/// `;/?:@&=+$,-_.!~*'()#%` becomes `%XX`. `%` itself is kept, so existing
/// escapes survive. Write the result into an attribute with
/// [`escape_href`].
#[must_use]
pub fn encode_uri(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for &c in s.as_bytes() {
        if c.is_ascii_alphanumeric() || b";/?:@&=+$,-_.!~*'()#%".contains(&c) {
            out.push(char::from(c));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(c >> 4)]));
            out.push(char::from(HEX[usize::from(c & 15)]));
        }
    }
    out
}

/// `path` percent-encoded for use as a URL path, segment by segment: every
/// byte other than an ASCII letter or digit, `/` or one of `-._~!$&'()*+,;=@`
/// becomes `%XX`. So `#`, `?`, `%`, `:`, spaces and non-ASCII text are
/// escaped, and the `/` separators are kept.
#[must_use]
pub fn encode_path(path: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(path.len());
    for &b in path.as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~!$&'()*+,;=@".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(b >> 4)]));
            out.push(char::from(HEX[usize::from(b & 15)]));
        }
    }
    out
}

/// `id` as a diagnostic shows it: on one line, with each control
/// character (line endings included) and backslash escaped as Rust
/// escapes them, so an id cannot print a line of its own.
#[must_use]
pub fn shown_id(id: &str) -> Cow<'_, str> {
    if !id.chars().any(|c| c.is_control() || c == '\\') {
        return Cow::Borrowed(id);
    }
    let mut out = String::with_capacity(id.len() + 8);
    for c in id.chars() {
        if c.is_control() || c == '\\' {
            out.extend(c.escape_debug());
        } else {
            out.push(c);
        }
    }
    Cow::Owned(out)
}

/// The HTML attribute an author's key-value pair is written as, or `None`
/// if `key` is not a key Markdown's attribute syntax can write
/// (`[A-Za-z_:][A-Za-z0-9_.:-]*`). `lang`, `dir`, `title`, `width`,
/// `height`, `role`, `aria-*` and `data-*` keep their names (in any case);
/// every other key is written as `data-` and the key. So no key becomes an
/// event handler such as `onclick`, or `style`, `href` or `src`.
#[must_use]
pub fn attribute_name(key: &str) -> Option<Cow<'_, str>> {
    let bytes = key.as_bytes();
    let first = *bytes.first()?;
    if !(first.is_ascii_alphabetic() || matches!(first, b'_' | b':'))
        || !bytes
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-'))
    {
        return None;
    }
    let lower = key.to_ascii_lowercase();
    let kept = matches!(
        lower.as_str(),
        "lang" | "dir" | "title" | "width" | "height" | "role"
    ) || lower.starts_with("aria-")
        || lower.starts_with("data-");
    Some(if kept {
        Cow::Borrowed(key)
    } else {
        Cow::Owned(format!("data-{key}"))
    })
}

/// The attributes an element is written with for what an author wrote
/// about its node (see [`crate::author`]): ` id`, then ` class`, then each
/// pair in key order, named by [`attribute_name`]. Values are escaped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HtmlAttributes<'a> {
    /// The id; an empty one is not written.
    pub id: Option<Cow<'a, str>>,
    /// The classes, in order; empty ones are not written.
    pub classes: Vec<Cow<'a, str>>,
    /// The key-value pairs, keys without [`crate::author::PREFIX`], in
    /// key order.
    pub pairs: Vec<(&'a str, &'a str)>,
}

impl<'a> HtmlAttributes<'a> {
    /// The author's attributes of a graph node: its `id`, `class` and
    /// `attr.*`.
    #[must_use]
    pub fn of(node: NodeRef<'a>) -> Self {
        let id = node.str_attr(crate::author::ID).map(Cow::Borrowed);
        let classes = match node.attr(crate::author::CLASS) {
            Some(crate::HirValue::List(values)) => values
                .iter()
                .filter_map(|value| match value {
                    crate::HirValue::String(class) => Some(Cow::Borrowed(class.as_str())),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        let pairs = node
            .attributes()
            .filter_map(|(name, value)| {
                let key = name.strip_prefix(crate::author::PREFIX)?;
                match value {
                    crate::HirValue::String(value) => Some((key, value.as_str())),
                    _ => None,
                }
            })
            .collect();
        Self { id, classes, pairs }
    }

    /// The attributes of a syntax node's [`crate::AuthorAttributes`], as
    /// [`HtmlAttributes::of`] finds them on the node lowering makes of it:
    /// a pair lowering leaves out is left out, and the pairs are in key
    /// order.
    #[must_use]
    pub fn from_author(author: crate::AuthorAttributes<'a>) -> Self {
        let mut pairs: Vec<(&str, &str)> = author
            .pairs
            .iter()
            .filter(|(key, _)| liminal_hir::is_ident(&format!("{}{key}", crate::author::PREFIX)))
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        pairs.sort_unstable();
        Self {
            id: author.id.map(Cow::Borrowed),
            classes: author
                .classes
                .iter()
                .map(|class| Cow::Borrowed(class.as_str()))
                .collect(),
            pairs,
        }
    }

    /// Whether there is nothing to write.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.id.as_deref().is_none_or(str::is_empty)
            && self.classes.iter().all(|class| class.is_empty())
            && self
                .pairs
                .iter()
                .all(|(key, _)| attribute_name(key).is_none())
    }

    /// Append the attributes to `out`, each after a space.
    pub fn write(&self, out: &mut String) {
        self.write_except(&[], out);
    }

    /// Append the attributes to `out`, each after a space, leaving out
    /// pairs written under a name in `taken` (in any case): one the
    /// element already has, such as a link's own `title`.
    ///
    /// Two pairs written under one name (HTML names ignore case) give one
    /// attribute, since a browser keeps only the first: a key written as
    /// the name itself (`data-x`) beats one that becomes it (`x`), and
    /// otherwise the first key in key order wins.
    pub fn write_except(&self, taken: &[&str], out: &mut String) {
        if let Some(id) = self.id.as_deref().filter(|id| !id.is_empty()) {
            out.push_str(" id=\"");
            escape_html(id, out);
            out.push('"');
        }
        let mut classes = self.classes.iter().filter(|class| !class.is_empty());
        if let Some(first) = classes.next() {
            out.push_str(" class=\"");
            escape_html(first, out);
            for class in classes {
                out.push(' ');
                escape_html(class, out);
            }
            out.push('"');
        }
        for (name, value) in self.named_pairs(taken) {
            out.push(' ');
            out.push_str(&name);
            out.push_str("=\"");
            escape_html(value, out);
            out.push('"');
        }
    }

    /// The pairs [`Self::write_except`] writes, in key order, each with
    /// the name it is written under.
    fn named_pairs(&self, taken: &[&str]) -> Vec<(Cow<'a, str>, &'a str)> {
        let named: Vec<(Cow<'a, str>, &'a str)> = self
            .pairs
            .iter()
            .filter_map(|&(key, value)| Some((attribute_name(key)?, value)))
            .collect();
        let mut chosen: BTreeMap<String, usize> = BTreeMap::new();
        for (at, (name, _)) in named.iter().enumerate() {
            if taken.iter().any(|taken| taken.eq_ignore_ascii_case(name)) {
                continue;
            }
            let held = chosen.entry(name.to_ascii_lowercase()).or_insert(at);
            // A key written as its name beats one that became it.
            if matches!(named[*held].0, Cow::Owned(_)) && matches!(name, Cow::Borrowed(_)) {
                *held = at;
            }
        }
        let mut kept: Vec<usize> = chosen.into_values().collect();
        kept.sort_unstable();
        let mut named: Vec<Option<(Cow<'a, str>, &'a str)>> = named.into_iter().map(Some).collect();
        kept.into_iter().filter_map(|at| named[at].take()).collect()
    }
}

/// The slug of a heading whose text is `text`, as GitHub makes it: the
/// text in lower case, with every character dropped but letters, marks,
/// decimal digits, connector punctuation (such as `_`), the zero-width
/// joiner and non-joiner, spaces and `-`, and each space then made a `-`.
/// So `Hello, World!` is `hello-world`, `A  b` is `a--b`, and `!!!` is
/// empty. "Letters" are Unicode's Alphabetic characters (see
/// [`crate::unicode::is_word`]). github-slugger drops the joiners; GitHub
/// keeps them, which Persian and some Indic words and emoji sequences
/// need.
#[must_use]
pub fn slug(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' | '-' => Some('-'),
            c if crate::unicode::is_word(c) => Some(c),
            _ => None,
        })
        .collect()
}

/// The role of a node's kind in the schema that declares it. Kinds no
/// schema declares are content.
pub(crate) fn role(registry: &Registry, node: NodeRef<'_>) -> Role {
    registry
        .kind_decl(node.kind())
        .map_or(Role::Content, |decl| decl.role)
}

/// The children of `node` that are content: not shared nodes, and not of a
/// shared or derived kind.
pub(crate) fn content_children<'v>(registry: &Registry, node: NodeRef<'v>) -> Vec<NodeRef<'v>> {
    node.children()
        .filter(|child| !child.is_shared() && role(registry, *child) == Role::Content)
        .collect()
}

/// The output path of a page for a source path: the extension becomes
/// `.html`.
#[must_use]
pub fn page_path(source: &str) -> String {
    let (dir, file) = source
        .rsplit_once('/')
        .map_or(("", source), |(d, f)| (d, f));
    let stem = match file.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => file,
    };
    if dir.is_empty() {
        format!("{stem}.html")
    } else {
        format!("{dir}/{stem}.html")
    }
}

/// The URL of `target` relative to the page at `from`, both site-relative
/// `/`-separated paths.
#[must_use]
pub fn relative_url(from: &str, target: &str) -> String {
    let from_dirs: Vec<&str> = from.split('/').collect();
    let from_dirs = &from_dirs[..from_dirs.len().saturating_sub(1)];
    let target_parts: Vec<&str> = target.split('/').collect();
    let (target_dirs, file) = target_parts.split_at(target_parts.len().saturating_sub(1));
    let common = from_dirs
        .iter()
        .zip(target_dirs)
        .take_while(|(a, b)| a == b)
        .count();
    let mut url = String::new();
    for _ in common..from_dirs.len() {
        url.push_str("../");
    }
    for dir in &target_dirs[common..] {
        url.push_str(dir);
        url.push('/');
    }
    url.push_str(file.first().copied().unwrap_or(""));
    url
}

impl<'a> Page<'a> {
    /// An empty page.
    #[must_use]
    pub fn new(registry: &'a Registry, links: Links<'a>) -> Self {
        Self {
            out: String::new(),
            registry,
            links,
            once: BTreeSet::new(),
            depth: 0,
            unrendered: BTreeSet::new(),
            heading_ids: None,
            duplicate_ids: BTreeSet::new(),
            site: SiteOptions::default(),
            hrefs: Vec::new(),
            warnings: Vec::new(),
            marks: Vec::new(),
            marking: false,
            marked: Vec::new(),
        }
    }

    /// This page, noting where the HTML of each node read from one of the
    /// source ranges `sources` is written (see [`Rendered::marked`]). Of
    /// nodes read from the same range, the outermost is noted, and no node
    /// inside a node noted so is noted with these marks.
    #[must_use]
    pub fn with_marks(self, sources: Vec<std::ops::Range<usize>>) -> Self {
        self.marked_as(sources.into_iter().map(|range| (range, None)))
    }

    /// This page, noting where the HTML of each node of kind `kind` read
    /// from one of the source ranges `sources` is written (see
    /// [`Rendered::marked`]), such as a citation whose paragraph holds it
    /// alone and was read from the same range. Each is noted, inside
    /// another node noted or not.
    #[must_use]
    pub fn with_marks_of(self, kind: &'static str, sources: Vec<std::ops::Range<usize>>) -> Self {
        self.marked_as(sources.into_iter().map(|range| (range, Some(kind))))
    }

    /// This page, with the marks `marks` too.
    fn marked_as(
        mut self,
        marks: impl Iterator<Item = (std::ops::Range<usize>, Option<&'static str>)>,
    ) -> Self {
        self.marks.extend(marks);
        self.marks
            .sort_by_key(|(range, kind)| (range.start, range.end, *kind));
        self.marks.dedup();
        self
    }

    /// Whether `node`, read from `source`, is to be noted: a mark of its
    /// kind is for its range, or a mark of any kind is and no node noted
    /// for such a mark is being rendered. Whether it is noted for one of
    /// any kind, too.
    fn mark_of(&self, node: NodeRef<'_>, source: &std::ops::Range<usize>) -> Option<bool> {
        let from = self
            .marks
            .partition_point(|(range, _)| (range.start, range.end) < (source.start, source.end));
        let (mut any, mut own) = (false, false);
        for (_, kind) in self.marks[from..]
            .iter()
            .take_while(|(range, _)| range == source)
        {
            match kind {
                Some(kind) => own |= node.is(kind),
                None => any |= !self.marking,
            }
        }
        (any || own).then_some(any)
    }

    /// This page, with ids for its headings (see [`Page::heading_id`]).
    #[must_use]
    pub fn with_heading_ids(mut self) -> Self {
        self.heading_ids = Some(BTreeMap::new());
        self
    }

    /// This page, rendered for a built site with `site`'s options.
    #[must_use]
    pub fn with_site(mut self, site: SiteOptions) -> Self {
        self.site = site;
        self
    }

    /// The site options this page renders with; all off unless the page
    /// was made [`Page::with_site`].
    #[must_use]
    pub fn site(&self) -> SiteOptions {
        self.site
    }

    /// Whether this page gives its headings ids.
    #[must_use]
    pub fn heading_ids(&self) -> bool {
        self.heading_ids.is_some()
    }

    /// The id of the next heading of this page, whose text is `text`, or
    /// `None` if the page gives no heading ids or the id would be empty.
    /// Ids are unique on the page, as github-slugger makes them: the first
    /// heading with a [`slug`] gets the slug, and a later one whose slug is
    /// taken gets `-1`, `-2` and so on after it, the first number that
    /// gives an id not yet given. So headings `a`, `a` and `a-1` get `a`,
    /// `a-1` and `a-1-1`. The first heading whose slug is empty gets no id,
    /// since an empty `id` is not valid HTML, but counts, so the next ones
    /// get `-1`, `-2` and so on. An id reserved with [`Page::reserve_id`]
    /// counts as given.
    pub fn heading_id(&mut self, text: &str) -> Option<String> {
        let given = self.heading_ids.as_mut()?;
        let slug = slug(text);
        let mut id = slug.clone();
        while given.contains_key(&id) {
            let count = given.entry(slug.clone()).or_insert(0);
            *count += 1;
            id = format!("{slug}-{count}");
        }
        given.insert(id.clone(), 0);
        (!id.is_empty()).then_some(id)
    }

    /// On a page with heading ids, keep `id` from every heading: it is the
    /// id of something else on the page, such as a footnote.
    pub fn reserve_id(&mut self, id: String) {
        if let Some(given) = self.heading_ids.as_mut() {
            given.entry(id).or_insert(0);
        }
    }

    /// The dialects this page renders with.
    #[must_use]
    pub fn registry(&self) -> &'a Registry {
        self.registry
    }

    /// Render one node: a literal is escaped, any other node goes to the
    /// backend of the schema that declares its kind. A node of a kind no
    /// schema declares is replaced by its children.
    pub fn node(&mut self, node: NodeRef<'_>) {
        if let Some(text) = node.literal() {
            escape_html(text, &mut self.out);
            return;
        }
        if self.depth >= MAX_DEPTH {
            self.unrendered.insert(node.kind().to_owned());
            return;
        }
        let mark = if self.marks.is_empty() {
            None
        } else {
            let source = source_range(node);
            self.mark_of(node, &source).map(|any| (source, any))
        };
        let start = self.out.len();
        // Whether this node is noted for a mark of any kind, and so starts
        // marking, which nodes inside it do not do again.
        let starts_marking = mark.as_ref().is_some_and(|(_, any)| *any);
        self.marking |= starts_marking;
        self.depth += 1;
        if let Some(schema) = self.registry.schema_for_kind(node.kind()) {
            schema.html.node(node, self);
        } else {
            self.unrendered.insert(node.kind().to_owned());
            self.children(node);
        }
        self.depth -= 1;
        if let Some((source, _)) = mark {
            if starts_marking {
                self.marking = false;
            }
            let lead = self.out[start..].len() - self.out[start..].trim_start_matches('\n').len();
            self.marked.push((start + lead..self.out.len(), source));
        }
    }

    /// Render the content children of `node`.
    pub fn children(&mut self, node: NodeRef<'_>) {
        for child in self.content_children(node) {
            self.node(child);
        }
    }

    /// The children of `node` that are content: not shared nodes, and not
    /// of a kind whose role is shared or derived.
    #[must_use]
    pub fn content_children<'v>(&self, node: NodeRef<'v>) -> Vec<NodeRef<'v>> {
        content_children(self.registry, node)
    }

    /// Render the region of `host` written in another dialect, if it has
    /// one, and say whether it did.
    ///
    /// A host lowered with a guest carries `liminal.embedded`, and the
    /// guest's primary schema renders the host's children after its own
    /// literal. A host without the marker, or whose guest has no schema,
    /// has no region here, and its backend renders it as it would any other
    /// node of its kind (a code block shows its text).
    pub fn region(&mut self, host: NodeRef<'_>) -> bool {
        let Some(name) = host.str_attr(reserved::EMBEDDED) else {
            return false;
        };
        let Some(schema) = self
            .registry
            .for_embed_name(name)
            .and_then(|guest| self.registry.primary_schema(guest))
        else {
            return false;
        };
        let nodes: Vec<NodeRef<'_>> = self
            .content_children(host)
            .into_iter()
            .skip(usize::from(host.own_literal().is_some()))
            .collect();
        if self.depth >= MAX_DEPTH {
            return true;
        }
        self.depth += 1;
        schema.html.region(&nodes, self);
        self.depth -= 1;
        true
    }

    /// The destination to write for a link node. With [`Links::Site`], a
    /// link that has a `liminal.links-to` relation to a document points at
    /// that document's page, relative to this page and percent-encoded
    /// (see [`encode_path`]), keeping the destination's `?query` and
    /// `#fragment` as written.
    #[must_use]
    pub fn href<'s>(&self, link: NodeRef<'_>, destination: &'s str) -> Cow<'s, str> {
        let Links::Site { page, renamed } = self.links else {
            return Cow::Borrowed(destination);
        };
        let target = link
            .out(reserved::LINKS_TO)
            .next()
            .map(liminal_cir::view::RelationRef::target)
            .and_then(|target| target.str_attr(reserved::PATH));
        let Some(target) = target else {
            return Cow::Borrowed(destination);
        };
        let target = renamed
            .get(target)
            .map_or_else(|| page_path(target), Clone::clone);
        let mut url = encode_path(&relative_url(page, &target));
        if let Some(at) = destination.find(['?', '#']) {
            url.push_str(&destination[at..]);
        }
        Cow::Owned(url)
    }

    /// Write the destination of link `link` (see [`Page::href`]), escaped
    /// for an attribute value, and note where it was written (see
    /// [`Rendered::hrefs`]).
    pub fn push_href(&mut self, link: NodeRef<'_>, destination: &str) {
        let href = self.href(link, destination);
        let start = self.out.len();
        escape_href(&href, &mut self.out);
        self.hrefs.push((start..self.out.len(), source_range(link)));
    }

    /// Note that `written`, bytes of [`Page::out`], hold a link destination
    /// a backend wrote itself, such as one in raw HTML, read from the bytes
    /// `source` (see [`Rendered::hrefs`]).
    pub fn note_href(&mut self, written: std::ops::Range<usize>, source: std::ops::Range<usize>) {
        self.hrefs.push((written, source));
    }

    /// Note that `node` could not be rendered as it was written, with the
    /// problem's code and why (see [`Rendered::warnings`]).
    pub fn warn(&mut self, node: NodeRef<'_>, code: crate::Code, why: impl Into<String>) {
        self.warnings.push((source_range(node), code, why.into()));
    }

    /// True the first time it is called with `key` on this page: for
    /// writing something, such as a style sheet, only once.
    pub fn once(&mut self, key: &'static str) -> bool {
        self.once.insert(key)
    }

    /// Append text, escaped.
    pub fn escape_text(&mut self, s: &str) {
        escape_html(s, &mut self.out);
    }

    /// Mark a node kind as one this page could not render.
    pub fn unrendered(&mut self, kind: &str) {
        self.unrendered.insert(kind.to_owned());
    }

    /// The finished page.
    #[must_use]
    pub fn finish(self) -> Rendered {
        Rendered {
            html: self.out,
            unrendered: self.unrendered,
            duplicate_ids: self.duplicate_ids,
            hrefs: self.hrefs,
            warnings: self.warnings,
            marked: self.marked,
        }
    }
}

/// The bytes of the source `node` was read from, or `0..0`.
fn source_range(node: NodeRef<'_>) -> std::ops::Range<usize> {
    node.provenance().map_or(0..0, |p| {
        usize::try_from(p.range.start).unwrap_or(usize::MAX)
            ..usize::try_from(p.range.end).unwrap_or(usize::MAX)
    })
}

/// The schema that renders a whole document: the primary schema of the
/// dialect named by its `liminal.dialect`.
fn document_schema(registry: &Registry, document: NodeRef<'_>) -> Option<&'static Schema> {
    let dialect = registry.by_id(document.str_attr(reserved::DIALECT)?)?;
    registry.primary_schema(dialect)
}

/// Render a document node: its dialect's primary schema renders its content
/// children as a region. A document whose dialect has no schema has its
/// children rendered one by one.
#[must_use]
pub fn render_document(registry: &Registry, document: NodeRef<'_>, links: Links<'_>) -> Rendered {
    let mut page = Page::new(registry, links);
    render_into(document, &mut page);
    page.finish()
}

/// Whether rendering `document` may give a warning ([`Page::warn`]): the
/// backend of some node in it says it may ([`HtmlBackend::may_warn`]). A
/// caller that wants only a page's problems need not render one that
/// cannot have any.
#[must_use]
pub fn may_warn(registry: &Registry, document: NodeRef<'_>) -> bool {
    let mut stack = vec![document];
    while let Some(node) = stack.pop() {
        if node.literal().is_some() {
            continue;
        }
        if registry
            .schema_for_kind(node.kind())
            .is_some_and(|schema| schema.html.may_warn(node))
        {
            return true;
        }
        stack.extend(node.children());
    }
    false
}

/// Render a document node onto `page`, as [`render_document`] does onto a
/// new page: for a page made in some other way, such as
/// [`Page::with_heading_ids`]. On such a page, the ids the document's
/// backend gives other elements ([`HtmlBackend::ids`]) are reserved first,
/// so that no heading takes one, and those it gives more than once are
/// [`Rendered::duplicate_ids`].
pub fn render_into(document: NodeRef<'_>, page: &mut Page<'_>) {
    let nodes = page.content_children(document);
    match document_schema(page.registry, document) {
        Some(schema) => {
            if page.heading_ids() {
                let mut seen = BTreeSet::new();
                for id in schema.html.ids(&nodes, page) {
                    if seen.contains(&id) {
                        page.duplicate_ids.insert(id);
                    } else {
                        seen.insert(id.clone());
                        page.reserve_id(id);
                    }
                }
            }
            schema.html.region(&nodes, page);
        }
        None => {
            for node in nodes {
                page.node(node);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_paths_replace_the_extension() {
        assert_eq!(page_path("index.md"), "index.html");
        assert_eq!(page_path("notes/a.b.md"), "notes/a.b.html");
        assert_eq!(page_path("readme"), "readme.html");
        assert_eq!(page_path(".hidden"), ".hidden.html");
    }

    #[test]
    fn relative_urls_climb_and_descend() {
        assert_eq!(relative_url("index.html", "notes/a.html"), "notes/a.html");
        assert_eq!(relative_url("notes/a.html", "index.html"), "../index.html");
        assert_eq!(relative_url("notes/a.html", "notes/b.html"), "b.html");
        assert_eq!(relative_url("a/b/c.html", "a/d/e.html"), "../d/e.html");
    }

    #[test]
    fn paths_are_encoded_by_segment() {
        assert_eq!(encode_path("c#1.html"), "c%231.html");
        assert_eq!(encode_path("what?.html"), "what%3F.html");
        assert_eq!(encode_path("100%.html"), "100%25.html");
        assert_eq!(
            encode_path("../with space/s p.html"),
            "../with%20space/s%20p.html"
        );
        assert_eq!(encode_path("caf\u{e9}:x.html"), "caf%C3%A9%3Ax.html");
        assert_eq!(encode_path("a-b_c.~d/e(1).html"), "a-b_c.~d/e(1).html");
    }

    #[test]
    fn escapes_match_the_commonmark_renderer() {
        let mut out = String::new();
        escape_html("a<b>&\"c'", &mut out);
        assert_eq!(out, "a&lt;b&gt;&amp;&quot;c'");
        out.clear();
        escape_href("it's", &mut out);
        assert_eq!(out, "it&#x27;s");
    }

    #[test]
    fn slugs_are_github_sluggers() {
        for (text, expected) in [
            ("Hello, World!", "hello-world"),
            ("Top section", "top-section"),
            ("A  b", "a--b"),
            (" a ", "-a-"),
            ("foo-bar_baz", "foo-bar_baz"),
            ("C++ & Rust: 2024", "c--rust-2024"),
            ("Caf\u{e9} \u{c9}t\u{e9}", "caf\u{e9}-\u{e9}t\u{e9}"),
            ("\u{4e2d}\u{6587} title", "\u{4e2d}\u{6587}-title"),
            ("x\u{301}y", "x\u{301}y"),
            ("\u{2160} \u{24b6} \u{b2} \u{bd}", "\u{2170}-\u{24d0}--"),
            ("tab\there\nnewline", "tabherenewline"),
            ("emoji \u{1f600} here", "emoji--here"),
            // Zero-width joiners and non-joiners are word characters, as
            // in GitHub's ids; other format characters are not.
            ("Ab\u{200c}cd", "ab\u{200c}cd"),
            (
                "\u{645}\u{6cc}\u{200c}\u{62e}\u{648}\u{627}\u{647}\u{645}",
                "\u{645}\u{6cc}\u{200c}\u{62e}\u{648}\u{627}\u{647}\u{645}",
            ),
            (
                "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} family",
                "\u{200d}\u{200d}-family",
            ),
            ("a\u{200b}b\u{2060}c\u{feff}d\u{200e}e\u{ad}f", "abcdef"),
            ("\u{3a3}\u{391}\u{3a3}", "\u{3c3}\u{3b1}\u{3c2}"),
            ("!!!", ""),
            ("", ""),
        ] {
            assert_eq!(slug(text), expected, "{text:?}");
        }
    }

    #[test]
    fn heading_ids_are_unique_on_a_page() {
        let registry = Registry::new();
        let mut page = Page::new(&registry, Links::Verbatim);
        assert!(!page.heading_ids());
        assert_eq!(page.heading_id("A"), None);
        let mut page = page.with_heading_ids();
        assert!(page.heading_ids());
        let ids: Vec<Option<String>> = ["a", "A", "a-1", "a", "!", "", "b", "a-2", "a", "?"]
            .into_iter()
            .map(|text| page.heading_id(text))
            .collect();
        // The first empty slug gives no id, but counts, as in
        // github-slugger: the next ones are `-1`, `-2` and so on.
        let expected = [
            Some("a"),
            Some("a-1"),
            Some("a-1-1"),
            Some("a-2"),
            None,
            Some("-1"),
            Some("b"),
            Some("a-2-1"),
            Some("a-3"),
            Some("-2"),
        ];
        assert_eq!(ids, expected.map(|id| id.map(str::to_owned)));
    }

    #[test]
    fn site_options_are_off_unless_a_page_is_given_them() {
        let registry = Registry::new();
        let page = Page::new(&registry, Links::Verbatim);
        assert_eq!(page.site(), SiteOptions::default());
        let off = SiteOptions::default();
        assert!(!(off.highlight || off.code_captions || off.math));
        assert!(!(off.heading_anchors || off.table_scroll || off.lazy_images));
        assert!(!(off.text_symbols || off.nowrap || off.labels));
        let all = SiteOptions::ALL;
        assert!(all.highlight && all.code_captions && all.math);
        assert!(all.heading_anchors && all.table_scroll && all.lazy_images);
        assert!(all.text_symbols && all.nowrap && all.labels);
        let page = page.with_heading_ids().with_site(all);
        assert_eq!(page.site(), all);
        assert!(page.heading_ids());
    }

    #[test]
    fn short_words_with_a_hyphen_or_slash_are_kept_together() {
        for text in ["--shelf", "2026-12-28", "a/b", "1858\u{2013}1859", "e-mail"] {
            assert!(keep_together(text), "{text}");
        }
        for text in [
            "",
            "plain",
            "two words-here",
            "a\tb-c",
            "an-overly-long-option-name-indeed",
        ] {
            assert!(!keep_together(text), "{text}");
        }
        assert!(keep_together(&"é-".repeat(12)));
    }

    #[test]
    fn controls_become_the_replacement_character() {
        let mut out = String::new();
        escape_html("a\0b\u{1f}c\u{7f}d\te\nf\rg\u{80}h\u{e9}", &mut out);
        assert_eq!(out, "a\u{fffd}b\u{fffd}c\u{fffd}d\te\nf\rg\u{80}h\u{e9}");
    }
}
