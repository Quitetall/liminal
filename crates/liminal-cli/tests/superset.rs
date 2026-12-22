//! The Markdown superset (`gfmx@1`) and every other dialect `lim` knows.
//!
//! The superset's emitter carries every kind the superset adds and the
//! author's attributes (track `emit` of `docs/design/superset-plan.md`).
//! Every other emitter must report them lost rather than drop them
//! silently: each new kind as a lost kind, or with a note on the node
//! where the emitter writes it some other way (GFM and CommonMark write
//! raw HTML or GitHub's syntax), and each author attribute as a lost
//! attribute. The graph here is lowered from a hand-built tree.

use std::fmt::Write as _;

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

/// The superset tree's graph, written by `dialect`'s emitter.
fn converted(dialect: &dyn Dialect) -> (String, Vec<Loss>) {
    let registry = dialects();
    let name = "superset.md";
    let tree = superset_tree();
    let hir = liminal_commonmark::lower_gfm(&tree, pipeline::source_basis(name, b""), 0)
        .expect("the tree lowers");
    let workspace = pipeline::workspace_basis([(name, ContentHash::of(b""))]);
    let resolved = pipeline::resolve(&Gfmx, name, &hir, &workspace).expect("the tree resolves");
    let view = GraphView::new(&resolved.graph).expect("a view");
    let document = view.documents().next().expect("one document");
    convert(&registry, document, dialect).expect("an emitter")
}

