//! GFM written as plain text.
//!
//! Plain text has none of GFM's kinds, so the text emitter reports them as
//! lost through its coverage and leaves front matter out. It keeps their
//! text: a table's cells as paragraphs, a task item's blocks, a footnote
//! reference as its number in brackets in the paragraph it is in, and a
//! footnote's blocks.
//!
//! No disallowed tag is live (law L8): plain text has no raw HTML, so the
//! HTML of text written from hostile or generated GFM or CommonMark is
//! left as it is by GFM's tag filter.

use std::borrow::Cow;

use liminal_commonmark::{Alignment, CommonMark, Gfm, Kind, Node};
use liminal_dialect::emit::{Loss, LossWhat, convert};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_id::ContentHash;
use liminal_plaintext::Text;
use liminal_prose::tagfilter_block;
use proptest::prelude::*;
use proptest::test_runner::RngSeed;

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&CommonMark);
    registry.register(&Gfm);
    registry.register(&Text);
    registry
}

/// `source`, read as `from`, written as text.
fn to_text(registry: &Registry, from: &'static dyn Dialect, source: &str) -> (String, Vec<Loss>) {
    let resolved = pipeline::graph(registry, from, "input.md", source)
        .unwrap_or_else(|error| panic!("{error} for {source:?}"));
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let document = view.documents().next().expect("one document");
    convert(registry, document, &Text).expect("text has an emitter")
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

#[test]
fn front_matter_is_left_out_of_text_and_reported() {
    let registry = registry();
    let (text, losses) = to_text(&registry, &Gfm, "---\ntitle: T\n---\nBody\n");
    assert_eq!(text, "Body\n");
    assert!(
        losses
            .iter()
            .any(|loss| loss.kind == "front-matter" && loss.what == LossWhat::Kind),
        "{:?}",
        notes(&losses)
    );
}

// A graph lowered from a hand-built tree, for GFM's kinds.

fn node(kind: Kind, children: Vec<Node>) -> Node {
    Node {
        kind,
        span: 0..0,
        children,
        attrs: None,
    }
}

fn words(value: &str) -> Node {
    node(Kind::Text(value.to_owned()), Vec::new())
}

fn paragraph(children: Vec<Node>) -> Node {
    node(Kind::Paragraph, children)
}

fn gfm_tree() -> Node {
    let cell = |children| node(Kind::TableCell, children);
    let table = node(
        Kind::Table {
            alignments: vec![Alignment::Left, Alignment::None],
        },
        vec![
            node(
                Kind::TableRow { header: true },
                vec![cell(vec![words("head")]), cell(vec![words("er")])],
            ),
            node(
                Kind::TableRow { header: false },
                vec![cell(vec![words("body")]), cell(Vec::new())],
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
        vec![node(
            Kind::TaskItem { checked: true },
            vec![paragraph(vec![words("done")])],
        )],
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
            vec![paragraph(vec![words("The note.")])],
        )],
    );
    node(
        Kind::Document,
        vec![
            node(Kind::FrontMatter("title: T\n".to_owned()), Vec::new()),
            table,
            tasks,
            paragraph(vec![
                words("Some "),
                node(Kind::Strike, vec![words("struck")]),
                words(" text"),
                reference,
                words("."),
            ]),
            footnotes,
        ],
    )
}

#[test]
fn gfm_kinds_are_reported_lost_and_their_text_kept() {
    let registry = registry();
    let name = "input.md";
    let hir = liminal_commonmark::lower_gfm(&gfm_tree(), pipeline::source_basis(name, b""), 0)
        .expect("the tree lowers");
    let basis = pipeline::workspace_basis([(name, ContentHash::of(b""))]);
    let resolved = pipeline::resolve(&Gfm, name, &hir, &basis).expect("the tree resolves");
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let document = view.documents().next().expect("one document");
    let (text, losses) = convert(&registry, document, &Text).expect("text has an emitter");
    assert_eq!(
        text,
        "head\n\ner\n\nbody\n\ndone\n\nSome struck text[1].\n\nThe note.\n"
    );
    let lost: Vec<(&str, &LossWhat)> = losses
        .iter()
        .map(|loss| (loss.kind.as_str(), &loss.what))
        .collect();
    for kind in [
        "front-matter",
        "table",
        "table-row",
        "table-cell",
        "list",
        "item",
        "strike",
        "footnote-reference",
        "footnotes",
        "footnote-definition",
    ] {
        assert!(
            lost.contains(&(kind, &LossWhat::Kind)),
            "{kind}: {:?}",
            notes(&losses)
        );
    }
}

/// The HTML of `source` read as `from`, written as text and read back, if
/// a disallowed tag is live in it.
fn live_tag(registry: &Registry, from: &'static dyn Dialect, source: &str) -> Option<String> {
    let (text, _) = to_text(registry, from, source);
    let page = pipeline::html(registry, &Text, "input.txt", &text)
        .unwrap_or_else(|error| panic!("{error} for {text:?}"))
        .html;
    matches!(tagfilter_block(&page), Cow::Owned(_)).then(|| format!("{text:?} renders {page:?}"))
}

#[test]
fn no_hostile_text_written_as_text_has_a_live_disallowed_tag() {
    let registry = registry();
    for source in [
        "<script>alert(1)</script>\n",
        "<div>\n<style>\n</div>\n",
        "a <textarea> b <!-- <title> -->\n",
        "| <xmp> | b |\n| - | - |\n",
        "- [ ] <iframe>\n",
        "x[^1]\n\n[^1]: <noembed>\n",
        "[a](<script>) ![<style>](x)\n",
        "`<plaintext>`\n\n    <noframes>\n",
        "&lt;script&gt;\n",
        "---\ntitle: <script>\n---\n",
    ] {
        for from in [&Gfm as &'static dyn Dialect, &CommonMark] {
            assert_eq!(live_tag(&registry, from, source), None, "{source:?}");
        }
    }
}

const PIECES: &[&str] = &[
    "<script>",
    "</style>",
    "<textarea",
    "<title/>",
    "<xmp>",
    "<!--",
    "-->",
    "<div>",
    "<em>",
    "<",
    ">",
    "|",
    "| - |\n",
    "- [ ] ",
    "[^1]",
    "[^1]: ",
    "~~",
    "`",
    "    ",
    "> ",
    "# ",
    "\n",
    "\n\n",
    " ",
    "\\",
    "&lt;",
    "a",
    "x",
];

fn source() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(PIECES), 0..100)
        .prop_map(|pieces| pieces.concat())
}

/// The seed comes from `LIMINAL_PROPTEST_SEED` when set, so other seeds can
/// be tried by hand; the default keeps the test reproducible.
fn config() -> ProptestConfig {
    let seed = std::env::var("LIMINAL_PROPTEST_SEED")
        .ok()
        .and_then(|seed| seed.parse().ok())
        .unwrap_or(0x4c38_7478);
    ProptestConfig {
        cases: 128,
        failure_persistence: None,
        rng_seed: RngSeed::Fixed(seed),
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn no_generated_text_written_as_text_has_a_live_disallowed_tag(source in source()) {
        let registry = registry();
        for from in [&Gfm as &'static dyn Dialect, &CommonMark] {
            let live = live_tag(&registry, from, &source);
            prop_assert!(live.is_none(), "{:?} from {}: {:?}", source, from.id(), live);
        }
    }
}
