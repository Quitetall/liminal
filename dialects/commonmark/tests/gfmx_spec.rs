//! The first bar for `gfmx@1`, the Markdown superset: it reads GitHub
//! Flavored Markdown exactly as `gfm@0.29` reads it. For every vendored
//! example (the GFM spec's, cmark-gfm's extension tests' and CommonMark
//! 0.31.2's, 1,354 in all) the superset gives the same tree, spans
//! included, the same HTML from the tree and from the graph, and a graph
//! with no author attributes. pandoc 3.11 reads all of them the same with
//! and without the superset's extensions, so none of them uses the new
//! syntax.
//!
//! The superset's own examples (`tests/gfmx_reference.rs`) and the GFM
//! examples are also cut and spliced: the parser must accept any text,
//! keep its spans in order, and lower and render it, and the graph must
//! render what the tree renders. See `docs/build/superset-plan.md`.

use liminal_commonmark::{Gfm, Gfmx, Kind, Node};
use liminal_dialect::schema::check;
use liminal_dialect::view::GraphView;
use liminal_dialect::{Registry, pipeline};
use liminal_prose::PROSE;
use serde::Deserialize;

/// The Markdown of one vendored example.
#[derive(Deserialize)]
struct Example {
    markdown: String,
}

fn markdown_of(json: &str) -> Vec<String> {
    let examples: Vec<Example> = serde_json::from_str(json).expect("vendored examples parse");
    examples.into_iter().map(|e| e.markdown).collect()
}

/// Every GFM and CommonMark example.
fn gfm_examples() -> Vec<String> {
    let mut all = markdown_of(include_str!("data/gfm-spec-0.29.json"));
    all.extend(markdown_of(include_str!("data/gfm-extensions-0.29.json")));
    all.extend(markdown_of(include_str!("data/spec-0.31.2.json")));
    all
}

/// Every example written in the superset: commonmark-extensions' and this
/// project's cases.
fn superset_examples() -> Vec<String> {
    let mut all = markdown_of(include_str!("data/gfmx-cmx-0.2.8.json"));
    all.extend(markdown_of(include_str!("data/gfmx-cases.json")));
    all
}

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&Gfm);
    registry.register(&Gfmx);
    registry
}

/// Whether a node of the graph carries an attribute only author
/// attributes give: a class, an `attr.*` pair, or an id on a node that is
/// not shared.
fn has_author_attributes(view: &GraphView<'_>) -> Option<String> {
    view.nodes().find_map(|node| {
        let names: Vec<&String> = node
            .attributes()
            .keys()
            .filter(|name| {
                name.as_str() == liminal_dialect::author::CLASS
                    || name.starts_with(liminal_dialect::author::PREFIX)
                    || (name.as_str() == liminal_dialect::author::ID && !node.is_shared())
            })
            .collect();
        (!names.is_empty()).then(|| format!("{} has {names:?}", node.kind()))
    })
}

