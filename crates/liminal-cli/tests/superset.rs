//! The Markdown superset (`gfmx@1`) and every other dialect `lim` knows.
//!
//! Until each emitter learns the superset's kinds and author attributes
//! (track `emit` of `docs/build/superset-plan.md` for the Markdown
//! emitters), every emitter must report them lost rather than drop them
//! silently. The graph here is lowered from a hand-built tree, since the
//! parser does not read the new syntax yet.

use liminal_cli::dialects;
use liminal_commonmark::{AlertKind, Attributes, Gfmx, Kind, Node};
use liminal_dialect::emit::{Loss, LossWhat, convert};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, pipeline};
use liminal_id::ContentHash;

fn node(kind: Kind, children: Vec<Node>) -> Node {
    Node::new(kind, 0..0, children)
}

fn text(text: &str) -> Node {
    node(Kind::Text(text.to_owned()), Vec::new())
}

fn with(mut node: Node, id: Option<&str>, classes: &[&str], pairs: &[(&str, &str)]) -> Node {
    node.attrs = Some(Box::new(Attributes {
        id: id.map(str::to_owned),
        classes: classes.iter().map(|&class| class.to_owned()).collect(),
        pairs: pairs
            .iter()
            .map(|&(key, value)| (key.to_owned(), value.to_owned()))
            .collect(),
        specs: Vec::new(),
    }));
    node
}

/// A document with every kind the superset adds, and author attributes
/// on a heading.
fn superset_tree() -> Node {
    let heading = with(
        node(Kind::Heading { level: 2 }, vec![text("Choice")]),
        Some("db-choice"),
        &["decision"],
        &[("status", "accepted")],
    );
    let span = with(
        node(Kind::Span, vec![text("Brian")]),
        None,
        &["person"],
        &[],
    );
    let math = node(
        Kind::Math {
            display: false,
            tex: "x^2".to_owned(),
        },
        Vec::new(),
    );
    let div = with(
        node(
            Kind::Div,
            vec![node(Kind::Paragraph, vec![text("a "), span, math])],
        ),
        None,
        &["note"],
        &[],
    );
    let alert = node(
        Kind::Alert(AlertKind::Warning),
        vec![node(Kind::Paragraph, vec![text("careful")])],
    );
    let list = node(
        Kind::DefinitionList,
        vec![node(
            Kind::DefinitionItem { tight: true },
            vec![
                node(Kind::Term, vec![text("term")]),
                node(
                    Kind::Definition,
                    vec![node(Kind::Paragraph, vec![text("meaning")])],
                ),
            ],
        )],
    );
    node(Kind::Document, vec![heading, div, alert, list])
}

/// Each new kind, and each author attribute on the heading.
const NEW_KINDS: &[&str] = &[
    "div",
    "span",
    "math",
    "alert",
    "definition-list",
    "definition-item",
    "term",
    "definition",
];
const AUTHOR_ATTRIBUTES: &[&str] = &["id", "class", "attr.status"];

fn lost_kinds(losses: &[Loss]) -> Vec<&str> {
    losses
        .iter()
        .filter(|loss| loss.what == LossWhat::Kind)
        .map(|loss| loss.kind.as_str())
        .collect()
}

#[test]
fn every_emitter_reports_the_superset_lost() {
    let registry = dialects();
    let name = "superset.md";
    let tree = superset_tree();
    let hir = liminal_commonmark::lower_gfm(&tree, pipeline::source_basis(name, b""), 0)
        .expect("the tree lowers");
    let workspace = pipeline::workspace_basis([(name, ContentHash::of(b""))]);
    let resolved = pipeline::resolve(&Gfmx, name, &hir, &workspace).expect("the tree resolves");
    let view = GraphView::new(&resolved.graph).expect("a view");
    let document = view.documents().next().expect("one document");
    let mut emitters = 0;
    for dialect in registry.all() {
        let Some(emitter) = dialect.emitter() else {
            continue;
        };
        emitters += 1;
        assert_eq!(emitter.coverage().dialect, dialect.id());
        let (_, losses) = convert(&registry, document, *dialect).expect("an emitter");
        let kinds = lost_kinds(&losses);
        for kind in NEW_KINDS {
            assert!(
                kinds.contains(kind),
                "{}: {kind} is not reported lost: {losses:?}",
                dialect.id()
            );
        }
        let heading_lost = kinds.contains(&"heading");
        for attribute in AUTHOR_ATTRIBUTES {
            let reported = losses.iter().any(|loss| {
                loss.kind == "heading" && loss.what == LossWhat::Attribute((*attribute).to_owned())
            });
            assert!(
                heading_lost || reported,
                "{}: the heading's {attribute} is not reported lost: {losses:?}",
                dialect.id()
            );
        }
    }
    assert!(emitters >= 8, "{emitters} emitters");
}

/// `gfmx@1` claims no file extension: Markdown files are GFM unless asked.
#[test]
fn the_superset_is_chosen_by_name() {
    let registry = dialects();
    assert!(Gfmx.extensions().is_empty());
    assert_eq!(
        registry.by_id("gfmx@1").map(Dialect::id),
        Some("gfmx@1"),
        "registered"
    );
    assert_eq!(
        registry.for_file_name("a.md").map(Dialect::id),
        Some("gfm@0.29")
    );
}
