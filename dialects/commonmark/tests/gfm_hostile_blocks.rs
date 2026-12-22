//! Hostile GFM tables, task list items and footnote definitions through
//! the whole `gfm@0.29` pipeline on a 1 MiB stack, the size of a Windows
//! main thread: parse, outline, lower, resolve, view, HTML and emit.
//!
//! Each input must finish without a panic or a stack overflow, give the same
//! output on a second run, and report diagnostics whose ranges lie inside
//! the text. The paragraphs and tables that cmark-gfm's caps exist for must
//! take time linear in their length.

use std::fmt::Write as _;

use liminal_commonmark::{Gfm, parse_gfm, to_html_gfm};
use liminal_dialect::html::{Links, render_document};
use liminal_dialect::limits::NESTING_MESSAGE;
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, emit, pipeline};
use liminal_id::ContentHash;
use proptest::prelude::*;
use proptest::test_runner::RngSeed;

const NAME: &str = "hostile.md";

/// Everything the pipeline produced for one text, as one string.
fn pipeline_output(text: &str) -> String {
    let mut registry = Registry::new();
    registry.register(&Gfm);
    let parsed = Gfm.parse(text);
    let mut out = parsed.outline();
    for diagnostic in parsed.diagnostics() {
        let range = diagnostic.range.clone();
        assert!(
            range.start <= range.end
                && range.end <= text.len()
                && text.is_char_boundary(range.start)
                && text.is_char_boundary(range.end),
            "diagnostic {diagnostic:?} is outside a text of {} bytes",
            text.len()
        );
        let _ = writeln!(out, "{range:?} {}", diagnostic.message);
    }
    let lowered = pipeline::lower(&registry, &Gfm, NAME, text, None).expect("lowers");
    let basis = pipeline::workspace_basis([(NAME, ContentHash::of(text.as_bytes()))]);
    let resolved = pipeline::resolve(&Gfm, NAME, &lowered.hir, &basis).expect("resolves");
    let view = GraphView::new(&resolved.graph).expect("has a view");
    let document = view.documents().next().expect("one document");
    let rendered = render_document(&registry, document, Links::Verbatim);
    out.push_str(&rendered.html);
    let (emitted, losses) = emit::convert(&registry, document, &Gfm).expect("emits");
    out.push_str(&emitted);
    let _ = writeln!(out, "{losses:?}");
    out
}

/// Run the pipeline twice on a 1 MiB thread and check the runs agree.
/// Returns the output.
fn run(text: &str) -> String {
    let text = text.to_owned();
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || {
            let first = pipeline_output(&text);
            let second = pipeline_output(&text);
            assert!(first == second, "two runs differ");
            first
        })
        .expect("thread starts")
        .join()
        .unwrap_or_else(|_| panic!("the pipeline panicked"))
}

fn deep(open: &str, middle: &str, close: &str, depth: usize) -> String {
    let mut text = open.repeat(depth);
    text.push_str(middle);
    text.push_str(&close.repeat(depth));
    text
}

/// The diagnostics' messages for a text.
fn messages(text: &str) -> Vec<String> {
    Gfm.parse(text)
        .diagnostics()
        .into_iter()
        .map(|diagnostic| diagnostic.message)
        .collect()
}

/// Footnote definitions count toward the nesting limit, alone and among
/// block quotes and list items; past it they are text, and the parser
/// says so once. Every definition is `[^a]`, so the page shows one of
/// them, which the parser also says once: of the outermost.
#[test]
fn footnote_definitions_nested_100000_deep_are_bounded() {
    const AGAIN: &str = "footnote [^a] is defined again, and the page shows only the first";
    const DEPTH: usize = 100_000;
    let inputs = [
        deep("[^a]: ", "b", "", DEPTH),
        deep("[^a]:", "b", "", DEPTH),
        deep("- [^a]: ", "b", "", DEPTH / 2),
        deep("> [^a]: ", "b", "", DEPTH / 2),
        deep("[^a]: 1. ", "[ ] b", "", DEPTH / 4),
    ];
    for text in &inputs {
        run(text);
        assert_eq!(
            messages(text),
            [AGAIN, NESTING_MESSAGE],
            "for {:?}...",
            &text[..12]
        );
    }
    // At the limit and below it, nothing is said of nesting.
    assert_eq!(messages(&deep("[^a]: ", "b", "", 128)), [AGAIN]);
    assert_eq!(
        messages(&deep("[^a]: ", "b", "", 129)),
        [AGAIN, NESTING_MESSAGE]
    );
}

#[test]
fn footnote_definitions_and_task_items_nested_line_by_line_are_bounded() {
    let mut text = String::new();
    for level in 0..1000 {
        text.push_str(&"    ".repeat(level));
        text.push_str("[^a]: b\n");
    }
    for level in 0..1000 {
        text.push_str(&"  ".repeat(level));
        text.push_str("- [x] c\n");
    }
    run(&text);
}

