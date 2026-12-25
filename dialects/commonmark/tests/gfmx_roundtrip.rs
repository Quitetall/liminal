//! `gfmx@1` written from the graph reads back to the same HTML (track
//! `emit` of `docs/design/superset-plan.md`, section 8).
//!
//! For every example of the vendored data, each read as `gfmx@1` (the GFM
//! spec and extension tests, the CommonMark 0.31.2 examples, the
//! commonmark-extensions 0.2.8 examples of the superset's extensions and
//! the superset's own cases), with G the graph of a text and `emit` the
//! superset's emitter:
//! - the conversion loses nothing: coverage and the emitter report nothing,
//!   but for the examples pinned in [`LOSSY`];
//! - `html(G(emit(G(md)))) == html(G(md))`;
//! - `emit(G(emit(G(md)))) == emit(G(md))`.
//!
//! Property tests check the same for generated text, and that author
//! attributes over arbitrary strings, and divs holding lines of colons,
//! read back as written or are reported.
//!
//! The data files are vendored from cmark-gfm 0.29.0.gfm.14, the
//! CommonMark 0.31.2 specification and commonmark-extensions 0.2.8; see
//! `THIRD_PARTY_NOTICES.md`.

use liminal_commonmark::{AlertKind, Attributes, Cite, CommonMark, Gfm, Gfmx, Kind, Node};
use liminal_dialect::emit::{Loss, LossWhat, convert};
use liminal_dialect::html::{Links, render_document};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_id::ContentHash;
use proptest::prelude::*;
use proptest::test_runner::RngSeed;
use serde::Deserialize;

#[derive(Deserialize)]
struct Example {
    #[serde(alias = "example")]
    number: u32,
    markdown: String,
    #[serde(default, alias = "section")]
    file: String,
}

fn examples(json: &str) -> Vec<Example> {
    serde_json::from_str(json).expect("the examples parse")
}

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&CommonMark);
    registry.register(&Gfm);
    registry.register(&Gfmx);
    registry
}

/// `markdown` read as `gfmx@1`, through the graph and back out as
/// `gfmx@1`, with every loss `convert` reports.
/// Whether `markdown` is read exactly as written: its parse says nothing,
/// such as that it leaves out a footnote definition. Only such text is
/// owed a read-back, as `lim fmt` and `lim convert` decide.
fn read_as_written(dialect: &dyn Dialect, markdown: &str) -> bool {
    dialect.parse(markdown).diagnostics().is_empty()
}

fn emit(registry: &Registry, markdown: &str) -> (String, Vec<Loss>) {
    let resolved = pipeline::graph(registry, &Gfmx, "example.md", markdown)
        .unwrap_or_else(|error| panic!("{error} for {markdown:?}"));
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let document = view.documents().next().expect("one document");
    convert(registry, document, &Gfmx).expect("gfmx has an emitter")
}

fn html(registry: &Registry, markdown: &str) -> String {
    pipeline::html(registry, &Gfmx, "example.md", markdown)
        .unwrap_or_else(|error| panic!("{error} for {markdown:?}"))
        .html
}

/// What goes wrong when `markdown` is written as `gfmx@1` and read back.
/// Losses are a problem unless `lossy`.
fn problems(registry: &Registry, markdown: &str, lossy: bool) -> Vec<String> {
    let (once, losses) = emit(registry, markdown);
    let mut problems = Vec::new();
    if !losses.is_empty() && !lossy {
        problems.push(format!("losses {:?}", notes(&losses)));
    }
    if losses.is_empty() && lossy {
        problems.push("pinned as lossy, but nothing is lost".to_owned());
    }
    if !lossy {
        let expected = html(registry, markdown);
        let reread = html(registry, &once);
        if reread != expected {
            problems.push(format!(
                "html\n--- expected\n{expected:?}\n--- actual\n{reread:?}"
            ));
        }
    }
    let (twice, _) = emit(registry, &once);
    if twice != once {
        problems.push(format!(
            "not idempotent\n--- once\n{once:?}\n--- twice\n{twice:?}"
        ));
    }
    if !problems.is_empty() {
        problems.insert(0, format!("--- emitted\n{once:?}"));
    }
    problems
}

/// `(file or section, example)` of the examples whose conversion reports
/// a loss, each for its reason.
const LOSSY: &[(&str, u32)] = &[];

