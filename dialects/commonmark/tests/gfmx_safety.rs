//! What the superset's text says cannot become something worse on the way
//! through an emitter (track `emit` of `docs/build/superset-plan.md`,
//! section 8).
//!
//! - **No live disallowed tag.** Read as `gfmx@1`, a text's HTML has no
//!   tag GFM's tag filter disables live. Written by the superset's, the
//!   GFM or the CommonMark emitter and read back in that dialect, it still
//!   has none; and GFM written as the superset has none. That is, every
//!   raw HTML node read back renders to HTML the filter leaves as it is.
//! - **No `liminal.*` attribute.** An author's key is always written and
//!   read back under `attr.`, so `{liminal.shared=true}` stays the
//!   harmless `attr.liminal.shared`: no node but the document gains a
//!   `liminal.*` attribute through any of those conversions.
//! - **No event handler.** No key an author writes renders as an HTML
//!   attribute that runs script, such as `onclick`.
//!
//! Inputs: every example of the vendored data, hostile texts, graphs built
//! by hand, and generated text.
//!
//! The data files are vendored from cmark-gfm 0.29.0.gfm.14, the
//! CommonMark 0.31.2 specification and commonmark-extensions 0.2.8; see
//! `THIRD_PARTY_NOTICES.md`.

use std::borrow::Cow;

use liminal_commonmark::{AlertKind, Attributes, CommonMark, Gfm, Gfmx, Kind, Node};
use liminal_dialect::emit::{Emission, convert};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_id::ContentHash;
use liminal_prose::kinds::{HTML_BLOCK, HTML_INLINE};
use liminal_prose::{tagfilter_block, tagfilter_inline};
use proptest::prelude::*;
use proptest::test_runner::RngSeed;
use serde::Deserialize;

#[derive(Deserialize)]
struct Example {
    markdown: String,
}

fn examples() -> Vec<String> {
    let mut all = Vec::new();
    for json in [
        include_str!("data/gfm-spec-0.29.json"),
        include_str!("data/gfm-extensions-0.29.json"),
        include_str!("data/spec-0.31.2.json"),
        include_str!("data/gfmx-cmx-0.2.8.json"),
        include_str!("data/gfmx-cases.json"),
    ] {
        let examples: Vec<Example> = serde_json::from_str(json).expect("the examples parse");
        all.extend(examples.into_iter().map(|example| example.markdown));
    }
    assert_eq!(all.len(), 672 + 30 + 652 + 90 + 51);
    all
}

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&CommonMark);
    registry.register(&Gfm);
    registry.register(&Gfmx);
    registry
}

/// What is wrong with `text` read as `dialect`: the HTML of each raw HTML
/// node with a tag GFM's filter disables live, each `liminal.*` attribute
/// on a node other than the document, and each event handler in its
/// HTML.
fn unsafe_parts(registry: &Registry, dialect: &'static dyn Dialect, text: &str) -> Vec<String> {
    let resolved = pipeline::graph(registry, dialect, "example.md", text)
        .unwrap_or_else(|error| panic!("{error} for {text:?}"));
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let emission = Emission::new(registry);
    let mut found = Vec::new();
    let mut raw = String::new();
    for node in view.nodes() {
        if !node.is("document") {
            for name in node.attributes().keys() {
                if name.starts_with("liminal.") {
                    found.push(format!("{} has {name}", node.kind()));
                }
            }
        }
        let block = node.is(HTML_BLOCK);
        if !block && !node.is(HTML_INLINE) {
            continue;
        }
        let html = emission.render_html(node);
        raw.push_str(&html);
        let filtered = if block {
            tagfilter_block(&html)
        } else {
            tagfilter_inline(&html)
        };
        if matches!(filtered, Cow::Owned(_)) {
            found.push(format!("live {html:?}"));
        }
    }
    let html = pipeline::html(registry, dialect, "example.md", text)
        .unwrap_or_else(|error| panic!("{error} for {text:?}"))
        .html;
    // Text is escaped, so every `<` of the HTML starts a tag.
    let tags: Vec<&str> = html
        .split('<')
        .skip(1)
        .map(|rest| rest.split('>').next().unwrap_or(rest))
        .collect();
    for handler in [
        " onclick=",
        " onerror=",
        " onload=",
        " style=",
        " href=\"javascript",
    ] {
        // Raw HTML may hold one as written; no author's key may make one.
        if tags.iter().any(|tag| tag.contains(handler)) && !raw.contains(handler) {
            found.push(format!("{handler} in {html:?}"));
        }
    }
    found
}

