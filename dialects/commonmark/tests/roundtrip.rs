//! CommonMark written from the graph reads back to the same HTML (law L1).
//!
//! For every example of the specification, with G the graph of a text and
//! `emit` the CommonMark emitter:
//! - the emitter's coverage loses nothing of G(md);
//! - `html(G(emit(G(md))))` is the specification's HTML;
//! - `emit(G(emit(G(md)))) == emit(G(md))`.
//!
//! A property test checks `html(md) == html(emit(G(md)))`, and that
//! emitting again gives the same text, for generated Markdown-like text
//! whose conversion reports no loss.
//!
//! `tests/data/spec-0.31.2.json` is the specification's own example file
//! (<https://spec.commonmark.org/0.31.2/spec.json>), by John MacFarlane,
//! licensed CC BY-SA 4.0. See `THIRD_PARTY_NOTICES.md`.

use liminal_commonmark::CommonMark;
use liminal_dialect::emit::{Loss, convert, coverage_loss};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use proptest::prelude::*;
use proptest::test_runner::RngSeed;
use serde::Deserialize;

#[derive(Deserialize)]
struct Example {
    markdown: String,
    html: String,
    #[serde(rename = "example")]
    number: u32,
}

fn examples() -> Vec<Example> {
    serde_json::from_str(include_str!("data/spec-0.31.2.json")).expect("spec.json parses")
}

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&CommonMark);
    registry
}

/// `markdown` through the graph and back out as CommonMark, with the
/// coverage loss and every loss `convert` reports.
fn emit(registry: &Registry, markdown: &str) -> (String, Vec<Loss>, Vec<Loss>) {
    let resolved = pipeline::graph(registry, &CommonMark, "example.md", markdown)
        .unwrap_or_else(|error| panic!("{error} for {markdown:?}"));
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let document = view.documents().next().expect("one document");
    let coverage = coverage_loss(
        registry,
        document,
        CommonMark.emitter().expect("an emitter").coverage(),
    );
    let (text, losses) = convert(registry, document, &CommonMark).expect("an emitter");
    (text, coverage, losses)
}

fn html(registry: &Registry, markdown: &str) -> String {
    pipeline::html(registry, &CommonMark, "example.md", markdown)
        .unwrap_or_else(|error| panic!("{error} for {markdown:?}"))
        .html
}

#[test]
fn every_spec_example_reads_back_from_its_emitted_text() {
    let registry = registry();
    let examples = examples();
    assert_eq!(examples.len(), 652);
    let mut failed = Vec::new();
    let mut details = Vec::new();
    for example in &examples {
        let (once, coverage, losses) = emit(&registry, &example.markdown);
        let reread = html(&registry, &once);
        let (twice, _, _) = emit(&registry, &once);
        let mut problems = Vec::new();
        if !coverage.is_empty() {
            problems.push(format!("coverage loss {coverage:?}"));
        }
        if !losses.is_empty() {
            problems.push(format!("losses {losses:?}"));
        }
        if reread != example.html {
            problems.push(format!(
                "html\n--- expected\n{:?}\n--- actual\n{reread:?}",
                example.html
            ));
        }
        if twice != once {
            problems.push(format!(
                "not idempotent\n--- once\n{once:?}\n--- twice\n{twice:?}"
            ));
        }
        if !problems.is_empty() {
            failed.push(example.number);
            details.push(format!(
                "example {}\n--- markdown\n{:?}\n--- emitted\n{once:?}\n{}\n",
                example.number,
                example.markdown,
                problems.join("\n")
            ));
        }
    }
    if !failed.is_empty() {
        eprintln!("failing examples: {failed:?}");
    }
    assert!(
        failed.is_empty(),
        "{} of {} examples failed: {failed:?}\n\n{}",
        failed.len(),
        examples.len(),
        details.join("\n")
    );
}

