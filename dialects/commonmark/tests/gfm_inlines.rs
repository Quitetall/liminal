//! GFM's inline extensions, case by case, against cmark-gfm 0.29.0.gfm.14
//! (`--unsafe` with all six extensions): strikethrough, extended
//! autolinks, and footnote references to labels the document does not
//! define, which stay their source text. The expected HTML is cmark-gfm's
//! output for each input, checked through the syntax tree and through the
//! graph, as in `gfm_spec.rs`.
//!
//! References to defined labels are tested in `src/inlines.rs` against a
//! hand-filled footnote map, and through whole documents in `gfm_spec.rs`
//! (`footnotes`) and here, for labels that hold NUL.

use liminal_commonmark::{Gfm, Kind, Node};
use liminal_dialect::schema::check;
use liminal_dialect::view::GraphView;
use liminal_dialect::{Registry, pipeline};
use liminal_prose::PROSE;

const STRIKETHROUGH: &[(&str, &str)] = &[
    ("~a ~~b~~ c~\n", "<p><del>a <del>b</del> c</del></p>\n"),
    ("~~a ~b~ c~~\n", "<p><del>a <del>b</del> c</del></p>\n"),
    ("*a ~b* c~\n", "<p><em>a ~b</em> c~</p>\n"),
    ("~~a **b~~ c**\n", "<p><del>a **b</del> c**</p>\n"),
    ("~a~~b~\n", "<p><del>a~~b</del></p>\n"),
    (
        "a~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~b~\n",
        "<p>a~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~<del>b</del></p>\n",
    ),
    (
        "a~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~b~~ c\n",
        "<p>a~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~<del>b</del> c</p>\n",
    ),
    ("a~~b~~c\n", "<p>a<del>b</del>c</p>\n"),
    ("~ a ~\n", "<p>~ a ~</p>\n"),
    ("~~a~ b~~\n", "<p>~~a~ b~~</p>\n"),
    ("~~*a~~*\n", "<p><del>*a</del>*</p>\n"),
    ("[~a](b)~\n", "<p><a href=\"b\">~a</a>~</p>\n"),
    ("~[a~](b)\n", "<p>~<a href=\"b\">a~</a></p>\n"),
    ("~a\n~b~\n", "<p>~a\n<del>b</del></p>\n"),
    ("~a~~~b~\n", "<p><del>a~~~b</del></p>\n"),
    ("~__~~a Z_\n", "<p>~_<em>~~a Z</em></p>\n"),
    (".__~~a Z_\n", "<p>._<em>~~a Z</em></p>\n"),
    ("x__~~a Z_\n", "<p>x__~~a Z_</p>\n"),
    ("~**~~a Z*\n", "<p>~*<em>~~a Z</em></p>\n"),
    // Emphasis looks past tildes for its neighbours.
    ("x~~*.a*\n", "<p>x~~*.a*</p>\n"),
    ("*a.*~~x\n", "<p>*a.*~~x</p>\n"),
    ("~~*.a**\n", "<p>~~<em>.a</em>*</p>\n"),
];

