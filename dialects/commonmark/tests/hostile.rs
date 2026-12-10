//! Hostile input through the whole CommonMark pipeline on a 1 MiB stack, the
//! size of a Windows main thread: parse, outline, lower, resolve, view,
//! HTML and emit.
//!
//! Each input must finish without a panic or a stack overflow, give the same
//! output on a second run, and report diagnostics whose ranges lie inside
//! the text.

use std::fmt::Write as _;

use liminal_commonmark::CommonMark;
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
    registry.register(&CommonMark);
    let parsed = CommonMark.parse(text);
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
    let lowered = pipeline::lower(&registry, &CommonMark, NAME, text, None).expect("lowers");
    let basis = pipeline::workspace_basis([(NAME, ContentHash::of(text.as_bytes()))]);
    let resolved = pipeline::resolve(&CommonMark, NAME, &lowered.hir, &basis).expect("resolves");
    let view = GraphView::new(&resolved.graph).expect("has a view");
    let document = view.documents().next().expect("one document");
    let rendered = render_document(&registry, document, Links::Verbatim);
    out.push_str(&rendered.html);
    let (emitted, losses) = emit::convert(&registry, document, &CommonMark).expect("emits");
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

#[test]
fn nesting_100000_deep_is_bounded() {
    const DEPTH: usize = 100_000;
    let inputs = [
        deep(">", " a", "", DEPTH),
        deep("> ", "a", "", DEPTH),
        deep("- ", "a", "", DEPTH),
        deep("1. ", "a", "", DEPTH),
        deep("> - ", "a", "", DEPTH / 2),
        deep("*", "a", "*", DEPTH),
        deep("_", "a", "_", DEPTH),
        deep("*a ", "b", " a*", DEPTH),
        deep("**a ", "b", " a**", DEPTH),
        deep("[", "a", "](b)", DEPTH),
        deep("![", "a", "](b)", DEPTH),
        deep("[![", "a", "](b)](c)", DEPTH / 2),
        deep("`", "a", "`", DEPTH),
        deep("<a>", "b", "</a>", DEPTH),
        deep("*", "a", "", DEPTH),
        deep("[", "a", "", DEPTH),
        deep("", "a", "]", DEPTH),
    ];
    for text in &inputs {
        run(text);
    }
    // Block quotes, list items, emphasis and images are cut at the limit,
    // and the parser says so once.
    for text in [
        &inputs[0],
        &inputs[2],
        &inputs[4],
        &inputs[5],
        &inputs[7],
        &inputs[10],
    ] {
        let parsed = CommonMark.parse(text);
        let messages: Vec<String> = parsed
            .diagnostics()
            .into_iter()
            .map(|diagnostic| diagnostic.message)
            .collect();
        assert_eq!(messages, [NESTING_MESSAGE], "for {:?}...", &text[..10]);
    }
}

#[test]
fn lists_nested_line_by_line_are_bounded() {
    let mut text = String::new();
    for level in 0..1000 {
        text.push_str(&"  ".repeat(level));
        text.push_str("- a\n");
    }
    for level in 0..1000 {
        text.push_str(&"  ".repeat(level));
        text.push_str("> b\n");
    }
    run(&text);
}

#[test]
fn a_one_megabyte_line_is_handled() {
    let piece = "a *b* _c_ [d](e \"f\") `g` <h> &amp; \\* ![i](j) ";
    let line = piece.repeat((1 << 20) / piece.len() + 1);
    run(&line);
    let stars = "*".repeat(1 << 20);
    run(&stars);
    let brackets = "[".repeat(1 << 19) + &"]".repeat(1 << 19);
    run(&brackets);
}

#[test]
fn nul_and_line_ending_mixes_are_handled() {
    let inputs = [
        "a\0b\r\nc\rd\n\0\r\r\n> \0- x\r",
        "\r\r\r\n\n\r- \0\r  - a\r\n    ```\0\r\n\0\r\n",
        "# \0 #\r===\r\n\0\r---\r",
        "\0",
        "\r",
        "\r\n",
        "<div>\r\0\r\n</div>\r",
        "[a]: <\0>\r\n[a]\r",
        "`\0`\r*\0*\r_\0_",
    ];
    for text in inputs {
        run(text);
    }
}

/// Every char-boundary cut of every `examples/commonmark/*.md`.
#[test]
fn every_truncation_of_the_examples_is_handled() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/commonmark");
    let mut seen = 0;
    for entry in std::fs::read_dir(&dir).expect("examples directory exists") {
        let path = entry.expect("readable entry").path();
        if path.extension().is_some_and(|ext| ext == "md") {
            let source = std::fs::read_to_string(&path).expect("example is UTF-8");
            let cuts: Vec<usize> = source
                .char_indices()
                .map(|(at, _)| at)
                .chain([source.len()])
                .collect();
            let source = source.clone();
            std::thread::Builder::new()
                .stack_size(1 << 20)
                .spawn(move || {
                    for at in cuts {
                        let text = &source[..at];
                        assert_eq!(pipeline_output(text), pipeline_output(text));
                    }
                })
                .expect("thread starts")
                .join()
                .unwrap_or_else(|_| panic!("the pipeline panicked on {}", path.display()));
            seen += 1;
        }
    }
    assert!(seen > 0, "no examples found in {}", dir.display());
}

