//! Readable Org: `org@0.1` text written to read naturally in Emacs.
//!
//! The readable emitter writes a zero-width space (U+200B) where the exact
//! emitter writes an escape such as `\star{}` or `\x{5B}`, and where Org
//! markup needs a boundary that the text does not have, such as two code
//! spans joined by a slash. Emacs gives U+200B whitespace syntax in an Org
//! buffer, so it ends or blocks markup there; Liminal's reader does the
//! same. Each paragraph or heading written so is reported as a change.
//!
//! - Readable text read back is the same graph as the exact text, but for
//!   the zero-width spaces.
//! - On every example of the CommonMark specification, the readable text
//!   reads back to the specification's HTML once U+200B is removed, unless
//!   a loss is reported, and loses no more examples than the exact text.

use liminal_commonmark::CommonMark;
use liminal_dialect::emit::{Loss, LossWhat, convert, convert_readable};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_org::Org;
use serde::Deserialize;

const ZW: char = '\u{200B}';

/// The number of specification examples whose readable Org reports no
/// loss, as measured when the law was written. It may never decrease.
const READABLE_LOSSLESS_MIN: usize = 489;

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&CommonMark);
    registry.register(&Org);
    registry
}

fn label(loss: &Loss) -> String {
    match &loss.what {
        LossWhat::Kind => loss.kind.clone(),
        LossWhat::Attribute(name) => format!("{}.{name}", loss.kind),
        LossWhat::Relation(name) => format!("{} -{name}->", loss.kind),
        LossWhat::Note(note) => format!("{}: {note}", loss.kind),
    }
}

/// What converting `source`, read by `from`, to readable Org gives: the
/// text, the losses and the changes, as `kind` or `kind: note` lines.
struct Readable {
    text: String,
    losses: Vec<String>,
    changes: Vec<String>,
}

fn readable_from(registry: &Registry, from: &'static dyn Dialect, source: &str) -> Readable {
    let resolved = pipeline::graph(registry, from, "input", source)
        .unwrap_or_else(|error| panic!("{error} for {source:?}"));
    let view = GraphView::new(&resolved.graph).expect("view");
    let document = view.documents().next().expect("one document");
    let (text, losses, changes) =
        convert_readable(registry, document, &Org).expect("Org has a readable form");
    Readable {
        text,
        losses: losses.iter().map(label).collect(),
        changes: changes.iter().map(label).collect(),
    }
}

fn exact_from(registry: &Registry, from: &'static dyn Dialect, source: &str) -> (String, usize) {
    let resolved = pipeline::graph(registry, from, "input", source)
        .unwrap_or_else(|error| panic!("{error} for {source:?}"));
    let view = GraphView::new(&resolved.graph).expect("view");
    let document = view.documents().next().expect("one document");
    let (text, losses) = convert(registry, document, &Org).expect("Org has an emitter");
    (text, losses.len())
}

/// Markdown `source` as readable Org, which must lose nothing.
fn md(source: &str) -> Readable {
    let readable = readable_from(&registry(), &CommonMark, source);
    assert_eq!(
        readable.losses,
        Vec::<String>::new(),
        "{source:?}\n{}",
        readable.text
    );
    readable
}

fn html(registry: &Registry, dialect: &'static dyn Dialect, source: &str) -> String {
    pipeline::html(registry, dialect, "input", source)
        .unwrap_or_else(|error| panic!("{error} for {source:?}"))
        .html
}

/// `text` with every `^` read as U+200B, so tests can show where it goes.
fn zw(text: &str) -> String {
    text.replace('^', &ZW.to_string())
}

#[test]
fn code_spans_joined_by_a_slash_get_boundaries() {
    let (_, exact_losses) = exact_from(&registry(), &CommonMark, "`a`/`b`\n");
    assert!(exact_losses > 0, "the exact text cannot write this");
    let readable = md("`a`/`b`\n");
    assert_eq!(readable.text, zw("~a~^/^~b~\n"));
    assert_eq!(readable.changes.len(), 1, "{:?}", readable.changes);
    assert!(
        readable.changes[0].starts_with("paragraph: "),
        "{:?}",
        readable.changes
    );
}

