//! Any dialect, the whole way: parse, lower, resolve, and render as a page
//! of a built site with every site option on, with links as written and
//! as the site writes them.
//!
//! The input is text in `gfmx@1`, or `\x01`, a byte that picks a dialect,
//! and text in that dialect (see `liminal_fuzz::choose`).
//!
//! Checks:
//! - lowering never fails, and every graph a dialect lowers resolves;
//! - each link's place in the HTML is in order and in the HTML;
//! - read as GFM or the superset, no raw HTML has a tag GFM's tag filter
//!   disables live (law L8);
//! - rendered a part at a time, the HTML and diagnostics are those of the
//!   whole (`tests/parts.rs` in `liminal-cli`).

#![no_main]

use std::collections::BTreeMap;

use libfuzzer_sys::fuzz_target;
use liminal_cir::view::GraphView;
use liminal_commonmark::{Gfm, Gfmx};
use liminal_dialect::html::Links;
use liminal_dialect::{Dialect, pipeline};
use liminal_fuzz::{NAME, registry};

fuzz_target!(|data: &[u8]| {
    let (dialect, rest) = liminal_fuzz::choose(data, &Gfmx);
    let text = liminal_fuzz::text(rest);
    let lowered = liminal_fuzz::lower(dialect, &text);
    let Some(resolved) = liminal_fuzz::resolve(dialect, &text, &lowered.hir) else {
        return;
    };
    let view = GraphView::new(&resolved.graph).expect("a resolved graph has a view");
    let document = liminal_fuzz::document(&view);

    liminal_fuzz::site_page(document, Links::Verbatim);
    if dialect.id() == Gfm.id() || dialect.id() == Gfmx.id() {
        let live = liminal_fuzz::live_raw_html(&view);
        assert!(
            live.is_empty(),
            "live raw HTML read as {}: {live:?}",
            dialect.id()
        );
    }
    let renamed = BTreeMap::from([("other.md".to_owned(), "other.md.html".to_owned())]);
    let links = Links::Site {
        page: "dir/input.html",
        renamed: &renamed,
    };
    liminal_fuzz::site_page(document, links);
    drop(view);
    drop(resolved);

    // The same in parts.
    let size = [0, 1, 20, 300][rest.len() % 4];
    let whole = pipeline::html_of(registry(), dialect, NAME, &text, lowered.hir)
        .expect("what resolved renders");
    let (parts, found) =
        pipeline::html_by_parts(registry(), dialect, NAME, &text, &*lowered.parsed, size)
            .expect("what renders whole renders in parts");
    assert_eq!(parts, whole, "{} rendered in parts of {size}", dialect.id());
    let found: Vec<_> = found
        .into_iter()
        .filter(|d| !d.message.ends_with(" is given to more than one element"))
        .collect();
    assert_eq!(
        liminal_dialect::in_source_order(lowered.parsed.diagnostics(), found),
        lowered.diagnostics,
        "{} diagnostics in parts of {size}",
        dialect.id()
    );
});