/// Pieces of CommonMark syntax that generated text is made of.
const SYNTAX: &[&str] = &[
    "a", " ", "\t", "\n", "\r", "\r\n", "\0", "*", "_", "`", "~", "#", ">", "-", "+", "1.", "2)",
    "[", "]", "(", ")", "!", "<", "/", "\\", "&", ";", "=", "\"", "'", ":", "é", "<div>", "<!--",
    "-->", "```", "    ",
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
        rng_seed: RngSeed::Fixed(0x686f_7374),
        ..ProptestConfig::default()
    })]

    /// Text from the syntax alphabet goes through without a panic, and the
    /// same way twice.
    #[test]
    fn syntax_soup_is_handled(text in syntax()) {
        run(&text);
    }
}

/// Emphasis and block quotes past the limit are their own source text,
/// delimiters included once. Links do not nest, so deep brackets make one.
#[test]
fn openers_past_the_limit_read_as_their_source_text() {
    let stars = deep("*", "a", "*", 300);
    let mut expected = "<p>".to_owned() + &"<strong>".repeat(128);
    expected.push_str(&deep("*", "a", "*", 44));
    expected.push_str(&"</strong>".repeat(128));
    expected.push_str("</p>\n");
    assert_eq!(
        liminal_commonmark::to_html(&liminal_commonmark::parse(&stars)),
        expected
    );

    let links = deep("[", "a", "](b)", 130);
    let html = liminal_commonmark::to_html(&liminal_commonmark::parse(&links));
    assert_eq!(html.matches("<a ").count(), 1, "{html}");

    let quotes = deep(">", " a", "", 130);
    let mut expected = "<blockquote>\n".repeat(128);
    expected.push_str("<p>&gt;&gt; a</p>\n");
    expected.push_str(&"</blockquote>\n".repeat(128));
    assert_eq!(
        liminal_commonmark::to_html(&liminal_commonmark::parse(&quotes)),
        expected
    );
}

fn html(text: &str) -> String {
    liminal_commonmark::to_html(&liminal_commonmark::parse(text))
}

/// Link destinations that never close, and image openers left open below
/// matched links, render as cmark 0.31.2 renders them. Parentheses nest at
/// most 32 deep in a destination, as in cmark.
#[test]
fn unclosed_destinations_and_image_openers_render_as_cmark_does() {
    let cases = [
        ("[a](", "<p>[a]([a]([a](</p>\n"),
        (
            "![[a](b)",
            "<p>![<a href=\"b\">a</a>![<a href=\"b\">a</a>![<a href=\"b\">a</a></p>\n",
        ),
        (
            "[[a](b)",
            "<p>[<a href=\"b\">a</a>[<a href=\"b\">a</a>[<a href=\"b\">a</a></p>\n",
        ),
        ("[](", "<p>[]([]([](</p>\n"),
        ("[a](b", "<p>[a](b[a](b[a](b</p>\n"),
        ("[a](()", "<p>[a](()[a](()[a](()</p>\n"),
        ("*[a](", "<p><em>[a](</em>[a](*[a](</p>\n"),
        ("`[a](", "<p><code>[a](</code>[a](`[a](</p>\n"),
        ("![a](", "<p>![a](![a](![a](</p>\n"),
    ];
    for (piece, expected) in cases {
        assert_eq!(html(&piece.repeat(3)), expected, "{piece:?}");
    }
    let nested = |depth: usize| format!("[a]({}{})", "(".repeat(depth), ")".repeat(depth));
    let destination = "(".repeat(32) + &")".repeat(32);
    assert_eq!(
        html(&nested(32)),
        format!("<p><a href=\"{destination}\">a</a></p>\n")
    );
    let text = nested(33);
    assert_eq!(html(&text), format!("<p>{text}</p>\n"));
    // A link deactivates the link openers before it, not one opened after
    // the brackets between them close.
    assert_eq!(
        html("[x [a](b) ] [c](d)"),
        "<p>[x <a href=\"b\">a</a> ] <a href=\"d\">c</a></p>\n"
    );
    assert_eq!(
        html("[x [a](b) [c](d)]"),
        "<p>[x <a href=\"b\">a</a> <a href=\"d\">c</a>]</p>\n"
    );
    assert_eq!(
        html("[x ![a](b) [c](d)](e)"),
        "<p>[x <img src=\"b\" alt=\"a\" /> <a href=\"d\">c</a>](e)</p>\n"
    );
}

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
            let html = html(&text);
            let _ = send.send((html.len(), start.elapsed()));
        });
        let (_, time) = receive.recv_timeout(limit).ok()?;
        best = Some(best.map_or(time, |best: std::time::Duration| best.min(time)));
    }
    best
}

/// Each `](` scans its destination no further than 32 parentheses deep,
/// and a matched link does not walk the openers below it, so these
/// paragraphs take time linear in their length: four times the text takes
/// about four times as long, not sixteen.
#[test]
fn unclosed_destinations_and_image_openers_take_linear_time() {
    let limit = std::time::Duration::from_secs(30);
    for piece in [
        "[a](", "![[a](b)", "[](", "[a](b", "[a](()", "*[a](", "`[a](", "![a](",
    ] {
        let mut times = Vec::new();
        for n in [20_000, 80_000] {
            let Some(time) = render_time(&piece.repeat(n), limit) else {
                panic!("{piece:?} x {n} took longer than {limit:?}");
            };
            times.push(time);
        }
        assert!(
            times[1] < times[0] * 8 + std::time::Duration::from_millis(200),
            "{piece:?}: {times:?}"
        );
    }
}
