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
//!
//! The same parser also reads `gfm@0.29`, GitHub Flavored Markdown
//! ([`Gfm`], [`parse_gfm`]): CommonMark 0.31.2 with GFM's tables, task list
//! items, strikethrough, extended autolinks and tag filter, footnotes as
//! cmark-gfm 0.29.0.gfm.14 renders them, and YAML front matter. Every GFM
//! branch of the parser is behind the GFM flavor, so CommonMark reads as
//! it always has. The bar for GFM is the vendored GFM spec and extension
//! examples (`tests/gfm_spec.rs`); `docs/design/gfm-plan.md` is the plan.
//!
//! It also reads `gfmx@1` ([`Gfmx`], [`parse_gfmx`]), the Markdown
//! superset: GFM with pandoc's attributes (`{#id .class key=value}`),
//! fenced divs, bracketed spans, definition lists, TeX math and GitHub
//! alerts. Every GFM rule applies to it, and every new rule sits behind its
//! own flavor, so a document that uses none of the new syntax reads as GFM
//! reads it (`tests/gfmx_spec.rs`). `docs/design/superset-plan.md` is the
//! plan.

mod alert;
mod attrs;
mod autolink;
mod blocks;
mod cite;
mod deflist;
mod div;
mod emit;
mod entities;
mod footnote;
mod front_matter;
mod html;
mod inlines;
mod lower;
mod math;
mod scan;
mod table;

use std::ops::Range;

pub use attrs::Attributes;
pub use emit::{CommonMarkEmitter, EMITTER, GFM_EMITTER, GFMX_EMITTER, GfmEmitter, GfmxEmitter};
pub use html::{to_html, to_html_gfm};
pub use lower::{lower, lower_gfm, lower_with};
pub use scan::unescape;

/// Which Markdown the parser reads: CommonMark; GFM, which is CommonMark
/// with the GFM extensions on; or the superset, which is GFM with more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flavor {
    /// `commonmark@0.31.2`.
    CommonMark,
    /// `gfm@0.29`.
    Gfm,
    /// `gfmx@1`: GFM with the superset's extensions.
    Gfmx,
}

impl Flavor {
    /// Whether the GFM extensions are on. They are for the superset too.
    pub(crate) fn gfm(self) -> bool {
        matches!(self, Flavor::Gfm | Flavor::Gfmx)
    }

    /// Whether the superset's extensions are on. Every rule that is not
    /// GFM's starts with this check.
    pub(crate) fn ext(self) -> bool {
        self == Flavor::Gfmx
    }
}

/// One node of a parsed CommonMark document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// What the node is, with its own data.
    pub kind: Kind,
    /// Byte range in the source the node was read from.
    pub span: Range<usize>,
    /// Ordered children.
    pub children: Vec<Node>,
    /// The attributes the author wrote on the node, `{#id .class
    /// key=value}`. Only `gfmx@1` reads them; CommonMark and GFM trees
    /// never have any.
    pub attrs: Option<Box<Attributes>>,
}

