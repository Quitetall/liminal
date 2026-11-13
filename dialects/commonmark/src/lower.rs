//! Lowering: a CommonMark tree becomes Liminal Human IR, which `liminal-cir`
//! resolves into the graph.
//!
//! Every node becomes a node construction named after its kind, with its data
//! as attributes and its children in order. Literal text (text, code, raw
//! HTML) becomes a literal item. Each item keeps its exact source range.

use std::collections::BTreeMap;

use liminal_hir::{
    Annotation, AnnotationKind, HirDocument, HirError, HirId, HirItem, HirItemKind, HirValue,
    SourceBasis, SourceMap, SourceRange, validate_source_map,
};

use crate::{Kind, Node};

/// Lower a parsed document into Human IR tied to `basis`. `source_len` is the
/// byte length of the source the document was parsed from.
///
/// # Errors
///
/// Fails if a node's range lies outside the source, which would mean the
/// tree was not parsed from that source.
pub fn lower(document: &Node, basis: SourceBasis, source_len: u64) -> Result<HirDocument, HirError> {
    let mut lowering = Lowering {
        items: Vec::new(),
        annotations: Vec::new(),
    };
    let roots = document
        .children
        .iter()
        .map(|child| lowering.node(child))
        .collect();
    let Lowering {
        items,
        mut annotations,
    } = lowering;
    annotations.sort_by_key(|a| (a.range.start, a.range.end, a.kind, a.hir));
    let source_map = SourceMap {
        basis: basis.clone(),
        annotations,
    };
    validate_source_map(&source_map, source_len)?;
    Ok(HirDocument {
        basis,
        roots,
        items,
        source_map,
    })
}

struct Lowering {
    items: Vec<HirItem>,
    annotations: Vec<Annotation>,
}

impl Lowering {
    fn push(
        &mut self,
        range: SourceRange,
        kind: HirItemKind,
        attributes: BTreeMap<String, HirValue>,
    ) -> HirId {
        let id = HirId(u32::try_from(self.items.len()).unwrap_or(u32::MAX));
        self.annotations.push(Annotation {
            kind: if matches!(kind, HirItemKind::Literal { .. }) {
                AnnotationKind::Token
            } else {
                AnnotationKind::Form
            },
            range,
            hir: Some(id),
        });
        self.items.push(HirItem {
            id,
            range,
            kind,
            attributes,
            children: Vec::new(),
        });
        id
    }

    fn node(&mut self, node: &Node) -> HirId {
        let range = SourceRange {
            start: node.span.start as u64,
            end: node.span.end as u64,
        };
        let text = |value: &str| HirValue::String(value.to_owned());
        let mut attributes = BTreeMap::new();
        let mut literal = None;
        match &node.kind {
            Kind::Text(value) => {
                return self.push(
                    range,
                    HirItemKind::Literal {
                        value: value.clone(),
                    },
                    attributes,
                );
            }
            Kind::Heading { level } => {
                attributes.insert("level".to_owned(), HirValue::Integer(i64::from(*level)));
            }
            Kind::List {
                ordered,
                start,
                tight,
                marker,
            } => {
                attributes.insert("ordered".to_owned(), HirValue::Bool(*ordered));
                attributes.insert("tight".to_owned(), HirValue::Bool(*tight));
                attributes.insert("marker".to_owned(), text(&char::from(*marker).to_string()));
                if *ordered {
                    attributes.insert(
                        "start".to_owned(),
                        HirValue::Integer(i64::try_from(*start).unwrap_or(i64::MAX)),
                    );
                }
            }
            Kind::CodeBlock {
                info,
                literal: code,
                fenced,
            } => {
                attributes.insert("info".to_owned(), text(info));
                attributes.insert("fenced".to_owned(), HirValue::Bool(*fenced));
                literal = Some(code);
            }
            Kind::HtmlBlock(value) | Kind::Code(value) | Kind::HtmlInline(value) => {
                literal = Some(value);
            }
            Kind::Link { destination, title } | Kind::Image { destination, title } => {
                attributes.insert("destination".to_owned(), text(destination));
                attributes.insert("title".to_owned(), text(title));
            }
            _ => {}
        }
        let id = self.push(
            range,
            HirItemKind::NodeConstruction {
                name: node.kind.name().to_owned(),
            },
            attributes,
        );
        let mut children = Vec::with_capacity(node.children.len() + 1);
        if let Some(value) = literal {
            children.push(self.push(
                range,
                HirItemKind::Literal {
                    value: value.clone(),
                },
                BTreeMap::new(),
            ));
        }
        for child in &node.children {
            children.push(self.node(child));
        }
        self.items[id.0 as usize].children = children;
        id
    }
}
