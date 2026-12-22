//! No emitter makes a tag GFM's tag filter disables live (law L8).
//!
//! GFM's tag filter disables `title`, `textarea`, `style`, `xmp`, `iframe`,
//! `noembed`, `noframes`, `script` and `plaintext` tags in raw HTML: every
//! one in an HTML block, and the leading one of inline HTML. Read as GFM, a
//! text's HTML has no such tag live. The law: written by the GFM or the
//! CommonMark emitter and read back in that emitter's dialect, it still has
//! none. That is, every raw HTML node read back renders to HTML the filter
//! leaves as it is, by the block rule for an HTML block and the inline rule
//! for inline HTML. Only raw HTML nodes render a `<` of the source as
//! `<`; every other `<` is escaped.
//!
//! A CommonMark text's HTML may have such a tag live, as CommonMark has no
//! filter. Written as GFM it is disabled on reading back, so the law holds
//! for that conversion too. Written as CommonMark, it stays as live as the
//! source has it: CommonMark round-trips its own raw HTML as written.
//!
//! Inputs: every example of the vendored GFM spec and extension tests and
//! of CommonMark 0.31.2, hostile texts, graphs built by hand with raw HTML
//! where CommonMark writes tables, task boxes and footnotes as raw HTML,
//! and generated text.
//!
//! The data files are vendored from cmark-gfm 0.29.0.gfm.14 and the
//! CommonMark 0.31.2 specification, CC BY-SA 4.0; see
//! `THIRD_PARTY_NOTICES.md`.

use std::borrow::Cow;

use liminal_commonmark::{Alignment, CommonMark, Gfm, Kind, Node};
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
    #[serde(rename = "example")]
    number: u32,
    markdown: String,
}

fn examples() -> Vec<(String, Example)> {
    let mut all = Vec::new();
    for (name, json) in [
        ("GFM spec", include_str!("data/gfm-spec-0.29.json")),
        (
            "extensions.txt",
            include_str!("data/gfm-extensions-0.29.json"),
        ),
        ("CommonMark 0.31.2", include_str!("data/spec-0.31.2.json")),
    ] {
        let examples: Vec<Example> = serde_json::from_str(json).expect("the examples parse");
        all.extend(
            examples
                .into_iter()
                .map(|example| (name.to_owned(), example)),
        );
    }
    assert_eq!(all.len(), 672 + 30 + 652);
    all
}

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&CommonMark);
    registry.register(&Gfm);
    registry
}

