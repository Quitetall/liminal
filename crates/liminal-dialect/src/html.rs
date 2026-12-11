//! HTML from the graph.
//!
//! A [`Page`] walks a document's nodes and hands each to the HTML backend of
//! the schema that declares its kind. Text is escaped by the page itself.
//! A region written in another dialect, such as a `pgn` block in Markdown,
//! is rendered by the guest dialect's own backend.

use std::borrow::Cow;
use std::collections::BTreeSet;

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

    /// For a long node at the top of a document, a writer that renders it
    /// from parts holding some of its children each, if the backend has one
    /// for the node's kind. It must write what [`HtmlBackend::more`] writes
    /// for the node whole.
    fn pieces(&self, node: NodeRef<'_>) -> Option<Box<dyn Pieces>> {
        let _ = node;
        None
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
    },
}

/// The result of rendering a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    /// The HTML.
    pub html: String,
    /// Kinds no schema renders; their children were rendered in their place.
    pub unrendered: BTreeSet<String>,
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
}

impl std::fmt::Debug for Page<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Page")
            .field("out", &self.out.len())
            .field("links", &self.links)
            .field("depth", &self.depth)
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

/// The role of a node's kind in the schema that declares it. Kinds no
/// schema declares are content.
pub(crate) fn role(registry: &Registry, node: NodeRef<'_>) -> Role {
    registry
        .schema_for_kind(node.kind())
        .and_then(|schema| schema.kind(node.kind()))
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
fn relative_url(from: &str, target: &str) -> String {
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
        self.depth += 1;
        if let Some(schema) = self.registry.schema_for_kind(node.kind()) {
            schema.html.node(node, self);
        } else {
            self.unrendered.insert(node.kind().to_owned());
            self.children(node);
        }
        self.depth -= 1;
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
        let Links::Site { page } = self.links else {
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
        let mut url = encode_path(&relative_url(page, &page_path(target)));
        if let Some(at) = destination.find(['?', '#']) {
            url.push_str(&destination[at..]);
        }
        Cow::Owned(url)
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
        }
    }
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
    let nodes = page.content_children(document);
    match document_schema(registry, document) {
        Some(schema) => schema.html.region(&nodes, &mut page),
        None => {
            for node in nodes {
                page.node(node);
            }
        }
    }
    page.finish()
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
    fn controls_become_the_replacement_character() {
        let mut out = String::new();
        escape_html("a\0b\u{1f}c\u{7f}d\te\nf\rg\u{80}h\u{e9}", &mut out);
        assert_eq!(out, "a\u{fffd}b\u{fffd}c\u{fffd}d\te\nf\rg\u{80}h\u{e9}");
    }
}