/// `source` read as `from`, written as `to`.
fn written(
    registry: &Registry,
    from: &'static dyn Dialect,
    to: &'static dyn Dialect,
    source: &str,
) -> String {
    let resolved = pipeline::graph(registry, from, "example.md", source)
        .unwrap_or_else(|error| panic!("{error} for {source:?}"));
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let document = view.documents().next().expect("one document");
    convert(registry, document, to).expect("an emitter").0
}

/// The conversions the laws cover.
const CONVERSIONS: [(&dyn Dialect, &dyn Dialect); 4] = [
    (&Gfmx, &Gfmx),
    (&Gfmx, &Gfm),
    (&Gfmx, &CommonMark),
    (&Gfm, &Gfmx),
];

/// What goes wrong with `source`: each conversion whose text, read back,
/// breaks a law.
fn problems(registry: &Registry, source: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for (from, to) in CONVERSIONS {
        let text = written(registry, from, to, source);
        let found = unsafe_parts(registry, to, &text);
        if !found.is_empty() {
            problems.push(format!(
                "{} to {}: written {text:?}: {found:?}",
                from.id(),
                to.id()
            ));
        }
    }
    problems
}

#[test]
fn the_checks_find_what_they_look_for() {
    let registry = registry();
    assert_ne!(
        unsafe_parts(&registry, &CommonMark, "<script>x</script>\n"),
        [] as [String; 0]
    );
    assert_eq!(
        unsafe_parts(&registry, &Gfmx, "<script>x</script>\n"),
        [] as [String; 0]
    );
}

