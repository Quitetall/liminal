//! CommonMark and Org through each other (law L3).
//!
//! - For every example of the CommonMark specification whose conversion
//!   to Org reports no loss, reading the Org text back renders the
//!   specification's HTML: `html(G_org(emit_org(G_md(md)))) == html`.
//!   The number of such examples was measured once and is pinned as
//!   [`LOSSLESS_MIN`]; it may grow but never shrink.
//! - For the Org corpus, CommonMark written from the Org graph renders the
//!   same HTML: `html(G_org(x)) == html(G_md(emit_md(G_org(x))))`.
//!
//! `../commonmark/tests/data/spec-0.31.2.json` is the specification's own
//! example file (<https://spec.commonmark.org/0.31.2/spec.json>), by John
//! MacFarlane, licensed CC BY-SA 4.0. See `THIRD_PARTY_NOTICES.md`.

use liminal_chess::{Fen, Pgn};
use liminal_commonmark::CommonMark;
use liminal_dialect::emit::{Loss, convert};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_org::Org;
use serde::Deserialize;

/// The number of specification examples that convert to Org with no loss,
/// as measured when the law was written. It may never decrease.
///
/// It was 464 until the reader counted U+00A0 beside a marker as
/// whitespace, as Emacs does: example 333 (`` `\u{a0}b\u{a0}` ``) was
/// written `~\u{a0}b\u{a0}~`, which Emacs does not read as code.
const LOSSLESS_MIN: usize = 463;

const CORPUS: &[(&str, &str)] = &[
    ("notes.org", include_str!("../../../examples/org/notes.org")),
    ("lists.org", include_str!("data/lists.org")),
    ("markup.org", include_str!("data/markup.org")),
    ("structure.org", include_str!("data/structure.org")),
];

#[derive(Deserialize)]
struct Example {
    markdown: String,
    html: String,
    #[serde(rename = "example")]
    number: u32,
}

fn examples() -> Vec<Example> {
    serde_json::from_str(include_str!("../../commonmark/tests/data/spec-0.31.2.json"))
        .expect("spec.json parses")
}

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&CommonMark);
    registry.register(&Org);
    registry.register(&Pgn);
    registry.register(&Fen);
    registry
}

/// `source`, read by `from`, written by `to`'s emitter.
fn convert_text(
    registry: &Registry,
    from: &'static dyn Dialect,
    source: &str,
    to: &dyn Dialect,
) -> (String, Vec<Loss>) {
    let resolved = pipeline::graph(registry, from, "input", source)
        .unwrap_or_else(|error| panic!("{error} for {source:?}"));
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let document = view.documents().next().expect("one document");
    convert(registry, document, to).expect("an emitter")
}

fn html(registry: &Registry, dialect: &'static dyn Dialect, source: &str) -> String {
    let page = pipeline::html(registry, dialect, "input", source)
        .unwrap_or_else(|error| panic!("{error} for {source:?}"));
    page.html
}

#[test]
fn lossless_examples_read_back_from_org() {
    let registry = registry();
    let examples = examples();
    assert_eq!(examples.len(), 652);
    let mut lossless = 0;
    let mut failed = Vec::new();
    let mut details = Vec::new();
    for example in &examples {
        let (org, losses) = convert_text(&registry, &CommonMark, &example.markdown, &Org);
        if !losses.is_empty() {
            continue;
        }
        lossless += 1;
        let reread = html(&registry, &Org, &org);
        if reread != example.html {
            failed.push(example.number);
            details.push(format!(
                "example {}\n--- markdown\n{:?}\n--- org\n{org:?}\n--- expected\n{:?}\n--- actual\n{reread:?}\n",
                example.number, example.markdown, example.html
            ));
        }
    }
    eprintln!(
        "{lossless} of {} examples convert to Org with no loss",
        examples.len()
    );
    if !failed.is_empty() {
        eprintln!("failing examples: {failed:?}");
    }
    assert!(
        failed.is_empty(),
        "{} lossless examples read back differently: {failed:?}\n\n{}",
        failed.len(),
        details.join("\n")
    );
    assert!(
        lossless >= LOSSLESS_MIN,
        "{lossless} lossless examples, fewer than the pinned {LOSSLESS_MIN}"
    );
}

/// `html` without what Markdown cannot carry and the conversion reports as
/// lost: an Org heading's keyword and tags, shown as pills.
fn without_pills(html: &str) -> String {
    let mut out = html.to_owned();
    for (open, close) in [
        ("<span class=\"org-keyword", "</span> "),
        (" <span class=\"org-tags\">", "</span></span>"),
    ] {
        while let Some(start) = out.find(open) {
            let end = start + out[start..].find(close).expect("closed") + close.len();
            out.replace_range(start..end, "");
        }
    }
    out
}

#[test]
fn the_org_corpus_renders_the_same_as_commonmark() {
    let registry = registry();
    for (name, source) in CORPUS {
        let (markdown, _) = convert_text(&registry, &Org, source, &CommonMark);
        assert_eq!(
            html(&registry, &CommonMark, &markdown),
            without_pills(&html(&registry, &Org, source)),
            "{name}\n--- markdown\n{markdown}"
        );
    }
}