impl Node {
    /// A node without attributes.
    #[must_use]
    pub fn new(kind: Kind, span: Range<usize>, children: Vec<Node>) -> Self {
        Self {
            kind,
            span,
            children,
            attrs: None,
        }
    }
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
    /// A raw HTML block: its lines, without the last line ending, which
    /// the renderers write back. GFM keeps that line ending when the
    /// block's last line is blank, so that the block renders every blank
    /// line it took in, as cmark-gfm renders them.
    HtmlBlock(String),
    /// A GFM table. Its children are [`Kind::TableRow`]s: the header row,
    /// then the body rows.
    Table {
        /// The alignment of each column. Its length is the number of
        /// columns.
        alignments: Vec<Alignment>,
    },
    /// A row of a [`Kind::Table`]. Its children are [`Kind::TableCell`]s:
    /// the cells written, never more than the table has columns. A shorter
    /// row is padded with empty cells when it is rendered.
    TableRow {
        /// The header row, whose cells render as `<th>`.
        header: bool,
    },
    /// A cell of a [`Kind::TableRow`]. Its children are inlines.
    TableCell,
    /// A GFM task list item: a list item whose text starts with `[ ]`,
    /// `[x]` or `[X]`. Otherwise it is a [`Kind::Item`].
    TaskItem {
        /// The box is checked.
        checked: bool,
    },
    /// The definitions of the footnotes a GFM document references, in
    /// number order. The parser moves them here, as cmark-gfm moves them to
    /// the end of the document, and makes this the document's last child;
    /// its span is the hull of its children's. Definitions nothing
    /// references are dropped, as link reference definitions are.
    Footnotes,
    /// A footnote definition (`[^label]: text`), a child of
    /// [`Kind::Footnotes`]. Its children are blocks.
    FootnoteDefinition {
        /// The label as the definition writes it.
        label: String,
        /// The footnote's number: the order of its first reference, from 1.
        number: u32,
        /// How many references point at it; at least 1.
        references: u32,
    },
    /// GFM front matter: the YAML text between a `---` line at the very
    /// start of the document and the next `---` or `...` line, each line
    /// with its line ending. Always the document's first child.
    FrontMatter(String),
    /// A `gfmx@1` fenced div (`::: name` … `:::`), or the div that an
    /// attribute line puts around a block that cannot carry attributes
    /// itself, such as a paragraph or a list. Its children are blocks; its
    /// attributes are the node's [`Node::attrs`].
    Div,
    /// A `gfmx@1` GitHub alert: a block quote whose first line is
    /// `> [!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]` or
    /// `[!CAUTION]`. Its children are the quote's blocks after that line;
    /// the title ("Note") is not stored.
    Alert(AlertKind),
    /// A `gfmx@1` definition list. Its children are
    /// [`Kind::DefinitionItem`]s.
    DefinitionList,
    /// One term of a [`Kind::DefinitionList`] with its definitions: a
    /// [`Kind::Term`], then one or more [`Kind::Definition`]s.
    DefinitionItem {
        /// No blank line separates the term from its first definition, so
        /// the definitions' paragraphs render without `<p>`.
        tight: bool,
    },
    /// The term of a [`Kind::DefinitionItem`]. Its children are inlines.
    Term,
    /// One definition (`: text`) of a [`Kind::DefinitionItem`]. Its
    /// children are blocks.
    Definition,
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
    /// GFM strikethrough: `~text~` or `~~text~~`.
    Strike,
    /// A GFM footnote reference (`[^label]`) to a definition that exists.
    FootnoteReference {
        /// The label of the definition it refers to, as the definition
        /// writes it.
        label: String,
        /// The footnote's number.
        number: u32,
        /// Which reference to this footnote this is, in document order,
        /// from 1.
        occurrence: u32,
    },
    /// A `gfmx@1` bracketed span (`[text]{.class}`), or the span that
    /// attributes put around an inline that cannot carry them itself, such
    /// as a word or emphasis. Its children are inlines; its attributes are
    /// the node's [`Node::attrs`].
    Span,
    /// `gfmx@1` TeX math: `$…$`, or `$$…$$` for display math.
    Math {
        /// Display math (`$$…$$`).
        display: bool,
        /// The TeX between the dollars, as written.
        tex: String,
    },
    /// A `gfmx@1` citation, Pandoc's bracketed form: `[see @knuth84,
    /// p. 3; -@sicp]`, with its text as written, brackets and all, on one
    /// line: a line break, with the spaces and tabs around it, is a
    /// space. Its children are [`Kind::Cite`]s, one for each work, in the
    /// order written.
    Citation(String),
    /// One work a [`Kind::Citation`] cites.
    Cite(Cite),
}

/// One work a [`Kind::Citation`] cites, a [`Kind::Cite`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cite {
    /// The work's key in a bibliography, without its `@` or braces.
    pub key: String,
    /// The text written before the key, as written, without the white
    /// space at its ends: `see`. Markdown in it is not read.
    pub prefix: String,
    /// The text written after the key, as written, without the white
    /// space at its end: `, p. 3`. Markdown in it is not read.
    pub suffix: String,
    /// Written `-@key`: the author is left out, as the text names them.
    pub suppress_author: bool,
}

/// The type of a GitHub alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    /// `[!NOTE]`.
    Note,
    /// `[!TIP]`.
    Tip,
    /// `[!IMPORTANT]`.
    Important,
    /// `[!WARNING]`.
    Warning,
    /// `[!CAUTION]`.
    Caution,
}

impl AlertKind {
    /// Every alert type, in GitHub's order.
    pub const ALL: [AlertKind; 5] = [
        AlertKind::Note,
        AlertKind::Tip,
        AlertKind::Important,
        AlertKind::Warning,
        AlertKind::Caution,
    ];

    /// The type's name in lower case, as the graph's `alert.type` holds
    /// it: `note`, `tip`, `important`, `warning` or `caution`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            AlertKind::Note => "note",
            AlertKind::Tip => "tip",
            AlertKind::Important => "important",
            AlertKind::Warning => "warning",
            AlertKind::Caution => "caution",
        }
    }
}

/// The alignment of a column of a GFM table, from the colons of its
/// delimiter row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alignment {
    /// `---`: no `align` attribute.
    None,
    /// `:--`.
    Left,
    /// `:-:`.
    Center,
    /// `--:`.
    Right,
}

