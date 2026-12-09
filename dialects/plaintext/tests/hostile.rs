//! Hostile input through the whole text pipeline: parse, outline, lower,
//! resolve, view, HTML and emit, on a 1 MiB stack as on a Windows main
//! thread. Each input must not panic, must give the same output twice, and
//! must keep its diagnostic ranges inside the source.

use std::fmt::Write as _;

use liminal_dialect::emit::convert;
use liminal_dialect::html::{Links, render_document};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_id::ContentHash;
use liminal_plaintext::{Text, normalize};
use proptest::prelude::*;

const README: &str = include_str!("../../../examples/text/readme.txt");

const STACK: usize = 1 << 20;

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&Text);
    registry.set_fallback(&Text);
    registry
}

/// Everything the pipeline makes of `text`, as one string. Checks the law
/// on the way: the emitted text is the source's normal form.
fn run(registry: &Registry, text: &str) -> String {
    let mut out = String::new();
    let parsed = Text.parse(text);
    out.push_str(&parsed.outline());
    for diagnostic in parsed.diagnostics() {
        let range = diagnostic.range.clone();
        assert!(
            range.start <= range.end && range.end <= text.len(),
            "diagnostic {range:?} outside a source of {} bytes",
            text.len()
        );
        let _ = writeln!(out, "{range:?} {}", diagnostic.message);
    }
    let lowered = pipeline::lower(registry, &Text, "input", text, None)
        .unwrap_or_else(|error| panic!("lower: {error}"));
    let basis = pipeline::workspace_basis([("input", ContentHash::of(text.as_bytes()))]);
    let resolved = pipeline::resolve(&Text, "input", &lowered.hir, &basis)
        .unwrap_or_else(|error| panic!("resolve: {error}"));
    let view = GraphView::new(&resolved.graph).unwrap_or_else(|error| panic!("view: {error}"));
    let _ = writeln!(
        out,
        "{} nodes, {} relations",
        resolved.graph.nodes.len(),
        resolved.graph.relations.len()
    );
    let document = view.documents().next().expect("one document");
    let rendered = render_document(registry, document, Links::Verbatim);
    assert!(!rendered.fallback_used);
    out.push_str(&rendered.html);
    let (emitted, losses) = convert(registry, document, &Text).expect("text emits");
    assert!(emitted == normalize(text), "emit is not the normal form");
    assert!(losses.is_empty(), "{losses:?}");
    out.push_str(&emitted);
    out
}

/// Run every input twice on a 1 MiB thread.
fn survive(inputs: Vec<String>) {
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            let registry = registry();
            for text in &inputs {
                let first = run(&registry, text);
                let second = run(&registry, text);
                assert!(first == second, "two runs differ");
            }
        })
        .expect("spawn")
        .join()
        .expect("the pipeline survives");
}

#[test]
fn a_ten_megabyte_line() {
    survive(vec![
        "x".repeat(10 << 20),
        format!("{}\0 \t", "<&".repeat(5 << 20)),
    ]);
}

#[test]
fn a_million_blank_lines() {
    survive(vec![
        "\n".repeat(1_000_000),
        format!("a{}b", "\r\n".repeat(1_000_000)),
        format!("a{}b", " \t\r".repeat(1_000_000)),
    ]);
}

/// Every paragraph and every line is a graph node, so these are smaller.
#[test]
fn many_paragraphs_and_lines() {
    survive(vec!["a\n\n".repeat(10_000), "a\n".repeat(10_000)]);
}

#[test]
fn nul_crlf_and_lone_cr() {
    let mixed = |text: &str| {
        text.replace('\n', "\r")
            .replacen('\r', "\r\n", 3)
            .replacen(' ', "\0", 5)
    };
    survive(vec![
        mixed(README),
        README.replace('\n', "\r\n"),
        README.replace('\n', "\r"),
        "\0\r\0\n\r\r\n \0 \r\n\n\r".to_owned(),
    ]);
}

#[test]
fn every_truncation_of_the_example() {
    let inputs = (0..=README.len())
        .filter(|&end| README.is_char_boundary(end))
        .map(|end| README[..end].to_owned())
        .collect();
    survive(inputs);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn arbitrary_text_survives(
        source in proptest::collection::vec(
            prop_oneof![
                Just("a"), Just(" "), Just("\t"), Just("\n"), Just("\r"), Just("\r\n"),
                Just("\0"), Just("\u{FFFD}"), Just("é"), Just("<"),
            ],
            0..1024,
        )
        .prop_map(|pieces| pieces.concat())
    ) {
        survive(vec![source]);
    }
}
