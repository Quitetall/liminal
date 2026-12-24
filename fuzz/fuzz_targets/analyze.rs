//! One file through `liminal_workspace::analyze`, as the language server
//! and the site builder read it, with its graph kept and its body rendered
//! with every site option on.
//!
//! The input is text in `gfm@0.29`, or `\x01`, a byte that picks a dialect,
//! and text in that dialect (see `liminal_fuzz::choose`).
//!
//! Checks:
//! - every range the analysis gives is a slice of the text: a rename or an
//!   editor slices the text with it;
//! - at those places, a line and column read back as the same offset in
//!   UTF-8, UTF-16 and characters;
//! - the places of the body's links are in order and in its HTML, each
//!   naming a link of the file;
//! - for text without raw HTML (no `<`), the anchors are the ids of the
//!   rendered page (the oracle of `tests/anchors_oracle.rs`), but for one
//!   known difference (see below);
//! - analysed for its problems only, as `lim check` reads it (with every
//!   data file read only for its diagnostics), the file has the problems it
//!   has read whole and with its body rendered.

#![no_main]

use std::collections::BTreeSet;
use std::sync::Arc;

use libfuzzer_sys::fuzz_target;
use liminal_cir::view::GraphView;
use liminal_commonmark::Gfm;
use liminal_dialect::html::{Links, Page, SiteOptions, render_into};
use liminal_fuzz::{NAME, check_range, registry};
use liminal_workspace::{AnalyzeOptions, Anchor, Render, analyze};

/// The body of the page `lim build` renders for `text`, with heading ids
/// and no site option, as the anchors oracle renders it.
fn rendered(dialect: &'static dyn liminal_dialect::Dialect, text: &str) -> Option<String> {
    let lowered = liminal_fuzz::lower(dialect, text);
    let resolved = liminal_fuzz::resolve(dialect, text, &lowered.hir)?;
    let view = GraphView::new(&resolved.graph).expect("a resolved graph has a view");
    let document = view.document_at(NAME)?;
    let mut page = Page::new(registry(), Links::Verbatim).with_heading_ids();
    render_into(document, &mut page);
    Some(page.finish().html)
}

fuzz_target!(|data: &[u8]| {
    let (dialect, rest) = liminal_fuzz::choose(data, &Gfm);
    let text = liminal_fuzz::text(rest);
    let options = AnalyzeOptions {
        keep_graph: true,
        receipts: None,
        runs: None,
        render: Render::Body(SiteOptions::ALL),
        bare_data_over: None,
    };
    let file = analyze(registry(), NAME, Arc::from(&*text), dialect, &options);
    let checked = AnalyzeOptions {
        render: Render::Problems(SiteOptions::ALL),
        bare_data_over: Some(0),
        ..options
    };
    let checked = analyze(registry(), NAME, Arc::from(&*text), dialect, &checked);
    assert_eq!(
        checked.problems, file.problems,
        "the problems of a check differ from a build's"
    );

    let mut places = Vec::new();
    let mut check = |range: &std::ops::Range<usize>, what: &str| {
        check_range(&text, range, what);
        places.extend([range.start, range.end]);
    };
    for link in &file.links {
        check(&link.range, "a link");
        if let Some(range) = &link.destination_range {
            check(range, "a link's destination");
        }
        if let Some(fragment) = &link.fragment {
            std::hint::black_box(file.anchor_for(fragment));
        }
    }
    for definition in &file.definitions {
        check(&definition.range, "a link definition");
        check(
            &definition.destination_range,
            "a link definition's destination",
        );
    }
    for anchor in &file.anchors {
        check(&anchor.range, "an anchor");
        if let Some(range) = &anchor.id_range {
            check(range, "an anchor's id");
        }
    }
    for heading in &file.headings {
        check(&heading.range, "a heading");
        if let Some(range) = &heading.text_range {
            check(range, "a heading's text");
        }
    }
    for footnote in &file.footnotes {
        check(&footnote.range, "a footnote");
    }
    for reference in &file.footnote_references {
        check(&reference.range, "a footnote reference");
    }
    for range in &file.code_blocks {
        check(range, "a code block");
    }
    for (range, _) in &file.duplicate_ids {
        check(range, "a duplicate id");
    }
    places.extend((0..=text.len()).step_by(61));
    places.sort_unstable();
    places.dedup();
    for &at in places.iter().take(256) {
        liminal_fuzz::check_line_index(&text, &file.lines, at);
        std::hint::black_box(file.index.at(at));
    }

    if let Some(body) = &file.body {
        let mut at = 0;
        for (range, link) in &body.hrefs {
            assert!(
                at <= range.start && range.end <= body.html.len(),
                "body href {range:?} out of order or outside the HTML (previous ended at {at})"
            );
            check_range(&body.html, range, "a body href");
            assert!(
                *link < file.links.len(),
                "body href names link {link} of {}",
                file.links.len()
            );
            at = range.end;
        }
    }

    if !text.contains('<') {
        if let Some(html) = rendered(dialect, &text) {
            let expected = liminal_fuzz::html_ids(&html);
            let found: BTreeSet<&str> = file.anchors.iter().map(|a| a.id.as_str()).collect();
            let only_html: Vec<&String> = expected
                .iter()
                .filter(|id| !found.contains(id.as_str()))
                .collect();
            let only_analysis: Vec<&Anchor> = file
                .anchors
                .iter()
                .filter(|a| !expected.contains(&a.id))
                .collect();
            assert!(
                only_html.is_empty() && only_analysis.is_empty(),
                "{} anchors: only in the HTML {only_html:?}, only in the analysis \
                 {only_analysis:?}; the HTML {html:?}",
                dialect.id()
            );
        }
    }
});
