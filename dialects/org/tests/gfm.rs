//! GFM written as Org.
//!
//! Org, as this dialect reads it, has no tables, task boxes or footnotes,
//! and no front matter: they are text. So the Org emitter reports GFM's
//! kinds as lost through its coverage, leaves front matter out, and keeps
//! the text in them: a table's cells as paragraphs and a footnote reference
//! as its number in brackets, as HTML shows it.
//!
//! - For every example of the vendored GFM spec and extension tests whose
//!   conversion to Org reports no loss, the Org text reads back to the
//!   example's HTML as GFM renders it.
//! - No disallowed tag is live (law L8): Org has no raw HTML, so the HTML
//!   of Org written from any example, hostile text or generated text,
//!   read as GFM or as CommonMark, is left as it is by GFM's tag filter.
//!
//! The data files are vendored from cmark-gfm 0.29.0.gfm.14 and the
//! CommonMark 0.31.2 specification, CC BY-SA 4.0; see
//! `THIRD_PARTY_NOTICES.md`.

use std::borrow::Cow;

use liminal_commonmark::{Alignment, CommonMark, Gfm, Kind, Node};
use liminal_dialect::emit::{Loss, LossWhat, convert};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_id::ContentHash;
use liminal_org::Org;
use liminal_prose::tagfilter_block;
use proptest::prelude::*;
use proptest::test_runner::RngSeed;
use serde::Deserialize;

#[derive(Deserialize)]
struct Example {
    #[serde(rename = "example")]
    number: u32,
    markdown: String,
}

fn examples(json: &str) -> Vec<Example> {
    serde_json::from_str(json).expect("the examples parse")
}

fn gfm_examples() -> Vec<Example> {
    let mut examples = examples(include_str!(
        "../../commonmark/tests/data/gfm-spec-0.29.json"
    ));
    // Extension examples are numbered from 10001, to keep them apart.
    examples.extend(
        self::examples(include_str!(
            "../../commonmark/tests/data/gfm-extensions-0.29.json"
        ))
        .into_iter()
        .map(|example| Example {
            number: example.number + 10_000,
            ..example
        }),
    );
    assert_eq!(examples.len(), 702);
    examples
}

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&CommonMark);
    registry.register(&Gfm);
    registry.register(&Org);
    registry
}

/// `source`, read as `from`, written as Org.
fn to_org(registry: &Registry, from: &'static dyn Dialect, source: &str) -> (String, Vec<Loss>) {
    let resolved = pipeline::graph(registry, from, "input.md", source)
        .unwrap_or_else(|error| panic!("{error} for {source:?}"));
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let document = view.documents().next().expect("one document");
    convert(registry, document, &Org).expect("org has an emitter")
}

