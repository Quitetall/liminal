//! Hostile input for `gfmx@1`'s inline syntax (attributes, bracketed
//! spans, math and citations) through the whole pipeline on a 1 MiB stack, the size
//! of a Windows main thread: parse, outline, lower, resolve, view, HTML
//! and emit.
//!
//! Each input must finish without a panic or a stack overflow and give the
//! same output on a second run. The inputs that could make a scan read
//! the same text again from each `{`, `$` or `[` must take time linear in
//! their length.

use std::fmt::Write as _;
use std::time::Duration;

use liminal_commonmark::Gfmx;
use liminal_dialect::html::{Links, render_document};
use liminal_dialect::limits::NESTING_MESSAGE;
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, emit, pipeline};
use liminal_id::ContentHash;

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
    let (emitted, losses) = emit::convert(&registry, document, &Gfmx).expect("emits");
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
        deep("[", "a", "]{.x}", DEPTH),
        deep("[a ", "b", " c]{#i}", DEPTH),
        deep("*", "a", "*{.x}", DEPTH),
        deep("[*", "a", "*{.x}]{.y}", DEPTH),
        deep("[", "$a$", "]{.x}", DEPTH),
        deep("$", "a", "{", DEPTH),
        deep("${", "a", "}$", DEPTH),
        deep("[@a ", "@b", "]", DEPTH),
        deep("", "a", "{.x}", DEPTH),
    ];
    for text in &inputs {
        run(text);
    }
    // Spans are cut at the limit, and the parser says so once.
    for text in [&inputs[0], &inputs[1]] {
        let parsed = Gfmx.parse(text);
        let messages: Vec<String> = parsed
            .diagnostics()
            .into_iter()
            .map(|diagnostic| diagnostic.message)
            .collect();
        assert_eq!(messages, [NESTING_MESSAGE], "for {:?}...", &text[..10]);
    }
}

/// Long lines of the pieces, and every pair of them, through the whole
/// pipeline.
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
    run(&"$".repeat(1 << 20));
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
            let html = liminal_commonmark::to_html_gfm(&liminal_commonmark::parse_gfmx(&text));
            let _ = send.send((html.len(), start.elapsed()));
        });
        let (_, time) = receive.recv_timeout(limit).ok()?;
        best = Some(best.map_or(time, |best: Duration| best.min(time)));
    }
    best
}

/// Pieces that a parser could read more than once: math openers whose
/// groups, comments or escapes never close, unclosed attribute specs and
/// quoted values, brackets before a span, and runs after words.
const PIECES: &[&str] = &[
    "$",
    "$$",
    "$a",
    "$a{",
    "${%",
    "$a%",
    "{$%",
    "$\\",
    "$}",
    "$$a{",
    "$a $",
    "$1$",
    "{",
    "{k=\"",
    "{k=\"{",
    "{.a",
    "{#",
    "{.a}",
    "a{.x}",
    "*a*{.x}",
    "[",
    "[a",
    "]{.x}",
    "![a]{.x}",
    "[^a]{.x}",
    "a@b.co{.x}",
    "`a`{.x}",
    "[@a]",
    "[see @a, p. 3; -@b]",
    "[@a;",
    "; @a]",
    "[@{",
    "[-@a `;` ",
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

/// Shapes whose later openers sit inside earlier ones' scans: math
/// openers inside a comment or a group, `[` openers before one `]{…}`,
/// citations' brackets inside others, and a long line after each.
#[test]
fn openers_inside_openers_take_linear_time() {
    let limit = Duration::from_secs(30);
    let shapes: [(&str, &str); 7] = [
        ("$a%", "\nx"),
        ("{%", "\n}"),
        ("$a{", "}"),
        ("[", "]{.x}"),
        ("{k=\"", "\""),
        ("[@a; ", "]"),
        ("[see ", "@a]"),
    ];
    for (unit, tail) in shapes {
        let mut times = Vec::new();
        for n in [20_000, 80_000] {
            let text = format!("{}{}", unit.repeat(n), tail.repeat(n));
            let Some(time) = render_time(&text, limit) else {
                panic!("{unit:?} x {n} took longer than {limit:?}");
            };
            times.push(time);
        }
        assert!(
            times[1] < times[0] * 8 + Duration::from_millis(200),
            "{unit:?}: {times:?}"
        );
    }
}

/// The attributes (an id, a class, a pair) every link of `node` holds.
fn link_attributes(node: &liminal_commonmark::Node) -> usize {
    let own = match (&node.kind, &node.attrs) {
        (liminal_commonmark::Kind::Link { .. }, Some(attrs)) => {
            usize::from(attrs.id.is_some()) + attrs.classes.len() + attrs.pairs.len()
        }
        _ => 0,
    };
    own + node.children.iter().map(link_attributes).sum::<usize>()
}

/// Links take a reference definition's attributes only up to a bound on
/// the whole document, so N links to a definition with N classes do not
/// make N² of them for every later stage to copy; links within the bound
/// take them all.
#[test]
fn reference_attributes_copied_to_links_are_bounded() {
    let spec = |n: usize| {
        (0..n)
            .map(|i| format!(".c{i}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let text = format!("{}\n\n[r]: /u {{{}}}\n", "[r] ".repeat(4000), spec(4000));
    let tree = liminal_commonmark::parse_gfmx(&text);
    let total = link_attributes(&tree);
    assert!(total <= 1 << 20, "{total}");
    assert!(total >= 4000, "{total}");
    let text = format!("{}\n\n[r]: /u {{{}}}\n", "[r] ".repeat(1000), spec(3));
    assert_eq!(
        link_attributes(&liminal_commonmark::parse_gfmx(&text)),
        3000
    );
}
