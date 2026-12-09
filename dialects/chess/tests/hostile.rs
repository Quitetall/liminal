//! Hostile input through the whole chess pipeline: parse, outline, lower,
//! resolve, view, HTML and emit, on a 1 MiB stack as on a Windows main
//! thread. Each input must not panic, must give the same output twice, and
//! must keep its diagnostic ranges inside the source.

use std::fmt::Write as _;

use liminal_chess::{Fen, Pgn};
use liminal_dialect::emit::convert;
use liminal_dialect::html::{Links, render_document};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_id::ContentHash;
use proptest::prelude::*;

const OPERA: &str = include_str!("../../../examples/chess/opera.pgn");
const POSITIONS: &str = include_str!("../../../examples/chess/positions.fen");

const STACK: usize = 1 << 20;

/// How many sibling nodes the wide inputs make. Every one is a graph node,
/// so these are smaller than the deep inputs, which collapse to one node.
const WIDE: usize = 10_000;

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&Pgn);
    registry.register(&Fen);
    registry
}

/// Everything the pipeline makes of `text`, as one string.
fn run(registry: &Registry, dialect: &'static dyn Dialect, text: &str) -> String {
    let mut out = String::new();
    let parsed = dialect.parse(text);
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
    out.push_str(&parsed.canonical().unwrap_or_default());
    let lowered = pipeline::lower(registry, dialect, "input", text, None)
        .unwrap_or_else(|error| panic!("lower: {error}"));
    let basis = pipeline::workspace_basis([("input", ContentHash::of(text.as_bytes()))]);
    let resolved = pipeline::resolve(dialect, "input", &lowered.hir, &basis)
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
    let (emitted, losses) = convert(registry, document, dialect).expect("chess emits");
    out.push_str(&emitted);
    let _ = writeln!(out, "{losses:?}");
    out
}

/// Run every input through both dialects twice on a 1 MiB thread.
fn survive(inputs: Vec<String>) {
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            let registry = registry();
            for text in &inputs {
                for dialect in [&Pgn as &'static dyn Dialect, &Fen] {
                    let t = std::time::Instant::now();
                    let first = run(&registry, dialect, text);
                    let second = run(&registry, dialect, text);
                    assert!(first == second, "two runs differ for {}", dialect.id());
                    eprintln!("TIME {} {} {:?}", dialect.id(), text.len(), t.elapsed());
                }
            }
        })
        .expect("spawn")
        .join()
        .expect("the pipeline survives");
}

#[test]
fn deep_variations() {
    survive(vec![
        format!("1. e4 {}", "(".repeat(100_000)),
        format!("1. e4 {}", "(1. d4 ".repeat(100_000)),
        format!("1. e4 {} e5 *", "(".repeat(100_000) + &")".repeat(100_000)),
        // Each `)` beyond the first 128 is a node of its own, so fewer.
        format!("1. e4 {} e5 *", "(".repeat(100) + &")".repeat(WIDE)),
        format!("1. e4 {}", "({".repeat(50_000)),
    ]);
}

#[test]
fn deep_comments() {
    survive(vec![
        format!("1. e4 {}", "{".repeat(100_000)),
        format!("1. e4 {}", "{".repeat(100_000) + &"}".repeat(WIDE)),
        format!("1. e4 {}", "{}".repeat(WIDE)),
        format!("1. e4 {} *", ";(\n".repeat(WIDE)),
    ]);
}

/// About a megabyte of legal moves: knights out and back again.
#[test]
fn a_megabyte_move_list() {
    let mut text = String::new();
    let mut number = 1;
    while text.len() < 1 << 20 {
        let _ = write!(
            text,
            "{number}. Nf3 Nf6 {}. Ng1 Ng8 ",
            number + 1
        );
        number += 2;
    }
    text.push('*');
    survive(vec![text]);
}

#[test]
fn a_megabyte_line() {
    survive(vec![
        "e".repeat(1 << 20),
        "8/".repeat(1 << 19),
        format!("[Event \"{}\"]", "x".repeat(1 << 20)),
    ]);
}

#[test]
fn nul_crlf_and_lone_cr() {
    let mixed = |text: &str| {
        text.replace('\n', "\r")
            .replacen('\r', "\r\n", 3)
            .replacen(' ', "\0", 5)
    };
    survive(vec![
        mixed(OPERA),
        mixed(POSITIONS),
        OPERA.replace('\n', "\r\n"),
        POSITIONS.replace('\n', "\r"),
        "\0\r\0\n\r\r\n[\0 \"\0\"]\r1.\0e4\r\n*".to_owned(),
    ]);
}

#[test]
fn every_truncation_of_the_examples() {
    let mut inputs = Vec::new();
    for example in [OPERA, POSITIONS] {
        for (at, _) in example.char_indices() {
            inputs.push(example[..at].to_owned());
        }
    }
    survive(inputs);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Text from PGN's own alphabet does not panic and gives the same
    /// output twice.
    #[test]
    fn syntax_soup(text in "[()\\[\\]{};$%\"*!?.0-9a-hKQRBNOx+#=/ \n\r\t-]{0,2048}") {
        survive(vec![text]);
    }
}
