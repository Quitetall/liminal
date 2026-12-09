//! The dialect contract with a toy dialect: lowering markers, the registry,
//! schemas, HTML pages and loss reports.

use std::ops::Range;

use liminal_dialect::emit::{Coverage, Covered, Emission, Emitter, LossWhat, convert};
use liminal_dialect::html::{HtmlBackend, Page};
use liminal_dialect::schema::{AttrDecl, AttrType, KindDecl, RelationDecl, Role, Schema, check};
use liminal_dialect::view::{GraphView, NodeRef};
use liminal_dialect::{
    Diagnostic, Dialect, Embed, EmbedLower, Embedded, Form, HirDocument, HirError, HirValue, Link,
    Parsed, Registry, Results, SourceBasis, SyntaxNode, lower_tree, pipeline,
};
use liminal_hir::reserved;

/// A toy syntax: one block per line. `>name text` embeds `text` under
/// `name`; `@key text` links the block to a shared position `key`.
#[derive(Clone)]
struct Block {
    span: Range<usize>,
    text: String,
    embed: Option<String>,
    link: Option<String>,
}

impl SyntaxNode for Block {
    fn span(&self) -> Range<usize> {
        self.span.clone()
    }

    fn children(&self) -> &[Self] {
        &[]
    }

    fn form(&self) -> Form<'_> {
        Form::Node {
            name: "toy.block",
            attributes: vec![
                ("label", HirValue::String(self.text.clone())),
                ("extra", HirValue::String("x".into())),
            ],
            literal: Some(&self.text),
        }
    }

    fn links(&self) -> Vec<Link> {
        self.link
            .iter()
            .map(|key| Link {
                relation: "toy.at",
                name: "toy.pos",
                key: key.clone(),
                attributes: vec![("key", HirValue::String(key.clone()))],
            })
            .collect()
    }

    fn embedded(&self) -> Option<Embedded<'_>> {
        Some(Embedded {
            name: self.embed.as_deref()?,
            text: &self.text,
            lines: &[],
        })
    }
}

struct ToyDocument(Vec<Block>);

impl Parsed for ToyDocument {
    fn outline(&self) -> String {
        String::new()
    }

    fn diagnostics(&self) -> Vec<Diagnostic> {
        Vec::new()
    }

    fn lower(
        &self,
        basis: SourceBasis,
        source_len: u64,
        embed: &EmbedLower<'_>,
    ) -> Result<HirDocument, HirError> {
        lower_tree(&self.0, basis, source_len, embed)
    }

    fn html(&self, _embed: &Embed<'_>, _results: &Results) -> String {
        "<p>tree</p>".to_owned()
    }
}

fn parse_toy(source: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut at = 0;
    for line in source.split_inclusive('\n') {
        let text = line.trim_end();
        let (embed, link, text) = if let Some(rest) = text.strip_prefix('>') {
            let (name, text) = rest.split_once(' ').unwrap_or((rest, ""));
            (Some(name.to_owned()), None, text)
        } else if let Some(rest) = text.strip_prefix('@') {
            let (key, text) = rest.split_once(' ').unwrap_or((rest, ""));
            (None, Some(key.to_owned()), text)
        } else {
            (None, None, text)
        };
        blocks.push(Block {
            span: at..at + line.len(),
            text: text.to_owned(),
            embed,
            link,
        });
        at += line.len();
    }
    blocks
}

/// The toy dialect, embeddable as `toy`.
struct Toy;

/// A dialect with no schema whose documents are empty, embeddable as
/// `empty`.
struct EmptyGuest;

/// A dialect embeddable as `nest` whose every document embeds itself.
struct Nest;

static TOY_SCHEMAS: [&Schema; 1] = [&TOY];

static TOY: Schema = Schema {
    id: "toy@1",
    kinds: &[
        KindDecl {
            name: "toy.block",
            attributes: &[AttrDecl {
                name: "label",
                ty: AttrType::String,
                required: true,
            }],
            literal: true,
            role: Role::Content,
            href: None,
        },
        KindDecl {
            name: "toy.pos",
            attributes: &[AttrDecl {
                name: "*",
                ty: AttrType::Any,
                required: false,
            }],
            literal: false,
            role: Role::Shared,
            href: None,
        },
    ],
    relations: &[RelationDecl {
        name: "toy.at",
        derived: true,
    }],
    extensions: &[],
    html: &ToyHtml,
};

struct ToyHtml;

