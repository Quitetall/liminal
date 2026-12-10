//! Hostile input through the whole data pipeline: parse, outline, lower,
//! resolve, view, HTML and emit, on a 1 MiB stack as on a Windows main
//! thread. Each input goes through both dialects; it must not panic, must
//! give the same output twice, and must keep its diagnostic ranges inside
//! the source.

use std::fmt::Write as _;

use liminal_data::{Csv, Json};
use liminal_dialect::emit::convert;
use liminal_dialect::html::{Links, render_document};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_id::ContentHash;
use proptest::prelude::*;

const PEOPLE_CSV: &str = include_str!("../../../examples/data/people.csv");
const PEOPLE_JSON: &str = include_str!("../../../examples/data/people.json");

const STACK: usize = 1 << 20;

/// How many cells or elements the wide inputs make. Every one is a graph
/// node, so these are smaller than the deep inputs.
const WIDE: usize = 10_000;

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&Json);
    registry.register(&Csv);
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
    assert!(rendered.unrendered.is_empty(), "{:?}", rendered.unrendered);
    out.push_str(&rendered.html);
    for target in [&Json as &dyn Dialect, &Csv] {
        let (emitted, losses) = convert(registry, document, target).expect("data emits");
        out.push_str(&emitted);
        let _ = writeln!(out, "{losses:?}");
    }
    out
}

/// Run every input through both dialects twice on a 1 MiB thread.
fn survive(inputs: Vec<String>) {
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            let registry = registry();
            for text in &inputs {
                for dialect in [&Json as &'static dyn Dialect, &Csv] {
                    let first = run(&registry, dialect, text);
                    let second = run(&registry, dialect, text);
                    assert!(first == second, "two runs differ for {}", dialect.id());
                }
            }
        })
        .expect("spawn")
        .join()
        .expect("the pipeline survives");
}

#[test]
fn deep_nesting() {
    survive(vec![
        "[".repeat(100_000),
        "{".repeat(100_000),
        "[".repeat(100_000) + &"]".repeat(100_000),
        "{\"a\":".repeat(100_000),
        "{\"a\":[".repeat(50_000) + &"]}".repeat(50_000),
        "[{".repeat(50_000),
        "[\"".repeat(100_000),
        // Each closer beyond the first 128 is text after the value.
        "[".repeat(100) + &"]".repeat(WIDE),
    ]);
}

#[test]
fn deep_nesting_is_read_as_text_once() {
    let nesting = |text: &str| {
        Json.parse(text)
            .diagnostics()
            .into_iter()
            .filter(|d| d.message == liminal_dialect::limits::NESTING_MESSAGE)
            .count()
    };
    assert_eq!(nesting(&("[".repeat(100_000) + &"]".repeat(100_000))), 1);
    assert_eq!(
        nesting(&("{\"a\":".repeat(50_000) + "1" + &"}".repeat(50_000))),
        1
    );
    // Unclosed, the 128 open arrays are reported first, and the cap keeps
    // the first problems in source order.
    assert_eq!(nesting(&"[".repeat(100_000)), 0);
}

#[test]
fn an_unterminated_quote_a_megabyte_long() {
    survive(vec![
        format!("a,b\n\"{}", "x,\n".repeat(1 << 18)),
        format!("\"{}", "x".repeat(1 << 20)),
        format!("[\"{}", "\\\"".repeat(1 << 19)),
    ]);
}

#[test]
fn a_ten_megabyte_string() {
    let long = "x".repeat(10 << 20);
    survive(vec![
        format!("\"{long}\""),
        format!("{{\"k\": \"{long}\"}}"),
        format!("k\n\"{long}\"\n"),
        long,
    ]);
}

#[test]
fn a_megabyte_line_and_wide_rows() {
    survive(vec![
        ",".repeat(1 << 20),
        "@".repeat(1 << 20),
        format!("{}\n{}\n", ",".repeat(WIDE), ",".repeat(WIDE)),
        format!("[{}]", "1,".repeat(WIDE) + "1"),
        format!("{{{}}}", "\"k\":1,".repeat(WIDE) + "\"k\":1"),
        ",".repeat(WIDE),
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
        mixed(PEOPLE_CSV),
        mixed(PEOPLE_JSON),
        PEOPLE_CSV.replace('\n', "\r\n"),
        PEOPLE_JSON.replace('\n', "\r"),
        "\0\r\0\n\r\r\n\"\0\",\0\r\n{\"\0\":\0}\r[\r\n]".to_owned(),
    ]);
}

#[test]
fn every_truncation_of_the_examples() {
    let mut inputs = Vec::new();
    for example in [PEOPLE_CSV, PEOPLE_JSON] {
        for (at, _) in example.char_indices() {
            inputs.push(example[..at].to_owned());
        }
    }
    survive(inputs);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Text from JSON's own alphabet does not panic and gives the same
    /// output twice.
    #[test]
    fn json_soup(text in "([\\[\\]{},:\"\\\\/ \n\r\t0-9.eE+-]|true|false|null|uD800|u00e9|a|é|\u{0}){0,400}") {
        survive(vec![text]);
    }

    /// Text from CSV's own alphabet does not panic and gives the same
    /// output twice.
    #[test]
    fn csv_soup(text in "[,\"\r\n a1é\u{0}]{0,2048}") {
        survive(vec![text]);
    }
}
