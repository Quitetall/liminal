//! The language "Make a language" (docs/guide/make-a-language.md) builds,
//! from the page itself: the grammar its blocks show loads, and reads the
//! page's Calc file as the page says.

use liminal_ir::checked::Linkage;

const PAGE: &str = include_str!("../../../docs/guide/make-a-language.md");

/// The page's `text` block whose first line starts with `start`.
fn block(start: &str) -> String {
    let mut lines = PAGE.lines();
    while let Some(line) = lines.next() {
        if line == "```text" {
            let body: Vec<&str> = lines.by_ref().take_while(|l| *l != "```").collect();
            if body.first().is_some_and(|first| first.starts_with(start)) {
                return body.join("\n") + "\n";
            }
        }
    }
    panic!("the page has no block that starts `{start}`")
}

#[test]
fn the_language_the_guide_makes_reads_its_file() {
    // The function rule, then its template, which the page shows apart.
    let grammar = [
        block("language calc 1"),
        block("items _item"),
        block("  => (func"),
        block("expr = operators"),
        block("message unknown-function"),
    ]
    .concat();
    let grammar = match liminal_grammar::Grammar::load(&grammar) {
        Ok(grammar) => grammar,
        Err(problems) => panic!("{problems:?}\n{grammar}"),
    };
    let reading = grammar.read(&block("# Areas"));
    assert!(reading.diagnostics.is_empty(), "{:?}", reading.diagnostics);
    let exported: Vec<&str> = reading
        .checked
        .module
        .functions
        .iter()
        .filter(|f| f.linkage == Linkage::Export)
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(exported, ["area", "ring"]);
    let mistakes = grammar.read("def f(x) = x +\ndef g(y) = cube(y)\nexport def h(z = z\n");
    let messages: Vec<&str> = mistakes
        .diagnostics
        .iter()
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "expected a value, found the end of the line",
            "Calc has no function `cube`",
            "expected `,` or `)`, found `=`"
        ]
    );
}

#[test]
fn the_document_language_the_guide_makes_reads_its_file() {
    let grammar = block("language memo 1");
    let dialect = match liminal_grammar::intern(&grammar) {
        Ok(dialect) => dialect,
        Err(problems) => panic!("{problems:?}\n{grammar}"),
    };
    let parsed = liminal_dialect::Dialect::parse(dialect, &block("= Plans"));
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    assert_eq!(parsed.outline(), block("document 0..67"));
    // The record rules the page shows load in a grammar of their own.
    let records = [
        "language rec 1\ntoken space /[ \\t\\r\\n]+/ skip\ntoken word /[A-Za-z0-9_.]+/\nitems record\nbraced = \"{\" text:word* \"}\" -> $text\n",
        &block("record = "),
    ]
    .concat();
    if let Err(problems) = liminal_grammar::Grammar::load(&records) {
        panic!("{problems:?}\n{records}");
    }
}