/// Each `examples/commonmark/*.md` reads back to its own HTML, with no
/// loss.
#[test]
fn repository_examples_read_back_from_their_emitted_text() {
    let registry = registry();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/commonmark");
    let mut seen = 0;
    for entry in std::fs::read_dir(&dir).expect("examples directory exists") {
        let path = entry.expect("readable entry").path();
        if path.extension().is_some_and(|ext| ext == "md") {
            let source = std::fs::read_to_string(&path).expect("example is UTF-8");
            let (once, coverage, losses) = emit(&registry, &source);
            assert!(coverage.is_empty(), "{}: {coverage:?}", path.display());
            assert!(losses.is_empty(), "{}: {losses:?}", path.display());
            assert_eq!(html(&registry, &once), html(&registry, &source));
            assert_eq!(emit(&registry, &once).0, once);
            seen += 1;
        }
    }
    assert!(seen > 0, "no examples found in {}", dir.display());
}

/// Pieces that Markdown-like test text is made of: syntax that opens and
/// closes blocks and inlines, and plain words.
const PIECES: &[&str] = &[
    "![a](b \"t\")",
    "[x](<y z> 't')",
    "<http://a.b>",
    "<a@b.c>",
    "<!--",
    "-->",
    "<pre>",
    "</pre>",
    "<?",
    "?>",
    "<![CDATA[",
    "]]>",
    "<!X",
    "0. ",
    "10) ",
    "> > ",
    "- - ",
    "~~~ x",
    "``` y",
    "    a",
    "\\\n",
    "a  \n",
    "&copy;",
    "&#x41;",
    "a",
    "b",
    "foo",
    " ",
    "  ",
    "\t",
    "\n",
    "\n",
    "\n\n",
    "*",
    "**",
    "_",
    "__",
    "`",
    "``",
    "```",
    "~~~",
    "#",
    "# ",
    "> ",
    ">",
    "- ",
    "+ ",
    "* ",
    "1. ",
    "2) ",
    "   ",
    "    ",
    "[",
    "]",
    "(",
    ")",
    "![",
    "](",
    "<",
    ">",
    "<em>",
    "</em>",
    "<div>",
    "</div>",
    "<!-- ",
    " -->",
    "\\",
    "&amp;",
    "&#32;",
    "&",
    ";",
    "=",
    "===",
    "---",
    "***",
    "___",
    ":",
    "/",
    ".",
    "'",
    "\"",
    "http://x.y",
    "[a]: /u\n",
    "[a]",
    "é",
    "\u{a0}",
    "\r\n",
];

fn markdown() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(PIECES), 0..400).prop_map(|pieces| {
        let mut text = String::new();
        for piece in pieces {
            if text.len() + piece.len() > 2048 {
                break;
            }
            text.push_str(piece);
        }
        text
    })
}

/// The seed comes from `LIMINAL_PROPTEST_SEED` when set, so other seeds can
/// be tried by hand; the default keeps the test reproducible.
fn config() -> ProptestConfig {
    let seed = std::env::var("LIMINAL_PROPTEST_SEED")
        .ok()
        .and_then(|seed| seed.parse().ok())
        .unwrap_or(0x4c31_636d);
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
    fn markdown_like_text_reads_back_from_its_emitted_text(markdown in markdown()) {
        let registry = registry();
        let (once, _, losses) = emit(&registry, &markdown);
        // A loss the emitter reports is a known limit, such as a leading
        // tab in an HTML block; the spec examples have none.
        if losses.is_empty() {
            prop_assert_eq!(
                html(&registry, &once),
                html(&registry, &markdown),
                "emitted {:?}",
                once
            );
            let (twice, _, _) = emit(&registry, &once);
            prop_assert_eq!(&twice, &once, "emitted twice");
        }
    }
}

proptest! {
    #![proptest_config(config())]

    /// The same for any Unicode text, control characters included.
    #[test]
    fn any_text_reads_back_from_its_emitted_text(markdown in "(?s).{0,300}") {
        let registry = registry();
        let (once, _, losses) = emit(&registry, &markdown);
        if losses.is_empty() {
            prop_assert_eq!(
                html(&registry, &once),
                html(&registry, &markdown),
                "emitted {:?}",
                once
            );
            let (twice, _, _) = emit(&registry, &once);
            prop_assert_eq!(&twice, &once, "emitted twice");
        }
    }
}
