//! BibTeX (`bibtex@1`), a grammar file `lim` carries: each entry is a
//! record whose id is its key, its values read as BibTeX reads them, and a
//! file is written back as it was read.

use liminal_dialect::emit::convert;
use liminal_dialect::view::GraphView;
use liminal_dialect::{Code, Dialect, Registry, pipeline};

const REFERENCES: &str = include_str!("../../../examples/paper/references.bib");

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(liminal_grammar::bibtex());
    registry
}

/// The outline of `source`, which has no problem.
fn outline(source: &str) -> String {
    let parsed = liminal_grammar::bibtex().parse(source);
    assert!(
        parsed.diagnostics().is_empty(),
        "{source:?}: {:?}",
        parsed.diagnostics()
    );
    parsed.outline()
}

/// `source` written back through its graph, with what was lost.
fn written_back(source: &str) -> (String, usize) {
    let bibtex = liminal_grammar::bibtex();
    let registry = registry();
    let resolved = pipeline::graph(&registry, bibtex, "refs.bib", source).expect("graph");
    let view = GraphView::new(&resolved.graph).expect("view");
    let document = view.documents().next().expect("a document");
    let (text, losses) = convert(&registry, document, bibtex).expect("an emitter");
    (text, losses.len())
}

#[test]
fn bibtex_is_a_language_lim_carries() {
    let bibtex = liminal_grammar::bibtex();
    assert_eq!(bibtex.id(), "bibtex@1");
    assert_eq!(bibtex.extensions(), ["bib"]);
}

#[test]
fn entries_are_records_with_their_keys_as_ids() {
    assert_eq!(
        outline(REFERENCES),
        r#"document 0..718
  bibtex.comment 0..63
  bibtex.text 63..64
  bibtex.string name="mit" 64..91
  bibtex.text 91..92
  bibtex.entry id="knuth84" class=["book"] attr.author="Donald E. Knuth" attr.publisher="Addison-Wesley" attr.title="The {\\TeX}book" attr.year="1984" 92..226
  bibtex.text 226..227
  bibtex.entry id="shannon48" class=["article"] attr.author="Claude E. Shannon" attr.journal="Bell System Technical Journal" attr.month="July" attr.number="3" attr.pages="379--423" attr.title="A Mathematical Theory of Communication" attr.volume="27" attr.year="1948" 227..471
  bibtex.text 471..472
  bibtex.entry id="sicp" class=["book"] attr.address="Cambridge, Massachusetts" attr.author="Harold Abelson and Gerald Jay Sussman" attr.edition="Second" attr.publisher="MIT Press" attr.title="Structure and Interpretation of Computer Programs" attr.year="1996" 472..718
"#
    );
}

#[test]
fn values_are_read_as_bibtex_reads_them() {
    // Strings, `#`, months and numbers; white space made one space, none
    // at the ends; braces inside a value kept; an empty value.
    let file = "@string{ieee = \"IEEE\"}\n@misc{k, publisher = ieee # { Press}, month = jan, number = 7,\n  title = {  A {Long}\n    Title }, edition = \"\", note = {{NASA}}}\n";
    assert_eq!(
        outline(file),
        r#"document 0..152
  bibtex.string name="ieee" 0..23
  bibtex.entry id="k" class=["misc"] attr.edition="" attr.month="January" attr.note="{NASA}" attr.number="7" attr.publisher="IEEE Press" attr.title="A {Long} Title" 23..152
"#
    );
}

#[test]
fn keywords_types_and_fields_are_read_in_any_case() {
    let file = "@BOOK{K, Title = {x}, YEAR = 2000}\n@String{s = {y}}\n@Comment{nothing here}\n@misc(p, note = s)\n";
    assert_eq!(
        outline(file),
        r#"document 0..94
  bibtex.entry id="K" class=["book"] attr.title="x" attr.year="2000" 0..35
  bibtex.string name="s" 35..52
  bibtex.comment 52..75
  bibtex.entry id="p" class=["misc"] attr.note="y" 75..94
"#
    );
}

#[test]
fn a_bibliography_is_written_back_as_it_was_read() {
    for file in [
        REFERENCES,
        "@BOOK{K, Title = {x}, YEAR = 2000}\n@String{s = {y}}\n@Comment{nothing here}\n@misc(p, note = s)\n",
        "  leading text\n@misc{k,\ttitle = {  spaced \n out }\n}\ntrailing",
    ] {
        assert_eq!(written_back(file), (file.to_owned(), 0));
    }
}

#[test]
fn problems_are_reported_where_they_are_and_reading_goes_on() {
    let file =
        "@book{a, title = nope}\n@book{b c}\n@misc{c, t = {unclosed}\n@misc{d, t = {fine}}\n";
    let parsed = liminal_grammar::bibtex().parse(file);
    let diagnostics = parsed.diagnostics();
    let problems: Vec<(Code, &str, &str)> = diagnostics
        .iter()
        .map(|d| (d.code, &file[d.range.clone()], d.message.as_str()))
        .collect();
    assert_eq!(
        problems,
        [
            (
                Code::CodeCheck,
                "nope",
                "`nope` is not defined: write it in braces, or define it with `@string`"
            ),
            (Code::CodeSyntax, "c", "expected `,` or `}`, found `c`"),
            (Code::CodeSyntax, "@", "expected `,` or `}`, found `@`"),
        ]
    );
    assert_eq!(
        parsed.outline(),
        r#"document 0..79
  bibtex.entry id="a" class=["book"] attr.title="nope" 0..23
  bibtex.unparsed 23..34
  bibtex.unparsed 34..58
  bibtex.entry id="d" class=["misc"] attr.t="fine" 58..79
"#
    );
    // What did not read is kept, and written back.
    assert_eq!(written_back(file).0, file);
}

#[test]
fn an_entry_renders_with_its_key_as_its_id_and_blank_lines_show_nothing() {
    let bibtex = liminal_grammar::bibtex();
    let page = pipeline::html(&registry(), bibtex, "refs.bib", REFERENCES).expect("html");
    assert!(page.unrendered.is_empty(), "{:?}", page.unrendered);
    let html = page.html;
    assert!(
        html.contains("<pre id=\"knuth84\" class=\"bibtex book\" data-author=\"Donald E. Knuth\""),
        "{html}"
    );
    assert!(
        html.contains("<pre id=\"shannon48\" class=\"bibtex article\""),
        "{html}"
    );
    assert!(
        html.contains("<pre id=\"sicp\" class=\"bibtex book\""),
        "{html}"
    );
    // Three entries, the comment and the string: no block for the blank
    // lines between them.
    assert_eq!(html.matches("<pre").count(), 5, "{html}");
}
