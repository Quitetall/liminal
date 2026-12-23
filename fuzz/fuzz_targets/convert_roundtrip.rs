//! The Markdown dialects through the graph and back out as text, as
//! `lim convert` writes it, and read again.
//!
//! Any text converts, and what is written reads back, without a panic.
//! Read back, it has no raw HTML with a tag GFM's tag filter disables live,
//! unless it is CommonMark written as CommonMark (law L8).
//! Equality is asserted only where `lim convert` would not refuse the
//! conversion: the emitter reports no loss, and the source was read
//! exactly as written (no diagnostic from its dialect or from resolving it;
//! see `misread` of `liminal_cli::Converted`). Then, as the dialects' round-trip tests say
//! (laws L1 and L7):
//! - the text written reads back, in the target dialect, to the HTML the
//!   source renders to in its own;
//! - written in its own dialect, writing it again gives the same text.
//!
//! Each input is converted from each Markdown dialect to itself, and one
//! pair of different dialects, picked by the input's length.

#![no_main]

use libfuzzer_sys::fuzz_target;
use liminal_cir::view::GraphView;
use liminal_commonmark::{CommonMark, Gfm, Gfmx};
use liminal_dialect::{Dialect, emit, pipeline};
use liminal_fuzz::{NAME, registry};

/// What converting a text gives.
struct Converted {
    /// The text written.
    written: String,
    /// Whether `lim convert` would write it without `--accept-loss`.
    lossless: bool,
    /// The raw HTML of the text read that has a tag GFM's filter disables
    /// live.
    live: Vec<String>,
}

/// `text` read as `from` and written as `to`. `None` if the graph is too
/// large to resolve.
fn convert(from: &'static dyn Dialect, to: &'static dyn Dialect, text: &str) -> Option<Converted> {
    let lowered = liminal_fuzz::lower(from, text);
    let resolved = liminal_fuzz::resolve(from, text, &lowered.hir)?;
    let misread = !lowered.parsed.diagnostics().is_empty() || !resolved.diagnostics.is_empty();
    let view = GraphView::new(&resolved.graph).expect("a resolved graph has a view");
    let (written, losses) = emit::convert(registry(), liminal_fuzz::document(&view), to)
        .expect("Markdown has an emitter");
    Some(Converted {
        written,
        lossless: losses.is_empty() && !misread,
        live: liminal_fuzz::live_raw_html(&view),
    })
}

/// The HTML of `text` read as `dialect`, as `lim compile` writes it.
fn html(dialect: &'static dyn Dialect, text: &str) -> Option<String> {
    pipeline::html(registry(), dialect, NAME, text)
        .ok()
        .map(|rendered| rendered.html)
}

fuzz_target!(|data: &[u8]| {
    let text = liminal_fuzz::text(data);
    let markdown: [&'static dyn Dialect; 3] = [&CommonMark, &Gfm, &Gfmx];
    let cross = [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)][data.len() % 6];
    let pairs = [(0, 0), (1, 1), (2, 2), cross];
    for (from, to) in pairs {
        let (from, to) = (markdown[from], markdown[to]);
        let Some(Converted {
            written: once,
            lossless,
            ..
        }) = convert(from, to, &text)
        else {
            continue;
        };
        let Some(Converted {
            written: twice,
            live,
            ..
        }) = convert(to, to, &once)
        else {
            continue;
        };
        // Only CommonMark read back as CommonMark keeps raw HTML live.
        if from.id() != CommonMark.id() || to.id() != CommonMark.id() {
            assert!(
                live.is_empty(),
                "{} to {} has live raw HTML read back: {live:?}; written {once:?}",
                from.id(),
                to.id()
            );
        }
        if !lossless {
            continue;
        }
        let (Some(read_back), Some(source)) = (html(to, &once), html(from, &text)) else {
            continue;
        };
        assert_eq!(
            read_back,
            source,
            "{} to {} reads back differently; written {once:?}",
            from.id(),
            to.id()
        );
        if from.id() == to.id() {
            assert_eq!(twice, once, "{} written twice differs", from.id());
        }
    }
});