#[test]
fn no_example_breaks_a_law_after_conversion() {
    let registry = registry();
    let mut failed = Vec::new();
    for source in examples() {
        let found = problems(&registry, &source);
        if !found.is_empty() {
            failed.push(format!("{source:?}\n{}", found.join("\n")));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n\n"));
}

/// Superset texts that put a disallowed tag, a reserved key or an event
/// handler wherever the superset's syntax can.
const HOSTILE: &[&str] = &[
    "::: {.a}\n<script>x</script>\n:::\n",
    "::: {#x}\n<div>\n<style>\n:::\n",
    "> [!NOTE]\n> <iframe src=x>\n",
    "term <textarea>\n: <script>def</script>\n\n: <div>\n  <xmp>\n",
    "[<script>]{.a} [x]{title=\"<script>\"}\n",
    "$<script>$ $$</style>$$ $ <title>$\n",
    "# h {liminal.shared=true}\n",
    "{liminal.embedded=pgn #liminal.path}\n# h\n",
    "`c`{liminal.dialect=x} [l](u){liminal.links-to=y}\n",
    "::: {liminal.shared=true}\nx\n:::\n",
    "[s]{onclick=\"alert(1)\" onerror=x style=\"color:red\" href=\"javascript:x\"}\n",
    "# h {onload=x}\n",
    "``` {.a onclick=x}\ncode\n```\n",
    "![i](u){src=\"javascript:x\" onerror=y}\n",
    "| a |\n| - |\n| <script> |\n",
    "{#t onclick=x}\n| a |\n| - |\n",
];

#[test]
fn no_hostile_text_breaks_a_law_after_conversion() {
    let registry = registry();
    for source in HOSTILE {
        let found = problems(&registry, source);
        assert!(found.is_empty(), "{source:?}\n{}", found.join("\n"));
    }
}

// A graph lowered from a hand-built tree, with disallowed tags in the
// superset's kinds and reserved names in its attributes.

fn node(kind: Kind, children: Vec<Node>) -> Node {
    Node::new(kind, 0..0, children)
}

fn inline_html(html: &str) -> Node {
    node(Kind::HtmlInline(html.to_owned()), Vec::new())
}

fn block_html(html: &str) -> Node {
    node(Kind::HtmlBlock(html.to_owned()), Vec::new())
}

fn paragraph(children: Vec<Node>) -> Node {
    node(Kind::Paragraph, children)
}

fn with_pairs(mut node: Node, pairs: &[(&str, &str)]) -> Node {
    node.attrs = Some(Box::new(Attributes {
        id: Some("liminal.shared".to_owned()),
        pairs: pairs
            .iter()
            .map(|&(key, value)| (key.to_owned(), value.to_owned()))
            .collect(),
        ..Attributes::default()
    }));
    node
}

fn hostile_tree() -> Node {
    let reserved = [
        ("liminal.shared", "true"),
        ("liminal.embedded", "pgn"),
        ("onclick", "alert(1)"),
    ];
    let item = node(
        Kind::DefinitionItem { tight: true },
        vec![
            node(Kind::Term, vec![inline_html("<script>")]),
            node(
                Kind::Definition,
                vec![block_html("<!-- <style> -->\n\n<title>\n")],
            ),
        ],
    );
    let span = with_pairs(node(Kind::Span, vec![inline_html("<xmp>")]), &reserved);
    let math = node(
        Kind::Math {
            display: false,
            tex: " <plaintext>".to_owned(),
        },
        Vec::new(),
    );
    let div = with_pairs(
        node(
            Kind::Div,
            vec![
                node(Kind::DefinitionList, vec![item]),
                paragraph(vec![span, math]),
            ],
        ),
        &reserved,
    );
    let alert = node(
        Kind::Alert(AlertKind::Caution),
        vec![block_html("<noembed>\n")],
    );
    node(Kind::Document, vec![div, alert])
}

#[test]
fn no_law_breaks_in_what_the_emitters_write_for_the_superset_kinds() {
    let registry = registry();
    let name = "example.md";
    let tree = hostile_tree();
    let hir = liminal_commonmark::lower_gfm(&tree, pipeline::source_basis(name, b""), 0)
        .expect("the tree lowers");
    let basis = pipeline::workspace_basis([(name, ContentHash::of(b""))]);
    let resolved = pipeline::resolve(&Gfmx, name, &hir, &basis).expect("the tree resolves");
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let document = view.documents().next().expect("one document");
    for to in [&Gfmx as &'static dyn Dialect, &Gfm, &CommonMark] {
        let (text, _) = convert(&registry, document, to).expect("an emitter");
        let found = unsafe_parts(&registry, to, &text);
        assert!(found.is_empty(), "{}: {text:?}\n{found:?}", to.id());
    }
}

/// Pieces of generated text: the superset's syntax and raw HTML with and
/// without disallowed tags.
const PIECES: &[&str] = &[
    "<script>",
    "</script>",
    "<style>",
    "<textarea",
    "<xmp>",
    "<!--",
    "-->",
    "<div>",
    "</div>",
    "::: {.a}\n",
    ":::\n",
    ": ",
    "> [!NOTE]\n",
    "> ",
    "[",
    "]{.b}",
    "{liminal.shared=true}",
    "{onclick=x}",
    "{#liminal.path}",
    "$",
    "$$",
    "`",
    "- ",
    "# ",
    "| a |\n| - |\n",
    "\n",
    "\n\n",
    " ",
    "a",
];

fn source() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(PIECES), 0..60)
        .prop_map(|pieces| pieces.concat())
}

/// The seed comes from `LIMINAL_PROPTEST_SEED` when set, so other seeds can
/// be tried by hand; the default keeps the test reproducible.
fn config() -> ProptestConfig {
    let seed = std::env::var("LIMINAL_PROPTEST_SEED")
        .ok()
        .and_then(|seed| seed.parse().ok())
        .unwrap_or(0x6766_7378);
    ProptestConfig {
        cases: 256,
        failure_persistence: None,
        rng_seed: RngSeed::Fixed(seed),
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn no_generated_text_breaks_a_law_after_conversion(source in source()) {
        let registry = registry();
        let found = problems(&registry, &source);
        prop_assert!(found.is_empty(), "{:?}\n{}", source, found.join("\n"));
    }
}
