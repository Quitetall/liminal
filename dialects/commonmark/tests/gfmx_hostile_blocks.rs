//! Hostile `gfmx@1` block syntax through the whole pipeline on a 1 MiB
//! stack, the size of a Windows main thread: parse, outline, lower,
//! resolve, view, HTML and emit (track `blocks` of
//! `docs/design/superset-plan.md`).
//!
//! Each input must finish without a panic or a stack overflow, give the
//! same output on a second run, and report diagnostics whose ranges lie
//! inside the text. Fenced divs and definitions count toward the nesting
//! limit. Long runs of div lines, attribute lines and definitions take
//! time linear in their length.

use std::fmt::Write as _;

use liminal_commonmark::{Gfmx, parse_gfmx, to_html_gfm};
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
    registry.register(&Gfmx);
    let parsed = Gfmx.parse(text);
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
    let lowered = pipeline::lower(&registry, &Gfmx, NAME, text, None).expect("lowers");
    let basis = pipeline::workspace_basis([(NAME, ContentHash::of(text.as_bytes()))]);
    let resolved = pipeline::resolve(&Gfmx, NAME, &lowered.hir, &basis).expect("resolves");
    let view = GraphView::new(&resolved.graph).expect("has a view");
    let document = view.documents().next().expect("one document");
    let rendered = render_document(&registry, document, Links::Verbatim);
    out.push_str(&rendered.html);
    out.push_str(&to_html_gfm(&parse_gfmx(text)));
    let (emitted, losses) = emit::convert(&registry, document, &Gfmx).expect("emits");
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
    Gfmx.parse(text)
        .diagnostics()
        .into_iter()
        .map(|diagnostic| diagnostic.message)
        .collect()
}

/// Fenced divs count toward the nesting limit, alone and among block
/// quotes, list items and definitions; past it their openers are text,
/// and the parser says so once.
#[test]
fn divs_nested_past_the_limit_are_text() {
    for opener in ["::: a\n", ":::: {#a .b k=v}\n"] {
        let text = deep(opener, "x\n", ":::\n", 200);
        let out = run(&text);
        assert_eq!(messages(&text), [NESTING_MESSAGE], "{opener:?}");
        assert!(out.contains("::: a") || out.contains("::::"), "{opener:?}");
    }
    assert_eq!(
        messages(&deep("::: a\n", "x\n", ":::\n", 128)),
        [] as [String; 0]
    );
    assert_eq!(
        messages(&deep("::: a\n", "x\n", ":::\n", 129)),
        [NESTING_MESSAGE]
    );
    // Each line opens a list item and a div inside the one before.
    let mut mixed = String::new();
    for level in 0..200 {
        mixed.push_str(&"  ".repeat(level));
        mixed.push_str("- ::: a\n");
    }
    run(&mixed);
    assert_eq!(messages(&mixed), [NESTING_MESSAGE]);
}

/// Definitions nested line by line, each inside the one before, and
/// alerts nested in quotes, are bounded by the nesting limit.
#[test]
fn definitions_and_alerts_nested_line_by_line_are_bounded() {
    let mut text = String::from("T\n");
    for level in 0..1000 {
        text.push_str(&"  ".repeat(level));
        text.push_str(": T\n");
    }
    run(&text);
    assert_eq!(messages(&text), [NESTING_MESSAGE]);
    let mut text = String::new();
    for level in 1..=300 {
        text.push_str(&"> ".repeat(level));
        text.push_str("[!NOTE]\n");
    }
    run(&text);
    assert_eq!(messages(&text), [NESTING_MESSAGE]);
    run(&"> [!NOTE]\n".repeat(10_000));
}

/// Parse and render the tree of `text` on a 1 MiB thread: for inputs too
/// big to send through the whole pipeline in a debug build.
fn tree_html(text: String) -> String {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || to_html_gfm(&parse_gfmx(&text)))
        .expect("thread starts")
        .join()
        .unwrap_or_else(|_| panic!("the parser panicked"))
}

