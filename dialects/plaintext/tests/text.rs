//! `text@1` through the graph: the round-trip law (emitting the graph of a
//! text gives its normal form, and emitting again changes nothing), the
//! HTML, the schema, and what a CommonMark document loses as text.

use liminal_commonmark::CommonMark;
use liminal_dialect::emit::{LossWhat, convert};
use liminal_dialect::schema::{check, check_kind_ids};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_plaintext::{Text, normalize};
use liminal_prose::PROSE;
use proptest::prelude::*;

const README: &str = include_str!("../../../examples/text/readme.txt");
const SITE_README: &str = include_str!("../../../examples/site/readme.txt");
const HELLO: &str = include_str!("../../../examples/commonmark/hello.md");

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&CommonMark);
    registry.register(&Text);
    registry.set_fallback(&Text);
    registry
}

/// The text `dialect` reads `source` as, written by `target`'s emitter,
/// with the losses as `kind what` lines.
fn emit(
    registry: &Registry,
    dialect: &'static dyn Dialect,
    source: &str,
    target: &dyn Dialect,
) -> (String, Vec<String>) {
    let resolved = pipeline::graph(registry, dialect, "input", source).expect("graph");
    let view = GraphView::new(&resolved.graph).expect("view");
    let document = view.documents().next().expect("one document");
    let (text, losses) = convert(registry, document, target).expect("an emitter");
    let losses = losses
        .into_iter()
        .map(|loss| match loss.what {
            LossWhat::Kind => loss.kind,
            LossWhat::Attribute(name) => format!("{}.{name}", loss.kind),
            LossWhat::Relation(name) => format!("{} -{name}->", loss.kind),
            LossWhat::Note(note) => format!("{}: {note}", loss.kind),
        })
        .collect();
    (text, losses)
}

/// Emitting the graph of `source` as text gives `normalize(source)`, with
/// nothing lost, and doing it again gives the same text.
fn law(registry: &Registry, source: &str) {
    let (once, losses) = emit(registry, &Text, source, &Text);
    assert_eq!(once, normalize(source), "{source:?}");
    assert!(losses.is_empty(), "{source:?}: {losses:?}");
    let (twice, losses) = emit(registry, &Text, &once, &Text);
    assert_eq!(twice, once, "{source:?}");
    assert!(losses.is_empty(), "{source:?}: {losses:?}");
    assert_eq!(Text.parse(source).canonical(), Some(once));
}

fn html(registry: &Registry, source: &str) -> String {
    let page = pipeline::html(registry, &Text, "input.txt", source).expect("html");
    assert!(page.unrendered.is_empty(), "{:?}", page.unrendered);
    page.html
}

#[test]
fn the_round_trip_law_holds_on_the_examples_and_edge_cases() {
    let registry = registry();
    for source in [
        README,
        SITE_README,
        HELLO,
        "",
        "\n",
        " \t\n\r\n\r",
        "a",
        "a\nb\n\nc\n",
        "a  \nb\t\n",
        "\n\n\na\n\n\n\nb\n\n\n",
        "a\r\nb\rc\r\n\r\nd",
        "\0\r\0\n\r\r\n \0 ",
        "  leading\n\tindent\n",
        "\u{feff}bom\n",
        "\u{a0}\n\u{a0}",
        "<p>&amp;</p>\n",
    ] {
        law(&registry, source);
    }
}

#[test]
fn paragraphs_render_as_p() {
    let registry = registry();
    assert_eq!(html(&registry, "a\nb\n\nc\n"), "<p>a\nb</p>\n<p>c</p>\n");
    assert_eq!(html(&registry, ""), "");
    assert_eq!(html(&registry, "\n\n  \n"), "");
    assert_eq!(
        html(&registry, "x < y & \"z\"\r\n\0\r\n\r\n  *q*  "),
        "<p>x &lt; y &amp; &quot;z&quot;\n\u{FFFD}</p>\n<p>  *q*</p>\n"
    );
}

/// The HTML is one `<p>` per block of the normal form, escaped.
#[test]
fn the_html_is_one_paragraph_per_block() {
    let registry = registry();
    for source in [README, SITE_README, HELLO, "a\r\nb\rc\0\n\n\nd  \n"] {
        let mut expected = String::new();
        for block in normalize(source).split("\n\n") {
            let block = block.trim_end_matches('\n');
            if block.is_empty() {
                continue;
            }
            expected.push_str("<p>");
            liminal_prose::escape_html(block, &mut expected);
            expected.push_str("</p>\n");
        }
        assert_eq!(html(&registry, source), expected, "{source:?}");
    }
}

