//! GFM written from the graph reads back to the same HTML (law L6).
//!
//! For every example of the vendored GFM spec and extension tests, and
//! every CommonMark 0.31.2 example, each read as `gfm@0.29`, with G the
//! graph of a text and `emit` the GFM emitter:
//! - the conversion loses nothing: coverage and the emitter report nothing;
//! - `html(G(emit(G(md)))) == html(G(md))`;
//! - `emit(G(emit(G(md)))) == emit(G(md))`.
//!
//! Property tests check the same for generated GFM-like text, and for any
//! text, where the conversion reports no loss.
//!
//! The emitter's text for each GFM kind is checked here too, on graphs
//! lowered from hand-built trees, and read back as GFM.
//!
//! The data files are vendored from cmark-gfm 0.29.0.gfm.14 and the
//! CommonMark 0.31.2 specification, CC BY-SA 4.0; see
//! `THIRD_PARTY_NOTICES.md`.

use liminal_commonmark::{Alignment, CommonMark, Gfm, Kind, Node};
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
    #[serde(rename = "example")]
    number: u32,
    markdown: String,
}

fn examples(json: &str) -> Vec<Example> {
    serde_json::from_str(json).expect("the examples parse")
}

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&CommonMark);
    registry.register(&Gfm);
    registry
}

/// `markdown` read as GFM, through the graph and back out as GFM, with
/// every loss `convert` reports.
/// Whether `markdown` is read exactly as written: its parse says nothing,
/// such as that it leaves out a footnote definition. Only such text is
/// owed a read-back, as `lim fmt` and `lim convert` decide.
fn read_as_written(dialect: &dyn Dialect, markdown: &str) -> bool {
    dialect.parse(markdown).diagnostics().is_empty()
}

fn emit(registry: &Registry, markdown: &str) -> (String, Vec<Loss>) {
    let resolved = pipeline::graph(registry, &Gfm, "example.md", markdown)
        .unwrap_or_else(|error| panic!("{error} for {markdown:?}"));
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let document = view.documents().next().expect("one document");
    convert(registry, document, &Gfm).expect("gfm has an emitter")
}

fn html(registry: &Registry, markdown: &str) -> String {
    pipeline::html(registry, &Gfm, "example.md", markdown)
        .unwrap_or_else(|error| panic!("{error} for {markdown:?}"))
        .html
}

