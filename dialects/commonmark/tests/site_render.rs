//! Prose rendered for a built site ([`SiteOptions`]): highlighted code,
//! file captions, MathML, heading anchors, tables that scroll and lazy
//! images. With every option off a page writes what `lim compile` writes.

use liminal_commonmark::{Gfm, Gfmx};
use liminal_dialect::html::{
    HtmlBackend as _, Links, Page, SiteOptions, render_document, render_into,
};
use liminal_dialect::view::{GraphView, NodeRef};
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_prose::PROSE_HTML;

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&Gfm);
    registry.register(&Gfmx);
    registry
}

/// `markdown` read as `dialect`, rendered on a page with heading ids and
/// `options`, as `lim build` renders a page.
fn page(dialect: &'static dyn Dialect, markdown: &str, options: SiteOptions) -> String {
    let registry = registry();
    let resolved = pipeline::graph(&registry, dialect, "page.md", markdown).expect("a graph");
    let view = GraphView::new(&resolved.graph).expect("a view");
    let document = view.documents().next().expect("a document");
    let mut page = Page::new(&registry, Links::Verbatim)
        .with_heading_ids()
        .with_site(options);
    render_into(document, &mut page);
    let rendered = page.finish();
    assert!(rendered.unrendered.is_empty(), "{:?}", rendered.unrendered);
    rendered.html
}

fn site(markdown: &str) -> String {
    page(&Gfmx, markdown, SiteOptions::ALL)
}

/// Options with only the one `set` turns on.
fn only(set: impl FnOnce(&mut SiteOptions)) -> SiteOptions {
    let mut options = SiteOptions::default();
    set(&mut options);
    options
}

const SAMPLE: &str = "# Title\n\n## Part {#own}\n\n```rust title=main.rs\nfn main() {}\n```\n\n\
                      ```math\n\\frac{a}{b}\n```\n\n$x^2$ and $$\\sum_i i$$\n\n\
                      | a | b |\n|---|--:|\n| 1 | 2 |\n\n![alt](pic.png \"t\")\n";

#[test]
fn with_every_option_off_a_page_is_what_compile_writes() {
    let registry = registry();
    for dialect in [&Gfm as &'static dyn Dialect, &Gfmx] {
        let resolved = pipeline::graph(&registry, dialect, "page.md", SAMPLE).expect("a graph");
        let view = GraphView::new(&resolved.graph).expect("a view");
        let document = view.documents().next().expect("a document");
        let compiled = render_document(&registry, document, Links::Verbatim).html;
        let mut page = Page::new(&registry, Links::Verbatim).with_site(SiteOptions::default());
        render_into(document, &mut page);
        assert_eq!(page.finish().html, compiled);
        assert_eq!(
            pipeline::html(&registry, dialect, "page.md", SAMPLE)
                .expect("renders")
                .html,
            compiled
        );
        for marker in ["hl-", "<math", "liminal-", "loading=", "<figure"] {
            assert!(!compiled.contains(marker), "{marker} in {compiled}");
        }
    }
}

#[test]
fn code_is_highlighted_with_classes_and_keeps_its_language_class() {
    let html = page(
        &Gfm,
        "```rust\nlet x = 1; // one\n```\n",
        only(|o| o.highlight = true),
    );
    assert!(
        html.starts_with("<pre><code class=\"language-rust\"><span class=\"hl-"),
        "{html}"
    );
    assert!(html.contains("<span class=\"hl-comment\">"), "{html}");
    assert!(html.ends_with("</code></pre>\n"), "{html}");
    assert!(!html.contains("style="), "{html}");
    // `language-` written by the author is not doubled, and still names
    // the language.
    let prefixed = page(
        &Gfm,
        "```language-rust\nlet x = 1;\n```\n",
        only(|o| o.highlight = true),
    );
    assert!(
        prefixed.starts_with("<pre><code class=\"language-rust\"><span"),
        "{prefixed}"
    );
}

#[test]
fn unknown_or_absent_languages_stay_plain_code() {
    for markdown in [
        "```no-such-language\na < b\n```\n",
        "```\na < b\n```\n",
        "    a < b\n",
    ] {
        let site = page(&Gfm, markdown, SiteOptions::ALL);
        let compiled = page(&Gfm, markdown, SiteOptions::default());
        assert_eq!(site, compiled, "{markdown:?}");
        assert!(site.contains("a &lt; b"), "{site}");
    }
}

