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
        for node in nodes {
            page.node(*node);
        }
    }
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
    /// Whether a region was rendered from its source text by the guest
    /// dialect's syntax-tree renderer, because no graph renderer had it.
    pub fallback_used: bool,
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
    fallback_used: bool,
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

/// Append `s` to `out` with `&`, `<`, `>` and `"` escaped.
pub fn escape_html(s: &str, out: &mut String) {
    let mut run = 0;
    for (i, b) in s.bytes().enumerate() {
        let rep = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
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
            fallback_used: false,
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
    /// literal. While some dialects have no schema yet, a host whose guest
    /// has none, or whose region was not lowered but whose `info` names an
    /// embeddable dialect, is rendered from its text by the guest's
    /// syntax-tree renderer, and the page records that it fell back.
    pub fn region(&mut self, host: NodeRef<'_>) -> bool {
        let marked = host.str_attr(reserved::EMBEDDED);
        let name = marked.or_else(|| {
            host.str_attr("info")
                .and_then(|info| info.split_ascii_whitespace().next())
        });
        let Some(name) = name else {
            return false;
        };
        let Some(guest) = self.registry.for_embed_name(name) else {
            return false;
        };
        if marked.is_some()
            && let Some(schema) = self.registry.primary_schema(guest)
        {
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
            return true;
        }
        let text = host.own_literal().unwrap_or("");
        match self
            .registry
            .embed(name, text, &liminal_effect::Results::none())
        {
            Some(html) => {
                self.out.push_str(&html);
                self.fallback_used = true;
                true
            }
            None => false,
        }
    }

    /// The destination to write for a link node. With [`Links::Site`], a
    /// link that has a `liminal.links-to` relation to a document points at
    /// that document's page, relative to this page, keeping the
    /// destination's `#fragment`.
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
        let mut url = relative_url(page, &page_path(target));
        if let Some((_, fragment)) = destination.split_once('#') {
            url.push('#');
            url.push_str(fragment);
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
            fallback_used: self.fallback_used,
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
    fn escapes_match_the_commonmark_renderer() {
        let mut out = String::new();
        escape_html("a<b>&\"c'", &mut out);
        assert_eq!(out, "a&lt;b&gt;&amp;&quot;c'");
        out.clear();
        escape_href("it's", &mut out);
        assert_eq!(out, "it&#x27;s");
    }
}