impl HtmlBackend for ToyHtml {
    fn node(&self, node: NodeRef<'_>, page: &mut Page<'_>) {
        page.out.push_str("<p>");
        if !page.region(node) {
            page.escape_text(node.own_literal().unwrap_or(""));
        }
        page.out.push_str("</p>\n");
    }
}

static TOY_COVERAGE: Coverage = Coverage {
    dialect: "toy@1",
    kinds: &[
        Covered {
            kind: "toy.block",
            attributes: &["label"],
        },
        Covered {
            kind: "literal",
            attributes: &[],
        },
    ],
};

struct ToyEmitter;

impl Emitter for ToyEmitter {
    fn coverage(&self) -> &'static Coverage {
        &TOY_COVERAGE
    }

    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>) {
        for block in out.content_children(document) {
            if let Some((name, text)) = out.region_text(block) {
                for part in [">", name, " ", text, "\n"] {
                    out.text.push_str(part);
                }
            } else {
                out.text.push_str(block.str_attr("label").unwrap_or(""));
                out.text.push('\n');
            }
            if block.str_attr("label") == Some("lossy") {
                out.lose(block, "cannot write lossy");
            }
        }
    }
}

impl Dialect for Toy {
    fn id(&self) -> &'static str {
        "toy@1"
    }
    fn summary(&self) -> &'static str {
        "toy"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["toy"]
    }
    fn embed_names(&self) -> &'static [&'static str] {
        &["toy"]
    }
    fn parse(&self, source: &str) -> Box<dyn Parsed> {
        Box::new(ToyDocument(parse_toy(source)))
    }
    fn schemas(&self) -> &'static [&'static Schema] {
        &TOY_SCHEMAS
    }
    fn emitter(&self) -> Option<&'static dyn Emitter> {
        Some(&ToyEmitter)
    }
}

impl Dialect for EmptyGuest {
    fn id(&self) -> &'static str {
        "empty@1"
    }
    fn summary(&self) -> &'static str {
        "empty"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &[]
    }
    fn embed_names(&self) -> &'static [&'static str] {
        &["empty"]
    }
    fn parse(&self, _source: &str) -> Box<dyn Parsed> {
        Box::new(ToyDocument(Vec::new()))
    }
}

impl Dialect for Nest {
    fn id(&self) -> &'static str {
        "nest@1"
    }
    fn summary(&self) -> &'static str {
        "nest"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["nest"]
    }
    fn embed_names(&self) -> &'static [&'static str] {
        &["nest"]
    }
    fn parse(&self, source: &str) -> Box<dyn Parsed> {
        Box::new(ToyDocument(vec![Block {
            span: 0..source.len(),
            text: source.to_owned(),
            embed: Some("nest".to_owned()),
            link: None,
        }]))
    }
}

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&Toy);
    registry.register(&EmptyGuest);
    registry.register(&Nest);
    registry.set_fallback(&Toy);
    registry
}

fn items_named<'h>(hir: &'h HirDocument, name: &str) -> Vec<&'h liminal_hir::HirItem> {
    hir.items
        .iter()
        .filter(|item| {
            matches!(&item.kind, liminal_hir::HirItemKind::NodeConstruction { name: n } if n == name)
        })
        .collect()
}

#[test]
fn lowering_marks_shared_and_embedded_nodes() {
    let registry = registry();
    let text = "@k one\n>empty two\n>toy three\n@k four\n";
    let lowered = pipeline::lower(&registry, &Toy, "a.toy", text, None).unwrap();
    let positions = items_named(&lowered.hir, "toy.pos");
    assert_eq!(positions.len(), 1, "one shared node for one key");
    assert_eq!(
        positions[0].attributes.get(reserved::SHARED),
        Some(&HirValue::Bool(true))
    );
    let blocks = items_named(&lowered.hir, "toy.block");
    let embedded: Vec<Option<&HirValue>> = blocks
        .iter()
        .map(|block| block.attributes.get(reserved::EMBEDDED))
        .collect();
    // The `empty` guest produced no roots and is still marked; the `toy`
    // guest's own block is not a host.
    assert_eq!(
        embedded,
        [
            None,
            Some(&HirValue::String("empty".into())),
            Some(&HirValue::String("toy".into())),
            None,
            None
        ]
    );
    assert_eq!(
        blocks[1].attributes.get("label"),
        Some(&HirValue::String("two".into()))
    );
}

#[test]
fn embedding_stops_at_the_depth_limit() {
    let registry = registry();
    let lowered = pipeline::lower(&registry, &Nest, "a.nest", "x", None).unwrap();
    assert_eq!(
        items_named(&lowered.hir, "toy.block").len(),
        1 + liminal_dialect::limits::MAX_EMBED_DEPTH
    );
}