const WWW: &[(&str, &str)] = &[
    // An underscore in the last two labels keeps a host from linking,
    // unless it has more than 10 dots: cmark-gfm then skips the rule, its
    // fix for advisory GHSA-29g3-96g3-jg6c. The scan stops before the
    // subject's last byte, so a dot there does not count.
    (
        "www.a.a.a.a.a.a.a.a.a.b_c.d_e\n",
        "<p><a href=\"http://www.a.a.a.a.a.a.a.a.a.b_c.d_e\">www.a.a.a.a.a.a.a.a.a.b_c.d_e</a></p>\n",
    ),
    (
        "www.1.2.3.4.5.6.7.8.9.0_.com\n",
        "<p><a href=\"http://www.1.2.3.4.5.6.7.8.9.0_.com\">www.1.2.3.4.5.6.7.8.9.0_.com</a></p>\n",
    ),
    (
        "x www.a.a.a.a.a.a.a.a.a._._ y\n",
        "<p>x <a href=\"http://www.a.a.a.a.a.a.a.a.a\">www.a.a.a.a.a.a.a.a.a</a>.<em>.</em> y</p>\n",
    ),
    (
        "www.a.a.a.a.a.a.a.a.b_c.d_e\n",
        "<p>www.a.a.a.a.a.a.a.a.b_c.d_e</p>\n",
    ),
    (
        "www.a.a.a.a.a.a.a.a.a.a_.\n",
        "<p>www.a.a.a.a.a.a.a.a.a.a_.</p>\n",
    ),
    ("www..\n", "<p><a href=\"http://www\">www</a>..</p>\n"),
    ("www.x\n", "<p><a href=\"http://www.x\">www.x</a></p>\n"),
    (
        "www._www.x\n",
        "<p>www._<a href=\"http://www.x\">www.x</a></p>\n",
    ),
    ("[a www.x.com\n", "<p>[a www.x.com</p>\n"),
    (
        "[a] www.x.com\n",
        "<p>[a] <a href=\"http://www.x.com\">www.x.com</a></p>\n",
    ),
    (
        "x\twww.x.com\n",
        "<p>x\t<a href=\"http://www.x.com\">www.x.com</a></p>\n",
    ),
    ("x\u{a0}www.x.com\n", "<p>x\u{a0}www.x.com</p>\n"),
    (
        "*www.x.com*\n",
        "<p><em><a href=\"http://www.x.com\">www.x.com</a></em></p>\n",
    ),
    (
        "_www.x.com_\n",
        "<p><em><a href=\"http://www.x.com\">www.x.com</a></em></p>\n",
    ),
    (
        "(www.x.com)\n",
        "<p>(<a href=\"http://www.x.com\">www.x.com</a>)</p>\n",
    ),
    (
        "~www.x.com~\n",
        "<p><del><a href=\"http://www.x.com\">www.x.com</a></del></p>\n",
    ),
    (
        "www.x.com/a\\_b\n",
        "<p><a href=\"http://www.x.com/a%5C_b\">www.x.com/a\\_b</a></p>\n",
    ),
    (
        "www.x.com/&amp;\n",
        "<p><a href=\"http://www.x.com/\">www.x.com/</a>&amp;</p>\n",
    ),
    (
        "www.x.com\"\n",
        "<p><a href=\"http://www.x.com\">www.x.com</a>&quot;</p>\n",
    ),
    (
        "www.x.com'\n",
        "<p><a href=\"http://www.x.com\">www.x.com</a>'</p>\n",
    ),
    (
        "www.x.com;\n",
        "<p><a href=\"http://www.x.com\">www.x.com</a>;</p>\n",
    ),
    (
        "www.x.com&;\n",
        "<p><a href=\"http://www.x.com&amp;\">www.x.com&amp;</a>;</p>\n",
    ),
    (
        "www.x.com/a&b;\n",
        "<p><a href=\"http://www.x.com/a\">www.x.com/a</a>&amp;b;</p>\n",
    ),
    ("www.a_\n", "<p><a href=\"http://www.a\">www.a</a>_</p>\n"),
    ("awww.x.com\n", "<p>awww.x.com</p>\n"),
    (
        "www.x.com/<b>\n",
        "<p><a href=\"http://www.x.com/\">www.x.com/</a><b></p>\n",
    ),
];