impl Alignment {
    /// The value of the HTML `align` attribute and of the graph's `align`
    /// list: `none`, `left`, `center` or `right`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Alignment::None => "none",
            Alignment::Left => "left",
            Alignment::Center => "center",
            Alignment::Right => "right",
        }
    }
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
            Kind::Table { .. } => "table",
            Kind::TableRow { .. } => "table-row",
            Kind::TableCell => "table-cell",
            Kind::TaskItem { .. } => "task-item",
            Kind::Footnotes => "footnotes",
            Kind::FootnoteDefinition { .. } => "footnote-definition",
            Kind::FrontMatter(_) => "front-matter",
            Kind::Strike => "strike",
            Kind::FootnoteReference { .. } => "footnote-reference",
            Kind::Div => "div",
            Kind::Alert(_) => "alert",
            Kind::DefinitionList => "definition-list",
            Kind::DefinitionItem { .. } => "definition-item",
            Kind::Term => "term",
            Kind::Definition => "definition",
            Kind::Span => "span",
            Kind::Math { .. } => "math",
            Kind::Citation(_) => "citation",
            Kind::Cite(_) => "cite",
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
    blocks::parse(source, Flavor::CommonMark).root
}

/// Parse GitHub Flavored Markdown (`gfm@0.29`) into a document tree. As
/// [`parse`], with the GFM extensions on.
#[must_use]
pub fn parse_gfm(source: &str) -> Node {
    blocks::parse(source, Flavor::Gfm).root
}

/// Parse the Markdown superset (`gfmx@1`) into a document tree. As
/// [`parse_gfm`], with the superset's extensions on as well.
#[must_use]
pub fn parse_gfmx(source: &str) -> Node {
    blocks::parse(source, Flavor::Gfmx).root
}

/// Write an indented outline of a tree: one line per node with its kind, its
/// source byte range and its literal text, and its attributes, if it has
/// any, as `{#id .class key="value"}`.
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
            Kind::HtmlBlock(s)
            | Kind::Text(s)
            | Kind::Code(s)
            | Kind::HtmlInline(s)
            | Kind::FrontMatter(s) => {
                write!(out, " {s:?}")
            }
            Kind::Link { destination, title } | Kind::Image { destination, title } => {
                write!(out, " destination={destination:?} title={title:?}")
            }
            Kind::Table { alignments } => {
                let names: Vec<&str> = alignments.iter().map(|a| a.name()).collect();
                write!(out, " align={}", names.join(","))
            }
            Kind::TableRow { header } => write!(out, " header={header}"),
            Kind::TaskItem { checked } => write!(out, " checked={checked}"),
            Kind::FootnoteDefinition {
                label,
                number,
                references,
            } => write!(
                out,
                " label={label:?} number={number} references={references}"
            ),
            Kind::FootnoteReference {
                label,
                number,
                occurrence,
            } => write!(
                out,
                " label={label:?} number={number} occurrence={occurrence}"
            ),
            Kind::Alert(kind) => write!(out, " type={}", kind.name()),
            Kind::DefinitionItem { tight } => write!(out, " tight={tight}"),
            Kind::Math { display, tex } => write!(out, " display={display} {tex:?}"),
            Kind::Citation(text) => write!(out, " {text:?}"),
            Kind::Cite(one) => write!(out, " {:?}", cite::written_one(one)),
            _ => Ok(()),
        };
        if let Some(attributes) = &node.attrs {
            out.push(' ');
            attrs::write(attributes, out);
        }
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

/// CommonMark, GFM and the superset write `prose@1`.
static SCHEMAS: [&liminal_dialect::schema::Schema; 1] = [&liminal_prose::PROSE];

impl liminal_dialect::Dialect for CommonMark {
    fn id(&self) -> &'static str {
        "commonmark@0.31.2"
    }

    fn summary(&self) -> &'static str {
        "CommonMark Markdown, as specified by CommonMark 0.31.2"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &[]
    }

    fn parse(&self, source: &str) -> Box<dyn liminal_dialect::Parsed> {
        let parsed = blocks::parse(source, Flavor::CommonMark);
        Box::new(Document {
            root: parsed.root,
            deep: parsed.deep,
            left_out: parsed.left_out,
            flavor: Flavor::CommonMark,
        })
    }

    fn schemas(&self) -> &'static [&'static liminal_dialect::schema::Schema] {
        &SCHEMAS
    }

    fn emitter(&self) -> Option<&'static dyn liminal_dialect::emit::Emitter> {
        Some(&EMITTER)
    }
}

/// The `gfm@0.29` dialect: GitHub Flavored Markdown. It claims `.md` and
/// `.markdown`, so it is how Markdown files are read unless
/// `commonmark@0.31.2` is chosen by name.
#[derive(Debug)]
pub struct Gfm;