#[test]
fn reads_every_vendored_example_as_gfm() {
    let registry = registry();
    let examples = gfm_examples();
    assert_eq!(examples.len(), 672 + 30 + 652);
    let mut failed = Vec::new();
    for (index, markdown) in examples.iter().enumerate() {
        let gfm = liminal_commonmark::parse_gfm(markdown);
        let gfmx = liminal_commonmark::parse_gfmx(markdown);
        if gfm != gfmx {
            failed.push(format!(
                "example {index} {markdown:?}: the trees differ\n--- gfm\n{}--- gfmx\n{}",
                liminal_commonmark::outline(&gfm),
                liminal_commonmark::outline(&gfmx)
            ));
            continue;
        }
        let tree = liminal_commonmark::to_html_gfm(&gfmx);
        let through_gfm = pipeline::html(&registry, &Gfm, "example.md", markdown)
            .unwrap_or_else(|error| panic!("{markdown:?}: {error}"));
        let through_gfmx = pipeline::html(&registry, &Gfmx, "example.md", markdown)
            .unwrap_or_else(|error| panic!("{markdown:?}: {error}"));
        if through_gfmx.html != through_gfm.html || through_gfmx.html != tree {
            failed.push(format!(
                "example {index} {markdown:?}: the HTML differs\n--- gfm\n{}--- gfmx\n{}",
                through_gfm.html, through_gfmx.html
            ));
            continue;
        }
        let resolved = pipeline::graph(&registry, &Gfmx, "example.md", markdown)
            .unwrap_or_else(|error| panic!("{markdown:?}: {error}"));
        let view = GraphView::new(&resolved.graph).unwrap();
        if let Some(found) = has_author_attributes(&view) {
            failed.push(format!("example {index} {markdown:?}: {found}"));
        }
        let problems = check(&view, &[&PROSE]);
        if !problems.is_empty() || !through_gfmx.unrendered.is_empty() {
            failed.push(format!(
                "example {index} {markdown:?}: schema problems {problems:?}, unrendered {:?}",
                through_gfmx.unrendered
            ));
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {} examples read differently as gfmx\n\n{}",
        failed.len(),
        examples.len(),
        failed.join("\n")
    );
}

/// Every node's range lies inside the source and children lie inside their
/// parent, in source order, except the footnotes, which the parser moves
/// to the end of the document in number order.
fn check_spans(node: &Node, source: &str) {
    assert!(
        node.span.start <= node.span.end && node.span.end <= source.len(),
        "{:?} outside source {source:?}",
        node.span
    );
    let mut previous = node.span.start;
    for child in &node.children {
        let in_order = child.span.start >= previous
            || matches!(child.kind, Kind::Footnotes)
            || matches!(node.kind, Kind::Footnotes);
        assert!(
            in_order && child.span.end <= node.span.end,
            "child {} {:?} escapes parent {} {:?} or precedes {previous} in {source:?}\n{}",
            child.kind.name(),
            child.span,
            node.kind.name(),
            node.span,
            liminal_commonmark::outline(node)
        );
        previous = previous.max(child.span.start);
        check_spans(child, source);
    }
}

#[test]
fn every_span_is_inside_its_parent_and_in_order() {
    for markdown in gfm_examples().iter().chain(&superset_examples()) {
        check_spans(&liminal_commonmark::parse_gfmx(markdown), markdown);
    }
}

/// Cut and splice the examples at character boundaries: the parser must
/// accept any text, keep its spans valid, and lower without error, and the
/// graph renders what the tree renders. The superset's examples are cut
/// at every character, the GFM examples at every seventh, which keeps the
/// run time reasonable in debug builds.
#[test]
fn truncated_and_spliced_examples_parse_lower_and_render() {
    let registry = registry();
    let superset = superset_examples();
    let gfm = gfm_examples();
    let basis = |text: &str| liminal_hir::SourceBasis {
        source: liminal_id::SourceId::from_name("example"),
        content_hash: liminal_id::ContentHash::of(text.as_bytes()),
    };
    let mut checked = 0;
    for (examples, step) in [(&superset, 1), (&gfm, 7)] {
        for (index, text) in examples.iter().enumerate() {
            let other = &examples[(index * 7 + 3) % examples.len()];
            for (at, _) in text.char_indices().step_by(step) {
                for input in [
                    text[..at].to_owned(),
                    format!("{}{}", &text[at..], other),
                    format!("> - \u{e9}\t{}\r\n{}\0", &text[at..], &text[..at]),
                    format!("::: {{.x}}\n{}\n:::\n{}", &text[..at], &text[at..]),
                ] {
                    let tree = liminal_commonmark::parse_gfmx(&input);
                    check_spans(&tree, &input);
                    let html = liminal_commonmark::to_html_gfm(&tree);
                    liminal_commonmark::lower_gfm(&tree, basis(&input), input.len() as u64)
                        .unwrap_or_else(|error| panic!("{error} for {input:?}"));
                    let graph = pipeline::html(&registry, &Gfmx, "example.md", &input)
                        .unwrap_or_else(|error| panic!("{error} for {input:?}"));
                    assert_eq!(graph.html, html, "for {input:?}");
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 10_000, "{checked}");
}