#[test]
fn the_registry_knows_schemas_and_the_fallback() {
    let mut registry = registry();
    registry.register(&Toy);
    assert_eq!(registry.schemas().len(), 1, "a schema is listed once");
    assert_eq!(registry.schema_for_kind("toy.pos").unwrap().id, "toy@1");
    assert!(registry.schema_for_kind("paragraph").is_none());
    assert_eq!(registry.primary_schema(&Toy).unwrap().id, "toy@1");
    assert!(registry.primary_schema(&EmptyGuest).is_none());
    let (dialect, fell_back) = registry.for_file_name_or_fallback("notes.xyz").unwrap();
    assert_eq!((dialect.id(), fell_back), ("toy@1", true));
    let (dialect, fell_back) = registry.for_file_name_or_fallback("a.nest").unwrap();
    assert_eq!((dialect.id(), fell_back), ("nest@1", false));
    assert!(registry.for_file_name("notes.xyz").is_none());
}

struct Rival;

static RIVAL_SCHEMAS: [&Schema; 1] = [&RIVAL];

static RIVAL: Schema = Schema {
    id: "rival@1",
    kinds: &[KindDecl {
        name: "toy.block",
        attributes: &[],
        literal: false,
        role: Role::Content,
        href: None,
    }],
    relations: &[],
    extensions: &[],
    html: &ToyHtml,
};

impl Dialect for Rival {
    fn id(&self) -> &'static str {
        "rival@1"
    }
    fn summary(&self) -> &'static str {
        "rival"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &[]
    }
    fn parse(&self, _source: &str) -> Box<dyn Parsed> {
        Box::new(ToyDocument(Vec::new()))
    }
    fn schemas(&self) -> &'static [&'static Schema] {
        &RIVAL_SCHEMAS
    }
}

#[test]
#[should_panic(expected = "is declared by both")]
fn two_schemas_may_not_declare_one_kind() {
    let mut registry = registry();
    registry.register(&Rival);
}

#[test]
fn documents_render_through_their_schema() {
    let registry = registry();
    let text = "a<b\n>toy inner\n>empty gone\n@k c\n";
    let rendered = pipeline::html(&registry, &Toy, "a.toy", text).unwrap();
    assert_eq!(
        rendered.html,
        "<p>a&lt;b</p>\n<p><p>inner</p>\n</p>\n<p><p>tree</p></p>\n<p>c</p>\n"
    );
    // The `empty` guest has no schema, so its region came from its tree.
    assert!(rendered.fallback_used);
    assert!(rendered.unrendered.is_empty());
}

#[test]
fn check_reports_what_the_schema_does_not_declare() {
    let registry = registry();
    let graph = pipeline::graph(&registry, &Toy, "a.toy", "@k a\n").unwrap();
    let view = GraphView::new(&graph.graph).unwrap();
    let problems = check(&view, &[&TOY]);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].ends_with("toy.block.extra is not declared"));
    let document = view.documents().next().unwrap();
    assert_eq!(document.str_attr(reserved::DIALECT), Some("toy@1"));
    assert_eq!(document.str_attr(reserved::PATH), Some("a.toy"));
}

#[test]
fn convert_reports_coverage_and_emitter_losses() {
    let registry = registry();
    let graph = pipeline::graph(&registry, &Toy, "a.toy", "lossy\n>toy kept\n@k b\n").unwrap();
    let view = GraphView::new(&graph.graph).unwrap();
    let document = view.documents().next().unwrap();
    let (text, losses) = convert(&registry, document, &Toy).unwrap();
    assert_eq!(text, "lossy\n>toy kept\nb\n");
    let what: Vec<(String, LossWhat)> = losses
        .into_iter()
        .map(|loss| (loss.kind, loss.what))
        .collect();
    // `extra` on each block outside the guest, and the emitter's note. The
    // guest block under `>toy` and the shared position are not counted,
    // nor the derived `toy.at` relation.
    assert_eq!(
        what,
        [
            ("toy.block".to_owned(), LossWhat::Attribute("extra".into())),
            (
                "toy.block".to_owned(),
                LossWhat::Note("cannot write lossy".into())
            ),
            ("toy.block".to_owned(), LossWhat::Attribute("extra".into())),
            ("toy.block".to_owned(), LossWhat::Attribute("extra".into())),
        ]
    );
    assert!(convert(&registry, document, &Nest).is_err());
}