const URLS: &[(&str, &str)] = &[
    ("http://a.b_c.d_e\n", "<p>http://a.b_c.d_e</p>\n"),
    (
        "http://a.a.a.a.a.a.a.a.a.b_c.d_e\n",
        "<p>http://a.a.a.a.a.a.a.a.a.b_c.d_e</p>\n",
    ),
    (
        "http://a.a.a.a.a.a.a.a.a.a.b_c.d_e\n",
        "<p><a href=\"http://a.a.a.a.a.a.a.a.a.a.b_c.d_e\">http://a.a.a.a.a.a.a.a.a.a.b_c.d_e</a></p>\n",
    ),
    (
        "HTTP://X.COM\n",
        "<p><a href=\"HTTP://X.COM\">HTTP://X.COM</a></p>\n",
    ),
    (
        "xhttp://x.com 1http://x.com\n",
        "<p>xhttp://x.com 1<a href=\"http://x.com\">http://x.com</a></p>\n",
    ),
    ("http://_x.com\n", "<p>http://_x.com</p>\n"),
    ("http://x\n", "<p><a href=\"http://x\">http://x</a></p>\n"),
    ("http://a_b.c\n", "<p>http://a_b.c</p>\n"),
    (
        "https://x.y.z/a(b)c)\n",
        "<p><a href=\"https://x.y.z/a(b)c\">https://x.y.z/a(b)c</a>)</p>\n",
    ),
    (
        "http://x.com>\n",
        "<p><a href=\"http://x.com%3E\">http://x.com&gt;</a></p>\n",
    ),
    (
        "http://x.com/&#65;\n",
        "<p><a href=\"http://x.com/&amp;#65\">http://x.com/&amp;#65</a>;</p>\n",
    ),
    ("http://a_\n", "<p><a href=\"http://a\">http://a</a>_</p>\n"),
    (
        "[http://x.com](/u)\n",
        "<p><a href=\"/u\">http://x.com</a></p>\n",
    ),
    (
        "![http://x.com](/u)\n",
        "<p><img src=\"/u\" alt=\"http://x.com\" /></p>\n",
    ),
    (
        "*http://x.com*\n",
        "<p><em><a href=\"http://x.com\">http://x.com</a></em></p>\n",
    ),
    (
        "ftp://a.b/c.\n",
        "<p><a href=\"ftp://a.b/c\">ftp://a.b/c</a>.</p>\n",
    ),
    (
        "http://é.fr/x\n",
        "<p><a href=\"http://%C3%A9.fr/x\">http://é.fr/x</a></p>\n",
    ),
];

const EMAILS: &[(&str, &str)] = &[
    (
        "a+b@c.d\n",
        "<p><a href=\"mailto:a+b@c.d\">a+b@c.d</a></p>\n",
    ),
    ("a@b.c.\n", "<p><a href=\"mailto:a@b.c\">a@b.c</a>.</p>\n"),
    ("a@b.c-\n", "<p>a@b.c-</p>\n"),
    ("@b.c\n", "<p>@b.c</p>\n"),
    ("a.@b.c\n", "<p><a href=\"mailto:a.@b.c\">a.@b.c</a></p>\n"),
    (".a@b.c\n", "<p><a href=\"mailto:.a@b.c\">.a@b.c</a></p>\n"),
    ("a@-b.c\n", "<p><a href=\"mailto:a@-b.c\">a@-b.c</a></p>\n"),
    (
        "a@b.c@d.e\n",
        "<p>a@<a href=\"mailto:b.c@d.e\">b.c@d.e</a></p>\n",
    ),
    (
        "MAILTO:a@b.c\n",
        "<p>MAILTO:<a href=\"mailto:a@b.c\">a@b.c</a></p>\n",
    ),
    (
        "xmpp:a@b.c/d/e\n",
        "<p><a href=\"xmpp:a@b.c/d/e\">xmpp:a@b.c/d/e</a></p>\n",
    ),
    (
        "mailto:@b.c\n",
        "<p><a href=\"mailto:@b.c\">mailto:@b.c</a></p>\n",
    ),
    ("xmpp:a@b.c/\n", "<p>xmpp:a@b.c/</p>\n"),
    ("a@b.c/d\n", "<p><a href=\"mailto:a@b.c\">a@b.c</a>/d</p>\n"),
    ("é@b.c\n", "<p>é@b.c</p>\n"),
    ("a@b.cé\n", "<p><a href=\"mailto:a@b.c\">a@b.c</a>é</p>\n"),
    ("*a*@b.c\n", "<p><em>a</em>@b.c</p>\n"),
    (
        "a\\_b@c.d\n",
        "<p><a href=\"mailto:a_b@c.d\">a_b@c.d</a></p>\n",
    ),
    (
        "a&#95;b@c.d\n",
        "<p><a href=\"mailto:a_b@c.d\">a_b@c.d</a></p>\n",
    ),
    (
        "x:mailto:a@b.c\n",
        "<p>x:<a href=\"mailto:a@b.c\">mailto:a@b.c</a></p>\n",
    ),
    (
        "xmpp:mailto:a@b.c\n",
        "<p><a href=\"xmpp:mailto:a@b.c\">xmpp:mailto:a@b.c</a></p>\n",
    ),
    (
        "a@b_c.d\n",
        "<p><a href=\"mailto:a@b_c.d\">a@b_c.d</a></p>\n",
    ),
    ("a@1.2\n", "<p>a@1.2</p>\n"),
    ("a@b.c\\\n", "<p><a href=\"mailto:a@b.c\">a@b.c</a>\\</p>\n"),
    (
        "[a foo@bar.com\n",
        "<p>[a <a href=\"mailto:foo@bar.com\">foo@bar.com</a></p>\n",
    ),
    (
        "[foo@bar.com](/u)\n",
        "<p><a href=\"/u\">foo@bar.com</a></p>\n",
    ),
    (
        "![foo@bar.com](/u)\n",
        "<p><img src=\"/u\" alt=\"foo@bar.com\" /></p>\n",
    ),
    (
        "p@xmpp:a@b.c\n",
        "<p>p@xmpp:<a href=\"mailto:a@b.c\">a@b.c</a></p>\n",
    ),
    (
        "phttp://x@y.co&#64;www._\n",
        "<p>phttp://x@<a href=\"mailto:y.co@www\">y.co@www</a>._</p>\n",
    ),
    (
        "mailto:a@b.cx@y.co\n",
        "<p>mailto:a@<a href=\"b.cx@y.co\">b.cx@y.co</a></p>\n",
    ),
    (
        "www.a@b.com\n",
        "<p><a href=\"http://www.a@b.com\">www.a@b.com</a></p>\n",
    ),
];

