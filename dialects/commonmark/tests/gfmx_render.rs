//! The superset's HTML (`docs/design/superset-plan.md` section 7): divs,
//! alerts, definition lists, spans and math, the attributes an author
//! writes and the policy that names them, explicit heading ids, duplicate
//! ids, and long divs, alerts and definition lists written from pieces.
//!
//! Every snapshot renders the same through the syntax tree
//! (`to_html_gfm`), through the graph whole and through the graph a part
//! at a time.

use std::fmt::Write as _;

use liminal_commonmark::{Gfmx, parse_gfmx, to_html_gfm};
use liminal_dialect::html::{HtmlBackend, Links, Page, Rendered, attribute_name, render_into};
use liminal_dialect::view::{GraphView, NodeRef};
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_prose::PROSE_HTML;
use proptest::prelude::*;

/// Part sizes that split every node as far as it goes, and a few that put
/// several nodes in a part.
const SIZES: [usize; 4] = [0, 1, 20, 300];

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&Gfmx);
    registry
}

/// The HTML of `markdown` read as gfmx: the same through the tree, the
/// graph whole and the graph in parts, with nothing left unrendered.
fn html(markdown: &str) -> String {
    let tree = to_html_gfm(&parse_gfmx(markdown));
    let registry = registry();
    let whole = pipeline::html(&registry, &Gfmx, "page.md", markdown).expect("renders");
    assert_eq!(whole.html, tree, "graph and tree differ for {markdown:?}");
    assert!(whole.unrendered.is_empty(), "{:?}", whole.unrendered);
    let parsed = Gfmx.parse(markdown);
    for size in SIZES {
        let (parts, _) =
            pipeline::html_by_parts(&registry, &Gfmx, "page.md", markdown, &*parsed, size)
                .expect("renders in parts");
        assert_eq!(parts.html, tree, "in parts of {size} for {markdown:?}");
    }
    tree
}

/// What `markdown` renders as on a page with heading ids, as `lim build`
/// renders it.
fn with_heading_ids(markdown: &str) -> Rendered {
    let registry = registry();
    let resolved = pipeline::graph(&registry, &Gfmx, "page.md", markdown).expect("a graph");
    let view = GraphView::new(&resolved.graph).expect("a view");
    let document = view.documents().next().expect("a document");
    let mut page = Page::new(&registry, Links::Verbatim).with_heading_ids();
    render_into(document, &mut page);
    page.finish()
}

#[test]
fn divs_are_divs_on_their_own_lines() {
    assert_eq!(
        html("::: {#d .note k=v}\nText\n\n- a\n:::\n"),
        "<div id=\"d\" class=\"note\" data-k=\"v\">\n<p>Text</p>\n<ul>\n<li>a</li>\n</ul>\n</div>\n"
    );
    assert_eq!(
        html(":::: outer\n::: inner\n:::\n::::\n"),
        "<div class=\"outer\">\n<div class=\"inner\">\n</div>\n</div>\n"
    );
    // An attribute line puts a div around a paragraph.
    assert_eq!(
        html("{.p}\nText\n"),
        "<div class=\"p\">\n<p>Text</p>\n</div>\n"
    );
}

#[test]
fn alerts_use_githubs_markup() {
    for (marker, kind, title) in [
        ("NOTE", "note", "Note"),
        ("tip", "tip", "Tip"),
        ("Important", "important", "Important"),
        ("WARNING", "warning", "Warning"),
        ("CAUTION", "caution", "Caution"),
    ] {
        assert_eq!(
            html(&format!("> [!{marker}]\n> Be *careful*.\n")),
            format!(
                "<div class=\"markdown-alert markdown-alert-{kind}\">\n\
                 <p class=\"markdown-alert-title\">{title}</p>\n\
                 <p>Be <em>careful</em>.</p>\n</div>\n"
            )
        );
    }
    assert_eq!(
        html("{#a .x}\n> [!NOTE]\n> n\n"),
        "<div id=\"a\" class=\"markdown-alert markdown-alert-note x\">\n\
         <p class=\"markdown-alert-title\">Note</p>\n<p>n</p>\n</div>\n"
    );
}

