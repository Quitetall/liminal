//! The Markdown superset and GFM and CommonMark through each other (track
//! `emit` of `docs/design/superset-plan.md`, section 8).
//!
//! - GFM to `gfmx@1`: every example of the vendored GFM spec, extension
//!   tests and CommonMark 0.31.2 examples, read as GFM, converts to the
//!   superset with no loss, and the text reads back, as `gfmx@1`, to the
//!   HTML the example renders as GFM.
//! - `gfmx@1` to GFM and to CommonMark: for each commonmark-extensions
//!   example and superset case whose conversion reports no loss, the text
//!   reads back to the HTML the example renders as `gfmx@1`.
//!
//! The number of lossless conversions each way is pinned; it may never
//! decrease.
//!
//! GFM and CommonMark have none of the superset's kinds. Their emitters
//! write a div and a span as raw HTML around their children, a definition
//! list as the raw HTML it renders to, an alert as GitHub writes it and
//! math as GitHub's `` $`…`$ `` or a `math` code block, and report each.
//! Those fallbacks are checked here on graphs lowered from hand-built
//! trees.
//!
//! The data files are vendored from cmark-gfm 0.29.0.gfm.14, the
//! CommonMark 0.31.2 specification and commonmark-extensions 0.2.8; see
//! `THIRD_PARTY_NOTICES.md`.

use liminal_commonmark::{AlertKind, Attributes, CommonMark, Gfm, Gfmx, Kind, Node};
use liminal_dialect::emit::{Loss, LossWhat, convert};
use liminal_dialect::html::{Links, render_document};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_id::ContentHash;
use serde::Deserialize;

#[derive(Deserialize)]
struct Example {
    markdown: String,
}

fn examples(json: &str) -> Vec<Example> {
    serde_json::from_str(json).expect("the examples parse")
}

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&CommonMark);
    registry.register(&Gfm);
    registry.register(&Gfmx);
    registry
}

/// `markdown` read as `from`, through the graph and out as `to`.
fn convert_text(
    registry: &Registry,
    from: &'static dyn Dialect,
    to: &'static dyn Dialect,
    markdown: &str,
) -> (String, Vec<Loss>) {
    let resolved = pipeline::graph(registry, from, "example.md", markdown)
        .unwrap_or_else(|error| panic!("{error} for {markdown:?}"));
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let document = view.documents().next().expect("one document");
    convert(registry, document, to).expect("an emitter")
}

fn html(registry: &Registry, dialect: &'static dyn Dialect, markdown: &str) -> String {
    pipeline::html(registry, dialect, "example.md", markdown)
        .unwrap_or_else(|error| panic!("{error} for {markdown:?}"))
        .html
}

/// Convert each of `examples` from `from` to `to`, and check that each
/// lossless one reads back, as `to`, to the HTML it renders as `from`.
/// Returns how many are lossless.
fn lossless(from: &'static dyn Dialect, to: &'static dyn Dialect, examples: &[Example]) -> usize {
    let registry = registry();
    let mut lossless = 0;
    let mut failed = Vec::new();
    for (index, example) in examples.iter().enumerate() {
        let (text, losses) = convert_text(&registry, from, to, &example.markdown);
        if !losses.is_empty() {
            continue;
        }
        let want = html(&registry, from, &example.markdown);
        let got = html(&registry, to, &text);
        if got == want {
            lossless += 1;
        } else {
            failed.push(format!(
                "example {index}\n--- markdown\n{:?}\n--- emitted\n{text:?}\n--- expected\n{want:?}\n--- actual\n{got:?}\n",
                example.markdown
            ));
        }
    }
    assert!(
        failed.is_empty(),
        "{} lossless conversions read back differently\n\n{}",
        failed.len(),
        failed.join("\n")
    );
    lossless
}

/// The 1,354 GFM spec, extension and CommonMark examples.
fn gfm_examples() -> Vec<Example> {
    let mut all = examples(include_str!("data/gfm-spec-0.29.json"));
    all.extend(examples(include_str!("data/gfm-extensions-0.29.json")));
    all.extend(examples(include_str!("data/spec-0.31.2.json")));
    assert_eq!(all.len(), 1354);
    all
}

/// The 90 commonmark-extensions examples and 51 superset cases.
fn superset_examples() -> Vec<Example> {
    let mut all = examples(include_str!("data/gfmx-cmx-0.2.8.json"));
    all.extend(examples(include_str!("data/gfmx-cases.json")));
    assert_eq!(all.len(), 141);
    all
}

/// Lossless GFM-to-superset conversions of the 1,354 examples: all.
const GFM_TO_GFMX_LOSSLESS: usize = 1354;

/// Lossless superset-to-GFM conversions of the 141 superset examples:
/// those with none of the superset's kinds or attributes.
const GFMX_TO_GFM_LOSSLESS: usize = 29;