impl liminal_dialect::Dialect for Gfm {
    fn id(&self) -> &'static str {
        "gfm@0.29"
    }

    fn summary(&self) -> &'static str {
        "GitHub Flavored Markdown: CommonMark 0.31.2 with GFM tables, task lists, \
         strikethrough, autolinks and tag filter, footnotes and YAML front matter"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["md", "markdown"]
    }

    fn parse(&self, source: &str) -> Box<dyn liminal_dialect::Parsed> {
        let parsed = blocks::parse(source, Flavor::Gfm);
        Box::new(Document {
            root: parsed.root,
            deep: parsed.deep,
            left_out: parsed.left_out,
            flavor: Flavor::Gfm,
        })
    }

    fn schemas(&self) -> &'static [&'static liminal_dialect::schema::Schema] {
        &SCHEMAS
    }

    fn emitter(&self) -> Option<&'static dyn liminal_dialect::emit::Emitter> {
        Some(&GFM_EMITTER)
    }
}

/// The `gfmx@1` dialect: the Markdown superset, GitHub Flavored Markdown
/// with pandoc's attributes, fenced divs, bracketed spans, definition
/// lists and TeX math, and GitHub's alerts. It claims no file extension;
/// it is chosen by name.
#[derive(Debug)]
pub struct Gfmx;

impl liminal_dialect::Dialect for Gfmx {
    fn id(&self) -> &'static str {
        "gfmx@1"
    }

    fn summary(&self) -> &'static str {
        "The Markdown superset: GitHub Flavored Markdown with attributes, fenced divs, \
         bracketed spans, definition lists, TeX math, alerts and citations"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &[]
    }

    fn parse(&self, source: &str) -> Box<dyn liminal_dialect::Parsed> {
        let parsed = blocks::parse(source, Flavor::Gfmx);
        Box::new(Document {
            root: parsed.root,
            deep: parsed.deep,
            left_out: parsed.left_out,
            flavor: Flavor::Gfmx,
        })
    }

    fn schemas(&self) -> &'static [&'static liminal_dialect::schema::Schema] {
        &SCHEMAS
    }

    fn emitter(&self) -> Option<&'static dyn liminal_dialect::emit::Emitter> {
        Some(&GFMX_EMITTER)
    }
}

/// A parsed CommonMark, GFM or superset document, as the dialect contract
/// sees it.
struct Document {
    root: Node,
    /// Source offset of the first opener read as text because it was nested
    /// too deeply.
    deep: Option<usize>,
    /// The footnote definitions GFM leaves out.
    left_out: Vec<footnote::LeftOut>,
    flavor: Flavor,
}

impl liminal_dialect::Parsed for Document {
    fn outline(&self) -> String {
        outline(&self.root)
    }

    fn diagnostics(&self) -> Vec<liminal_dialect::Diagnostic> {
        // Every text is valid CommonMark. What is worth saying is that some
        // openers were nested too deeply to be read as such, and that GFM
        // leaves out footnote definitions, text the page never shows. The
        // opener is an ASCII character, so its range is one byte.
        let mut found: Vec<liminal_dialect::Diagnostic> = self
            .deep
            .map(|at| {
                liminal_dialect::Diagnostic::new(
                    liminal_dialect::Code::TooDeep,
                    at..at + 1,
                    liminal_dialect::limits::NESTING_MESSAGE,
                )
            })
            .into_iter()
            .collect();
        found.extend(self.left_out.iter().map(|left| {
            let label = liminal_dialect::html::shown_id(&left.label);
            let message = if left.duplicate {
                format!("footnote [^{label}] is defined again, and the page shows only the first")
            } else {
                format!("footnote [^{label}] is never referenced, so the page leaves it out")
            };
            // At `[^label]:`, not the whole definition.
            let start = left.span.start;
            let end = (start + left.label.len() + 4).min(left.span.end);
            liminal_dialect::Diagnostic::new(
                liminal_dialect::Code::FootnoteLeftOut,
                start..end,
                message,
            )
        }));
        found.sort_by_key(|diagnostic| diagnostic.range.start);
        found
    }

    fn lower(
        &self,
        basis: liminal_dialect::SourceBasis,
        source_len: u64,
        embed: &liminal_dialect::EmbedLower<'_>,
    ) -> Result<liminal_dialect::HirDocument, liminal_dialect::HirError> {
        let mut hir = lower_with(&self.root, basis, source_len, embed)?;
        if self.flavor.gfm() {
            liminal_prose::mark_tagfilter(&mut hir);
        }
        Ok(hir)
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
        let mut hir =
            liminal_dialect::lower_tree_part(&self.root.children, part, basis, source_len, embed)?;
        if self.flavor.gfm() {
            liminal_prose::mark_tagfilter(&mut hir);
        }
        Ok(hir)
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
            if let Kind::CodeBlock { literal, .. } = &node.kind
                && let Some(name) = lower::language(node)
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