#[test]
fn definition_lists_are_dl() {
    assert_eq!(
        html("Term\n: Def\n"),
        "<dl>\n<dt>Term</dt>\n<dd>\nDef\n</dd>\n</dl>\n"
    );
    assert_eq!(
        html("Term *a*\n\n: One\n\n: Two\n\n    more\n"),
        "<dl>\n<dt>Term <em>a</em></dt>\n<dd>\n<p>One</p>\n</dd>\n\
         <dd>\n<p>Two</p>\n<p>more</p>\n</dd>\n</dl>\n"
    );
    assert_eq!(
        html("A\n: x\n\nB\n: y\n"),
        "<dl>\n<dt>A</dt>\n<dd>\nx\n</dd>\n<dt>B</dt>\n<dd>\ny\n</dd>\n</dl>\n"
    );
}

#[test]
fn math_is_a_span_with_its_tex_escaped() {
    assert_eq!(
        html("$x<y$ and $$a & b$$\n"),
        "<p><span class=\"math inline\">\\(x&lt;y\\)</span> and \
         <span class=\"math display\">\\[a &amp; b\\]</span></p>\n"
    );
}

/// With no bibliography formatted, a citation is a span of its keys
/// holding its text as written, on one line, as pandoc writes it.
#[test]
fn a_citation_is_a_span_of_its_keys_and_its_text() {
    assert_eq!(
        html("[see @a&b, p. <3>;\n  -@{c.}]\n"),
        "<p><span class=\"citation\" data-cites=\"a&amp;b c.\">\
         [see @a&amp;b, p. &lt;3&gt;; -@{c.}]</span></p>\n"
    );
}

#[test]
fn spans_and_inline_elements_take_attributes() {
    assert_eq!(
        html("[a]{.kbd .x} [b]{#s} [c]{.underline} [d]{.mark} [e]{.dfn}\n"),
        "<p><kbd class=\"x\">a</kbd> <span id=\"s\">b</span> <u>c</u> \
         <mark>d</mark> <dfn>e</dfn></p>\n"
    );
    assert_eq!(
        html("`x`{.y} [l](/u \"t\"){#i} ![a](/i.png){width=50}\n"),
        "<p><code class=\"y\">x</code> <a href=\"/u\" title=\"t\" id=\"i\">l</a> \
         <img src=\"/i.png\" alt=\"a\" width=\"50\" /></p>\n"
    );
}

#[test]
fn blocks_take_attributes() {
    assert_eq!(
        html("## Choice {.decision status=accepted}\n"),
        "<h2 class=\"decision\" data-status=\"accepted\">Choice</h2>\n"
    );
    assert_eq!(
        html("```rust {#c .x}\nfn\n```\n"),
        "<pre id=\"c\" class=\"x\"><code class=\"language-rust\">fn\n</code></pre>\n"
    );
    assert_eq!(
        html("{#t}\n| a |\n|---|\n| b |\n"),
        "<table id=\"t\">\n<thead>\n<tr>\n<th>a</th>\n</tr>\n</thead>\n\
         <tbody>\n<tr>\n<td>b</td>\n</tr>\n</tbody>\n</table>\n"
    );
}

/// Pairs are written in key order, as `data-KEY` unless the key is on the
/// safe list; values are escaped.
#[test]
fn pairs_follow_the_policy() {
    assert_eq!(
        html(
            "[x]{onclick=\"alert(1)\" style=\"color:red\" href=h src=s lang=en dir=rtl \
             title=\"a&quot;<b>\" width=1 height=2 role=r aria-label=a data-x=1 ONLOAD=2}\n"
        ),
        "<p><span data-ONLOAD=\"2\" aria-label=\"a\" data-x=\"1\" dir=\"rtl\" height=\"2\" \
         data-href=\"h\" lang=\"en\" data-onclick=\"alert(1)\" role=\"r\" data-src=\"s\" \
         data-style=\"color:red\" title=\"a&quot;&lt;b&gt;\" width=\"1\">x</span></p>\n"
    );
}