fn html(registry: &Registry, dialect: &'static dyn Dialect, source: &str) -> String {
    pipeline::html(registry, dialect, "input", source)
        .unwrap_or_else(|error| panic!("{error} for {source:?}"))
        .html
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
fn front_matter_is_left_out_of_org_and_reported() {
    let registry = registry();
    let (text, losses) = to_org(&registry, &Gfm, "---\ntitle: T\n---\n# Body\n");
    assert_eq!(text, "* Body\n");
    assert!(
        losses
            .iter()
            .any(|loss| loss.kind == "front-matter" && loss.what == LossWhat::Kind),
        "{:?}",
        notes(&losses)
    );
}

#[test]
fn lossless_gfm_examples_read_back_from_org() {
    let registry = registry();
    let mut lossless = 0;
    let mut failed = Vec::new();
    for example in gfm_examples() {
        let (text, losses) = to_org(&registry, &Gfm, &example.markdown);
        if !losses.is_empty() {
            continue;
        }
        let expected = html(&registry, &Gfm, &example.markdown);
        let actual = html(&registry, &Org, &text);
        if actual == expected {
            lossless += 1;
        } else {
            failed.push(format!(
                "example {}: {:?}\n--- org\n{text:?}\n--- expected\n{expected:?}\n--- actual\n{actual:?}",
                example.number, example.markdown
            ));
        }
    }
    eprintln!("GFM to Org: {lossless} lossless");
    assert!(failed.is_empty(), "{}", failed.join("\n\n"));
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
            alignments: vec![Alignment::None, Alignment::Center],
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
        vec![
            node(
                Kind::TaskItem { checked: true },
                vec![paragraph(vec![words("done")])],
            ),
            node(
                Kind::TaskItem { checked: false },
                vec![paragraph(vec![words("todo")])],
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
    let (text, losses) = convert(&registry, document, &Org).expect("org has an emitter");
    assert_eq!(
        text,
        "head\n\ner\n\nbody\n\n- done\n- todo\n\nSome +struck+ text[1].\n\nThe note.\n"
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
    let task = LossWhat::Attribute("task".to_owned());
    assert_eq!(
        lost.iter().filter(|loss| **loss == ("item", &task)).count(),
        2,
        "{:?}",
        notes(&losses)
    );
}

/// The HTML of `source` read as `from`, written as Org and read back, if
/// a disallowed tag is live in it.
fn live_tag(registry: &Registry, from: &'static dyn Dialect, source: &str) -> Option<String> {
    let (text, _) = to_org(registry, from, source);
    let page = html(registry, &Org, &text);
    matches!(tagfilter_block(&page), Cow::Owned(_)).then(|| format!("{text:?} renders {page:?}"))
}

#[test]
fn no_example_written_as_org_has_a_live_disallowed_tag() {
    let registry = registry();
    let mut all = gfm_examples();
    all.extend(examples(include_str!(
        "../../commonmark/tests/data/spec-0.31.2.json"
    )));
    let mut failed = Vec::new();
    for example in &all {
        for from in [&Gfm as &'static dyn Dialect, &CommonMark] {
            if let Some(live) = live_tag(&registry, from, &example.markdown) {
                failed.push(format!(
                    "example {} from {}: {live}",
                    example.number,
                    from.id()
                ));
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

#[test]
fn no_hostile_text_written_as_org_has_a_live_disallowed_tag() {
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

/// Org reads `@@backend:value@@` as an export snippet, which Emacs exports
/// as it stands: `@@html:<script>@@` is a live tag. This subset reads it as
/// text, so text holding `@@` is written with its second `@` escaped, and
/// no snippet reaches Org, whatever the source held.
#[test]
fn text_is_never_written_as_an_org_export_snippet() {
    let registry = registry();
    for source in [
        "a @@html:\\<script>alert(1)\\</script>@@ b\n",
        "a @@html:<script>alert(1)</script>@@ b\n",
        "@@@html:x@@@\n",
        "[@@html:<b>x</b>@@](/u)\n",
        "# @@html:<i>@@\n",
        "*@@*html:x@@\n",
    ] {
        for from in [&Gfm as &'static dyn Dialect, &CommonMark] {
            let (text, losses) = to_org(&registry, from, source);
            assert!(
                !text.contains("@@"),
                "{source:?} from {} written as {text:?}",
                from.id()
            );
            if losses.is_empty() {
                assert_eq!(
                    html(&registry, &Org, &text),
                    html(&registry, from, source),
                    "{source:?} from {} written as {text:?}",
                    from.id()
                );
            }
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
    "* ",
    "# ",
    "\n",
    "\n\n",
    " ",
    "\\",
    "&lt;",
    "[[",
    "]]",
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
        .unwrap_or(0x4c38_6f72);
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
    fn no_generated_text_written_as_org_has_a_live_disallowed_tag(source in source()) {
        let registry = registry();
        for from in [&Gfm as &'static dyn Dialect, &CommonMark] {
            let live = live_tag(&registry, from, &source);
            prop_assert!(live.is_none(), "{:?} from {}: {:?}", source, from.id(), live);
        }
    }
}