#[test]
fn every_emitter_writes_the_superset_or_reports_it_lost() {
    let registry = dialects();
    let mut emitters = 0;
    for dialect in registry.all() {
        let Some(emitter) = dialect.emitter() else {
            continue;
        };
        emitters += 1;
        assert_eq!(emitter.coverage().dialect, dialect.id());
        let (text, losses) = converted(*dialect);
        if dialect.id() == "gfmx@1" {
            assert!(losses.is_empty(), "gfmx@1 loses {losses:?}\n{text}");
            continue;
        }
        let kinds = lost_kinds(&losses);
        for kind in NEW_KINDS {
            // A node of a kind the emitter covers, written as something
            // else, carries a note; its children may be covered by it.
            let noted = losses.iter().any(|loss| {
                matches!(loss.what, LossWhat::Note(_))
                    && (loss.kind == *kind
                        || (loss.kind == "definition-list" && kind.starts_with("definition"))
                        || (loss.kind == "definition-list" && *kind == "term"))
            });
            assert!(
                kinds.contains(kind) || noted,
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

#[test]
fn the_superset_emitter_writes_its_syntax() {
    let (text, _) = converted(&Gfmx);
    assert_eq!(
        text,
        "## Choice {#db-choice .decision status=\"accepted\"}\n\n\
         ::: {.note}\na [Brian]{.person}$x^2$\n:::\n\n\
         > [!WARNING]\n> careful\n\n\
         term\n: meaning\n"
    );
}

/// Org and plain text keep what the superset's kinds hold: a div's and an
/// alert's blocks, a span's text, math's TeX, and a definition list's
/// term and then its definition.
#[test]
fn org_and_text_keep_the_text_of_the_superset_kinds() {
    let registry = dialects();
    for id in ["org@0.1", "text@1"] {
        let dialect = registry.by_id(id).expect("registered");
        let (text, _) = converted(dialect);
        for part in ["Choice", "a Brianx^2", "careful", "term", "meaning"] {
            assert!(text.contains(part), "{id}: {part:?} is not in {text:?}");
        }
        let term = text.find("term").expect("the term");
        assert!(text[term..].contains("meaning"), "{id}: {text:?}");
    }
}

/// `gfmx@1` claims no file extension: Markdown files are GFM unless asked.
#[test]
fn the_superset_is_chosen_by_name() {
    let registry = dialects();
    assert_eq!(Gfmx.extensions(), [] as [&str; 0]);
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

/// A code block whose language names an embedded dialect is rendered by
/// that dialect; when it has attributes, its HTML is wrapped in a `<div>`
/// that carries them, and without attributes it is not wrapped.
#[test]
fn an_embedded_block_with_attributes_is_wrapped_in_a_div() {
    let registry = dialects();
    let gfmx = registry.by_id("gfmx@1").expect("registered");
    let render = |source: &str| {
        let page = pipeline::html(&registry, gfmx, "input", source).expect("renders");
        assert!(page.unrendered.is_empty(), "{:?}", page.unrendered);
        page.html
    };
    let wrapped = render("```pgn {#game .wide k=v}\n1. e4 e5 *\n```\n");
    assert!(
        wrapped.starts_with("<div id=\"game\" class=\"wide\" data-k=\"v\">\n<style>"),
        "{wrapped}"
    );
    assert!(wrapped.ends_with("</section>\n</div>\n"), "{wrapped}");
    assert_eq!(
        wrapped
            .matches("<table class=\"chess-board\" role=\"img\"")
            .count(),
        1
    );
    assert!(!wrapped.contains("language-pgn"), "{wrapped}");
    assert!(!wrapped.contains("<pre"), "{wrapped}");
    let bare = render("```pgn\n1. e4 e5 *\n```\n");
    assert!(bare.starts_with("<style>"), "{bare}");
    assert!(!bare.contains("<div"), "{bare}");
    assert_eq!(
        wrapped,
        format!("<div id=\"game\" class=\"wide\" data-k=\"v\">\n{bare}</div>\n")
    );
}

/// Rendering one part at a time, as `lim compile --to html` does, reports
/// each element whose author's id another element is given too, at the
/// element, whether or not the parts split a node into pieces.
#[test]
fn rendering_by_parts_reports_duplicate_ids() {
    let registry = dialects();
    let gfmx = registry.by_id("gfmx@1").expect("registered");
    let mut source = String::from("# A {#x}\n\n::: {#x}\n");
    for n in 0..40 {
        let _ = write!(source, "Paragraph {n} of the div.\n\n");
    }
    source.push_str("A [span]{#y} and a [span]{#y}.\n:::\n\nAn [own]{#z} id.\n");
    let starts =
        |needle: &str| -> Vec<usize> { source.match_indices(needle).map(|(at, _)| at).collect() };
    let mut expected: Vec<(usize, &str)> = vec![(0, "x"), (starts(":::")[0], "x")];
    for at in starts("[span]") {
        expected.push((at, "y"));
    }
    let whole = pipeline::html(&registry, gfmx, "input", &source).expect("renders");
    for size in [64, 1 << 20] {
        let parsed = gfmx.parse(&source);
        let (rendered, found) =
            pipeline::html_by_parts(&registry, gfmx, "input", &source, &*parsed, size)
                .expect("renders");
        assert_eq!(rendered.html, whole.html, "size {size}");
        let found: Vec<(usize, String)> = found
            .into_iter()
            .map(|diagnostic| (diagnostic.range.start, diagnostic.message))
            .collect();
        let want: Vec<(usize, String)> = expected
            .iter()
            .map(|(at, id)| (*at, format!("id #{id} is given to more than one element")))
            .collect();
        assert_eq!(found, want, "size {size}");
    }
    // An id with a line ending is written with it escaped.
    let twice = "[x]{id=\"a\nb\"} [y]{id=\"a\nb\"}\n";
    let parsed = gfmx.parse(twice);
    let (_, found) =
        pipeline::html_by_parts(&registry, gfmx, "input", twice, &*parsed, 64).expect("renders");
    let messages: Vec<&str> = found.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(
        messages, ["id #a\\nb is given to more than one element"; 2],
        "{found:?}"
    );
    let parsed = gfmx.parse("# A {#x}\n\n[b]{#y}\n");
    let (_, found) = pipeline::html_by_parts(
        &registry,
        gfmx,
        "input",
        "# A {#x}\n\n[b]{#y}\n",
        &*parsed,
        64,
    )
    .expect("renders");
    assert!(found.is_empty(), "{found:?}");
}
