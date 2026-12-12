//! Hostile input for GFM's inline extensions (strikethrough, extended
//! autolinks and footnote references) through the whole GFM pipeline on a
//! 1 MiB stack, the size of a Windows main thread: parse, outline, lower,
//! resolve, view, HTML and emit.
//!
//! Each input must finish without a panic or a stack overflow and give the
//! same output on a second run. The inputs that could make a scan read
//! the same text again and again must take time linear in their length.

use std::fmt::Write as _;
use std::time::Duration;

use liminal_commonmark::Gfm;
use liminal_dialect::html::{Links, render_document};
use liminal_dialect::limits::NESTING_MESSAGE;
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, emit, pipeline};
use liminal_id::ContentHash;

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
fn run(text: &str) {
    let text = text.to_owned();
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || {
            let first = pipeline_output(&text);
            let second = pipeline_output(&text);
            assert!(first == second, "two runs differ");
        })
        .expect("thread starts")
        .join()
        .unwrap_or_else(|_| panic!("the pipeline panicked"));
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
        deep("~a ", "b", " a~", DEPTH),
        deep("~~a ", "b", " a~~", DEPTH),
        // GFM lets a link hold a link when a bracket opens between them.
        deep("[a ", "[x](/u)", " [y] b](/v)", DEPTH),
        deep("~", "a", "~", DEPTH),
        deep("*~", "a", "~*", DEPTH),
        deep("[^", "a", "]", DEPTH),
        deep("[^a ", "b", " c]", DEPTH),
        deep("[^", "a", "](/u)", DEPTH),
        deep("~a ", "b", "", DEPTH),
        deep("[^", "a", "", DEPTH),
        deep("", "a", "]", DEPTH),
        deep("~", "www.a.b", "~", DEPTH / 10),
        deep("[^a ", "b@c.de", " c]", DEPTH),
    ];
    for text in &inputs {
        run(text);
    }
    // Strikethrough and links are cut at the limit, and the parser says
    // so once.
    for text in [&inputs[0], &inputs[1], &inputs[2]] {
        let parsed = Gfm.parse(text);
        let messages: Vec<String> = parsed
            .diagnostics()
            .into_iter()
            .map(|diagnostic| diagnostic.message)
            .collect();
        assert_eq!(messages, [NESTING_MESSAGE], "for {:?}...", &text[..10]);
    }
}

/// Long lines of the extensions' characters, and every pair of the
/// pieces below, through the whole pipeline.
#[test]
fn long_lines_and_pairs_are_handled() {
    for piece in PIECES {
        run(&piece.repeat(10_000));
    }
    for first in PIECES {
        for second in PIECES {
            run(&format!("{first}{second}{first}\n{second}{first}{second}"));
        }
    }
    run(&format!("{}\0@\0.co\0", "a\0".repeat(1000)));
}

/// How long the fastest of three renders of `text` takes, or `None` if
/// one takes longer than `limit`. Each render runs on a thread of its
/// own, which is left behind if it runs over.
fn render_time(text: &str, limit: Duration) -> Option<Duration> {
    let mut best = None;
    for _ in 0..3 {
        let text = text.to_owned();
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let start = std::time::Instant::now();
            let html = liminal_commonmark::to_html_gfm(&liminal_commonmark::parse_gfm(&text));
            let _ = send.send((html.len(), start.elapsed()));
        });
        let (_, time) = receive.recv_timeout(limit).ok()?;
        best = Some(best.map_or(time, |best: Duration| best.min(time)));
    }
    best
}

/// Pieces that a parser could read more than once: long tilde runs,
/// emphasis that looks past tildes, `www.` and `_` chains in host names,
/// URL schemes, `@` signs between and inside addresses, footnote openers
/// and links nested in links.
const PIECES: &[&str] = &[
    "~",
    "~a",
    "~~a ",
    "a~~~",
    "*~",
    "_~~a",
    "www.",
    "www._",
    "_www.",
    "www.a_",
    "wwww.",
    "http://",
    "http://a_",
    "https://a.b/(",
    "ftp:",
    "x@",
    "@",
    "a.b@",
    "@a.",
    "mailto:a@",
    "xmpp:a@b/",
    "a@b.co ",
    "a@b.co *x* ",
    "[^",
    "[^a",
    "[^a]",
    "[^a ",
    "[a [x](/u) [y] ",
];

/// Each piece repeated: four times the text takes about four times as
/// long, not sixteen.
#[test]
fn repeated_pieces_take_linear_time() {
    let limit = Duration::from_secs(30);
    for piece in PIECES {
        let mut times = Vec::new();
        for n in [20_000, 80_000] {
            let Some(time) = render_time(&piece.repeat(n), limit) else {
                panic!("{piece:?} x {n} took longer than {limit:?}");
            };
            times.push(time);
        }
        assert!(
            times[1] < times[0] * 8 + Duration::from_millis(200),
            "{piece:?}: {times:?}"
        );
    }
}

/// Nested footnote openers and links in links: each `]` is read once.
#[test]
fn nested_brackets_take_linear_time() {
    let limit = Duration::from_secs(30);
    let shapes: [(&str, &str, &str); 3] = [
        ("[^", "a", "]"),
        ("[^a ", "b", " c]"),
        ("[a ", "[x](/u)", " [y] b](/v)"),
    ];
    for (open, middle, close) in shapes {
        let mut times = Vec::new();
        for n in [20_000, 80_000] {
            let Some(time) = render_time(&deep(open, middle, close, n), limit) else {
                panic!("{open:?} x {n} took longer than {limit:?}");
            };
            times.push(time);
        }
        assert!(
            times[1] < times[0] * 8 + Duration::from_millis(200),
            "{open:?}: {times:?}"
        );
    }
}

/// A run of tildes is read 100 at a time, and counted no further than
/// that: a run of a few hundred thousand is linear too.
#[test]
fn a_long_tilde_run_takes_linear_time() {
    let limit = Duration::from_secs(30);
    let mut times = Vec::new();
    for n in [100_000, 400_000] {
        let text = format!("a{}a", "~".repeat(n));
        let Some(time) = render_time(&text, limit) else {
            panic!("{n} tildes took longer than {limit:?}");
        };
        times.push(time);
    }
    assert!(
        times[1] < times[0] * 8 + Duration::from_millis(200),
        "{times:?}"
    );
}