#[test]
fn markup_inside_a_word_gets_boundaries() {
    assert_eq!(md("**a**b c**d**\n").text, zw("*a*^b c^*d*\n"));
    assert_eq!(md("x`y`z\n").text, zw("x^~y~^z\n"));
    assert_eq!(
        md("[a](http://x)*b*c\n").text,
        zw("[[http://x][a]]^/b/^c\n")
    );
}

#[test]
fn text_that_org_would_read_as_syntax_is_kept_text() {
    let cases = [
        ("\\* not a heading\n", "^* not a heading\n"),
        ("\\- not an item\n", "^- not an item\n"),
        ("\\+ not an item\n", "^+ not an item\n"),
        ("1\\. not an item\n", "^1. not an item\n"),
        ("\\# not a comment\n", "^# not a comment\n"),
        ("| not a table\n", "^| not a table\n"),
        (": not fixed width\n", "^: not fixed width\n"),
        ("\\[ ] not a checkbox\n", "^[ ] not a checkbox\n"),
        ("\\[\\[1,2]]\n", "[^[1,2]]\n"),
        ("a@@b\n", "a@^@b\n"),
        (
            "\\\\alpha and \\\\(x\\\\) C:\\\\dir\n",
            "\\^alpha and \\^(x\\) C:\\^dir\n",
        ),
        ("a \\*b\\* c\n", "a *^b* c\n"),
        ("\\<\\<t>> {{{m}}} \\[fn:1]\n", "<^<t>> {^{{m}}} [^fn:1]\n"),
    ];
    for (source, expected) in cases {
        assert_eq!(md(source).text, zw(expected), "{source:?}");
    }
}

#[test]
fn checkbox_text_in_list_items_is_kept_text_in_either_case() {
    // Org reads `[x]` as a checkbox as well as `[X]`: Emacs matches the
    // checkbox without regard to case, and an export drops it.
    let readable = md("- [x] lower\n- [X] upper\n- [ ] blank\n- [-] half\n");
    assert_eq!(
        readable.text,
        zw("- ^[x] lower\n- ^[X] upper\n- ^[ ] blank\n- ^[-] half\n")
    );
    assert_eq!(readable.changes.len(), 4, "{:?}", readable.changes);
    assert_eq!(
        md("\\[x] not a checkbox\n").text,
        zw("^[x] not a checkbox\n")
    );
}

#[test]
fn text_needing_no_boundary_is_written_as_it_is() {
    for source in [
        "The path /usr/bin and ~/x, a_b, x*y, and C:\\\\1.\n",
        "#hashtag and :colon: and a -- b\n",
        "x [y] z, [[ alone, and a @ b\n",
    ] {
        let readable = md(source);
        assert!(!readable.text.contains(ZW), "{source:?}\n{}", readable.text);
        assert_eq!(readable.changes, Vec::<String>::new(), "{source:?}");
        assert!(
            !readable.text.contains("\\x{") && !readable.text.contains("{}"),
            "{source:?}\n{}",
            readable.text
        );
    }
}

#[test]
fn a_slash_that_would_close_is_broken() {
    assert_eq!(md("/usr/bin/ x\n").text, zw("/^usr/bin/ x\n"));
    assert_eq!(md("**a\\* b**\n").text, zw("*a^* b*\n"));
}

#[test]
fn headings_that_would_read_as_keywords_or_tags_are_kept_text() {
    assert_eq!(md("# TODO x\n").text, zw("* ^TODO x\n"));
    assert_eq!(md("# COMMENT x\n").text, zw("* ^COMMENT x\n"));
    assert_eq!(md("# x :a:b:\n").text, zw("* x :a:b:^\n"));
    assert_eq!(md("# x\n").text, "* x\n");
}