#[test]
fn a_named_file_is_the_code_caption() {
    let html = site("```rust title=main.rs\nfn main() {}\n```\n");
    assert!(
        html.starts_with(
            "<figure class=\"liminal-code\">\n<figcaption>main.rs</figcaption>\n\
             <pre><code class=\"language-rust\"><span"
        ),
        "{html}"
    );
    assert!(html.ends_with("</code></pre>\n</figure>\n"), "{html}");
    let quoted = page(
        &Gfm,
        "```sh x title=\"my <file>.sh\" y\nls\n```\n",
        only(|o| o.code_captions = true),
    );
    assert_eq!(
        quoted,
        "<figure class=\"liminal-code\">\n<figcaption>my &lt;file&gt;.sh</figcaption>\n\
         <pre><code class=\"language-sh\">ls\n</code></pre>\n</figure>\n"
    );
    // Only after the language: a first word is the language, as in
    // `lim compile`.
    for markdown in [
        "```title=main.rs\nx\n```\n",
        "```rust subtitle=x\nx\n```\n",
        "```rust title=\nx\n```\n",
    ] {
        assert!(!site(markdown).contains("<figure"), "{markdown:?}");
    }
    // Captions are their own option.
    assert!(
        !page(
            &Gfm,
            "```rust title=main.rs\nx\n```\n",
            only(|o| o.highlight = true)
        )
        .contains("<figure")
    );
}

#[test]
fn math_is_mathml() {
    let html = site("$x^2$ and $$\\frac{a}{b}$$\n");
    assert!(
        html.starts_with("<p><span class=\"math inline\"><math display=\"inline\"><semantics>"),
        "{html}"
    );
    assert!(
        html.contains("<span class=\"math display\"><math display=\"block\">"),
        "{html}"
    );
    assert!(html.contains("<msup>"), "{html}");
    assert!(html.contains("<mfrac>"), "{html}");
    let block = site("```math\n\\sum_{i=1}^n i\n```\n");
    assert!(
        block.starts_with("<div class=\"math display\"><math display=\"block\">"),
        "{block}"
    );
    assert!(block.ends_with("</math></div>\n"), "{block}");
    // GFM has no `$` math, but GitHub renders a `math` block.
    let gfm = page(&Gfm, "```math\nx\n```\n", only(|o| o.math = true));
    assert!(
        gfm.starts_with("<div class=\"math display\"><math"),
        "{gfm}"
    );
}

#[test]
fn malformed_math_is_its_source_and_the_page_still_renders() {
    let html = site("Before $x^$ after.\n\n```math\n\\left( x\n```\n");
    assert!(
        html.contains("<span class=\"math inline\"><code class=\"math-error\" title=\""),
        "{html}"
    );
    assert!(html.contains("\">x^</code></span> after.</p>"), "{html}");
    assert!(
        html.contains("<div class=\"math display\"><code class=\"math-error\""),
        "{html}"
    );
}

/// TeX written to put markup on the page renders as math or as its
/// escaped source, inline, display and in a `math` block. (TeX with an
/// unclosed group is not `$` math at all, and the Markdown around it is
/// the author's own; in a `math` block it is TeX.)
#[test]
fn math_never_writes_markup() {
    let hostile = [
        r"\text{<img src=x onerror=alert(1)>}",
        r"\operatorname{<script>}",
        r"x</annotation><img src=x>",
        r#"a"onmouseover="b"#,
    ];
    let mut pages = Vec::new();
    for tex in hostile {
        pages.push(format!("${tex}$\n"));
        pages.push(format!("$${tex}$$\n"));
        pages.push(format!("```math\n{tex}\n```\n"));
    }
    pages.push("```math\n\\text{<img src=x onerror=alert(1)>\n```\n".to_owned());
    for markdown in pages {
        let html = site(&markdown);
        assert!(html.contains("class=\"math "), "{markdown:?}: {html}");
        let lower = html.to_ascii_lowercase();
        assert!(!lower.contains("<img"), "{markdown:?}: {html}");
        assert!(!lower.contains("<script"), "{markdown:?}: {html}");
        assert!(!lower.contains("onmouseover=\""), "{markdown:?}: {html}");
    }
}

#[test]
fn headings_link_to_themselves_outside_their_text() {
    let html = site("# Hello, *World*\n\n## Hello, World! {#own}\n\n## !!!\n");
    assert_eq!(
        html,
        "<div class=\"liminal-heading\"><h1 id=\"hello-world\">Hello, <em>World</em></h1>\
         <a class=\"liminal-anchor\" href=\"#hello-world\" aria-label=\"Link to this section: Hello, World\">#</a></div>\n\
         <div class=\"liminal-heading\"><h2 id=\"own\">Hello, World!</h2>\
         <a class=\"liminal-anchor\" href=\"#own\" aria-label=\"Link to this section: Hello, World!\">#</a></div>\n\
         <h2>!!!</h2>\n"
    );
    // Without heading ids there is nothing to link to.
    let registry = registry();
    let resolved = pipeline::graph(&registry, &Gfm, "page.md", "# A\n").expect("a graph");
    let view = GraphView::new(&resolved.graph).expect("a view");
    let document = view.documents().next().expect("a document");
    let mut plain = Page::new(&registry, Links::Verbatim).with_site(SiteOptions::ALL);
    render_into(document, &mut plain);
    assert_eq!(plain.finish().html, "<h1>A</h1>\n");
}