const UNKNOWN_FOOTNOTES: &[(&str, &str)] = &[
    ("a [^*foo*] b\n", "<p>a [^*foo*] b</p>\n"),
    ("*x [^a*] y*\n", "<p><em>x [^a*] y</em></p>\n"),
    ("[^a  \nb] c\n", "<p>[^a  \nb] c</p>\n"),
    ("[^a\n   b] c\n", "<p>[^a\nb] c</p>\n"),
    ("![^a](/u)\n", "<p>!<a href=\"/u\">^a</a></p>\n"),
    ("[^a](/u)\n", "<p><a href=\"/u\">^a</a></p>\n"),
    ("x [^] y\n", "<p>x [^] y</p>\n"),
    ("[^*a*][]\n", "<p>[^*a*][]</p>\n"),
    (
        "[^a foo@bar.com] x\n",
        "<p>[^a <a href=\"mailto:foo@bar.com\">foo@bar.com</a>] x</p>\n",
    ),
    ("[\\^a*b*] x\n", "<p>[^a<em>b</em>] x</p>\n"),
    ("[^a ![b](/c) d] x\n", "<p>[^a ![b](/c) d] x</p>\n"),
    ("[^a <b> c] x\n", "<p>[^a &lt;b&gt; c] x</p>\n"),
    ("[^[^a]] x\n", "<p>[^[^a]] x</p>\n"),
    (
        "[^x `c` <b> [y](/u)] z\n",
        "<p>[^x <code>c</code> <b> <a href=\"/u\">y</a>] z</p>\n",
    ),
    ("[^www.x.com] y\n", "<p>[^www.x.com] y</p>\n"),
    ("~~[^a~~]\n", "<p>~~[^a~~]</p>\n"),
];