/// What goes wrong when `markdown` is written as GFM and read back.
fn problems(registry: &Registry, markdown: &str) -> Vec<String> {
    let (once, losses) = emit(registry, markdown);
    let mut problems = Vec::new();
    if !losses.is_empty() {
        problems.push(format!("losses {losses:?}"));
    }
    let expected = html(registry, markdown);
    let reread = html(registry, &once);
    if reread != expected {
        problems.push(format!(
            "html\n--- expected\n{expected:?}\n--- actual\n{reread:?}"
        ));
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

fn check_all(name: &str, examples: &[Example], expected_count: usize) {
    assert_eq!(examples.len(), expected_count, "{name}");
    let registry = registry();
    let mut failed = Vec::new();
    let mut details = Vec::new();
    for example in examples {
        let found = problems(&registry, &example.markdown);
        if !found.is_empty() {
            failed.push(example.number);
            details.push(format!(
                "{name} example {}\n--- markdown\n{:?}\n{}\n",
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
fn every_commonmark_example_read_as_gfm_reads_back_from_its_emitted_text() {
    check_all(
        "CommonMark 0.31.2",
        &examples(include_str!("data/spec-0.31.2.json")),
        652,
    );
}

// Graphs lowered from hand-built trees, for the emitter's text.

fn node(kind: Kind, children: Vec<Node>) -> Node {
    Node {
        kind,
        span: 0..0,
        children,
        attrs: None,
    }
}

fn words(value: &str) -> Node {
    node(Kind::Text(value.to_owned()), Vec::new())
}

fn paragraph(children: Vec<Node>) -> Node {
    node(Kind::Paragraph, children)
}

fn cell(children: Vec<Node>) -> Node {
    node(Kind::TableCell, children)
}

fn row(header: bool, cells: Vec<Node>) -> Node {
    node(Kind::TableRow { header }, cells)
}

fn list(tight: bool, items: Vec<Node>) -> Node {
    node(
        Kind::List {
            ordered: false,
            start: 1,
            tight,
            marker: b'-',
        },
        items,
    )
}

fn task(checked: bool, children: Vec<Node>) -> Node {
    node(Kind::TaskItem { checked }, children)
}

fn reference(label: &str, number: u32, occurrence: u32) -> Node {
    node(
        Kind::FootnoteReference {
            label: label.to_owned(),
            number,
            occurrence,
        },
        Vec::new(),
    )
}

fn definition(label: &str, number: u32, references: u32, children: Vec<Node>) -> Node {
    node(
        Kind::FootnoteDefinition {
            label: label.to_owned(),
            number,
            references,
        },
        children,
    )
}

/// A tree written as text, its HTML and every loss: the tree is lowered as
/// GFM, resolved, rendered and converted to `to`.
fn written(tree: &Node, to: &'static dyn Dialect) -> (String, String, Vec<Loss>) {
    let registry = registry();
    let name = "example.md";
    let basis = pipeline::source_basis(name, b"");
    let hir = liminal_commonmark::lower_gfm(tree, basis, 0).expect("the tree lowers");
    let workspace = pipeline::workspace_basis([(name, ContentHash::of(b""))]);
    let resolved = pipeline::resolve(&Gfm, name, &hir, &workspace).expect("the tree resolves");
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

/// `tree` written as GFM: the text, with no loss.
fn gfm(tree: &Node) -> String {
    let (text, _, losses) = written(tree, &Gfm);
    assert!(losses.is_empty(), "{:?}\n{text}", notes(&losses));
    text
}

/// `tree` written as GFM reads back to the HTML the tree renders.
fn assert_reads_back(tree: &Node) {
    let registry = registry();
    let (text, expected, losses) = written(tree, &Gfm);
    assert!(losses.is_empty(), "{:?}\n{text}", notes(&losses));
    assert_eq!(html(&registry, &text), expected, "read back from {text:?}");
    let (twice, _) = emit(&registry, &text);
    assert_eq!(twice, text, "emitted twice");
}

fn sample_table() -> Node {
    node(
        Kind::Table {
            alignments: vec![
                Alignment::None,
                Alignment::Left,
                Alignment::Center,
                Alignment::Right,
            ],
        },
        vec![
            row(
                true,
                vec![
                    cell(vec![words("a")]),
                    cell(vec![words("b|c")]),
                    cell(vec![node(Kind::Code("x|y".to_owned()), Vec::new())]),
                    cell(Vec::new()),
                ],
            ),
            row(
                false,
                vec![
                    cell(vec![node(Kind::Emph, vec![words("e")])]),
                    cell(vec![words(" padded ")]),
                ],
            ),
            row(false, vec![cell(vec![words("back\\")])]),
        ],
    )
}

#[test]
fn tables_are_written_with_pipes_and_a_delimiter_row() {
    let tree = node(Kind::Document, vec![sample_table()]);
    assert_eq!(
        gfm(&tree),
        "| a | b\\|c | `x\\|y` |  |\n\
         | --- | :-- | :-: | --: |\n\
         | *e* | &#32;padded&#32; |\n\
         | back\\\\ |\n"
    );
}

#[test]
fn tables_read_back() {
    assert_reads_back(&node(Kind::Document, vec![sample_table()]));
    // In a tight list a table is followed by a quote with no blank line.
    let quote = node(Kind::BlockQuote, vec![paragraph(vec![words("q")])]);
    assert_reads_back(&node(
        Kind::Document,
        vec![list(
            true,
            vec![node(Kind::Item, vec![sample_table(), quote])],
        )],
    ));
}

#[test]
fn a_paragraph_after_a_table_in_a_tight_item_is_kept_out_of_it() {
    let tree = node(
        Kind::Document,
        vec![list(
            true,
            vec![node(
                Kind::Item,
                vec![sample_table(), paragraph(vec![words("after")])],
            )],
        )],
    );
    let (text, _, losses) = written(&tree, &Gfm);
    assert!(text.contains("| back\\\\ |\n\n  after\n"), "{text}");
    assert!(
        notes(&losses)
            .iter()
            .any(|note| note.contains("makes the list loose")),
        "{:?}",
        notes(&losses)
    );
    // A quote starts a block of its own, so it needs no blank line.
    let quote = node(Kind::BlockQuote, vec![paragraph(vec![words("q")])]);
    let tree = node(
        Kind::Document,
        vec![list(
            true,
            vec![node(Kind::Item, vec![sample_table(), quote])],
        )],
    );
    assert!(gfm(&tree).contains("| back\\\\ |\n  > q\n"));
}

fn sample_tasks() -> Node {
    list(
        true,
        vec![
            task(false, vec![paragraph(vec![words("todo")])]),
            task(true, vec![paragraph(vec![words("done")])]),
            task(false, Vec::new()),
            task(
                true,
                vec![node(
                    Kind::CodeBlock {
                        info: String::new(),
                        literal: "code\n".to_owned(),
                        fenced: true,
                        lines: Vec::new(),
                    },
                    Vec::new(),
                )],
            ),
            node(
                Kind::Item,
                vec![list(
                    true,
                    vec![task(false, vec![paragraph(vec![words("nested")])])],
                )],
            ),
            node(Kind::Item, vec![paragraph(vec![words("[ ] not a task")])]),
        ],
    )
}

#[test]
fn task_items_are_written_with_their_box() {
    let tree = node(Kind::Document, vec![sample_tasks()]);
    assert_eq!(
        gfm(&tree),
        "- [ ] todo\n\
         - [x] done\n\
         - [ ] \n\
         - [x] \n  ```\n  code\n  ```\n\
         -\n  - [ ] nested\n\
         - \\[ \\] not a task\n"
    );
}

#[test]
fn task_items_read_back() {
    assert_reads_back(&node(Kind::Document, vec![sample_tasks()]));
    let loose = list(
        false,
        vec![
            task(
                true,
                vec![paragraph(vec![words("a")]), paragraph(vec![words("b")])],
            ),
            task(false, vec![paragraph(vec![words("c")])]),
        ],
    );
    assert_reads_back(&node(Kind::Document, vec![loose]));
}

#[test]
fn an_unchecked_task_whose_line_holds_a_checked_box_is_reported() {
    let tree = node(
        Kind::Document,
        vec![list(
            true,
            vec![task(
                false,
                vec![paragraph(vec![node(
                    Kind::Code("[x]".to_owned()),
                    Vec::new(),
                )])],
            )],
        )],
    );
    let (text, _, losses) = written(&tree, &Gfm);
    assert_eq!(text, "- [ ] `[x]`\n");
    assert!(
        notes(&losses)
            .iter()
            .any(|note| note.contains("as checked")),
        "{:?}",
        notes(&losses)
    );
}

#[test]
fn a_task_in_a_block_quote_is_reported() {
    let tree = node(
        Kind::Document,
        vec![node(
            Kind::BlockQuote,
            vec![list(
                true,
                vec![task(true, vec![paragraph(vec![words("a")])])],
            )],
        )],
    );
    let (text, _, losses) = written(&tree, &Gfm);
    assert_eq!(text, "> - [x] a\n");
    assert!(
        notes(&losses)
            .iter()
            .any(|note| note.contains("inside a block quote")),
        "{:?}",
        notes(&losses)
    );
}

fn sample_strike() -> Node {
    paragraph(vec![
        words("a "),
        node(Kind::Strike, vec![words("struck")]),
        words(" b~c"),
    ])
}

#[test]
fn strike_through_is_written_with_tildes() {
    let tree = node(Kind::Document, vec![sample_strike()]);
    let (text, _, _) = written(&tree, &Gfm);
    assert!(text.starts_with("a ~~struck~~ b\\~c"), "{text}");
}

#[test]
fn strike_through_reads_back() {
    assert_reads_back(&node(Kind::Document, vec![sample_strike()]));
}

/// Strike-through inside strike-through is written with `~` inside `~~`,
/// and an escaped `~` next to a run is not part of it, so neither needs
/// raw `<del>` tags.
#[test]
fn nested_strike_through_and_escaped_tildes_are_written_as_tildes() {
    let registry = registry();
    for (source, written) in [
        ("~~a~b~a~~\n", "~~a~b~a~~\n"),
        ("~a~~a~~a~\n", "~~a~a~a~~\n"),
        ("a ~~x~y~x~~\n", "a ~~x~y~x~~\n"),
        ("a \\~~~del~~ b\n", "a \\~~~del~~ b\n"),
        ("~~del~~\\~\n", "~~del~~\\~\n"),
    ] {
        let found = problems(&registry, source);
        assert!(found.is_empty(), "{source:?}\n{}", found.join("\n"));
        assert_eq!(emit(&registry, source).0, written, "{source:?}");
    }
}

fn sample_footnotes() -> Node {
    node(
        Kind::Document,
        vec![
            paragraph(vec![
                words("One"),
                reference("a", 1, 1),
                words(" two"),
                reference("Note-2", 2, 1),
                words(" again"),
                reference("a", 1, 2),
            ]),
            node(
                Kind::Footnotes,
                vec![
                    definition(
                        "a",
                        1,
                        2,
                        vec![
                            paragraph(vec![words("First.")]),
                            paragraph(vec![words("More.")]),
                        ],
                    ),
                    definition(
                        "Note-2",
                        2,
                        1,
                        vec![node(
                            Kind::CodeBlock {
                                info: String::new(),
                                literal: "a\n\nb\n".to_owned(),
                                fenced: false,
                                lines: Vec::new(),
                            },
                            Vec::new(),
                        )],
                    ),
                ],
            ),
        ],
    )
}

#[test]
fn footnotes_are_written_at_the_end() {
    let (text, _, _) = written(&sample_footnotes(), &Gfm);
    assert_eq!(
        text,
        "One[^a] two[^Note-2] again[^a]\n\
         \n\
         [^a]: First.\n\
         \n    More.\n\
         \n\
         [^Note-2]:\n    ```\n    a\n\n    b\n    ```\n"
    );
}

#[test]
fn footnotes_read_back() {
    assert_reads_back(&sample_footnotes());
}

/// A definition GFM leaves out is said by the parse, so the text is not
/// read exactly as written; `lim fmt` leaves such a file alone.
#[test]
fn a_footnote_definition_left_out_is_said() {
    for (source, says) in [
        (
            "Text.\n\n[^later]: A note.\n",
            "[^later] is never referenced",
        ),
        (
            "A[^a].\n\n[^a]: One.\n\n[^a]: Two.\n",
            "[^a] is defined again",
        ),
        // Found by a property seed: the definition made the list loose.
        (
            "* [X] | a | b |\n| a | b |\n    \n    [^a]: note\n",
            "[^a] is never",
        ),
    ] {
        let said = Gfm.parse(source).diagnostics();
        assert_eq!(said.len(), 1, "{source:?}: {said:?}");
        assert!(said[0].message.contains(says), "{source:?}: {said:?}");
        assert_eq!(said[0].code.as_str(), "L0150");
    }
    assert!(read_as_written(&Gfm, "A[^a].\n\n[^a]: One.\n"));
}

/// A referenced definition in a list's one item makes the list loose, and
/// moves to the end; written tight, the list is said to be lost.
#[test]
fn a_loose_list_of_one_paragraph_is_reported() {
    let registry = registry();
    let (_, losses) = emit(&registry, "Ref[^a].\n\n* a\n\n  [^a]: note\n");
    let found = notes(&losses);
    assert!(
        found
            .iter()
            .any(|note| note.contains("a loose list of one item holding one paragraph")),
        "{found:?}"
    );
}

/// After a task's box, a first line that would open an HTML block on its
/// own line opens none, and is written there (found by a property seed).
#[test]
fn a_task_that_starts_with_raw_html_reads_back() {
    let registry = registry();
    for (source, written) in [
        ("- [ ] <script>a\n", "- [ ] <script>a\n"),
        ("- [x] <div>a</div> b\n", "- [x] <div>a</div> b\n"),
    ] {
        let found = problems(&registry, source);
        assert!(found.is_empty(), "{source:?}\n{}", found.join("\n"));
        assert_eq!(emit(&registry, source).0, written, "{source:?}");
    }
}

#[test]
fn footnotes_that_would_read_back_numbered_otherwise_are_reported() {
    // As read from "A[^1]\n\n[^1]: see [^2]\n\nB[^3] [^2]\n\n[^2]: two\n\n[^3]: three":
    // the reference inside the first footnote stood before B's. Written at
    // the end, it comes after them.
    let tree = node(
        Kind::Document,
        vec![
            paragraph(vec![words("A"), reference("1", 1, 1)]),
            paragraph(vec![
                words("B"),
                reference("3", 3, 1),
                words(" "),
                reference("2", 2, 2),
            ]),
            node(
                Kind::Footnotes,
                vec![
                    definition(
                        "1",
                        1,
                        1,
                        vec![paragraph(vec![words("see "), reference("2", 2, 1)])],
                    ),
                    definition("2", 2, 2, vec![paragraph(vec![words("two")])]),
                    definition("3", 3, 1, vec![paragraph(vec![words("three")])]),
                ],
            ),
        ],
    );
    let (_, _, losses) = written(&tree, &Gfm);
    let found = notes(&losses);
    assert!(
        found
            .iter()
            .any(|note| note.starts_with("footnote-reference: GFM numbers footnotes")),
        "{found:?}"
    );
    // A footnote nothing refers to, and a reference to nothing.
    let tree = node(
        Kind::Document,
        vec![
            paragraph(vec![reference("missing", 1, 1)]),
            node(
                Kind::Footnotes,
                vec![definition(
                    "unused",
                    1,
                    1,
                    vec![paragraph(vec![words("x")])],
                )],
            ),
        ],
    );
    let (_, _, losses) = written(&tree, &Gfm);
    let found = notes(&losses);
    assert!(
        found.iter().any(|note| note.contains("nothing refers to")),
        "{found:?}"
    );
    assert!(
        found.iter().any(|note| note.contains("reads back as text")),
        "{found:?}"
    );
}

#[test]
fn a_footnote_label_gfm_cannot_write_is_reported() {
    let tree = node(
        Kind::Document,
        vec![
            paragraph(vec![reference("two words", 1, 1)]),
            node(
                Kind::Footnotes,
                vec![definition(
                    "two words",
                    1,
                    1,
                    vec![paragraph(vec![words("x")])],
                )],
            ),
        ],
    );
    let (_, _, losses) = written(&tree, &Gfm);
    assert!(
        notes(&losses)
            .iter()
            .any(|note| note.contains("cannot write this footnote label")),
        "{:?}",
        notes(&losses)
    );
}

#[test]
fn footnotes_go_before_an_html_block_with_no_end() {
    // `<style>` with no `</style>` runs to the end of the document, so the
    // definitions are written before it. GFM renders them at the end all
    // the same.
    let tree = node(
        Kind::Document,
        vec![
            paragraph(vec![words("x"), reference("n", 1, 1)]),
            node(Kind::HtmlBlock("<style>".to_owned()), Vec::new()),
            node(
                Kind::Footnotes,
                vec![definition("n", 1, 1, vec![paragraph(vec![words("note")])])],
            ),
        ],
    );
    let (text, _, _) = written(&tree, &Gfm);
    assert_eq!(text, "x[^n]\n\n[^n]: note\n\n<style>\n");
}

#[test]
fn footnotes_before_an_html_block_with_no_end_read_back() {
    let registry = registry();
    assert_eq!(
        problems(&registry, "x[^n]\n\n[^n]: note\n\n<style>\n"),
        [] as [String; 0]
    );
    assert_eq!(
        problems(&registry, "x[^n]\n\n<script>\n[^n]: note\n"),
        [] as [String; 0]
    );
}

#[test]
fn a_block_after_an_html_block_with_no_end_is_reported() {
    let tree = node(
        Kind::Document,
        vec![
            node(Kind::HtmlBlock("<pre>".to_owned()), Vec::new()),
            paragraph(vec![words("after")]),
        ],
    );
    for to in [&Gfm as &'static dyn Dialect, &CommonMark] {
        let (_, _, losses) = written(&tree, to);
        assert!(
            notes(&losses)
                .iter()
                .any(|note| note.contains("has no end")),
            "{:?}",
            notes(&losses)
        );
    }
}

fn front_matter(yaml: &str) -> Node {
    node(Kind::FrontMatter(yaml.to_owned()), Vec::new())
}

#[test]
fn front_matter_is_written_first() {
    let tree = node(
        Kind::Document,
        vec![
            front_matter("title: Hello\nid: x\n"),
            node(Kind::Heading { level: 1 }, vec![words("Hello")]),
        ],
    );
    assert_eq!(gfm(&tree), "---\ntitle: Hello\nid: x\n---\n\n# Hello\n");
    assert_reads_back(&tree);
}

#[test]
fn front_matter_that_would_not_read_back_is_left_out() {
    for yaml in ["just text\n", "a: b\n---\nc: d\n", "a: b\n...\n", ""] {
        let tree = node(
            Kind::Document,
            vec![front_matter(yaml), paragraph(vec![words("body")])],
        );
        let (text, _, losses) = written(&tree, &Gfm);
        assert_eq!(text, "body\n", "{yaml:?}");
        assert!(
            notes(&losses)
                .iter()
                .any(|note| note.contains("would not read back as front matter")),
            "{yaml:?}: {:?}",
            notes(&losses)
        );
    }
}

#[test]
fn raw_html_the_tag_filter_would_change_is_reported() {
    // A CommonMark graph: its raw HTML is live, and GFM would filter it.
    let registry = registry();
    let source = "<script>alert(1)</script>\n\na <style>b</style>\n";
    let resolved = pipeline::graph(&registry, &CommonMark, "example.md", source).unwrap();
    let view = GraphView::new(&resolved.graph).unwrap();
    let document = view.documents().next().unwrap();
    let (text, losses) = convert(&registry, document, &Gfm).unwrap();
    assert_eq!(text, source);
    let found = notes(&losses);
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(
        found.iter().all(|note| note.contains("tag filter")),
        "{found:?}"
    );
    // Read as GFM, the same HTML is filtered already, and nothing is lost.
    assert_eq!(problems(&registry, source), [] as [String; 0]);
}

#[test]
fn an_email_address_in_text_is_reported() {
    let registry = registry();
    let source = "write to foo@example.com\n";
    let resolved = pipeline::graph(&registry, &CommonMark, "example.md", source).unwrap();
    let view = GraphView::new(&resolved.graph).unwrap();
    let document = view.documents().next().unwrap();
    let (text, losses) = convert(&registry, document, &Gfm).unwrap();
    assert_eq!(text, "write to foo@example.com\n");
    assert!(
        notes(&losses).iter().any(|note| note.contains("email")),
        "{:?}",
        notes(&losses)
    );
    // Read as GFM, the address is a link already, written as one.
    assert_eq!(problems(&registry, source), [] as [String; 0]);
}

/// Pieces that GFM-like test text is made of: GFM's syntax, CommonMark's,
/// and plain words.
const PIECES: &[&str] = &[
    "| a | b |\n",
    "|---|:-:|\n",
    "| --- |\n",
    "|",
    " | ",
    "\\|",
    "`x|y`",
    "- [ ] ",
    "- [x] ",
    "* [X] ",
    "1. [ ] ",
    "[ ]",
    "[x]",
    "~~",
    "~",
    "~~~",
    "www.example.com",
    "http://a.b/c",
    "https://x.y",
    "a@b.co",
    "foo.bar@baz.org",
    "[^1]",
    "[^1]: ",
    "[^a]",
    "[^a]: note\n",
    "---\n",
    "title: x\n",
    "<script>",
    "</script>",
    "<!-- <style> -->",
    "<textarea>",
    "<div>",
    "</div>",
    "<em>",
    "![a](b \"t\")",
    "[x](<y z> 't')",
    "<http://a.b>",
    "0. ",
    "> ",
    "- ",
    "    ",
    "  ",
    " ",
    "\t",
    "\n",
    "\n",
    "\n\n",
    "*",
    "**",
    "_",
    "`",
    "```",
    "#",
    "# ",
    "[",
    "]",
    "(",
    ")",
    "\\",
    "&amp;",
    ":",
    "-",
    ".",
    "a",
    "b",
    "foo",
    "\u{e9}",
];

fn markdown() -> impl Strategy<Value = String> {
    (
        any::<bool>(),
        proptest::collection::vec(proptest::sample::select(PIECES), 0..300),
    )
        .prop_map(|(front, pieces)| {
            let mut text = if front {
                String::from("---\ntitle: t\n---\n")
            } else {
                String::new()
            };
            for piece in pieces {
                if text.len() + piece.len() > 2048 {
                    break;
                }
                text.push_str(piece);
            }
            text
        })
}

/// The seed comes from `LIMINAL_PROPTEST_SEED` when set, so other seeds can
/// be tried by hand; the default keeps the test reproducible.
fn config() -> ProptestConfig {
    let seed = std::env::var("LIMINAL_PROPTEST_SEED")
        .ok()
        .and_then(|seed| seed.parse().ok())
        .unwrap_or(0x4c36_6766);
    ProptestConfig {
        cases: 256,
        failure_persistence: None,
        rng_seed: RngSeed::Fixed(seed),
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn gfm_like_text_reads_back_from_its_emitted_text(markdown in markdown()) {
        let registry = registry();
        let (once, losses) = emit(&registry, &markdown);
        if losses.is_empty() && read_as_written(&Gfm, &markdown) {
            prop_assert_eq!(
                html(&registry, &once),
                html(&registry, &markdown),
                "emitted {:?}",
                once
            );
            let (twice, _) = emit(&registry, &once);
            prop_assert_eq!(&twice, &once, "emitted twice");
        }
    }

    /// The same for any Unicode text, control characters included.
    #[test]
    fn any_text_reads_back_from_its_emitted_gfm(markdown in "(?s).{0,300}") {
        let registry = registry();
        let (once, losses) = emit(&registry, &markdown);
        if losses.is_empty() && read_as_written(&Gfm, &markdown) {
            prop_assert_eq!(
                html(&registry, &once),
                html(&registry, &markdown),
                "emitted {:?}",
                once
            );
            let (twice, _) = emit(&registry, &once);
            prop_assert_eq!(&twice, &once, "emitted twice");
        }
    }
}

/// A line of raw HTML that could be a table's delimiter row stays in its
/// paragraph when written back, even where the source held it as a lazy
/// line or kept it from being one with a header of another width.
#[test]
fn raw_html_lines_that_could_be_a_delimiter_row_stay_in_their_paragraph() {
    let registry = registry();
    for source in [
        "x | y <!--\n:--\n-->\n",
        "> Note <!-- draft\n|---|\n-->\n",
        "> a <!--\n| b |\n|---|\n-->\n",
    ] {
        let found = problems(&registry, source);
        assert!(found.is_empty(), "{source:?}\n{}", found.join("\n"));
    }
}

/// An HTML block that keeps blank lines at its end (see `gfm_blocks.rs`)
/// is written with them and reads back the same.
#[test]
fn html_blocks_that_end_with_blank_lines_read_back() {
    let registry = registry();
    for source in [
        "<script\nx\n\n",
        "<script\nx\n\n\n\n",
        "<pre\n\n",
        "<style\n\n# h\n\n",
        "<!-- a\n\n",
        "<![CDATA[\n\n",
        "<script\r\nx\r\n\r\n",
        "- <pre\n  x\n\n\n- b\n",
        "- <pre\n  x\n\n",
        "- <pre\n  x\n\nfoo\n",
        "- <pre\n  x\n  \n- b\n",
        "- <pre\n\n\n",
        "> <pre\n> x\n>\n",
        "> <pre\n> x\n>\nfoo\n",
        "> - <pre\n>   x\n>\n> - b\n",
        "a[^1]\n\n[^1]: <pre\n    x\n\n",
        "a[^1]\n\n[^1]: <pre\n    x\n\n\nb\n",
        "a[^1] b[^2]\n\n[^1]: <pre\n\n[^2]: c\n",
        "a[^1] b[^2]\n\n[^1]: <pre\n[^2]: c\n",
        "a[^1]\n\n[^1]: <script>\n<script>\n",
        "a[^1]\n\n[^1]: <script>\n\n<script>\n",
    ] {
        let found = problems(&registry, source);
        assert!(found.is_empty(), "{source:?}\n{}", found.join("\n"));
    }
}
