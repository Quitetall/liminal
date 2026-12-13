//! CommonMark and GFM through each other (law L7).
//!
//! - CommonMark to GFM: for each CommonMark 0.31.2 example whose
//!   conversion to `gfm@0.29` reports no loss, the GFM text reads back,
//!   as GFM, to the example's HTML.
//! - GFM to CommonMark: for each example of the vendored GFM spec and
//!   extension tests whose conversion to `commonmark@0.31.2` reports no
//!   loss, the CommonMark text reads back, as CommonMark, to the HTML the
//!   example renders as GFM.
//!
//! The number of lossless conversions each way is pinned; it may never
//! decrease.
//!
//! CommonMark has none of GFM's kinds, so its emitter writes tables and
//! footnotes as raw HTML, a task's box as a raw `<input>` tag, and raw HTML
//! that GFM's tag filter disables so that it stays disabled. Those
//! fallbacks are checked here on graphs lowered from hand-built trees.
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
use serde::Deserialize;

#[derive(Deserialize)]
struct Example {
    #[serde(rename = "example")]
    number: u32,
    markdown: String,
    html: String,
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

/// `markdown` read as `from`, through the graph and out as `to`.
fn convert_text(
    registry: &Registry,
    from: &'static dyn Dialect,
    to: &'static dyn Dialect,
    markdown: &str,
) -> (String, Vec<Loss>) {
    let resolved = pipeline::graph(registry, from, "example.md", markdown)
        .unwrap_or_else(|error| panic!("{error} for {markdown:?}"));
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let document = view.documents().next().expect("one document");
    convert(registry, document, to).expect("an emitter")
}

fn html(registry: &Registry, dialect: &'static dyn Dialect, markdown: &str) -> String {
    pipeline::html(registry, dialect, "example.md", markdown)
        .unwrap_or_else(|error| panic!("{error} for {markdown:?}"))
        .html
}

/// Convert each of `examples` from `from` to `to`, and check that each
/// lossless one reads back to the HTML `expected` gives it. Returns the
/// numbers of the lossless examples.
fn lossless(
    from: &'static dyn Dialect,
    to: &'static dyn Dialect,
    examples: &[Example],
    expected: impl Fn(&Registry, &Example) -> String,
) -> Vec<u32> {
    let registry = registry();
    let mut lossless = Vec::new();
    let mut failed = Vec::new();
    for example in examples {
        let (text, losses) = convert_text(&registry, from, to, &example.markdown);
        if !losses.is_empty() {
            continue;
        }
        let want = expected(&registry, example);
        let got = html(&registry, to, &text);
        if got == want {
            lossless.push(example.number);
        } else {
            failed.push(format!(
                "example {}\n--- markdown\n{:?}\n--- emitted\n{text:?}\n--- expected\n{want:?}\n--- actual\n{got:?}\n",
                example.number, example.markdown
            ));
        }
    }
    assert!(
        failed.is_empty(),
        "{} lossless conversions read back differently\n\n{}",
        failed.len(),
        failed.join("\n")
    );
    lossless
}

/// Lossless CommonMark-to-GFM conversions of the 652 CommonMark examples.
/// The rest hold raw HTML that GFM's tag filter disables (170, 171, 172,
/// 173, 176 and 178), or an email address GFM would link (606 and 612).
const COMMONMARK_TO_GFM_LOSSLESS: usize = 644;

/// Lossless GFM-to-CommonMark conversions of the 702 GFM spec and
/// extension examples.
const GFM_TO_COMMONMARK_LOSSLESS: usize = 660;

fn commonmark_to_gfm() -> Vec<u32> {
    let examples = examples(include_str!("data/spec-0.31.2.json"));
    assert_eq!(examples.len(), 652);
    lossless(&CommonMark, &Gfm, &examples, |_, example| {
        example.html.clone()
    })
}

fn gfm_to_commonmark() -> Vec<u32> {
    let mut examples = examples(include_str!("data/gfm-spec-0.29.json"));
    // Extension examples are numbered from 10001, to keep them apart.
    examples.extend(
        self::examples(include_str!("data/gfm-extensions-0.29.json"))
            .into_iter()
            .map(|example| Example {
                number: example.number + 10_000,
                ..example
            }),
    );
    assert_eq!(examples.len(), 702);
    lossless(&Gfm, &CommonMark, &examples, |registry, example| {
        html(registry, &Gfm, &example.markdown)
    })
}

#[test]
fn commonmark_written_as_gfm_reads_back_where_nothing_is_lost() {
    let lossless = commonmark_to_gfm();
    eprintln!("CommonMark to GFM: {} lossless", lossless.len());
    assert!(
        lossless.len() >= COMMONMARK_TO_GFM_LOSSLESS,
        "{} lossless, fewer than {COMMONMARK_TO_GFM_LOSSLESS}",
        lossless.len()
    );
}

#[test]
fn gfm_written_as_commonmark_reads_back_where_nothing_is_lost() {
    let lossless = gfm_to_commonmark();
    eprintln!("GFM to CommonMark: {} lossless", lossless.len());
    assert!(
        lossless.len() >= GFM_TO_COMMONMARK_LOSSLESS,
        "{} lossless, fewer than {GFM_TO_COMMONMARK_LOSSLESS}",
        lossless.len()
    );
}

// Graphs lowered from hand-built trees, for CommonMark's fallbacks.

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

fn document(children: Vec<Node>) -> Node {
    node(Kind::Document, children)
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

fn code_block(code: &str) -> Node {
    node(
        Kind::CodeBlock {
            info: String::new(),
            literal: code.to_owned(),
            fenced: true,
            lines: Vec::new(),
        },
        Vec::new(),
    )
}

fn table() -> Node {
    node(
        Kind::Table {
            alignments: vec![Alignment::Left, Alignment::None],
        },
        vec![
            row(true, vec![cell(vec![words("a")]), cell(vec![words("b")])]),
            row(false, vec![cell(vec![node(Kind::Emph, vec![words("c")])])]),
        ],
    )
}

/// A tree as GFM reads it, written as `to`: the text, the HTML the tree
/// renders and every loss.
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

fn has_note(losses: &[Loss], part: &str) -> bool {
    notes(losses).iter().any(|note| note.contains(part))
}

/// `tree` written as CommonMark reads back, as CommonMark, to the HTML the
/// tree renders as GFM. Returns the text and the losses.
fn same_html_in_commonmark(tree: &Node) -> (String, Vec<Loss>) {
    let (text, expected, losses) = written(tree, &CommonMark);
    assert_eq!(
        html(&registry(), &CommonMark, &text),
        expected,
        "read back from {text:?}"
    );
    (text, losses)
}

#[test]
fn a_table_is_written_to_commonmark_as_raw_html() {
    let (text, losses) = same_html_in_commonmark(&document(vec![table()]));
    assert!(
        text.starts_with("<table>\n<thead>\n<tr>\n<th align=\"left\">a</th>"),
        "{text}"
    );
    assert!(
        has_note(&losses, "a table is written as raw HTML"),
        "{:?}",
        notes(&losses)
    );
}

#[test]
fn a_disallowed_tag_in_a_table_written_to_commonmark_is_disabled() {
    // Inline HTML holding a disallowed tag is live in GFM, but in the
    // HTML block the table becomes, the tag would be live in a way GFM's
    // filter disables, so it is written with `&lt;`, and reported.
    let tree = document(vec![node(
        Kind::Table {
            alignments: vec![Alignment::None],
        },
        vec![row(
            true,
            vec![cell(vec![node(
                Kind::HtmlInline("<!-- <script> -->".to_owned()),
                Vec::new(),
            )])],
        )],
    )]);
    let (text, _, losses) = written(&tree, &CommonMark);
    assert!(text.contains("<th><!-- &lt;script> --></th>"), "{text}");
    assert!(has_note(&losses, "tag filter"), "{:?}", notes(&losses));
}

#[test]
fn a_block_after_raw_html_in_a_tight_item_has_a_blank_line_before_it() {
    let tree = document(vec![list(
        true,
        vec![node(
            Kind::Item,
            vec![table(), paragraph(vec![words("after")])],
        )],
    )]);
    let (text, _, losses) = written(&tree, &CommonMark);
    assert!(text.contains("</table>\n\n  after\n"), "{text}");
    assert!(
        has_note(&losses, "makes the list loose"),
        "{:?}",
        notes(&losses)
    );
}

#[test]
fn a_task_box_is_written_to_commonmark_as_raw_html() {
    let tasks = list(
        true,
        vec![
            task(false, vec![paragraph(vec![words("todo")])]),
            task(true, vec![paragraph(vec![words(" spaced")])]),
            task(false, Vec::new()),
            task(true, vec![code_block("code\n")]),
        ],
    );
    let (text, losses) = same_html_in_commonmark(&document(vec![tasks]));
    assert_eq!(
        text,
        "- <input type=\"checkbox\" disabled=\"\" /> todo\n\
         - <input type=\"checkbox\" checked=\"\" disabled=\"\" /> &#32;spaced\n\
         - <input type=\"checkbox\" disabled=\"\" />&#32;\n\
         - <input type=\"checkbox\" checked=\"\" disabled=\"\" />&#32;\n  ```\n  code\n  ```\n"
    );
    assert_eq!(
        notes(&losses)
            .iter()
            .filter(|note| note.contains("a task's box is written as raw HTML"))
            .count(),
        4
    );
}

#[test]
fn a_loose_task_is_written_to_commonmark_with_its_box_in_its_paragraph() {
    let tasks = list(
        false,
        vec![task(
            true,
            vec![paragraph(vec![words("a")]), paragraph(vec![words("b")])],
        )],
    );
    let (text, _, losses) = written(&document(vec![tasks]), &CommonMark);
    assert_eq!(
        text,
        "- <input type=\"checkbox\" checked=\"\" disabled=\"\" /> a\n\n  b\n"
    );
    assert!(has_note(&losses, "a task's box"), "{:?}", notes(&losses));
}

fn footnotes() -> Node {
    document(vec![
        paragraph(vec![
            words("text"),
            node(
                Kind::FootnoteReference {
                    label: "n".to_owned(),
                    number: 1,
                    occurrence: 1,
                },
                Vec::new(),
            ),
        ]),
        node(
            Kind::Footnotes,
            vec![node(
                Kind::FootnoteDefinition {
                    label: "n".to_owned(),
                    number: 1,
                    references: 1,
                },
                vec![paragraph(vec![words("note")])],
            )],
        ),
    ])
}

#[test]
fn footnotes_are_written_to_commonmark_as_raw_html() {
    let (_, losses) = same_html_in_commonmark(&footnotes());
    assert!(
        has_note(&losses, "a footnote reference is written as raw HTML"),
        "{:?}",
        notes(&losses)
    );
    assert!(
        has_note(&losses, "the footnotes are written as raw HTML"),
        "{:?}",
        notes(&losses)
    );
}

#[test]
fn a_blank_line_in_raw_html_is_written_as_a_reference() {
    let tree = document(vec![node(
        Kind::Footnotes,
        vec![node(
            Kind::FootnoteDefinition {
                label: "n".to_owned(),
                number: 1,
                references: 1,
            },
            vec![code_block("a\n\n  \nb\n")],
        )],
    )]);
    let (text, _, losses) = written(&tree, &CommonMark);
    assert!(text.contains("a\n&#10;  &#10;b\n"), "{text}");
    assert!(
        has_note(&losses, "a blank line or carriage return in it"),
        "{:?}",
        notes(&losses)
    );
    // It stays one HTML block: nothing after the blank line reads as text.
    let document = liminal_commonmark::parse(&text);
    assert_eq!(document.children.len(), 1, "{text}");
    assert!(matches!(document.children[0].kind, Kind::HtmlBlock(_)));
}

#[test]
fn html_the_tag_filter_disables_stays_disabled_in_commonmark() {
    let registry = registry();
    for (source, written, note) in [
        // The filter leaves an HTML block that still reads as one.
        (
            "<div>\n<script>x</script>\n</div>\n",
            "<div>\n&lt;script>x&lt;/script>\n</div>\n",
            "written starting with `&lt;`",
        ),
        // A block the filter would no longer open is written as text.
        (
            "<script>alert(1)</script>\n",
            "\\<script\\>alert\\(1\\)\\<\\/script\\>\n",
            "the HTML is written as text",
        ),
        // So is inline HTML that starts with a disallowed tag.
        (
            "a <style>b</style> c\n",
            "a \\<style\\>b\\<\\/style\\> c\n",
            "so it is written as text",
        ),
        // Inline HTML that only holds one is live in GFM too.
        ("a <!-- <script> --> c\n", "a <!-- <script> --> c\n", ""),
    ] {
        let (text, losses) = convert_text(&registry, &Gfm, &CommonMark, source);
        assert_eq!(text, written, "{source:?}");
        if note.is_empty() {
            assert!(losses.is_empty(), "{source:?}: {:?}", notes(&losses));
        } else {
            assert!(has_note(&losses, note), "{source:?}: {:?}", notes(&losses));
        }
    }
}

/// An HTML block GFM's tag filter would no longer open is written to
/// CommonMark as text, all of it: the note says so, for the tags GFM keeps
/// and the character references it renders show as written too.
#[test]
fn an_html_block_written_as_text_says_what_shows() {
    let registry = registry();
    let source = "<script>\n<b>bold</b> &amp; more\n</script>\n";
    let (text, losses) = convert_text(&registry, &Gfm, &CommonMark, source);
    // GFM shows `<b>` as bold and `&amp;` as `&`; CommonMark shows both
    // as written.
    let page = html(&registry, &CommonMark, &text);
    assert!(
        page.contains("&lt;b&gt;bold&lt;/b&gt; &amp;amp; more"),
        "{text:?} renders {page:?}"
    );
    let notes = notes(&losses);
    assert!(
        notes
            .iter()
            .any(|note| note.contains("the HTML is written as text")
                && note.contains("other tags and character references")),
        "{notes:?}"
    );
    assert!(
        !notes
            .iter()
            .any(|note| note.contains("shows the tags as GFM does")),
        "{notes:?}"
    );
}

#[test]
fn front_matter_is_left_out_of_commonmark() {
    let registry = registry();
    let (text, losses) = convert_text(&registry, &Gfm, &CommonMark, "---\ntitle: T\n---\n# Body\n");
    assert_eq!(text, "# Body\n");
    assert!(
        losses
            .iter()
            .any(|loss| loss.kind == "front-matter" && loss.what == LossWhat::Kind),
        "{:?}",
        notes(&losses)
    );
}

/// Raw HTML can hold a line that GFM would read as a block of its own: a
/// table's delimiter row, which makes the line before it a header, or a
/// footnote definition, which can interrupt a paragraph. CommonMark has
/// neither, so such a line, written to GFM, must stay in its paragraph.
#[test]
fn raw_html_lines_that_gfm_reads_as_blocks_stay_in_their_paragraph() {
    let registry = registry();
    for source in [
        "Totals are below. <!-- old table:\n| a | b |\n|---|---|\n| 1 | 2 |\n-->\n",
        "See the notes. <!--\n[^1]: TODO cite this\n-->\n",
        "x | y <!--\n:--\n-->\n",
        "> Note <!-- draft\n|---|\n-->\n",
        "- a <!--\n  [^n]: x\n  :-: | --\n  -->\n",
    ] {
        let (text, losses) = convert_text(&registry, &CommonMark, &Gfm, source);
        assert!(losses.is_empty(), "{source:?}: {:?}", notes(&losses));
        assert_eq!(
            html(&registry, &Gfm, &text),
            html(&registry, &CommonMark, source),
            "{source:?} written as {text:?}"
        );
    }
}

/// An HTML block that ends with blank lines converts both ways to text
/// that reads back to the same HTML, though GFM keeps one more line ending
/// of it than CommonMark does (see `gfm_blocks.rs`). The one exception:
/// where CommonMark's block ends with one blank line in a list item that
/// another item follows, that blank line makes the list loose, and GFM
/// reads it into the block. That is reported.
#[test]
fn html_blocks_that_end_with_blank_lines_convert_both_ways() {
    let registry = registry();
    let both: [(&'static dyn Dialect, &'static dyn Dialect); 2] =
        [(&CommonMark, &Gfm), (&Gfm, &CommonMark)];
    let mut reported = Vec::new();
    for source in [
        "<pre\nx\n\n",
        "<pre\nx\n\n\n\n",
        "<pre\n\n",
        "<!-- a\n\n",
        "<?x\n\n",
        "<!X\n\n",
        "<![CDATA[\n\n",
        "<pre\r\nx\r\n\r\n",
        "- <pre\n  x\n\n\n- b\n",
        "- <pre\n  x\n\n",
        "- <pre\n  x\n\nfoo\n",
        "- <pre\n  x\n  \n- b\n",
        "- - <pre\n    x\n\n- b\n",
        "- <pre\n\n\n",
        "> <pre\n> x\n>\n",
        "> <pre\n> x\n>\nfoo\n",
        "> - <pre\n>   x\n>\n> - b\n",
    ] {
        for (from, to) in both {
            let (text, losses) = convert_text(&registry, from, to, source);
            if losses.is_empty() {
                assert_eq!(
                    html(&registry, to, &text),
                    html(&registry, from, source),
                    "{source:?} to {}, written {text:?}",
                    to.id()
                );
            } else {
                assert!(
                    has_note(
                        &losses,
                        "GFM keeps the blank line that ends this HTML block"
                    ),
                    "{source:?} to {}: {:?}",
                    to.id(),
                    notes(&losses)
                );
                reported.push((source, to.id()));
            }
        }
    }
    assert_eq!(
        reported,
        [
            ("- <pre\n  x\n  \n- b\n", "gfm@0.29"),
            ("- - <pre\n    x\n\n- b\n", "gfm@0.29"),
            ("> - <pre\n>   x\n>\n> - b\n", "gfm@0.29"),
        ]
    );
}
