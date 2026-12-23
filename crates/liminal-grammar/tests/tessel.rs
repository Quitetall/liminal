//! Tessel, as a grammar file: it loads, and reads programs as Tessel does.

use liminal_grammar::{Grammar, ItemKind};

const TESSEL: &str = include_str!("../../../dialects/tessel/tessel.grammar");

const SAMPLE: &str = "-- numbers\nextern fn sq(x)\n\nfn gcd(a, b) = if b == 0 then a else gcd(b, a % b)\n\nexport fn collatz(n) {\n  let steps = 0\n  while n != 1 {\n    n = if n % 2 == 0 then n / 2 else 3 * n + 1\n    steps = steps + 1\n  }\n  steps\n}\n\nfn main() {\n  for i in 1..4 { i |> sq |> print }\n  assert(gcd(12, 18) == 6)\n  0\n}\n";

fn tessel() -> Grammar {
    match Grammar::load(TESSEL) {
        Ok(grammar) => grammar,
        Err(problems) => {
            let shown: Vec<String> = problems
                .iter()
                .map(|p| {
                    let line = 1 + TESSEL[..p.span.start.min(TESSEL.len())]
                        .matches('\n')
                        .count();
                    format!("line {line}: {}", p.message)
                })
                .collect();
            panic!("tessel.grammar does not load:\n{}", shown.join("\n"));
        }
    }
}

#[test]
fn the_grammar_loads() {
    let grammar = tessel();
    assert_eq!(grammar.id(), "tessel@1");
}

#[test]
fn a_program_reads_without_problems() {
    let reading = tessel().read(SAMPLE);
    assert_eq!(reading.diagnostics, Vec::new());
    let kinds: Vec<String> = reading
        .items
        .iter()
        .map(|item| match &item.kind {
            ItemKind::Rule(_) => item
                .attributes
                .iter()
                .find(|(n, _)| n == "name")
                .map_or_else(String::new, |(_, v)| format!("{v:?}")),
            ItemKind::Text => "text".to_owned(),
            ItemKind::Unparsed => "unparsed".to_owned(),
        })
        .collect();
    assert_eq!(kinds.len(), 8, "{kinds:?}");
    assert_eq!(reading.checked.problems, Vec::new());
}

fn messages(source: &str) -> Vec<String> {
    tessel()
        .read(source)
        .diagnostics
        .into_iter()
        .map(|d| d.message)
        .collect()
}

#[test]
fn the_items_hold_all_the_text() {
    let grammar = tessel();
    for source in [
        SAMPLE,
        "",
        "fn",
        "fn f() = (\n",
        "\u{feff}fn f() = 1",
        "x\r\nfn g() = 2\r\n",
        "-- only a comment",
        "\n\n\nfn f() = 1\n\n",
    ] {
        let reading = grammar.read(source);
        let mut at = liminal_dialect::text_start(source);
        for item in &reading.items {
            assert_eq!(item.span.start, at, "{source:?}: {:?}", reading.items);
            at = item.span.end;
        }
        assert_eq!(at, source.len(), "{source:?}: {:?}", reading.items);
    }
}

#[test]
fn mistakes_are_diagnostics() {
    let cases = [
        ("fn f() = g(1)\n", "no function `g`"),
        ("fn f(x) = y\n", "`y` is not a variable here"),
        ("fn f(x) = f()\n", "`f` takes 1 value, and is given 0"),
        ("fn f() = if 1 then 2\n", "an `if` needs an `else`"),
        ("fn f() = 1\nfn f() = 2\n", "`f` is defined twice"),
        (
            "fn f() = 99999999999999999999\n",
            "is not a number Tessel has",
        ),
        ("fn f() = 1 $ 2\n", "`$` has no meaning in Tessel"),
        ("export fn int() = 1\n", "a word C reserves"),
    ];
    for (source, expected) in cases {
        let found = messages(source);
        assert!(
            found.iter().any(|m| m.contains(expected)),
            "{source:?}: {found:?}"
        );
    }
}

/// A node holds a NUL as U+FFFD, so a file with one does not read back
/// byte for byte: every NUL is a diagnostic, in a comment too.
#[test]
fn a_nul_is_a_diagnostic_wherever_it_is() {
    for (source, at) in [("-- a\0b\n", 4), ("fn f() = 1\0\n", 10), ("\0", 0)] {
        let found: Vec<_> = tessel()
            .read(source)
            .diagnostics
            .into_iter()
            .map(|d| (d.range, d.message))
            .collect();
        assert!(
            found.iter().any(|(range, _)| *range == (at..at + 1)),
            "{source:?}: {found:?}"
        );
    }
}

#[test]
fn one_mistake_does_not_hide_the_next_function() {
    let reading = tessel().read("fn broken( = 1\nfn fine() = 2\n");
    assert_eq!(reading.diagnostics.len(), 1, "{:?}", reading.diagnostics);
    assert!(reading.items.iter().any(|item| {
        item.attributes
            .iter()
            .any(|(n, v)| n == "name" && *v == liminal_dialect::HirValue::String("fine".to_owned()))
    }));
}

#[test]
fn deep_nesting_is_refused_not_a_stack_overflow() {
    let grammar = tessel();
    let deep = format!("fn f() = {}1{}\n", "(".repeat(100_000), ")".repeat(100_000));
    let found = std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn_scoped(scope, || grammar.read(&deep).diagnostics)
            .expect("spawn")
            .join()
            .expect("no stack overflow")
    });
    assert!(
        found.iter().any(|d| d.message.contains("nesting")),
        "{found:?}"
    );
}

#[test]
fn long_chains_are_refused_not_a_stack_overflow() {
    let grammar = tessel();
    for deep in [
        format!("fn f() = 1{}\n", " + 1".repeat(200_000)),
        format!("fn f(x) = x{}\n", " |> f".repeat(200_000)),
        format!("fn f() = {}0\n", "if 1 then 1 else ".repeat(200_000)),
    ] {
        let found = std::thread::scope(|scope| {
            std::thread::Builder::new()
                .stack_size(1 << 20)
                .spawn_scoped(scope, || grammar.read(&deep).diagnostics)
                .expect("spawn")
                .join()
                .expect("no stack overflow")
        });
        assert!(
            found.iter().any(|d| d.message.contains("nesting")),
            "{}: {found:?}",
            &deep[..30]
        );
    }
}

#[test]
fn nesting_within_the_limit_reads() {
    let grammar = tessel();
    let source = format!("fn f() = {}1{}\n", "(".repeat(120), ")".repeat(120));
    let chain = format!("fn g() = 1{}\n", " + 1".repeat(300));
    for text in [source, chain] {
        let found = std::thread::scope(|scope| {
            std::thread::Builder::new()
                .stack_size(1 << 20)
                .spawn_scoped(scope, || grammar.read(&text).diagnostics)
                .expect("spawn")
                .join()
                .expect("no stack overflow")
        });
        assert_eq!(found, Vec::new());
    }
}