/// Two pairs written under one HTML name (in any case) give one
/// attribute: a key written as the name itself beats one that becomes it,
/// and otherwise the first key wins. A link's or image's own title beats a
/// `title` pair.
#[test]
fn one_attribute_per_name() {
    assert_eq!(html("# H {x=1 data-x=2}\n"), "<h1 data-x=\"2\">H</h1>\n");
    assert_eq!(
        html("[t]{data-onclick=2 onclick=1}\n"),
        "<p><span data-onclick=\"2\">t</span></p>\n"
    );
    assert_eq!(
        html("[t]{x=1 X=2 Title=a title=b}\n"),
        "<p><span Title=\"a\" data-X=\"2\">t</span></p>\n"
    );
    assert_eq!(
        html("[a](x \"T\"){title=Q} ![i](y.png \"T2\"){title=Q2 lang=en}\n"),
        "<p><a href=\"x\" title=\"T\">a</a> \
         <img src=\"y.png\" alt=\"i\" title=\"T2\" lang=\"en\" /></p>\n"
    );
    assert_eq!(
        html("[a][r]\n\n[r]: b.md \"T\" {title=Q}\n"),
        "<p><a href=\"b.md\" title=\"T\">a</a></p>\n"
    );
    // With no Markdown title, the pair gives the title.
    assert_eq!(
        html("[a](x){title=Q}\n"),
        "<p><a href=\"x\" title=\"Q\">a</a></p>\n"
    );
}

#[test]
fn attribute_names_are_never_handlers() {
    for (key, name) in [
        ("onclick", Some("data-onclick")),
        ("OnLoad", Some("data-OnLoad")),
        ("style", Some("data-style")),
        ("Lang", Some("Lang")),
        ("ARIA-hidden", Some("ARIA-hidden")),
        ("data-", Some("data-")),
        (":k", Some("data-:k")),
        ("", None),
        ("1a", None),
        ("a b", None),
        ("a=b", None),
        ("a\"b", None),
        ("-a", None),
    ] {
        assert_eq!(attribute_name(key).as_deref(), name, "{key:?}");
    }
}