#[test]
fn runs_of_div_lines_are_handled() {
    // A million lines of colons, bare and inside divs, as a tree.
    let million = ":::\n".repeat(1 << 20);
    tree_html(million.clone());
    tree_html(format!("::: a\n{million}"));
    tree_html(format!("{}{million}", "::: a\n".repeat(128)));
    tree_html("::: a\n".repeat(1 << 20));
    // Fewer through the whole pipeline.
    let colons = ":::\n".repeat(1 << 13);
    run(&colons);
    run(&format!("::: a\n{colons}"));
    run(&"::: a\n".repeat(1 << 13));
    run(&format!(
        "{}{}",
        "::: a\n".repeat(128),
        "::::\n".repeat(1 << 13)
    ));
    run(&":".repeat(1 << 20));
    run(&format!("::: {}\n", "{.a}".repeat(1 << 18)));
}

#[test]
fn megabyte_lines_of_attribute_syntax_are_handled() {
    for line in [
        "{.a}".repeat(1 << 18),
        "{k=\"".repeat(1 << 18),
        "{".repeat(1 << 20),
        "{#a ".repeat(1 << 18),
    ] {
        run(&format!("{line}\n# H\n"));
        run(&format!("# H {line}\n"));
        run(&format!("```{line}\nx\n```\n"));
        run(&format!("[a]: /u {line}\n\n[a]\n"));
        run(&format!("::: {line}\n"));
    }
}

#[test]
fn many_attribute_lines_definitions_and_alerts_are_handled() {
    let mut text = String::new();
    for i in 0..2000 {
        let _ = write!(
            text,
            "{{#h{i} .c{i}}}\n# T{i} {{k=v{i}}}\n\nterm {i}\n: def\n~ other\n\n> [!TIP]\n> {i}\n\n::: d{i}\n{{.p}}\npara\n:::\n\n"
        );
    }
    run(&text);
}

#[test]
fn nul_and_line_ending_mixes_are_handled() {
    let inputs = [
        "::: a\r\0\r\n:::\r",
        "{#\0}\r\n# H {.\0}\r",
        "T\r:\0\r\n~ \r",
        "> [!NOTE]\r> \0\r\n",
        "```{.a}\r\0\r```\r\n",
        "[a]: /u {#\0}\r\n\r\n[a]\r",
    ];
    for text in inputs {
        run(text);
    }
}

/// Pieces of `gfmx@1` block syntax that generated text is made of.
const SYNTAX: &[&str] = &[
    "a", " ", "\t", "\n", "\r", "\r\n", "\0", ":::", "::::", "{", "}", "{.a}", "{#b}", "k=v", "\"",
    ": ", "~ ", ":", "> ", "[!NOTE]", "[!tip]", "# ", "- ", "1. ", "    ", "```", "|", "-|-",
    "[a]: /u ", "[a]", "[^1]: ", "é", "===",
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
        rng_seed: RngSeed::Fixed(0x6766_6d78),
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
            let html = to_html_gfm(&parse_gfmx(&text));
            let _ = send.send((html.len(), start.elapsed()));
        });
        let (_, time) = receive.recv_timeout(limit).ok()?;
        best = Some(best.map_or(time, |best: std::time::Duration| best.min(time)));
    }
    best
}

/// Four times the text takes about four times as long, not sixteen.
#[test]
fn block_inputs_take_linear_time() {
    let limit = std::time::Duration::from_mins(1);
    let inputs: [(&str, Make); 8] = [
        ("closers inside 128 divs", |n| {
            "::: a\n".repeat(128) + &":::: \nx\n".repeat(n)
        }),
        ("div openers past the limit", |n| "::: a\n".repeat(n)),
        ("bare colon lines", |n| ":::\n".repeat(n)),
        ("terms and definitions", |n| "term\n: x\n".repeat(n)),
        ("loose terms and definitions", |n| {
            "term\n\n: x\n\n".repeat(n)
        }),
        ("attribute lines before a heading", |n| {
            let mut text = String::new();
            for i in 0..n {
                let _ = writeln!(text, "{{.a{i} k{i}=v}}");
            }
            text + "# H\n"
        }),
        ("one attribute line repeated", |n| {
            "{.a}\n".repeat(n) + "# H\n"
        }),
        ("alerts", |n| "> [!NOTE]\n> x\n\n".repeat(n)),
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