#[test]
fn the_graph_follows_the_prose_schema() {
    let registry = registry();
    for source in [README, SITE_README, HELLO, "a\nb\n\nc", "\0\r\n"] {
        let resolved = pipeline::graph(&registry, &Text, "input.txt", source).unwrap();
        let view = GraphView::new(&resolved.graph).unwrap();
        assert_eq!(check(&view, &[&PROSE]), Vec::<String>::new());
    }
    assert_eq!(check_kind_ids(registry.schemas()), Ok(()));
}

#[test]
fn parsing_reports_nothing_and_outlines_the_lines() {
    let parsed = Text.parse("a \r\nb\n\nc");
    assert_eq!(parsed.diagnostics(), [] as [liminal_dialect::Diagnostic; 0]);
    assert_eq!(
        parsed.outline(),
        "document 0..8\n  \
         paragraph 0..5\n    \
         text 0..1 \"a\"\n    \
         soft-break 1..4\n    \
         text 4..5 \"b\"\n  \
         paragraph 7..8\n    \
         text 7..8 \"c\"\n"
    );
}

#[test]
fn commonmark_as_text_loses_headings_lists_and_links() {
    let registry = registry();
    let (text, losses) = emit(&registry, &CommonMark, HELLO, &Text);
    for lost in [
        "heading",
        "list",
        "item",
        "link",
        "emph",
        "strong",
        "block-quote",
        "code",
        "code-block",
        "image",
        "hard-break: a hard line break is written as a plain line break",
    ] {
        assert!(losses.iter().any(|loss| loss == lost), "{lost}: {losses:?}");
    }
    assert!(!losses.iter().any(|loss| loss.starts_with("paragraph")));
    assert_eq!(
        text,
        "Hello, Liminal\n\
         \n\
         This is CommonMark, compiled by Liminal. See the spec.\n\
         \n\
         A quote with code in it,\n\
         on two lines.\n\
         \n\
         First\n\
         \n\
         Second\n\
         \n\
         nested bullet\n\
         \n\
         another\n\
         \n\
         fn main() {\n    \
         println!(\"hello\");\n\
         }\n\
         \n\
         Setext heading\n\
         \n\
         A line with a hard break\n\
         and an image: alt text\n"
    );
    // The text it writes is text in normal form, so reading it back as
    // text and writing it again changes nothing.
    let (again, losses) = emit(&registry, &Text, &text, &Text);
    assert_eq!(again, text);
    assert_eq!(losses, [] as [String; 0]);
}

#[test]
fn a_text_graph_is_paragraphs_of_lines_and_breaks() {
    let registry = registry();
    let resolved = pipeline::graph(&registry, &Text, "input.txt", "a\nb\n\nc").unwrap();
    let view = GraphView::new(&resolved.graph).unwrap();
    let document = view.documents().next().unwrap();
    let kinds: Vec<&str> = document
        .children()
        .map(liminal_dialect::view::NodeRef::kind)
        .collect();
    assert_eq!(kinds, ["paragraph", "paragraph"]);
    let first: Vec<&str> = document
        .children()
        .next()
        .unwrap()
        .children()
        .map(liminal_dialect::view::NodeRef::kind)
        .collect();
    assert_eq!(first, ["literal", "soft-break", "literal"]);
}

/// The notes `losses` reports, without the kind losses.
fn notes(losses: &[String]) -> Vec<&str> {
    losses
        .iter()
        .filter(|loss| loss.contains(": "))
        .map(String::as_str)
        .collect()
}

#[test]
fn literal_text_that_does_not_read_back_is_reported() {
    let registry = registry();
    // A blank line inside a literal reads back as a paragraph break.
    let (text, losses) = emit(&registry, &CommonMark, "e&#10;&#10;f", &Text);
    assert_eq!(text, "e\n\nf\n");
    assert_eq!(
        notes(&losses),
        ["literal: a line ending inside a literal is written as a line break"]
    );
    // A lone CR inside a literal reads back as a line break.
    let (text, losses) = emit(&registry, &CommonMark, "c&#13;d", &Text);
    assert_eq!(text, "c\nd\n");
    assert_eq!(
        notes(&losses),
        ["literal: a line ending inside a literal is written as a line break"]
    );
    // A space that ends a line, before a soft break or at the end of the
    // paragraph, is dropped.
    for source in ["a&#32;&#32;\nb", "a\nb&#32;", "a&#9;"] {
        let (_, losses) = emit(&registry, &CommonMark, source, &Text);
        assert_eq!(
            notes(&losses),
            ["literal: spaces and tabs at the end of a line are dropped"],
            "{source:?}"
        );
    }
}