fn check_all(name: &str, examples: &[Example], expected_count: usize) {
    assert_eq!(examples.len(), expected_count, "{name}");
    let registry = registry();
    let mut failed = Vec::new();
    let mut details = Vec::new();
    for example in examples {
        let lossy = LOSSY.contains(&(example.file.as_str(), example.number));
        let found = problems(&registry, &example.markdown, lossy);
        if !found.is_empty() {
            failed.push((example.file.clone(), example.number));
            details.push(format!(
                "{name} {} example {}\n--- markdown\n{:?}\n{}\n",
                example.file,
                example.number,
                example.markdown,
                found.join("\n")
            ));
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {} {name} examples failed: {failed:?}\n\n{}",
        failed.len(),
        examples.len(),
        details.join("\n")
    );
}

#[test]
fn every_gfm_spec_example_reads_back_from_its_emitted_text() {
    check_all(
        "GFM spec",
        &examples(include_str!("data/gfm-spec-0.29.json")),
        672,
    );
}

#[test]
fn every_extension_example_reads_back_from_its_emitted_text() {
    check_all(
        "extensions.txt",
        &examples(include_str!("data/gfm-extensions-0.29.json")),
        30,
    );
}

#[test]
fn every_commonmark_example_reads_back_from_its_emitted_text() {
    check_all(
        "CommonMark 0.31.2",
        &examples(include_str!("data/spec-0.31.2.json")),
        652,
    );
}

#[test]
fn every_upstream_superset_example_reads_back_from_its_emitted_text() {
    check_all(
        "commonmark-extensions 0.2.8",
        &examples(include_str!("data/gfmx-cmx-0.2.8.json")),
        90,
    );
}

#[test]
fn every_superset_case_reads_back_from_its_emitted_text() {
    check_all(
        "gfmx cases",
        &examples(include_str!("data/gfmx-cases.json")),
        51,
    );
}

/// A block indented after a definition list, as raw HTML keeps its
/// indent, stays after it: the definitions are offset further than the
/// block is indented, or it would be read into the last of them.
#[test]
fn a_block_indented_after_definitions_stays_after_them() {
    let registry = registry();
    for markdown in ["<\n ~ <\n  <p\n", "Term\n  : Def\n\n  <div>\n"] {
        let problems = problems(&registry, markdown, false);
        assert!(problems.is_empty(), "{markdown:?}: {problems:#?}");
    }
}

/// In a tight item, text after a list that ends in a paragraph would be
/// read into that paragraph: the blank line written between them is
/// reported (found by fuzzing, from an attribute line that attaches to
/// nothing). Like the other blank lines written in a tight item, it makes
/// the list loose, so a second write, of a loose list, differs; only a
/// lossless write is owed a fixed point. A list that ends in a closed
/// block takes nothing in.
#[test]
fn text_after_a_list_ending_in_a_paragraph_is_reported() {
    let registry = registry();
    let markdown = "- b\n  - c\n  {.a}\n";
    let (once, losses) = emit(&registry, markdown);
    assert_eq!(once, "- b\n  - c\n\n  \\{.a}\n");
    assert!(
        notes(&losses)
            .iter()
            .any(|note| note.contains("is not read into its last one")),
        "{:?}",
        notes(&losses)
    );
    let fenced = "- a\n  - b\n    ```\n    code\n    ```\n  c\n";
    let found = problems(&registry, fenced, false);
    assert!(found.is_empty(), "{fenced:?}: {found:#?}");
    assert_eq!(emit(&registry, fenced).0, fenced);
}

// Graphs lowered from hand-built trees, for the emitter's text.

fn node(kind: Kind, children: Vec<Node>) -> Node {
    Node::new(kind, 0..0, children)
}

fn words(value: &str) -> Node {
    node(Kind::Text(value.to_owned()), Vec::new())
}

fn paragraph(children: Vec<Node>) -> Node {
    node(Kind::Paragraph, children)
}

fn attributes(id: Option<&str>, classes: &[&str], pairs: &[(&str, &str)]) -> Attributes {
    Attributes {
        id: id.map(str::to_owned),
        classes: classes.iter().map(|&class| class.to_owned()).collect(),
        pairs: pairs
            .iter()
            .map(|&(key, value)| (key.to_owned(), value.to_owned()))
            .collect(),
        specs: Vec::new(),
    }
}

fn with(mut node: Node, attrs: Attributes) -> Node {
    node.attrs = Some(Box::new(attrs));
    node
}

fn math(display: bool, tex: &str) -> Node {
    node(
        Kind::Math {
            display,
            tex: tex.to_owned(),
        },
        Vec::new(),
    )
}

/// A tree written as text, its HTML and every loss: the tree is lowered,
/// resolved, rendered and converted to `to`.
fn written(tree: &Node, to: &'static dyn Dialect) -> (String, String, Vec<Loss>) {
    let registry = registry();
    let name = "example.md";
    let basis = pipeline::source_basis(name, b"");
    let hir = liminal_commonmark::lower_gfm(tree, basis, 0).expect("the tree lowers");
    let workspace = pipeline::workspace_basis([(name, ContentHash::of(b""))]);
    let resolved = pipeline::resolve(&Gfmx, name, &hir, &workspace).expect("the tree resolves");
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let document = view.documents().next().expect("one document");
    let html = render_document(&registry, document, Links::Verbatim).html;
    let (text, losses) = convert(&registry, document, to).expect("an emitter");
    (text, html, losses)
}

fn notes(losses: &[Loss]) -> Vec<String> {
    losses
        .iter()
        .map(|loss| match &loss.what {
            LossWhat::Note(note) => format!("{}: {note}", loss.kind),
            other => format!("{}: {other:?}", loss.kind),
        })
        .collect()
}

/// `tree` written as `gfmx@1`: the text, with no loss.
fn gfmx(tree: &Node) -> String {
    let (text, _, losses) = written(tree, &Gfmx);
    assert!(losses.is_empty(), "{:?}\n{text}", notes(&losses));
    text
}

/// `tree` written as `gfmx@1` reads back to the HTML the tree renders,
/// with no loss, and writing that again gives the same text.
fn assert_reads_back(tree: &Node) -> String {
    let registry = registry();
    let (text, expected, losses) = written(tree, &Gfmx);
    assert!(losses.is_empty(), "{:?}\n{text}", notes(&losses));
    assert_eq!(html(&registry, &text), expected, "read back from {text:?}");
    let (twice, _) = emit(&registry, &text);
    assert_eq!(twice, text, "emitted twice");
    text
}

fn document(children: Vec<Node>) -> Node {
    node(Kind::Document, children)
}

#[test]
fn attributes_are_written_where_they_read_back() {
    let heading = with(
        node(Kind::Heading { level: 2 }, vec![words("Choice")]),
        attributes(Some("db-choice"), &["decision"], &[("status", "accepted")]),
    );
    let code = with(
        node(
            Kind::CodeBlock {
                info: "rust".to_owned(),
                literal: "fn main() {}\n".to_owned(),
                fenced: true,
                lines: Vec::new(),
            },
            Vec::new(),
        ),
        attributes(Some("main"), &["numbered"], &[]),
    );
    let link = with(
        node(
            Kind::Link {
                destination: "/a".to_owned(),
                title: String::new(),
            },
            vec![words("a")],
        ),
        attributes(None, &["external"], &[]),
    );
    let span = with(
        node(Kind::Span, vec![words("Brian")]),
        attributes(None, &["person"], &[("role", "owner")]),
    );
    let tree = document(vec![heading, code, paragraph(vec![link, words(" "), span])]);
    let text = assert_reads_back(&tree);
    assert_eq!(
        text,
        "## Choice {#db-choice .decision status=\"accepted\"}\n\n\
         ```rust {#main .numbered}\nfn main() {}\n```\n\n\
         [a](/a){.external} [Brian]{.person role=\"owner\"}\n"
    );
}

#[test]
fn a_heading_with_no_text_has_its_attributes_on_a_line_before_it() {
    let heading = with(
        node(Kind::Heading { level: 1 }, Vec::new()),
        attributes(Some("e"), &[], &[]),
    );
    let text = assert_reads_back(&document(vec![heading]));
    assert_eq!(text, "{#e}\n#\n");
}

#[test]
fn divs_are_fenced_longer_than_the_colons_inside() {
    let code = node(
        Kind::CodeBlock {
            info: String::new(),
            literal: ":::\n::::\n".to_owned(),
            fenced: true,
            lines: Vec::new(),
        },
        Vec::new(),
    );
    let inner = with(
        node(Kind::Div, vec![paragraph(vec![words("x")])]),
        attributes(None, &["inner"], &[]),
    );
    let div = with(
        node(Kind::Div, vec![code, inner]),
        attributes(Some("outer"), &[], &[]),
    );
    let text = assert_reads_back(&document(vec![div]));
    assert!(text.starts_with("::::: {#outer}\n"), "{text}");
}

#[test]
fn alerts_definition_lists_and_math_read_back() {
    let alert = with(
        node(
            Kind::Alert(AlertKind::Warning),
            vec![paragraph(vec![words("careful")])],
        ),
        attributes(Some("w"), &[], &[]),
    );
    let item = |tight: bool, term: &str, definitions: &[&str]| {
        let mut children = vec![node(Kind::Term, vec![words(term)])];
        for definition in definitions {
            children.push(node(
                Kind::Definition,
                vec![paragraph(vec![words(definition)])],
            ));
        }
        node(Kind::DefinitionItem { tight }, children)
    };
    let list = node(
        Kind::DefinitionList,
        vec![
            item(true, "a", &["one", "two"]),
            item(false, "b", &["three"]),
        ],
    );
    let formulas = paragraph(vec![
        words("so "),
        math(false, "x^2"),
        words("2 and "),
        math(true, "\\sum_{i} i"),
    ]);
    let text = assert_reads_back(&document(vec![alert, list, formulas]));
    assert_eq!(
        text,
        "{#w}\n> [!WARNING]\n> careful\n\n\
         a\n: one\n\n: two\n\nb\n\n: three\n\n\
         so $x^2$&#50; and $$\\sum_{i} i$$\n"
    );
}

/// A citation written `written`, of `cites`: `(prefix, key, suffix,
/// suppress-author)`.
fn citation(written: &str, cites: &[(&str, &str, &str, bool)]) -> Node {
    let cites = cites
        .iter()
        .map(|&(prefix, key, suffix, suppress_author)| {
            node(
                Kind::Cite(Cite {
                    key: key.to_owned(),
                    prefix: prefix.to_owned(),
                    suffix: suffix.to_owned(),
                    suppress_author,
                }),
                Vec::new(),
            )
        })
        .collect();
    node(Kind::Citation(written.to_owned()), cites)
}

#[test]
fn citations_are_written_as_written() {
    let tree = document(vec![paragraph(vec![
        words("as "),
        citation(
            "[see @a,  p. 3;-@b]",
            &[("see", "a", ",  p. 3", false), ("", "b", "", true)],
        ),
        words(" said; "),
        citation("[@{a.b.}]", &[("", "a.b.", "", false)]),
    ])]);
    assert_eq!(
        assert_reads_back(&tree),
        "as [see @a,  p. 3;-@b] said; [@{a.b.}]\n"
    );
}

/// A citation whose text does not read back as its cites is written from
/// them; GFM and CommonMark write its text. Each is reported.
#[test]
fn a_citation_that_cannot_be_kept_is_reported() {
    let tree = document(vec![paragraph(vec![citation(
        "[@x]",
        &[("", "a.b.", "", false), ("see", "c", "d", true)],
    )])]);
    let (text, _, losses) = written(&tree, &Gfmx);
    assert_eq!(text, "[@{a.b.}; see -@{c}d]\n");
    assert_eq!(
        notes(&losses),
        [
            "citation: this citation's text does not read back as its cites; they are written \
          as the superset writes them"
        ]
    );
    for to in [&Gfm as &'static dyn Dialect, &CommonMark] {
        let (text, _, losses) = written(&tree, to);
        assert_eq!(text.replace('\\', ""), "[@x]\n", "{}", to.id());
        assert!(
            notes(&losses).contains(
                &"citation: a citation is written as its text, which reads back as text".to_owned()
            ),
            "{:?}",
            notes(&losses)
        );
    }
}

#[test]
fn underline_is_a_bracketed_span() {
    let span = with(
        node(Kind::Span, vec![words("under")]),
        attributes(None, &["underline"], &[]),
    );
    let tree = document(vec![paragraph(vec![span])]);
    assert_eq!(assert_reads_back(&tree), "[under]{.underline}\n");
}

/// A div or span with no attributes is written with an empty class,
/// which reads back as no attributes.
#[test]
fn bare_divs_and_spans_read_back() {
    let bare_div = node(Kind::Div, vec![paragraph(vec![words("x")])]);
    let bare_span = paragraph(vec![node(Kind::Span, vec![words("y")])]);
    assert_eq!(
        assert_reads_back(&document(vec![bare_div, bare_span])),
        "::: {class=\"\"}\nx\n:::\n\n[y]{class=\"\"}\n"
    );
    for markdown in [
        "::: {class=\"\"}\nx\n:::\n",
        "[t]{class=\"\"}\n",
        "[t]{id=\"\"}\n",
    ] {
        assert!(
            problems(&registry(), markdown, false).is_empty(),
            "{markdown:?}"
        );
    }
}

#[test]
fn what_cannot_be_written_is_reported() {
    let spaced = paragraph(vec![math(false, " z")]);
    let bad_key = with(
        node(Kind::Heading { level: 1 }, vec![words("h")]),
        attributes(None, &["a b"], &[("1x", "v")]),
    );
    let (text, _, losses) = written(&document(vec![spaced, bad_key]), &Gfmx);
    let notes = notes(&losses);
    for expected in [
        "math: this TeX would not read back",
        "heading: the attribute class \"a b\"",
    ] {
        assert!(
            notes.iter().any(|note| note.starts_with(expected)),
            "{expected}: {notes:?}\n{text}"
        );
    }
}

#[test]
fn attribute_values_are_quoted_with_references() {
    let heading = with(
        node(Kind::Heading { level: 1 }, vec![words("h")]),
        attributes(None, &[], &[("note", "a \"b\" & c\nd}")]),
    );
    let text = gfmx(&document(vec![heading.clone()]));
    assert_eq!(text, "# h {note=\"a &quot;b&quot; &amp; c&#10;d}\"}\n");
    assert_reads_back(&document(vec![heading]));
}

// Property tests.

fn config() -> ProptestConfig {
    ProptestConfig {
        cases: 256,
        failure_persistence: None,
        rng_seed: RngSeed::Fixed(0x6766_6d78),
        ..ProptestConfig::default()
    }
}

/// Pieces of `gfmx@1` text, put together at random.
const PIECES: &[&str] = &[
    "a",
    "b c",
    " ",
    "\n",
    "\n\n",
    "{#i}",
    "{.c}",
    "{k=v}",
    "{k=\"x y\"}",
    "[s]",
    "]{.d}",
    "$",
    "$$",
    "x^2",
    "\\",
    "`",
    "::: {.n}\n",
    ":::\n",
    "::::\n",
    ": ",
    "~ ",
    "> [!NOTE]\n",
    "> ",
    "# ",
    "- ",
    "1. ",
    "| a |\n| - |\n",
    "```",
    "~~",
    "*",
    "_",
    "<div>",
    "</div>",
    "&amp;",
    "[^1]",
    "[^1]: n\n",
    "{",
    "}",
    "\"",
    "=",
    "#",
    ".",
    "\t",
    "    ",
];

fn source() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(PIECES), 0..24).prop_map(|pieces| pieces.concat())
}

