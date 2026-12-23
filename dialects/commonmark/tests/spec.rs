//! The bar for the dialect: every example of the CommonMark 0.31.2
//! specification must render to the specification's HTML, byte for byte.
//!
//! `tests/data/spec-0.31.2.json` is the specification's own example file
//! (<https://spec.commonmark.org/0.31.2/spec.json>), by John MacFarlane,
//! licensed CC BY-SA 4.0. See `THIRD_PARTY_NOTICES.md`.

use serde::Deserialize;

#[derive(Deserialize)]
#[allow(clippy::struct_field_names)] // found by clippy 1.97; left as it is in this change
struct Example {
    markdown: String,
    html: String,
    example: u32,
    section: String,
}

fn examples() -> Vec<Example> {
    serde_json::from_str(include_str!("data/spec-0.31.2.json")).expect("spec.json parses")
}

#[test]
fn every_spec_example_renders_to_the_spec_html() {
    let examples = examples();
    assert_eq!(examples.len(), 652);
    let mut failures = Vec::new();
    for example in &examples {
        let html = liminal_commonmark::to_html(&liminal_commonmark::parse(&example.markdown));
        if html != example.html {
            failures.push(format!(
                "example {} ({})\n--- markdown\n{:?}\n--- expected\n{:?}\n--- actual\n{:?}\n",
                example.example, example.section, example.markdown, example.html, html
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} examples failed\n\n{}",
        failures.len(),
        examples.len(),
        failures.join("\n")
    );
}

/// Every node's range lies inside the source, children lie inside their
/// parent, and siblings are in source order.
#[test]
fn every_span_is_inside_its_parent_and_in_order() {
    fn check(node: &liminal_commonmark::Node, source: &str, example: u32) {
        assert!(
            node.span.start <= node.span.end && node.span.end <= source.len(),
            "example {example}: {:?} outside source",
            node.span
        );
        let mut previous = node.span.start;
        for child in &node.children {
            assert!(
                child.span.start >= previous && child.span.end <= node.span.end,
                "example {example}: child {} {:?} escapes parent {} {:?} or precedes {previous}\n{}",
                child.kind.name(),
                child.span,
                node.kind.name(),
                node.span,
                liminal_commonmark::outline(node)
            );
            previous = child.span.start;
            check(child, source, example);
        }
    }
    for example in examples() {
        let tree = liminal_commonmark::parse(&example.markdown);
        check(&tree, &example.markdown, example.example);
    }
}

/// Cut and splice the examples at every character boundary: the parser must
/// accept any text, keep its spans valid, and lower without error.
#[test]
fn truncated_and_spliced_examples_parse_and_lower() {
    let examples = examples();
    let basis = |text: &str| liminal_hir::SourceBasis {
        source: liminal_id::SourceId::from_name("example"),
        content_hash: liminal_id::ContentHash::of(text.as_bytes()),
    };
    let mut inputs = Vec::new();
    for (index, example) in examples.iter().enumerate() {
        let text = &example.markdown;
        let other = &examples[(index * 7 + 3) % examples.len()].markdown;
        for (at, _) in text.char_indices() {
            inputs.push(text[..at].to_owned());
            inputs.push(format!("{}{}", &text[at..], other));
            inputs.push(format!("> - \u{e9}\t{}\r\n{}\0", &text[at..], &text[..at]));
        }
    }
    for input in &inputs {
        let tree = liminal_commonmark::parse(input);
        assert!(tree.span.end <= input.len());
        let _ = liminal_commonmark::to_html(&tree);
        liminal_commonmark::lower(&tree, basis(input), input.len() as u64)
            .unwrap_or_else(|error| panic!("{error} for {input:?}"));
    }
}

/// Each `examples/commonmark/*.md` compiles to its `.html` file in
/// `tests/data/examples`.
#[test]
fn repository_examples_compile_to_their_html() {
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
            let html = liminal_commonmark::to_html(&liminal_commonmark::parse(&source));
            assert_eq!(html, expected, "{}", path.display());
            seen += 1;
        }
    }
    assert!(seen > 0, "no examples found in {}", dir.display());
}