#[test]
fn text_with_a_loss_is_still_written_to_read_naturally() {
    let registry = registry();
    for (source, expected) in [
        ("\\* x ` y`\n", "^* x  y\n"),
        ("# TODO a ` b`\n", "* ^TODO a  b\n"),
        // The exact text reads the two code spans as one; the readable
        // text reads them as two, as the graph has them.
        ("`a`/`b` with ` c`\n", "~a~^/^~b~ with  c\n"),
        ("# `a`/`b` with ` c`\n", "* ~a~^/^~b~ with  c\n"),
    ] {
        let readable = readable_from(&registry, &CommonMark, source);
        assert_eq!(readable.text, zw(expected), "{source:?}");
        assert_eq!(readable.losses.len(), 1, "{:?}", readable.losses);
        assert!(
            readable.losses[0].starts_with("code: "),
            "{:?}",
            readable.losses
        );
        assert_eq!(readable.changes.len(), 1, "{:?}", readable.changes);
    }
}

#[test]
fn org_text_with_no_escapes_reads_back_unchanged() {
    let registry = registry();
    let source = "* TODO Heading :tag:\n\nSome *bold*, /emph/, ~code~ and [[https://a][a link]].\n\n- one\n- two\n";
    let readable = readable_from(&registry, &Org, source);
    assert_eq!(readable.text, source);
    assert_eq!(readable.losses, Vec::<String>::new());
    assert_eq!(readable.changes, Vec::<String>::new());
}

#[test]
fn readable_text_reads_back_as_the_same_graph_but_for_zero_width_spaces() {
    let registry = registry();
    for source in [
        "`a`/`b` and **c**d\n",
        "\\* x\n\n1\\. y\n\n- \\[\\[z]]\n",
        "# TODO x :a:\n\nsee [a\\]](http://x) and \\\\beta\n",
    ] {
        let readable = md(source);
        let expected = html(&registry, &CommonMark, source);
        let reread = html(&registry, &Org, &readable.text).replace(ZW, "");
        assert_eq!(reread, expected, "{source:?}\n{}", readable.text);
    }
}

#[derive(Deserialize)]
struct Example {
    markdown: String,
    html: String,
    #[serde(rename = "example")]
    number: u32,
}

#[test]
fn readable_spec_examples_read_back_to_the_spec_html() {
    let registry = registry();
    let examples: Vec<Example> =
        serde_json::from_str(include_str!("../../commonmark/tests/data/spec-0.31.2.json"))
            .expect("spec.json parses");
    let (mut exact_lossless, mut readable_lossless) = (0, 0);
    let mut failed = Vec::new();
    for example in &examples {
        let (_, exact_losses) = exact_from(&registry, &CommonMark, &example.markdown);
        if exact_losses == 0 {
            exact_lossless += 1;
        }
        let readable = readable_from(&registry, &CommonMark, &example.markdown);
        if exact_losses == 0 {
            assert_eq!(
                readable.losses,
                Vec::<String>::new(),
                "example {}: the exact text loses nothing, so the readable text loses nothing",
                example.number
            );
        }
        if readable.changes.is_empty() {
            assert!(
                !readable.text.contains(ZW),
                "example {}: a zero-width space was written, but no change reported",
                example.number
            );
        }
        if !readable.losses.is_empty() {
            continue;
        }
        readable_lossless += 1;
        let reread = html(&registry, &Org, &readable.text).replace(ZW, "");
        if reread != example.html {
            failed.push(format!(
                "example {}\n--- markdown\n{:?}\n--- org\n{:?}\n--- expected\n{:?}\n--- actual\n{reread:?}",
                example.number, example.markdown, readable.text, example.html
            ));
        }
    }
    eprintln!(
        "{readable_lossless} of {} examples convert to readable Org with no loss ({exact_lossless} exactly)",
        examples.len()
    );
    assert!(failed.is_empty(), "{}", failed.join("\n\n"));
    assert!(readable_lossless >= exact_lossless);
    assert!(
        readable_lossless >= READABLE_LOSSLESS_MIN,
        "{readable_lossless} lossless examples, fewer than the pinned {READABLE_LOSSLESS_MIN}"
    );
}
