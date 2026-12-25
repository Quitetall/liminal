//! The CommonMark schema: how each node of the tree appears in Human IR.
//!
//! Every node becomes a node construction named after its kind, with its data
//! as attributes and its children in order. Text becomes a literal item, and
//! code and raw HTML carry theirs as a literal child.
//!
//! GFM's kinds lower the same way. A task item is a prose `item` with a
//! `task` attribute. Raw HTML that GFM's tag filter changes gets
//! `tagfilter = true`, which `liminal_prose::mark_tagfilter` adds after
//! lowering, since a node alone does not know which flavor read it.
//!
//! The superset's kinds lower to prose kinds of the same names. The
//! attributes an author writes, `{#id .class key=value}`, become the
//! node's `id`, `class` and `attr.KEY` (see
//! [`liminal_dialect::AuthorAttributes`]); a class never changes the kind.
//! The one exception is a span whose only attribute is the class
//! `underline`, which lowers to the `underline` kind, as pandoc's writers
//! treat it, so that Org's underline reads back the same.

use liminal_dialect::{
    AuthorAttributes, EmbedLower, Embedded, Form, HirDocument, HirError, HirValue, SourceBasis,
    SyntaxNode, lower_tree, no_embed,
};

use liminal_prose::kinds;

use crate::{Kind, Node};

/// Whether `node` is a span whose only attribute is the class
/// `underline`: `[text]{.underline}`.
pub(crate) fn is_underline(node: &Node) -> bool {
    node.kind == Kind::Span
        && node.attrs.as_deref().is_some_and(|attrs| {
            attrs.id.is_none() && attrs.pairs.is_empty() && attrs.classes == ["underline"]
        })
}

/// The name a fenced code block's text is written in: the first word of
/// its info string, or, when it has none, its first class, as in
/// ```` ```{.pgn} ````.
pub(crate) fn language(node: &Node) -> Option<&str> {
    let Kind::CodeBlock { info, .. } = &node.kind else {
        return None;
    };
    info.split_ascii_whitespace().next().or_else(|| {
        node.attrs
            .as_deref()
            .and_then(|attrs| attrs.classes.first())
            .map(String::as_str)
    })
}

/// A cite's attributes: its key, its prefix and suffix if it has them,
/// and `suppress-author` only when true.
fn cite_attributes(cite: &crate::Cite) -> Vec<(&'static str, HirValue)> {
    let text = |value: &str| HirValue::String(value.to_owned());
    let mut attributes = vec![("key", text(&cite.key))];
    if !cite.prefix.is_empty() {
        attributes.push(("prefix", text(&cite.prefix)));
    }
    if !cite.suffix.is_empty() {
        attributes.push(("suffix", text(&cite.suffix)));
    }
    if cite.suppress_author {
        attributes.push(("suppress-author", HirValue::Bool(true)));
    }
    attributes
}

/// The `prose@1` kind a node lowers to. Text lowers to a literal, and the
/// document's children are the roots, so neither has a kind here.
fn prose_kind(node: &Node) -> &'static str {
    let kind = &node.kind;
    match kind {
        Kind::Document | Kind::Text(_) => kind.name(),
        Kind::BlockQuote => kinds::BLOCK_QUOTE,
        Kind::List { .. } => kinds::LIST,
        Kind::Item | Kind::TaskItem { .. } => kinds::ITEM,
        Kind::Paragraph => kinds::PARAGRAPH,
        Kind::Heading { .. } => kinds::HEADING,
        Kind::ThematicBreak => kinds::THEMATIC_BREAK,
        Kind::CodeBlock { .. } => kinds::CODE_BLOCK,
        Kind::HtmlBlock(_) => kinds::HTML_BLOCK,
        Kind::SoftBreak => kinds::SOFT_BREAK,
        Kind::HardBreak => kinds::HARD_BREAK,
        Kind::Code(_) => kinds::CODE,
        Kind::Emph => kinds::EMPH,
        Kind::Strong => kinds::STRONG,
        Kind::Link { .. } => kinds::LINK,
        Kind::Image { .. } => kinds::IMAGE,
        Kind::HtmlInline(_) => kinds::HTML_INLINE,
        Kind::Table { .. } => kinds::TABLE,
        Kind::TableRow { .. } => kinds::TABLE_ROW,
        Kind::TableCell => kinds::TABLE_CELL,
        Kind::Footnotes => kinds::FOOTNOTES,
        Kind::FootnoteDefinition { .. } => kinds::FOOTNOTE_DEFINITION,
        Kind::FrontMatter(_) => kinds::FRONT_MATTER,
        Kind::Strike => kinds::STRIKE,
        Kind::FootnoteReference { .. } => kinds::FOOTNOTE_REFERENCE,
        Kind::Div => kinds::DIV,
        Kind::Span if is_underline(node) => kinds::UNDERLINE,
        Kind::Span => kinds::SPAN,
        Kind::Math { .. } => kinds::MATH,
        Kind::Citation(_) => kinds::CITATION,
        Kind::Cite(_) => kinds::CITE,
        Kind::Alert(_) => kinds::ALERT,
        Kind::DefinitionList => kinds::DEFINITION_LIST,
        Kind::DefinitionItem { .. } => kinds::DEFINITION_ITEM,
        Kind::Term => kinds::TERM,
        Kind::Definition => kinds::DEFINITION,
    }
}