/// Rows of 65535 cells are rows; one more cell and the line is text, as
/// in cmark-gfm. Short rows under a wide header stop once the padding
/// passes cmark-gfm's cap.
#[test]
fn wide_tables_are_bounded() {
    let columns = 65_535;
    let header = vec!["a"; columns].join("|");
    let delimiter = vec!["-"; columns].join("|");
    let table = format!("{header}\n{delimiter}\n{header}\n");
    let html = to_html_gfm(&parse_gfm(&table));
    assert_eq!(html.matches("<th>").count(), columns);
    assert_eq!(html.matches("<td>").count(), columns);
    run(&table);

    let too_wide = format!("{header}|a\n{delimiter}|-\n");
    let html = to_html_gfm(&parse_gfm(&too_wide));
    assert!(!html.contains("<table>"), "{}", &html[..100]);
    run(&too_wide);

    // Each row of one cell pads 65534: the table takes nine rows, and the
    // tenth line starts a paragraph, as in cmark-gfm.
    let short_rows = format!("{header}\n{delimiter}\n{}", "x\n".repeat(1000));
    let html = to_html_gfm(&parse_gfm(&short_rows));
    assert_eq!(html.matches("<tr>").count(), 10);
    let rest = "x\n".repeat(991);
    assert!(html.ends_with(&format!("</table>\n<p>{}</p>\n", rest.trim_end())));
    run(&short_rows);
}

#[test]
fn megabyte_lines_of_table_syntax_are_handled() {
    for line in [
        "|".repeat(1 << 20),
        "-|".repeat(1 << 19),
        "\\|".repeat(1 << 19),
        "a\\".repeat(1 << 19) + "|",
        "[ ]".repeat(1 << 18),
        "[^".repeat(1 << 19) + "]:",
    ] {
        run(&format!("a|b\n-|-\n{line}\n"));
        run(&format!("{line}\n-|-\n- [ ] {line}\n"));
    }
}

#[test]
fn many_tables_tasks_and_footnotes_are_handled() {
    let mut text = String::new();
    for i in 0..2000 {
        let _ = write!(
            text,
            "| {i} | x\\|y |\n|:-|-:|\n| a |\n- [x] t{i}\n\n[^{i}]: d{i}\n    [^{i}]: e\n\n"
        );
    }
    run(&text);
}

#[test]
fn nul_and_line_ending_mixes_are_handled() {
    let inputs = [
        "a|\0\r-|-\r\n\0|b\r",
        "- [\0] a\r- [x]\0\r\n",
        "[^\0]: a\r\n\r\n    \0\r",
        "|\0|\r|-|\r\0\r\n",
        "\r\n[^a]:\r    [^b]:\r\n- [ ] \r",
        "a\\|\0\r-|\r\n",
    ];
    for text in inputs {
        run(text);
    }
}

/// Pieces of GFM block syntax that generated text is made of.
const SYNTAX: &[&str] = &[
    "a", " ", "\t", "\u{b}", "\n", "\r", "\r\n", "\0", "|", "\\|", "\\", "-", ":", "|-|", ":-:",
    "[^", "]:", "[^a]: ", "[ ]", "[x]", "[X]", "- ", "1. ", "> ", "    ", "`", "*", "#", "é",
    "<div>", "```",
];

fn syntax() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(SYNTAX), 0..1024).prop_map(|pieces| {
        let mut text = String::new();
        for piece in pieces {
            if text.len() + piece.len() > 2048 {
                break;
            }
            text.push_str(piece);
        }
        text
    })
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 256,
        failure_persistence: None,
        rng_seed: RngSeed::Fixed(0x6766_6d62),
        ..ProptestConfig::default()
    })]

    /// Text from the syntax alphabet goes through without a panic, and the
    /// same way twice.
    #[test]
    fn syntax_soup_is_handled(text in syntax()) {
        run(&text);
    }
}

/// Makes an input of a size.
type Make = fn(usize) -> String;

/// How long the fastest of three renders of `text` takes, or `None`
/// if one takes longer than `limit`. Each render runs on a thread of its
/// own, which is left behind if it runs over.
fn render_time(text: &str, limit: std::time::Duration) -> Option<std::time::Duration> {
    let mut best = None;
    for _ in 0..3 {
        let text = text.to_owned();
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let start = std::time::Instant::now();
            let html = to_html_gfm(&parse_gfm(&text));
            let _ = send.send((html.len(), start.elapsed()));
        });
        let (_, time) = receive.recv_timeout(limit).ok()?;
        best = Some(best.map_or(time, |best: std::time::Duration| best.min(time)));
    }
    best
}

/// A paragraph tried once as a table header is not tried again, so
/// delimiter rows after it take linear time; so do long tables, rows of
/// escaped pipes, and many footnote definitions: four times the text takes
/// about four times as long, not sixteen.
#[test]
fn table_and_footnote_inputs_take_linear_time() {
    let limit = std::time::Duration::from_mins(1);
    let inputs: [(&str, Make); 6] = [
        ("delimiter rows after a paragraph", |n| {
            // Each row's cells differ in number from the line before it,
            // so each would fail as a table header.
            "a\n".to_owned() + &"-|-\n-|-|-\n".repeat(n / 2)
        }),
        ("tables after paragraphs", |n| "p\na|b\n-|-\n\n".repeat(n)),
        ("table rows", |n| {
            "a|b\n-|-\n".to_owned() + &"c|d\n".repeat(n)
        }),
        ("escaped pipes in one cell", |n| {
            format!("a|b\n-|-\n|{}|\n", "x\\|".repeat(n))
        }),
        ("footnote definitions", |n| {
            let mut text = String::new();
            for i in 0..n {
                let _ = writeln!(text, "[^{i}]: x");
            }
            text
        }),
        ("one footnote label defined again and again", |n| {
            "[^a]: x\n".repeat(n)
        }),
    ];
    for (name, make) in inputs {
        let mut times = Vec::new();
        for n in [5_000, 20_000] {
            let Some(time) = render_time(&make(n), limit) else {
                panic!("{name} x {n} took longer than {limit:?}");
            };
            times.push(time);
        }
        assert!(
            times[1] < times[0] * 8 + std::time::Duration::from_millis(200),
            "{name}: {times:?}"
        );
    }
}
