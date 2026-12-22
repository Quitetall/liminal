//! TeX to MathML, as a built site writes math (`SiteOptions::math`): the
//! input is TeX, put in a `gfmx@1` page as a `math` code block, as display
//! math and as inline math, and rendered with every site option on.
//!
//! No TeX may make the page fail, and none may put script on it. In what
//! the page writes for its math (the `math` code block's `<div>` and the
//! math `<span>`s): no live `<script` (or other tag GFM's tag filter
//! disables), no event handler attribute and no `javascript:` URL in any
//! tag, and no `javascript:` at all unless the TeX spells it. Outside the
//! math, the TeX is Markdown, whose raw HTML is the author's.

#![no_main]

use libfuzzer_sys::fuzz_target;
use liminal_cir::view::GraphView;
use liminal_commonmark::Gfmx;
use liminal_dialect::html::Links;

/// A Markdown page that holds `tex` three ways.
fn page(tex: &str) -> String {
    // A fence longer than any run of backticks in the TeX, so no line of
    // it closes the block.
    let mut longest = 0;
    let mut run = 0;
    for c in tex.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence} math\n{tex}\n{fence}\n\n$${tex}$$\n\nA $${tex}$$ and ${tex}$.\n")
}

/// What `html` writes for math: each element whose class starts with
/// `math `, to the end of the first element of its name that ends after
/// it. MathML and the fallback for TeX that does not render hold no
/// `<div>` or `<span>`.
fn math(html: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for (open, close) in [
        ("<div class=\"math ", "</div>"),
        ("<span class=\"math ", "</span>"),
    ] {
        let mut from = 0;
        while let Some(at) = html[from..].find(open) {
            let start = from + at;
            let end = html[start..]
                .find(close)
                .map_or(html.len(), |end| start + end + close.len());
            found.push(&html[start..end]);
            from = end;
        }
    }
    found
}

fuzz_target!(|data: &[u8]| {
    let tex = liminal_fuzz::text(data);
    let text = page(&tex);
    let lowered = liminal_fuzz::lower(&Gfmx, &text);
    let Some(resolved) = liminal_fuzz::resolve(&Gfmx, &text, &lowered.hir) else {
        return;
    };
    let view = GraphView::new(&resolved.graph).expect("a resolved graph has a view");
    let html = liminal_fuzz::site_page(liminal_fuzz::document(&view), Links::Verbatim).html;
    let regions = math(&html);
    assert!(
        !regions.is_empty(),
        "the math code block writes no math: {html:?}"
    );
    let spelled = tex.to_ascii_lowercase().contains("javascript");
    for region in regions {
        if let Some(tag) = liminal_fuzz::live_filtered_tag(region) {
            panic!("a live <{tag}> from TeX {tex:?}: {region:?}");
        }
        let scripted = liminal_fuzz::scripted_attributes(region);
        assert!(
            scripted.is_empty(),
            "script in attributes {scripted:?} from TeX {tex:?}: {region:?}"
        );
        assert!(
            spelled || !region.to_ascii_lowercase().contains("javascript:"),
            "javascript: from TeX {tex:?}: {region:?}"
        );
    }
});
