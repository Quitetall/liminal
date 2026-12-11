//! `commonmark@0.31.2` — a native CommonMark dialect for Liminal.
//!
//! The pipeline is bytes → [`parse`] → a tree of [`Node`]s that each carry
//! their exact source byte range → [`lower`] into the Human IR that
//! `liminal-cir` resolves into the graph, which `liminal_prose::PROSE_HTML`
//! renders. [`to_html`] renders the syntax tree directly; the emitter and
//! the specification tests use it.
//!
//! The parser follows the reference algorithm of the CommonMark spec's
//! appendix: a line-by-line block phase that builds containers and leaves,
//! then an inline phase with a delimiter stack. It never rejects input.
//! Nesting is capped at [`liminal_dialect::limits::MAX_NESTING`] levels;
//! deeper openers are read as text, with one diagnostic.
//!
//! [`EMITTER`] writes a `prose@1` graph back out as CommonMark that reads
//! back to the same HTML (`tests/roundtrip.rs`).
//!
//! The bar for this crate is the specification's own 652 examples
//! (`tests/spec.rs`, and through the graph `tests/graph.rs`).

mod blocks;
mod emit;
mod entities;
mod html;
mod inlines;
mod lower;
mod punct;
mod scan;

use std::ops::Range;

pub use emit::{CommonMarkEmitter, EMITTER};
pub use html::to_html;
pub use lower::{lower, lower_with};

/// One node of a parsed CommonMark document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// What the node is, with its own data.
    pub kind: Kind,
    /// Byte range in the source the node was read from.
    pub span: Range<usize>,
    /// Ordered children.
    pub children: Vec<Node>,
}

/// The kind of a [`Node`]. Block kinds come first, then inline kinds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// The document root.
    Document,
    /// A block quote.
    BlockQuote,
    /// A bullet or ordered list.
    List {
        /// Ordered (`1.`) or bullet (`-`).
        ordered: bool,
        /// Start number of an ordered list.
        start: u64,
        /// Tight lists render their paragraphs without `<p>`.
        tight: bool,
        /// The bullet character, or the ordered delimiter (`.` or `)`).
        marker: u8,
    },
    /// A list item.
    Item,
    /// A paragraph.
    Paragraph,
    /// An ATX or setext heading.
    Heading {
        /// 1 to 6.
        level: u8,
    },
    /// A thematic break.
    ThematicBreak,
    /// A fenced or indented code block.
    CodeBlock {
        /// The info string, unescaped. Empty for indented code.
        info: String,
        /// The code text.
        literal: String,
        /// Fenced rather than indented.
        fenced: bool,
        /// `(offset in literal, offset in source)` at the start of each line
        /// of the code.
        lines: Vec<(usize, usize)>,
    },
    /// A raw HTML block.
    HtmlBlock(String),
    /// Text, with escapes and character references already decoded.
    Text(String),
    /// A soft line break.
    SoftBreak,
    /// A hard line break.
    HardBreak,
    /// A code span.
    Code(String),
    /// Emphasis.
    Emph,
    /// Strong emphasis.
    Strong,
    /// A link.
    Link {
        /// Percent-encoded destination.
        destination: String,
        /// Title, or empty.
        title: String,
    },
    /// An image. Its children are the alternative text.
    Image {
        /// Percent-encoded destination.
        destination: String,
        /// Title, or empty.
        title: String,
    },
    /// Raw inline HTML.
    HtmlInline(String),
}

impl Kind {
    /// Stable lower-case name of the kind, as used in dumps and in the graph.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Document => "document",
            Kind::BlockQuote => "block-quote",
            Kind::List { .. } => "list",
            Kind::Item => "item",
            Kind::Paragraph => "paragraph",
            Kind::Heading { .. } => "heading",
            Kind::ThematicBreak => "thematic-break",
            Kind::CodeBlock { .. } => "code-block",
            Kind::HtmlBlock(_) => "html-block",
            Kind::Text(_) => "text",
            Kind::SoftBreak => "soft-break",
            Kind::HardBreak => "hard-break",
            Kind::Code(_) => "code",
            Kind::Emph => "emph",
            Kind::Strong => "strong",
            Kind::Link { .. } => "link",
            Kind::Image { .. } => "image",
            Kind::HtmlInline(_) => "html-inline",
        }
    }
}

/// Parse CommonMark source into a document tree. Never fails: every input is
/// a valid CommonMark document.
///
/// Block quotes and list items nested more than
/// [`liminal_dialect::limits::MAX_NESTING`] deep are not opened, and the
/// rest of such a line is read as paragraph text. Emphasis, links and images
/// nested deeper than that are read as their source text.
#[must_use]
pub fn parse(source: &str) -> Node {
    blocks::parse(source).0
}

