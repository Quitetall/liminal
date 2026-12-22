//! CommonMark through the graph: every example of the specification goes
//! text → Human IR → graph → HTML (`pipeline::html`) and must give the
//! specification's HTML, byte for byte, as the syntax-tree renderer does.
//!
//! `tests/data/spec-0.31.2.json` is the specification's own example file
//! (<https://spec.commonmark.org/0.31.2/spec.json>), by John MacFarlane,
//! licensed CC BY-SA 4.0. See `THIRD_PARTY_NOTICES.md`.

use liminal_dialect::schema::{check, check_kind_ids};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Registry, pipeline};
use liminal_prose::PROSE;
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
    registry.register(&liminal_commonmark::CommonMark);
    registry
}

fn graph_html(registry: &Registry, markdown: &str) -> liminal_dialect::html::Rendered {
    pipeline::html(
        registry,
        &liminal_commonmark::CommonMark,
        "example.md",
        markdown,
    )
    .unwrap_or_else(|error| panic!("{error} for {markdown:?}"))
}

#[test]
fn every_spec_example_renders_to_the_spec_html_through_the_graph() {
    let registry = registry();
    let examples = examples();
    assert_eq!(examples.len(), 652);
    let mut failed = Vec::new();
    let mut details = Vec::new();
    for example in &examples {
        let rendered = graph_html(&registry, &example.markdown);
        assert!(
            rendered.unrendered.is_empty(),
            "example {}: {:?}",
            example.number,
            rendered.unrendered
        );
        if rendered.html != example.html {
            failed.push(example.number);
            details.push(format!(
                "example {}\n--- markdown\n{:?}\n--- expected\n{:?}\n--- actual\n{:?}\n",
                example.number, example.markdown, example.html, rendered.html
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

#[test]
fn every_spec_graph_matches_the_prose_schema() {
    let registry = registry();
    for example in examples() {
        let resolved = pipeline::graph(
            &registry,
            &liminal_commonmark::CommonMark,
            "example.md",
            &example.markdown,
        )
        .unwrap();
        let view = GraphView::new(&resolved.graph).unwrap();
        let problems = check(&view, &[&PROSE]);
        assert!(
            problems.is_empty(),
            "example {}: {problems:?}",
            example.number
        );
    }
}

#[test]
fn kind_ids_do_not_collide() {
    assert_eq!(check_kind_ids(registry().schemas()), Ok(()));
}

/// Cut and splice the examples at character boundaries: the graph HTML is
/// the tree HTML for any text.
#[test]
fn truncated_and_spliced_examples_render_the_same_through_the_graph() {
    let registry = registry();
    let examples = examples();
    let mut checked = 0;
    for (index, example) in examples.iter().enumerate() {
        let text = &example.markdown;
        let other = &examples[(index * 7 + 3) % examples.len()].markdown;
        // Every third boundary keeps the run time reasonable in debug builds.
        for (at, _) in text.char_indices().step_by(3) {
            for input in [
                text[..at].to_owned(),
                format!("{}{}", &text[at..], other),
                format!("> - \u{e9}\t{}\r\n{}\0", &text[at..], &text[..at]),
            ] {
                let tree = liminal_commonmark::to_html(&liminal_commonmark::parse(&input));
                let graph = graph_html(&registry, &input);
                assert_eq!(graph.html, tree, "for {input:?}");
                checked += 1;
            }
        }
    }
    assert!(checked > 10_000, "{checked}");
}

/// Each `examples/commonmark/*.md` renders through the graph to its
/// `.html` file in `tests/data/examples`, kept here so that building
/// `examples/` as a site does not meet it.
#[test]
fn repository_examples_render_to_their_html_through_the_graph() {
    let registry = registry();
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = manifest.join("../../examples/commonmark");
    let expected_dir = manifest.join("tests/data/examples");
    let mut seen = 0;
    for entry in std::fs::read_dir(&dir).expect("examples directory exists") {
        let path = entry.expect("readable entry").path();
        if path.extension().is_some_and(|ext| ext == "md") {
            let source = std::fs::read_to_string(&path).expect("example is UTF-8");
            let name = path.with_extension("html");
            let name = name.file_name().expect("a file name");
            let expected = std::fs::read_to_string(expected_dir.join(name))
                .expect("example has an .html in tests/data/examples");
            let rendered = graph_html(&registry, &source);
            assert_eq!(rendered.html, expected, "{}", path.display());
            seen += 1;
        }
    }
    assert!(seen > 0, "no examples found in {}", dir.display());
}