/// Lower a parsed document into Human IR tied to `basis`. `source_len` is the
/// byte length of the source the document was parsed from. Fenced blocks in
/// other dialects stay plain code blocks.
///
/// # Errors
///
/// Fails if a node's range lies outside the source, which would mean the
/// tree was not parsed from that source.
pub fn lower(
    document: &Node,
    basis: SourceBasis,
    source_len: u64,
) -> Result<HirDocument, HirError> {
    lower_with(document, basis, source_len, &no_embed)
}

/// As [`lower`], and a fenced block whose info string names another dialect
/// is also lowered by `embed`, under the code block's node.
///
/// # Errors
///
/// Fails if a node's range lies outside the source.
pub fn lower_with(
    document: &Node,
    basis: SourceBasis,
    source_len: u64,
    embed: &EmbedLower<'_>,
) -> Result<HirDocument, HirError> {
    lower_tree(&document.children, basis, source_len, embed)
}

/// Lower a document read as GFM ([`crate::parse_gfm`]): as [`lower`], and
/// raw HTML that GFM's tag filter changes is marked `tagfilter = true`.
///
/// # Errors
///
/// Fails if a node's range lies outside the source.
pub fn lower_gfm(
    document: &Node,
    basis: SourceBasis,
    source_len: u64,
) -> Result<HirDocument, HirError> {
    let mut hir = lower(document, basis, source_len)?;
    liminal_prose::mark_tagfilter(&mut hir);
    Ok(hir)
}

impl SyntaxNode for Node {
    fn span(&self) -> std::ops::Range<usize> {
        self.span.clone()
    }

    fn children(&self) -> &[Self] {
        &self.children
    }

    fn form(&self) -> Form<'_> {
        let text = |value: &str| HirValue::String(value.to_owned());
        let mut literal = None;
        let attributes = match &self.kind {
            Kind::Text(value) => return Form::Literal(value),
            Kind::Heading { level } => vec![("level", HirValue::Integer(i64::from(*level)))],
            Kind::List {
                ordered,
                start,
                tight,
                marker,
            } => {
                let mut attributes = vec![
                    ("ordered", HirValue::Bool(*ordered)),
                    ("tight", HirValue::Bool(*tight)),
                    ("marker", text(&char::from(*marker).to_string())),
                ];
                if *ordered {
                    let start = i64::try_from(*start).unwrap_or(i64::MAX);
                    attributes.push(("start", HirValue::Integer(start)));
                }
                attributes
            }
            Kind::CodeBlock {
                info,
                literal: code,
                fenced,
                ..
            } => {
                literal = Some(code.as_str());
                vec![("info", text(info)), ("fenced", HirValue::Bool(*fenced))]
            }
            Kind::HtmlBlock(value)
            | Kind::Code(value)
            | Kind::HtmlInline(value)
            | Kind::Citation(value) => {
                literal = Some(value.as_str());
                Vec::new()
            }
            Kind::Link { destination, title } | Kind::Image { destination, title } => {
                vec![("destination", text(destination)), ("title", text(title))]
            }
            Kind::Table { alignments } => vec![(
                "align",
                HirValue::List(alignments.iter().map(|a| text(a.name())).collect()),
            )],
            Kind::TableRow { header } => vec![("header", HirValue::Bool(*header))],
            Kind::TaskItem { checked } => {
                vec![("task", text(if *checked { "checked" } else { "unchecked" }))]
            }
            Kind::FootnoteDefinition {
                label,
                number,
                references,
            } => vec![
                ("label", text(label)),
                ("number", HirValue::Integer(i64::from(*number))),
                ("references", HirValue::Integer(i64::from(*references))),
            ],
            Kind::FootnoteReference {
                label,
                number,
                occurrence,
            } => vec![
                ("label", text(label)),
                ("number", HirValue::Integer(i64::from(*number))),
                ("occurrence", HirValue::Integer(i64::from(*occurrence))),
            ],
            Kind::FrontMatter(yaml) => {
                literal = Some(yaml.as_str());
                vec![("format", text("yaml"))]
            }
            Kind::Math { display, tex } => {
                literal = Some(tex.as_str());
                if *display {
                    vec![("display", HirValue::Bool(true))]
                } else {
                    Vec::new()
                }
            }
            Kind::Alert(kind) => vec![("type", text(kind.name()))],
            Kind::DefinitionItem { tight } => vec![("tight", HirValue::Bool(*tight))],
            Kind::Cite(cite) => cite_attributes(cite),
            _ => Vec::new(),
        };
        Form::Node {
            name: prose_kind(self),
            attributes,
            literal,
        }
    }

    fn author_attributes(&self) -> Option<AuthorAttributes<'_>> {
        let attrs = self.attrs.as_deref()?;
        if is_underline(self) {
            return None;
        }
        Some(AuthorAttributes {
            id: attrs.id.as_deref(),
            classes: &attrs.classes,
            pairs: &attrs.pairs,
        })
    }

    fn embedded(&self) -> Option<Embedded<'_>> {
        let Kind::CodeBlock { literal, lines, .. } = &self.kind else {
            return None;
        };
        Some(Embedded {
            name: language(self)?,
            text: literal,
            lines,
        })
    }
}