/// Strings for attribute values, ids and classes: any characters, with
/// the ones the syntax treats specially more often.
fn value() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            prop::sample::select(vec![
                '"', '}', '{', '&', '\n', '\r', ' ', '\t', '=', '#', '.', '<', '>', '`', '\'',
                '\\', ':', '-', '_', 'é', '\u{0}',
            ]),
            any::<char>(),
        ],
        0..12,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn generated_text_reads_back_from_its_emitted_text(source in source()) {
        let registry = registry();
        let (once, losses) = emit(&registry, &source);
        if losses.is_empty() && read_as_written(&Gfmx, &source) {
            prop_assert_eq!(html(&registry, &once), html(&registry, &source), "{:?}", once);
        }
        let (twice, _) = emit(&registry, &once);
        prop_assert_eq!(twice, once);
    }

    #[test]
    fn attributes_over_any_strings_read_back_or_are_reported(
        id in value(),
        class in value(),
        key in "[a-z_:][a-z0-9_.:-]{0,6}",
        pair in value(),
    ) {
        let heading = with(
            node(Kind::Heading { level: 2 }, vec![words("h")]),
            attributes(Some(&id), &[&class], &[(&key, &pair)]),
        );
        let span = with(
            node(Kind::Span, vec![words("s")]),
            attributes(Some(&format!("s{id}")), &[&class], &[(&key, &pair)]),
        );
        let tree = document(vec![heading, paragraph(vec![span])]);
        let registry = registry();
        let (text, expected, losses) = written(&tree, &Gfmx);
        if losses.is_empty() {
            prop_assert_eq!(html(&registry, &text), expected, "{:?}", text);
        }
        let (twice, _) = emit(&registry, &text);
        prop_assert_eq!(twice, text);
    }

    #[test]
    fn divs_holding_colon_lines_read_back(
        lines in prop::collection::vec("[: a]{0,6}", 0..6),
        depth in 1_usize..4,
    ) {
        let code = node(
            Kind::CodeBlock {
                info: String::new(),
                literal: lines.iter().flat_map(|line| [line.as_str(), "\n"]).collect(),
                fenced: true,
                lines: Vec::new(),
            },
            Vec::new(),
        );
        let mut tree = code;
        for level in 0..depth {
            tree = with(
                node(Kind::Div, vec![tree, paragraph(vec![words(&format!("p{level}"))])]),
                attributes(None, &[&format!("d{level}")], &[]),
            );
        }
        assert_reads_back(&document(vec![tree]));
    }
}