/// Lossless superset-to-CommonMark conversions of the 141 examples: as to
/// GFM, less those with GFM's kinds.
const GFMX_TO_COMMONMARK_LOSSLESS: usize = 22;

#[test]
fn gfm_written_as_gfmx_reads_back_with_no_loss() {
    let count = lossless(&Gfm, &Gfmx, &gfm_examples());
    eprintln!("GFM to gfmx: {count} lossless");
    assert!(
        count >= GFM_TO_GFMX_LOSSLESS,
        "{count} lossless, fewer than {GFM_TO_GFMX_LOSSLESS}"
    );
}

#[test]
fn gfmx_written_as_gfm_reads_back_where_nothing_is_lost() {
    let count = lossless(&Gfmx, &Gfm, &superset_examples());
    eprintln!("gfmx to GFM: {count} lossless");
    assert!(
        count >= GFMX_TO_GFM_LOSSLESS,
        "{count} lossless, fewer than {GFMX_TO_GFM_LOSSLESS}"
    );
}

#[test]
fn gfmx_written_as_commonmark_reads_back_where_nothing_is_lost() {
    let count = lossless(&Gfmx, &CommonMark, &superset_examples());
    eprintln!("gfmx to CommonMark: {count} lossless");
    assert!(
        count >= GFMX_TO_COMMONMARK_LOSSLESS,
        "{count} lossless, fewer than {GFMX_TO_COMMONMARK_LOSSLESS}"
    );
}

// Graphs lowered from hand-built trees, for the fallbacks.

fn node(kind: Kind, children: Vec<Node>) -> Node {
    Node::new(kind, 0..0, children)
}

fn words(value: &str) -> Node {
    node(Kind::Text(value.to_owned()), Vec::new())
}

fn paragraph(children: Vec<Node>) -> Node {
    node(Kind::Paragraph, children)
}

fn document(children: Vec<Node>) -> Node {
    node(Kind::Document, children)
}

fn classed(mut node: Node, class: &str) -> Node {
    node.attrs = Some(Box::new(Attributes {
        classes: vec![class.to_owned()],
        ..Attributes::default()
    }));
    node
}

fn math(display: bool, tex: &str) -> Node {
    node(
        Kind::Math {
            display,
            tex: tex.to_owned(),
        },
        Vec::new(),
    )
}

/// A tree written as text, its HTML and every loss: the tree is lowered,
/// resolved, rendered and converted to `to`.
fn written(tree: &Node, to: &'static dyn Dialect) -> (String, String, Vec<Loss>) {
    let registry = registry();
    let name = "example.md";
    let basis = pipeline::source_basis(name, b"");
    let hir = liminal_commonmark::lower_gfm(tree, basis, 0).expect("the tree lowers");
    let workspace = pipeline::workspace_basis([(name, ContentHash::of(b""))]);
    let resolved = pipeline::resolve(&Gfmx, name, &hir, &workspace).expect("the tree resolves");
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let document = view.documents().next().expect("one document");
    let html = render_document(&registry, document, Links::Verbatim).html;
    let (text, losses) = convert(&registry, document, to).expect("an emitter");
    (text, html, losses)
}

fn notes(losses: &[Loss]) -> Vec<String> {
    losses
        .iter()
        .map(|loss| match &loss.what {
            LossWhat::Note(note) => format!("{}: {note}", loss.kind),
            other => format!("{}: {other:?}", loss.kind),
        })
        .collect()
}

fn has_note(losses: &[Loss], part: &str) -> bool {
    notes(losses).iter().any(|note| note.contains(part))
}

