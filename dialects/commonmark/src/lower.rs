//! The CommonMark schema: how each node of the tree appears in Human IR.
//!
//! Every node becomes a node construction named after its kind, with its data
//! as attributes and its children in order. Text becomes a literal item, and
//! code and raw HTML carry theirs as a literal child.

use liminal_dialect::{
    EmbedLower, Embedded, Form, HirDocument, HirError, HirValue, SourceBasis, SyntaxNode, lower_tree,
    no_embed,
};

use crate::{Kind, Node};

/// Lower a parsed document into Human IR tied to `basis`. `source_len` is the
/// byte length of the source the document was parsed from. Fenced blocks in
/// other dialects stay plain code blocks.
///
/// # Errors
///
/// Fails if a node's range lies outside the source, which would mean the
/// tree was not parsed from that source.
pub fn lower(document: &Node, basis: SourceBasis, source_len: u64) -> Result<HirDocument, HirError> {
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
            Kind::HtmlBlock(value) | Kind::Code(value) | Kind::HtmlInline(value) => {
                literal = Some(value.as_str());
                Vec::new()
            }
            Kind::Link { destination, title } | Kind::Image { destination, title } => {
                vec![("destination", text(destination)), ("title", text(title))]
            }
            _ => Vec::new(),
        };
        Form::Node {
            name: self.kind.name(),
            attributes,
            literal,
        }
    }

    fn embedded(&self) -> Option<Embedded<'_>> {
        let Kind::CodeBlock {
            info,
            literal,
            lines,
            ..
        } = &self.kind
        else {
            return None;
        };
        Some(Embedded {
            name: info.split_ascii_whitespace().next()?,
            text: literal,
            lines,
        })
    }
}