/// References to labels the document defines, where cmark-gfm reads NUL
/// as U+FFFD on both sides, so that they match.
const DEFINED_FOOTNOTES: &[(&str, &str)] = &[
    (
        "x[^a\0b]\n\n[^a\0b]: long hidden note\n",
        "<p>x<sup class=\"footnote-ref\"><a href=\"#fn-a%EF%BF%BDb\" id=\"fnref-a%EF%BF%BDb\" data-footnote-ref>1</a></sup></p>\n\
         <section class=\"footnotes\" data-footnotes>\n<ol>\n<li id=\"fn-a%EF%BF%BDb\">\n\
         <p>long hidden note <a href=\"#fnref-a%EF%BF%BDb\" class=\"footnote-backref\" data-footnote-backref \
         data-footnote-backref-idx=\"1\" aria-label=\"Back to reference 1\">\u{21a9}</a></p>\n</li>\n</ol>\n</section>\n",
    ),
    (
        "x[^\u{fffd}]\n\n[^\0]: y\n",
        "<p>x<sup class=\"footnote-ref\"><a href=\"#fn-%EF%BF%BD\" id=\"fnref-%EF%BF%BD\" data-footnote-ref>1</a></sup></p>\n\
         <section class=\"footnotes\" data-footnotes>\n<ol>\n<li id=\"fn-%EF%BF%BD\">\n\
         <p>y <a href=\"#fnref-%EF%BF%BD\" class=\"footnote-backref\" data-footnote-backref \
         data-footnote-backref-idx=\"1\" aria-label=\"Back to reference 1\">\u{21a9}</a></p>\n</li>\n</ol>\n</section>\n",
    ),
];

/// Spaces and tabs at the end of a line, before a soft or hard break:
/// cmark-gfm trims both from text as the source has it, and a hard break
/// needs two spaces right before the line ending. A tab written as `&#9;`
/// stays.
const LINE_ENDS: &[(&str, &str)] = &[
    ("a\t\nb\n", "<p>a\nb</p>\n"),
    ("c\t  \nd\n", "<p>c<br />\nd</p>\n"),
    ("c  \t\nd\n", "<p>c\nd</p>\n"),
    ("a \t\nb\n", "<p>a\nb</p>\n"),
    ("x\t\t\ny\n", "<p>x\ny</p>\n"),
    ("a&#9;\nb\n", "<p>a\t\nb</p>\n"),
    ("a&#32;\t\nb\n", "<p>a \nb</p>\n"),
    ("a\\\t\nb\n", "<p>a\\\nb</p>\n"),
    ("`a`\t\nb\n", "<p><code>a</code>\nb</p>\n"),
    ("Setext\t\nline\n===\n", "<h1>Setext\nline</h1>\n"),
    (
        "- [ ] t\t\n  u\n",
        "<ul>\n<li><input type=\"checkbox\" disabled=\"\" /> t\nu</li>\n</ul>\n",
    ),
];

/// Brackets as cmark-gfm reads them: one flag marks link openers
/// inactive after a link, and any new link opener clears it, so a link can
/// hold a link, and a `[^` before a link can close as a reference (an
/// unknown one, here: its source text).
const BRACKETS: &[(&str, &str)] = &[
    (
        "[a [x](/u) [y] b](/v)\n",
        "<p><a href=\"/v\">a <a href=\"/u\">x</a> [y] b</a></p>\n",
    ),
    (
        "[a [x](/u) ![y] b](/v)\n",
        "<p>[a <a href=\"/u\">x</a> ![y] b](/v)</p>\n",
    ),
    (
        "[a [b [x](/u) [y] c](/v) d](/w)\n",
        "<p>[a <a href=\"/v\">b <a href=\"/u\">x</a> [y] c</a> d](/w)</p>\n",
    ),
    ("[^a [x](/u) [y] b]\n", "<p>[^a [x](/u) [y] b]</p>\n"),
    ("[^a [x](/u) b]\n", "<p>[^a <a href=\"/u\">x</a> b]</p>\n"),
];

/// Strikethrough holding autolinks: extensions.txt example 26, which
/// `gfm_spec.rs` runs with example 27 (a table) in `interop`.
const INTEROP: &[(&str, &str)] = &[(
    "~~www.google.com~~\n\n~~http://google.com~~\n",
    "<p><del><a href=\"http://www.google.com\">www.google.com</a></del></p>\n\
     <p><del><a href=\"http://google.com\">http://google.com</a></del></p>\n",
)];