/// Write an indented outline of a tree: one line per node with its kind, its
/// source byte range and its literal text.
#[must_use]
pub fn outline(node: &Node) -> String {
    fn walk(node: &Node, depth: usize, out: &mut String) {
        use std::fmt::Write as _;
        let _ = write!(
            out,
            "{:indent$}{} {}..{}",
            "",
            node.kind.name(),
            node.span.start,
            node.span.end,
            indent = depth * 2
        );
        let _ = match &node.kind {
            Kind::Heading { level } => write!(out, " level={level}"),
            Kind::List {
                ordered,
                start,
                tight,
                ..
            } => write!(out, " ordered={ordered} start={start} tight={tight}"),
            Kind::CodeBlock { info, literal, .. } => write!(out, " info={info:?} {literal:?}"),
            Kind::HtmlBlock(s) | Kind::Text(s) | Kind::Code(s) | Kind::HtmlInline(s) => {
                write!(out, " {s:?}")
            }
            Kind::Link { destination, title } | Kind::Image { destination, title } => {
                write!(out, " destination={destination:?} title={title:?}")
            }
            _ => Ok(()),
        };
        out.push('\n');
        for child in &node.children {
            walk(child, depth + 1, out);
        }
    }
    let mut out = String::new();
    walk(node, 0, &mut out);
    out
}

/// The `commonmark@0.31.2` dialect.
#[derive(Debug)]
pub struct CommonMark;

/// CommonMark writes `prose@1`.
static SCHEMAS: [&liminal_dialect::schema::Schema; 1] = [&liminal_prose::PROSE];

impl liminal_dialect::Dialect for CommonMark {
    fn id(&self) -> &'static str {
        "commonmark@0.31.2"
    }

    fn summary(&self) -> &'static str {
        "CommonMark Markdown, as specified by CommonMark 0.31.2"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["md", "markdown"]
    }

    fn parse(&self, source: &str) -> Box<dyn liminal_dialect::Parsed> {
        let (root, deep) = blocks::parse(source);
        Box::new(Document { root, deep })
    }

    fn schemas(&self) -> &'static [&'static liminal_dialect::schema::Schema] {
        &SCHEMAS
    }

    fn emitter(&self) -> Option<&'static dyn liminal_dialect::emit::Emitter> {
        Some(&EMITTER)
    }
}

/// A parsed CommonMark document, as the dialect contract sees it.
struct Document {
    root: Node,
    /// Source offset of the first opener read as text because it was nested
    /// too deeply.
    deep: Option<usize>,
}

impl liminal_dialect::Parsed for Document {
    fn outline(&self) -> String {
        outline(&self.root)
    }

    fn diagnostics(&self) -> Vec<liminal_dialect::Diagnostic> {
        // Every text is valid CommonMark. The one thing worth saying is that
        // some openers were nested too deeply to be read as such. The
        // opener is an ASCII character, so the range is one byte.
        self.deep
            .map(|at| liminal_dialect::Diagnostic {
                range: at..at + 1,
                message: liminal_dialect::limits::NESTING_MESSAGE.to_owned(),
            })
            .into_iter()
            .collect()
    }

    fn lower(
        &self,
        basis: liminal_dialect::SourceBasis,
        source_len: u64,
        embed: &liminal_dialect::EmbedLower<'_>,
    ) -> Result<liminal_dialect::HirDocument, liminal_dialect::HirError> {
        lower_with(&self.root, basis, source_len, embed)
    }

    fn parts(&self, size: usize) -> Vec<liminal_dialect::Part> {
        liminal_dialect::parts_of(&self.root.children, size)
    }

    fn lower_part(
        &self,
        part: &liminal_dialect::Part,
        basis: liminal_dialect::SourceBasis,
        source_len: u64,
        embed: &liminal_dialect::EmbedLower<'_>,
    ) -> Result<liminal_dialect::HirDocument, liminal_dialect::HirError> {
        liminal_dialect::lower_tree_part(&self.root.children, part, basis, source_len, embed)
    }

    fn requests(
        &self,
        embed: &liminal_dialect::EmbedRequests<'_>,
    ) -> Vec<liminal_dialect::Request> {
        fn walk(
            node: &Node,
            embed: &liminal_dialect::EmbedRequests<'_>,
            out: &mut Vec<liminal_dialect::Request>,
        ) {
            if let Kind::CodeBlock { info, literal, .. } = &node.kind
                && let Some(name) = info.split_ascii_whitespace().next()
            {
                out.extend(embed(name, literal));
            }
            for child in &node.children {
                walk(child, embed, out);
            }
        }
        let mut out = Vec::new();
        walk(&self.root, embed, &mut out);
        out
    }
}