/// An `id` or `class` written as a pair is the span's id or classes,
/// escaped; an empty id and classes of white space are dropped.
#[test]
fn id_and_class_pairs_are_the_id_and_classes() {
    for (markdown, out) in [
        (r#"[x]{id="a" class="b c"}"#, r#"<span id="a" class="b c">"#),
        (
            r#"[x]{id="a<b" class="c&d"}"#,
            r#"<span id="a&lt;b" class="c&amp;d">"#,
        ),
        (r#"[x]{id="" class=" "}"#, "<span>"),
    ] {
        assert_eq!(
            html(markdown),
            format!("<p>{out}x</span></p>\n"),
            "{markdown}"
        );
    }
}

/// A name is one HTML keeps as it is, and none is an event handler or one
/// of `style`, `href`, `src`.
fn safe(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let kept = matches!(
        lower.as_str(),
        "lang" | "dir" | "title" | "width" | "height" | "role"
    ) || lower.starts_with("aria-")
        || lower.starts_with("data-");
    kept && name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
}

proptest! {
    /// The safety law: whatever key an author writes, the name it is
    /// written under is safe.
    #[test]
    fn no_key_is_written_unsafe(key in "\\PC{0,12}") {
        if let Some(name) = attribute_name(&key) {
            prop_assert!(safe(&name), "{key:?} as {name:?}");
        }
    }

    /// Whatever key and value an author writes, the span's tag has one
    /// attribute whose value stays inside its quotes: `id` or `class` for
    /// those keys, and a safe name for any other. An empty `id` or a
    /// `class` of white space gives none.
    #[test]
    fn no_pair_breaks_out_of_its_tag(
        key in "[A-Za-z_:][A-Za-z0-9_.:-]{0,10}",
        value in "[^\"\r\n]{0,16}",
    ) {
        let markdown = format!("[x]{{{key}=\"{value}\"}}\n");
        let out = html(&markdown);
        let own = key == "id" || key == "class";
        if out == "<p><span>x</span></p>\n" {
            prop_assert!(own, "{key:?}={value:?}");
            return Ok(());
        }
        let rest = out.strip_prefix("<p><span ").expect("a span");
        let (name, rest) = rest.split_once("=\"").expect("an attribute");
        if own {
            prop_assert_eq!(name, key.as_str());
        } else {
            prop_assert!(safe(name), "{name:?}");
        }
        let (escaped, rest) = rest.split_once('"').expect("a closing quote");
        prop_assert!(!escaped.contains(['<', '>']), "{escaped:?}");
        prop_assert_eq!(rest, ">x</span></p>\n");
    }
}

/// An explicit id is written on every page, takes no slug, and on a page
/// with heading ids is kept from every slug: `# B` then `# X {#b}` gives
/// `b-1` and `b`.
#[test]
fn explicit_ids_beat_slugs() {
    let markdown = "# B\n\n# X {#b}\n\n# B\n\n[s]{#c}\n\n# C\n";
    assert_eq!(
        with_heading_ids(markdown).html,
        "<h1 id=\"b-1\">B</h1>\n<h1 id=\"b\">X</h1>\n<h1 id=\"b-2\">B</h1>\n\
         <p><span id=\"c\">s</span></p>\n<h1 id=\"c-1\">C</h1>\n"
    );
    assert_eq!(
        html(markdown),
        "<h1>B</h1>\n<h1 id=\"b\">X</h1>\n<h1>B</h1>\n\
         <p><span id=\"c\">s</span></p>\n<h1>C</h1>\n"
    );
    assert!(with_heading_ids(markdown).duplicate_ids.is_empty());
}

/// An id given twice, by two authors' nodes or by an author and a
/// footnote, is reported; a footnote's own ids are not.
#[test]
fn duplicate_ids_are_found() {
    let rendered = with_heading_ids(
        "# A {#x}\n\n[s]{#x} and a note[^1] and again[^1]\n\n## N {#fn-1}\n\n[^1]: Note.\n",
    );
    let found: Vec<&str> = rendered.duplicate_ids.iter().map(String::as_str).collect();
    assert_eq!(found, ["fn-1", "x"]);
    assert!(
        with_heading_ids("[^1] [^1]\n\n[^1]: n\n")
            .duplicate_ids
            .is_empty()
    );
}

/// A long div, alert or definition list at the top of a document is
/// written from pieces, as it is whole.
#[test]
fn long_blocks_render_in_pieces() {
    let mut long = String::from("::: {#wrap .all}\n");
    for n in 0..120 {
        let _ = write!(long, "Paragraph {n} $x_{n}$.\n\n");
        if n % 10 == 0 {
            let _ = write!(long, "::: inner\nin {n}\n:::\n\n");
        }
    }
    long.push_str(":::\n\n> [!TIP]\n");
    for n in 0..120 {
        let _ = write!(long, "> Tip {n}.\n>\n");
    }
    long.push('\n');
    for n in 0..120 {
        let _ = write!(long, "Term {n}\n: Def {n}\n\n");
    }
    let out = html(&long);
    assert!(out.starts_with("<div id=\"wrap\" class=\"all\">\n<p>Paragraph 0"));
    assert_eq!(out.matches("<div").count(), 14, "{out}");
    assert_eq!(out.matches("<dl>").count(), 1);
    let registry = registry();
    let resolved = pipeline::graph(&registry, &Gfmx, "page.md", &long).expect("a graph");
    let view = GraphView::new(&resolved.graph).expect("a view");
    let document = view.documents().next().expect("a document");
    let kinds: Vec<&str> = document.children().map(NodeRef::kind).collect();
    assert_eq!(kinds, ["div", "alert", "definition-list"]);
    for node in document.children() {
        assert!(PROSE_HTML.pieces(node).is_some(), "{}", node.kind());
    }
}