const FLAVORS: [&'static dyn Dialect; 2] = [&Gfm, &CommonMark];

#[test]
fn a_div_and_a_span_are_raw_html_that_renders_the_same() {
    let span = node(Kind::Span, vec![words("s")]);
    let tree = document(vec![node(
        Kind::Div,
        vec![paragraph(vec![words("a "), span])],
    )]);
    for to in FLAVORS {
        let (text, expected, losses) = written(&tree, to);
        assert_eq!(text, "<div>\n\na <span>s</span>\n\n</div>\n", "{}", to.id());
        assert!(
            has_note(&losses, "div: a div is written as raw HTML"),
            "{losses:?}"
        );
        assert!(
            has_note(&losses, "span: a span is written as raw HTML"),
            "{losses:?}"
        );
        assert_eq!(html(&registry(), to, &text), expected, "{}", to.id());
    }
}

#[test]
fn author_attributes_are_reported_lost() {
    let tree = document(vec![classed(
        node(Kind::Div, vec![paragraph(vec![words("a")])]),
        "note",
    )]);
    for to in FLAVORS {
        let (_, _, losses) = written(&tree, to);
        assert!(
            losses
                .iter()
                .any(|loss| loss.kind == "div" && loss.what == LossWhat::Attribute("class".into())),
            "{}: {losses:?}",
            to.id()
        );
    }
    let (text, _, losses) = written(&tree, &Gfmx);
    assert!(losses.is_empty(), "{losses:?}");
    assert_eq!(text, "::: {.note}\na\n:::\n");
}

#[test]
fn a_definition_list_is_the_raw_html_it_renders_to() {
    let item = node(
        Kind::DefinitionItem { tight: true },
        vec![
            node(Kind::Term, vec![words("term")]),
            node(Kind::Definition, vec![paragraph(vec![words("meaning")])]),
        ],
    );
    let tree = document(vec![node(Kind::DefinitionList, vec![item])]);
    for to in FLAVORS {
        let (text, expected, losses) = written(&tree, to);
        assert_eq!(
            text,
            "<dl>\n<dt>term</dt>\n<dd>\nmeaning\n</dd>\n</dl>\n",
            "{}",
            to.id()
        );
        assert!(
            has_note(
                &losses,
                "definition-list: a definition list is written as raw HTML"
            ),
            "{losses:?}"
        );
        assert_eq!(html(&registry(), to, &text), expected, "{}", to.id());
    }
}

#[test]
fn an_alert_is_written_as_github_writes_it() {
    let tree = document(vec![node(
        Kind::Alert(AlertKind::Tip),
        vec![paragraph(vec![words("try")])],
    )]);
    for to in FLAVORS {
        let (text, _, losses) = written(&tree, to);
        assert_eq!(text, "> [!TIP]\n> try\n", "{}", to.id());
        assert!(
            has_note(&losses, "alert: an alert is written as GitHub"),
            "{losses:?}"
        );
    }
    let (text, _, losses) = written(&tree, &Gfmx);
    assert!(losses.is_empty(), "{losses:?}");
    assert_eq!(text, "> [!TIP]\n> try\n");
}

#[test]
fn math_is_written_as_github_writes_it() {
    let tree = document(vec![
        paragraph(vec![words("so "), math(false, "x^2")]),
        paragraph(vec![math(true, "\\sum_i i")]),
    ]);
    for to in FLAVORS {
        let (text, _, losses) = written(&tree, to);
        assert_eq!(
            text,
            "so $`x^2`$\n\n```math\n\\sum_i i\n```\n",
            "{}",
            to.id()
        );
        assert!(
            has_note(&losses, "math: math is written as GitHub"),
            "{losses:?}"
        );
        assert!(
            has_note(&losses, "math: display math is written"),
            "{losses:?}"
        );
    }
}

/// A div written as raw `<div>` whose last block is raw HTML that only
/// its end marker closes (`<pre>`, `<!--`) would read back with the
/// `</div>` and everything after it inside that HTML: the HTML block is
/// reported.
#[test]
fn an_unclosed_html_block_at_the_end_of_a_div_is_reported() {
    let registry = registry();
    for markdown in [
        "::: a\n<pre>\nx\n:::\n\nAfter *para*\n\n# Heading\n",
        "::: a\n<!-- draft\n:::\n\nAfter\n",
    ] {
        for to in [&Gfm as &'static dyn Dialect, &CommonMark] {
            let (text, losses) = convert_text(&registry, &Gfmx, to, markdown);
            assert!(
                losses.iter().any(|loss| loss.kind == "html-block"
                    && matches!(&loss.what, LossWhat::Note(note) if note.contains("has no end"))),
                "{} {markdown:?}: {:?}\n{text}",
                to.id(),
                losses
            );
        }
    }
    // A closed one is not.
    let (_, losses) = convert_text(&registry, &Gfmx, &Gfm, "::: a\n<pre>\nx\n</pre>\n:::\n");
    assert!(
        !losses.iter().any(|loss| loss.kind == "html-block"),
        "{losses:?}"
    );
}

/// Author attributes inside a definition list, which GFM and CommonMark
/// write as the HTML it renders to, are kept in that HTML, so they are
/// not reported lost; the list is.
#[test]
fn attributes_in_raw_html_are_not_reported_lost() {
    let registry = registry();
    for markdown in ["Term [x]{#tm .c k=v}\n: def\n", "Term {#tm}\n: def\n"] {
        for to in [&Gfm as &'static dyn Dialect, &CommonMark] {
            let (text, losses) = convert_text(&registry, &Gfmx, to, markdown);
            assert!(text.contains("id=\"tm\""), "{text}");
            assert!(
                !losses
                    .iter()
                    .any(|loss| matches!(loss.what, LossWhat::Attribute(_))),
                "{} {markdown:?}: {losses:?}",
                to.id()
            );
            assert!(
                losses.iter().any(|loss| loss.kind == "definition-list"),
                "{losses:?}"
            );
        }
    }
    // Outside it, they are.
    let (_, losses) = convert_text(&registry, &Gfmx, &Gfm, "Text [x]{#tm}\n");
    assert!(
        losses
            .iter()
            .any(|loss| loss.what == LossWhat::Attribute("id".into())),
        "{losses:?}"
    );
}
