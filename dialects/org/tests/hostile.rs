//! Hostile input through the whole Org pipeline: parse, outline, lower,
//! resolve, view, HTML and emit, on a 1 MiB stack as on a Windows main
//! thread. Each input must not panic, must give the same output twice, and
//! must keep its diagnostic ranges inside the source.

use std::fmt::Write as _;

use liminal_dialect::emit::convert;
use liminal_dialect::html::{Links, render_document};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_id::ContentHash;
use liminal_org::Org;
use proptest::prelude::*;

const NOTES: &str = include_str!("../../../examples/org/notes.org");
const MARKUP: &str = include_str!("data/markup.org");

const STACK: usize = 1 << 20;

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&Org);
    registry.register(&liminal_chess::Pgn);
    registry.register(&liminal_chess::Fen);
    registry
}

/// Everything the pipeline makes of `text`, as one string.
fn run(registry: &Registry, text: &str) -> String {
    let mut out = String::new();
    let parsed = Org.parse(text);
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
    let lowered = pipeline::lower(registry, &Org, "input.org", text, None)
        .unwrap_or_else(|error| panic!("lower: {error}"));
    let basis = pipeline::workspace_basis([("input.org", ContentHash::of(text.as_bytes()))]);
    let resolved = pipeline::resolve(&Org, "input.org", &lowered.hir, &basis)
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
    let (emitted, losses) = convert(registry, document, &Org).expect("Org emits");
    out.push_str(&emitted);
    let _ = writeln!(out, "{} losses", losses.len());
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

const DEEP: usize = 100_000;

/// List nesting comes from indentation, so a list nested `n` deep needs
/// lines `n` columns wide; these inputs nest far past the cap of 128
/// without being gigabytes long.
#[test]
fn deep_lists() {
    survive(vec![
        (0..20_000).fold(String::new(), |mut out, n| {
            let _ = writeln!(out, "{}- a", " ".repeat(n % 300));
            out
        }),
        (0..2000).fold(String::new(), |mut out, n| {
            let _ = writeln!(out, "{}{n}. a", " ".repeat(n));
            out
        }),
        "- ".repeat(DEEP) + "a",
    ]);
}

#[test]
fn deep_quotes() {
    survive(vec![
        // Blocks of one type do not nest in Org: the first end line closes
        // the first quote, and the other lines are paragraph text, two
        // nodes each, so this stays smaller than the other inputs.
        "#+BEGIN_QUOTE\n".repeat(DEEP / 5) + &"#+END_QUOTE\n".repeat(DEEP / 5),
        "#+BEGIN_QUOTE\n- a\n  ".repeat(2000) + &"#+END_QUOTE\n".repeat(2000),
        "#+BEGIN_SRC pgn\n".repeat(DEEP / 10) + "#+END_SRC\n",
    ]);
}

#[test]
fn deep_markup_and_links() {
    survive(vec![
        "*/".repeat(DEEP / 2) + "a" + &"/*".repeat(DEEP / 2),
        "*".repeat(DEEP) + " a",
        "*a ".repeat(DEEP),
        "[[".repeat(DEEP),
        "[[a][".repeat(DEEP) + &"]]".repeat(DEEP),
        "a ".to_owned() + &"=a ".repeat(DEEP) + "=",
        "\\x{".repeat(DEEP),
    ]);
}

#[test]
fn a_one_megabyte_line() {
    survive(vec![
        "x".repeat(1 << 20),
        // Markup every hundred bytes or so: each piece is a graph node.
        "*some bold text* and /some italic text/, then [[https://example.com][a link]] \\star{} and plain words "
            .repeat((1 << 20) / 100),
        "- ".to_owned() + &"a".repeat(1 << 20),
    ]);
}

#[test]
fn nul_crlf_and_lone_cr() {
    let mixed = |text: &str| {
        text.replace('\n', "\r")
            .replacen('\r', "\r\n", 7)
            .replacen(' ', "\0", 9)
    };
    survive(vec![
        mixed(NOTES),
        mixed(MARKUP),
        NOTES.replace('\n', "\r\n"),
        MARKUP.replace('\n', "\r"),
        "\0\r\0\n\r\r\n \0 \r\n\n\r* \0\r- \0".to_owned(),
    ]);
}

#[test]
fn every_truncation_of_the_examples() {
    let inputs = [NOTES, MARKUP]
        .into_iter()
        .flat_map(|text| {
            (0..=text.len())
                .filter(|&end| text.is_char_boundary(end))
                .map(|end| text[..end].to_owned())
        })
        .collect();
    survive(inputs);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn arbitrary_org_survives(
        source in proptest::collection::vec(
            prop_oneof![
                Just("a"), Just(" "), Just("\t"), Just("\n"), Just("\r"), Just("\r\n"),
                Just("\0"), Just("*"), Just("/"), Just("_"), Just("+"), Just("="), Just("~"),
                Just("-"), Just("1."), Just("2)"), Just("[["), Just("]]"), Just("]["),
                Just("[@3]"), Just("\\\\"), Just("\\"), Just("\\star{}"), Just("\\x{41}"),
                Just("#+BEGIN_SRC pgn\n"), Just("#+END_SRC\n"), Just("#+BEGIN_QUOTE\n"),
                Just("#+END_QUOTE\n"), Just("#+begin_example\n"), Just("#+END_EXAMPLE\n"),
                Just("-----"), Just(":a:"), Just("TODO "), Just(","), Just("é"),
                Just("1. e4 e5"),
            ],
            0..512,
        )
        .prop_map(|pieces| pieces.concat())
    ) {
        survive(vec![source]);
    }
}