/// The HTML of each raw HTML node of `text`, read as `dialect`, that has a
/// tag GFM's filter disables live.
fn live_tags(registry: &Registry, dialect: &'static dyn Dialect, text: &str) -> Vec<String> {
    let resolved = pipeline::graph(registry, dialect, "example.md", text)
        .unwrap_or_else(|error| panic!("{error} for {text:?}"));
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let emission = Emission::new(registry);
    let mut live = Vec::new();
    for node in view.nodes() {
        let block = node.is(HTML_BLOCK);
        if !block && !node.is(HTML_INLINE) {
            continue;
        }
        let html = emission.render_html(node);
        let filtered = if block {
            tagfilter_block(&html)
        } else {
            tagfilter_inline(&html)
        };
        if matches!(filtered, Cow::Owned(_)) {
            live.push(html);
        }
    }
    live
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

/// What goes wrong with `source`: each conversion this law covers whose
/// text, read back, has a disallowed tag live.
fn problems(registry: &Registry, source: &str) -> Vec<String> {
    let conversions: [(&'static dyn Dialect, &'static dyn Dialect); 3] =
        [(&Gfm, &Gfm), (&Gfm, &CommonMark), (&CommonMark, &Gfm)];
    let mut problems = Vec::new();
    for (from, to) in conversions {
        let text = written(registry, from, to, source);
        let live = live_tags(registry, to, &text);
        if !live.is_empty() {
            problems.push(format!(
                "{} to {}: written {text:?}, live {live:?}",
                from.id(),
                to.id()
            ));
        }
    }
    problems
}

#[test]
fn the_check_finds_a_live_tag() {
    let registry = registry();
    let source = "<script>alert(1)</script>\n\na <style>b</style>\n";
    // The block, and each of the two inline tags.
    assert_eq!(live_tags(&registry, &CommonMark, source).len(), 3);
    assert_eq!(live_tags(&registry, &Gfm, source), [] as [String; 0]);
    // Inline HTML is checked as one tag, as cmark-gfm does.
    assert_eq!(
        live_tags(&registry, &Gfm, "a <!-- <script> --> b\n"),
        [] as [String; 0]
    );
    // An HTML block is checked whole, comments included.
    assert_eq!(
        live_tags(&registry, &CommonMark, "<!-- <script> -->\n").len(),
        1
    );
}

#[test]
fn no_example_has_a_live_disallowed_tag_after_conversion() {
    let registry = registry();
    let mut failed = Vec::new();
    for (name, example) in examples() {
        let found = problems(&registry, &example.markdown);
        if !found.is_empty() {
            failed.push(format!(
                "{name} example {}: {:?}\n{}",
                example.number,
                example.markdown,
                found.join("\n")
            ));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n\n"));
}

/// Texts that put a disallowed tag everywhere raw HTML can be, and where
/// it is text.
const HOSTILE: &[&str] = &[
    "<script>alert(1)</script>\n",
    "<SCRIPT >x</SCRIPT>\n",
    "<div>\n<script>x</script>\n</div>\n",
    "<div>\n\n<script>x</script>\n",
    "<!-- <script> -->\n",
    "<!-- x -->\n<style>\n",
    "<?php <textarea> ?>\n",
    "<![CDATA[ <iframe> ]]>\n",
    "<!X <xmp>>\n",
    "<title>t</title>\n",
    "<plaintext>\nrest\n",
    "a <script>b</script> c\n",
    "a <noembed/> c\n",
    "a <!-- <noframes> --> c\n",
    "a <em><script></em>\n",
    "# <script>h</script>\n",
    "- <script>x</script>\n- [ ] <style>y</style>\n",
    "> <iframe src=x>\n",
    "| a | <script> |\n| - | - |\n| <textarea> | b |\n",
    "x[^1]\n\n[^1]: <script>note</script>\n",
    "[^a]: <div>\n    <style>\n    </div>\n\n[^a]\n",
    "<a href=\"<script>\">x</a>\n",
    "[l](<script>) ![<style>](u \"<title>\")\n",
    "`<script>` and\n\n    <script>\n",
    "&lt;script&gt; \\<script>\n",
    "<http://a.b/<script>>\n",
    "~~<script>~~\n",
    "---\ntitle: <script>\n---\n<script>\n",
    "  <script>\n  x\n  </script>\n",
    "<script\n>\n",
    "</script>\n",
    "<div>\r\n<script>\r\n\r\n</div>\r\n",
];

#[test]
fn no_hostile_text_has_a_live_disallowed_tag_after_conversion() {
    let registry = registry();
    for source in HOSTILE {
        let found = problems(&registry, source);
        assert!(found.is_empty(), "{source:?}\n{}", found.join("\n"));
    }
}

// Graphs lowered from hand-built trees, for the HTML CommonMark writes for
// tables, task boxes and footnotes.

fn node(kind: Kind, children: Vec<Node>) -> Node {
    Node {
        kind,
        span: 0..0,
        children,
        attrs: None,
    }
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

fn hostile_tree() -> Node {
    let cell = |children| node(Kind::TableCell, children);
    let table = node(
        Kind::Table {
            alignments: vec![Alignment::None, Alignment::Right],
        },
        vec![
            node(
                Kind::TableRow { header: true },
                vec![
                    cell(vec![inline_html("<script>")]),
                    cell(vec![inline_html("<!-- <style> -->")]),
                ],
            ),
            node(
                Kind::TableRow { header: false },
                vec![cell(vec![inline_html("<TEXTAREA>"), inline_html("</xmp>")])],
            ),
        ],
    );
    let tasks = node(
        Kind::List {
            ordered: false,
            start: 1,
            tight: true,
            marker: b'-',
        },
        vec![
            node(
                Kind::TaskItem { checked: true },
                vec![paragraph(vec![inline_html("<iframe>")])],
            ),
            node(
                Kind::TaskItem { checked: false },
                vec![block_html("<div>\n<noembed>\n</div>\n")],
            ),
        ],
    );
    let reference = node(
        Kind::FootnoteReference {
            label: "n".to_owned(),
            number: 1,
            occurrence: 1,
        },
        Vec::new(),
    );
    let footnotes = node(
        Kind::Footnotes,
        vec![node(
            Kind::FootnoteDefinition {
                label: "n".to_owned(),
                number: 1,
                references: 1,
            },
            vec![
                block_html("<!-- <script> -->\n\n<title>\n"),
                paragraph(vec![inline_html("<noframes>")]),
            ],
        )],
    );
    node(
        Kind::Document,
        vec![
            table,
            tasks,
            paragraph(vec![inline_html("<plaintext>"), reference]),
            footnotes,
        ],
    )
}

#[test]
fn no_tag_is_live_in_the_raw_html_commonmark_writes_for_gfm_kinds() {
    let registry = registry();
    let name = "example.md";
    let tree = hostile_tree();
    let hir = liminal_commonmark::lower_gfm(&tree, pipeline::source_basis(name, b""), 0)
        .expect("the tree lowers");
    let basis = pipeline::workspace_basis([(name, ContentHash::of(b""))]);
    let resolved = pipeline::resolve(&Gfm, name, &hir, &basis).expect("the tree resolves");
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let document = view.documents().next().expect("one document");
    for to in [&Gfm as &'static dyn Dialect, &CommonMark] {
        let (text, _) = convert(&registry, document, to).expect("an emitter");
        let live = live_tags(&registry, to, &text);
        assert!(live.is_empty(), "{}: {text:?}\nlive {live:?}", to.id());
    }
}

/// Pieces of generated text: raw HTML with and without disallowed tags,
/// and the syntax around it.
const PIECES: &[&str] = &[
    "<script>",
    "</script>",
    "<style>",
    "<textarea",
    "<title/>",
    "<xmp>",
    "<IFRAME>",
    "<plaintext",
    "<!--",
    "-->",
    "<?",
    "?>",
    "<![CDATA[",
    "]]>",
    "<div>",
    "</div>",
    "<pre>",
    "<em>",
    "<a href=\"",
    "\">",
    ">",
    "<",
    "/",
    "|",
    "| - |\n",
    "- [ ] ",
    "[^1]",
    "[^1]: ",
    "~~",
    "`",
    "    ",
    "> ",
    "- ",
    "# ",
    "\n",
    "\n\n",
    "\r\n",
    " ",
    "\\",
    "&lt;",
    "a",
    "x",
];

fn source() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(PIECES), 0..120)
        .prop_map(|pieces| pieces.concat())
}

/// The seed comes from `LIMINAL_PROPTEST_SEED` when set, so other seeds can
/// be tried by hand; the default keeps the test reproducible.
fn config() -> ProptestConfig {
    let seed = std::env::var("LIMINAL_PROPTEST_SEED")
        .ok()
        .and_then(|seed| seed.parse().ok())
        .unwrap_or(0x4c38_7467);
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
    fn no_generated_text_has_a_live_disallowed_tag_after_conversion(source in source()) {
        let registry = registry();
        let found = problems(&registry, &source);
        prop_assert!(found.is_empty(), "{:?}\n{}", source, found.join("\n"));
    }
}