#[test]
fn literals_that_read_back_report_nothing() {
    let registry = registry();
    for source in ["a &amp; b\nc", "a&#32;b", "&#32; a\nb", "a\\\nb"] {
        let (_, losses) = emit(&registry, &CommonMark, source, &Text);
        assert!(
            losses
                .iter()
                .all(|loss| !loss.starts_with("literal") && !loss.starts_with("soft-break")),
            "{source:?}: {losses:?}"
        );
    }
}

fn texty() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            Just("a"),
            Just("b c"),
            Just(" "),
            Just("\t"),
            Just("\n"),
            Just("\r"),
            Just("\r\n"),
            Just("\0"),
            Just("*"),
            Just("<&>"),
            Just("\u{a0}"),
            Just("é"),
            Just("\u{feff}"),
        ],
        0..512,
    )
    .prop_map(|pieces| pieces.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn the_law_holds_on_arbitrary_text(source in texty()) {
        let registry = registry();
        law(&registry, &source);
        prop_assert_eq!(html(&registry, &source), html(&registry, &source));
    }

    #[test]
    fn the_law_holds_on_arbitrary_strings(source in "\\PC{0,256}") {
        let registry = registry();
        law(&registry, &source);
    }
}

/// A node of a kind text cannot carry and `prose@1` does not have, such as
/// a data value, is written as a block: its text is a paragraph of its own,
/// as CommonMark writes it, not run into its neighbours'.
#[test]
fn data_values_are_written_as_paragraphs() {
    let mut registry = registry();
    registry.register(&liminal_data::Csv);
    registry.register(&liminal_data::Json);
    let csv = "name,city\nAlice,Paris\nBob,Rome\n";
    let (text, mut losses) = emit(&registry, &liminal_data::Csv, csv, &Text);
    assert_eq!(text, "Alice\n\nParis\n\nBob\n\nRome\n");
    losses.sort();
    losses.dedup();
    assert_eq!(
        losses,
        ["data.array", "data.member", "data.object", "data.string"]
    );
    let (commonmark, _) = emit(&registry, &liminal_data::Csv, csv, &CommonMark);
    assert_eq!(commonmark, "Alice\n\nParis\n\nBob\n\nRome\n");
    for (json, expected) in [
        (r#"{"a":"x","b":"y"}"#, "x\n\ny\n"),
        (r#"{"a": "x", "b": ["y", "z"]}"#, "x\n\ny\n\nz\n"),
        (r#"["x"]"#, "x\n"),
    ] {
        let (text, losses) = emit(&registry, &liminal_data::Json, json, &Text);
        assert_eq!(text, expected, "{json}");
        assert!(!losses.is_empty(), "{json}");
    }
}

/// Emphasis, strong emphasis, links and images stay inside their
/// paragraph, written as their text.
#[test]
fn inline_prose_stays_in_its_paragraph() {
    let registry = registry();
    let (text, _) = emit(
        &registry,
        &CommonMark,
        "a *b* **c** [d](e) ![f](g) `h` <i>j</i>\n\nPara two.\n",
        &Text,
    );
    assert_eq!(text, "a b c d f h <i>j</i>\n\nPara two.\n");
    let (text, losses) = emit(&registry, &CommonMark, "Para one.\n\nPara two.\n", &Text);
    assert_eq!(text, "Para one.\n\nPara two.\n");
    assert!(losses.is_empty(), "{losses:?}");
}

/// A CommonMark paragraph of a lone form feed has no text, so the text
/// output has nothing to write for it: that is a loss.
#[test]
fn an_empty_paragraph_is_reported() {
    let registry = registry();
    for source in ["a\n\n\x0c\n\nb\n", "a\n\n\x0b\n\nb\n"] {
        let (text, losses) = emit(&registry, &CommonMark, source, &Text);
        assert_eq!(text, "a\n\nb\n", "{source:?}");
        assert_eq!(
            losses,
            ["paragraph: an empty paragraph cannot be written in plain text"],
            "{source:?}"
        );
    }
}