#[test]
fn tables_scroll_in_a_div() {
    let html = page(
        &Gfm,
        "| a | b |\n|---|--:|\n| 1 | 2 |\n",
        only(|o| o.table_scroll = true),
    );
    assert_eq!(
        html,
        "<div class=\"liminal-table\">\n<table>\n<thead>\n<tr>\n<th>a</th>\n<th align=\"right\">b</th>\n\
         </tr>\n</thead>\n<tbody>\n<tr>\n<td>1</td>\n<td align=\"right\">2</td>\n</tr>\n</tbody>\n\
         </table>\n</div>\n"
    );
}

/// The table writer that writes a long table from pieces wraps it too.
#[test]
fn tables_written_in_pieces_scroll_too() {
    let registry = registry();
    let markdown = "| a |\n|---|\n| 1 |\n| 2 |\n";
    let resolved = pipeline::graph(&registry, &Gfm, "page.md", markdown).expect("a graph");
    let view = GraphView::new(&resolved.graph).expect("a view");
    let document = view.documents().next().expect("a document");
    let table: NodeRef<'_> = document.children().next().expect("a table");
    let mut whole = Page::new(&registry, Links::Verbatim).with_site(SiteOptions::ALL);
    render_into(document, &mut whole);
    let mut page = Page::new(&registry, Links::Verbatim).with_site(SiteOptions::ALL);
    let mut writer = PROSE_HTML.pieces(table).expect("a table writer");
    assert!(writer.piece(table, &mut page) && writer.finish(&mut page));
    assert_eq!(page.finish().html, whole.finish().html);
}

#[test]
fn images_load_lazily() {
    let html = page(
        &Gfmx,
        "![a *b*](p.png \"t\") ![c](q.png){.x}\n",
        only(|o| o.lazy_images = true),
    );
    assert_eq!(
        html,
        "<p><img src=\"p.png\" alt=\"a b\" title=\"t\" loading=\"lazy\" decoding=\"async\" /> \
         <img src=\"q.png\" alt=\"c\" class=\"x\" loading=\"lazy\" decoding=\"async\" /></p>\n"
    );
}

/// A footnote's back link asks for its `↩` as text, which a browser could
/// otherwise draw as a colour emoji; `lim compile` writes what cmark-gfm
/// writes.
#[test]
fn back_links_ask_for_text() {
    let markdown = "a[^n] b[^n]\n\n[^n]: note\n";
    let html = page(&Gfm, markdown, only(|o| o.text_symbols = true));
    assert_eq!(html.matches("\u{21a9}\u{fe0e}").count(), 2, "{html}");
    assert!(
        html.contains("aria-label=\"Back to reference 1\">\u{21a9}\u{fe0e}</a>"),
        "{html}"
    );
    let compiled = page(&Gfm, markdown, SiteOptions::default());
    assert_eq!(compiled.matches('\u{21a9}').count(), 2, "{compiled}");
    assert!(!compiled.contains('\u{fe0e}'), "{compiled}");
}

/// Short code and short table cells that a browser could break at a hyphen
/// or slash are kept on one line; longer ones, and ones with a space, are
/// not.
#[test]
fn short_code_and_cells_with_a_hyphen_stay_on_one_line() {
    let html = page(
        &Gfmx,
        "Use `--shelf`, `ls`, `stockpot add rice --qty 2` and `x`{.k}`a-b`.\n\n\
         | when | what | note |\n|---|---|---|\n| 2026-12-28 | milk | best before 2026-12-28 |\n",
        only(|o| o.nowrap = true),
    );
    assert!(
        html.contains("<code class=\"liminal-nowrap\">--shelf</code>"),
        "{html}"
    );
    assert!(html.contains("<code>ls</code>"), "{html}");
    assert!(
        html.contains("<code>stockpot add rice --qty 2</code>"),
        "{html}"
    );
    assert!(
        html.contains("<td class=\"liminal-nowrap\">2026-12-28</td>"),
        "{html}"
    );
    assert!(html.contains("<td>milk</td>"), "{html}");
    assert!(html.contains("<td>best before 2026-12-28</td>"), "{html}");
    let plain = page(&Gfmx, "`--shelf`\n", SiteOptions::default());
    assert_eq!(plain, "<p><code>--shelf</code></p>\n");
}

/// A task's box is named by the task on a site page, so that a screen
/// reader says what is done; `lim compile` writes what cmark-gfm writes.
#[test]
fn task_boxes_are_named_by_their_task() {
    let markdown = "- [x] Fit the *new*\n  lock\n- [ ] Print \"the\" sheet\n";
    let html = page(&Gfm, markdown, only(|o| o.labels = true));
    assert_eq!(
        html,
        "<ul>\n<li><input type=\"checkbox\" checked=\"\" disabled=\"\" aria-label=\"Fit the new lock\" /> \
         Fit the <em>new</em>\nlock</li>\n\
         <li><input type=\"checkbox\" disabled=\"\" aria-label=\"Print &quot;the&quot; sheet\" /> \
         Print &quot;the&quot; sheet</li>\n</ul>\n"
    );
    let compiled = page(&Gfm, "- [ ] a\n", SiteOptions::default());
    assert_eq!(
        compiled,
        "<ul>\n<li><input type=\"checkbox\" disabled=\"\" /> a</li>\n</ul>\n"
    );
}