/// What renders differently from cmark-gfm, through the tree or the
/// graph, described for a failure message.
fn failures(cases: &[(&str, &str)]) -> Vec<String> {
    let mut registry = Registry::new();
    registry.register(&Gfm);
    let mut out = Vec::new();
    for &(markdown, expected) in cases {
        let tree = liminal_commonmark::to_html_gfm(&liminal_commonmark::parse_gfm(markdown));
        let resolved = pipeline::graph(&registry, &Gfm, "inline.md", markdown).expect("resolves");
        let view = GraphView::new(&resolved.graph).expect("has a view");
        let problems = check(&view, &[&PROSE]);
        let graph = pipeline::html(&registry, &Gfm, "inline.md", markdown).expect("renders");
        if tree != expected || graph.html != expected || !problems.is_empty() {
            out.push(format!(
                "{markdown:?}\n  expected {expected:?}\n  tree     {tree:?}\n  graph    {:?}\n  \
                 schema problems {problems:?}",
                graph.html
            ));
        }
    }
    out
}

fn run(name: &str, cases: &[(&str, &str)]) {
    let failed = failures(cases);
    assert!(
        failed.is_empty(),
        "{} of {} {name} cases differ from cmark-gfm:\n{}",
        failed.len(),
        cases.len(),
        failed.join("\n")
    );
}

#[test]
fn strikethrough() {
    run("strikethrough", STRIKETHROUGH);
}

#[test]
fn www_autolinks() {
    run("www", WWW);
}

#[test]
fn url_autolinks() {
    run("url", URLS);
}

#[test]
fn email_autolinks() {
    run("email", EMAILS);
}

#[test]
fn unknown_footnote_references() {
    run("footnote reference", UNKNOWN_FOOTNOTES);
}

#[test]
fn defined_footnote_references() {
    run("footnote reference", DEFINED_FOOTNOTES);
}

#[test]
fn spaces_and_tabs_before_a_line_break() {
    run("line end", LINE_ENDS);
}

#[test]
fn brackets() {
    run("bracket", BRACKETS);
}

#[test]
fn strikethrough_around_autolinks() {
    run("interop", INTEROP);
}

/// The links of a paragraph: (destination, source range).
fn links(markdown: &str) -> Vec<(String, std::ops::Range<usize>)> {
    fn walk(node: &Node, out: &mut Vec<(String, std::ops::Range<usize>)>) {
        if let Kind::Link { destination, .. } = &node.kind {
            out.push((destination.clone(), node.span.clone()));
        }
        for child in &node.children {
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    walk(&liminal_commonmark::parse_gfm(markdown), &mut out);
    out
}

/// An autolink's range is the source it was read from. An email is found
/// in text already merged and decoded, so where an escape or a character
/// reference starts or ends it, its range takes in the whole escape.
#[test]
fn autolinks_cover_their_source() {
    let mail = |s: &str| format!("mailto:{s}");
    assert_eq!(
        links("x www.a.b y\n"),
        [("http://www.a.b".to_owned(), 2..9)]
    );
    assert_eq!(
        links("x\n  http://a.b/c y\n"),
        [("http://a.b/c".to_owned(), 4..16)]
    );
    assert_eq!(links("x a@b.co y\n"), [(mail("a@b.co"), 2..8)]);
    assert_eq!(links("x a\\_b@c.de y\n"), [(mail("a_b@c.de"), 2..11)]);
    assert_eq!(links("x &#97;b@c.de y\n"), [(mail("ab@c.de"), 2..13)]);
    assert_eq!(
        links("*a* b@c.de, d@e.fg\n"),
        [(mail("b@c.de"), 4..10), (mail("d@e.fg"), 12..18)]
    );
    // Vertical tab and form feed do not end an autolink; cmark-gfm's
    // HTML has them raw, where the renderers write U+FFFD.
    assert_eq!(
        links("www.x.com\u{b}y \u{c}http://a.b\u{c}c\n"),
        [
            ("http://www.x.com%0By".to_owned(), 0..11),
            ("http://a.b%0Cc".to_owned(), 13..25)
        ]
    );
    // Inside an unknown footnote reference, which is its source text.
    assert_eq!(links("[^a\n  b@c.de]\n"), [(mail("b@c.de"), 6..12)]);
}
