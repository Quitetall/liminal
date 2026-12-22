//! `org@0.1` through the graph: the HTML it renders, the schema, the
//! emitter's round trip over the corpus, its escapes, and what it reports
//! as lost.

use liminal_chess::{CHESS, Fen, Pgn};
use liminal_commonmark::CommonMark;
use liminal_dialect::emit::{LossWhat, convert};
use liminal_dialect::schema::{check, check_kind_ids};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_org::{ESCAPES, ORG, Org};
use liminal_prose::PROSE;

const NOTES: &str = include_str!("../../../examples/org/notes.org");

/// The Org corpus: the repository example and the test data.
const CORPUS: &[(&str, &str)] = &[
    ("notes.org", NOTES),
    ("lists.org", include_str!("data/lists.org")),
    ("markup.org", include_str!("data/markup.org")),
    ("structure.org", include_str!("data/structure.org")),
];

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&CommonMark);
    registry.register(&Org);
    registry.register(&Pgn);
    registry.register(&Fen);
    registry
}

/// `source` read by `dialect` and rendered from the graph, checking that
/// every kind was rendered.
fn html_as(registry: &Registry, dialect: &'static dyn Dialect, source: &str) -> String {
    let page = pipeline::html(registry, dialect, "input", source)
        .unwrap_or_else(|error| panic!("{error} for {source:?}"));
    assert!(page.unrendered.is_empty(), "{:?}", page.unrendered);
    page.html
}

fn html(registry: &Registry, source: &str) -> String {
    html_as(registry, &Org, source)
}

/// `source` read by `dialect` and written as Org, with the losses as
/// `kind what` lines.
fn emit_from(
    registry: &Registry,
    dialect: &'static dyn Dialect,
    source: &str,
) -> (String, Vec<String>) {
    let resolved = pipeline::graph(registry, dialect, "input", source).expect("graph");
    let view = GraphView::new(&resolved.graph).expect("view");
    let document = view.documents().next().expect("one document");
    let (text, losses) = convert(registry, document, &Org).expect("Org emits");
    let losses = losses
        .into_iter()
        .map(|loss| match loss.what {
            LossWhat::Kind => loss.kind,
            LossWhat::Attribute(name) => format!("{}.{name}", loss.kind),
            LossWhat::Relation(name) => format!("{} -{name}->", loss.kind),
            LossWhat::Note(note) => format!("{}: {note}", loss.kind),
        })
        .collect();
    (text, losses)
}

fn emit(registry: &Registry, source: &str) -> (String, Vec<String>) {
    emit_from(registry, &Org, source)
}

#[test]
fn the_notes_example_renders_a_board_through_the_graph() {
    let registry = registry();
    assert_eq!(Org.parse(NOTES).diagnostics(), Vec::new());
    let page = html(&registry, NOTES);
    assert!(page.contains("class=\"chess-board"), "{page}");
    assert!(
        page.contains(
            "<h1>Chess notes <span class=\"org-tags\"><span class=\"org-tag\">chess</span></span></h1>"
        ),
        "{page}"
    );
    assert!(
        page.contains(
            "<h2><span class=\"org-keyword org-todo\">TODO</span> Review the Scholar's Mate</h2>"
        ),
        "{page}"
    );
    assert!(page.contains("<blockquote>"), "{page}");
}

#[test]
fn the_corpus_reads_back_from_its_emitted_text() {
    let registry = registry();
    for (name, source) in CORPUS {
        let (once, losses) = emit(&registry, source);
        assert!(losses.is_empty(), "{name}: {losses:?}");
        assert_eq!(
            html(&registry, &once),
            html(&registry, source),
            "{name}:\n{once}"
        );
        let (twice, losses) = emit(&registry, &once);
        assert!(losses.is_empty(), "{name}: {losses:?}");
        assert_eq!(twice, once, "{name}");
        assert_eq!(Org.parse(source).canonical(), Some(once.clone()), "{name}");
        assert_eq!(Org.parse(&once).canonical(), Some(once), "{name}");
    }
}

#[test]
fn the_corpus_matches_the_schema() {
    let registry = registry();
    assert_eq!(check_kind_ids(&[&PROSE, &ORG, &CHESS]), Ok(()));
    for (name, source) in CORPUS {
        let resolved = pipeline::graph(&registry, &Org, name, source).expect("graph");
        let view = GraphView::new(&resolved.graph).expect("view");
        assert_eq!(
            check(&view, &[&PROSE, &ORG, &CHESS]),
            Vec::<String>::new(),
            "{name}"
        );
    }
}

#[test]
fn blocks_render_as_prose() {
    let registry = registry();
    let cases: &[(&str, &str)] = &[
        (
            "* TODO Title :a:b:\ntext",
            "<h1><span class=\"org-keyword org-todo\">TODO</span> Title <span class=\"org-tags\">\
             <span class=\"org-tag\">a</span> <span class=\"org-tag\">b</span></span></h1>\n<p>text</p>\n",
        ),
        (
            "** DONE /Done/ :x_y@1:",
            "<h2><span class=\"org-keyword org-done\">DONE</span> <em>Done</em> <span class=\"org-tags\">\
             <span class=\"org-tag\">x_y@1</span></span></h2>\n",
        ),
        ("******* deep", "<h6>deep</h6>\n"),
        ("- a\n- b", "<ul>\n<li>a</li>\n<li>b</li>\n</ul>\n"),
        (
            "- a\n\n- b",
            "<ul>\n<li>\n<p>a</p>\n</li>\n<li>\n<p>b</p>\n</li>\n</ul>\n",
        ),
        (
            "3. [@3] a\n4. b",
            "<ol start=\"3\">\n<li>a</li>\n<li>b</li>\n</ol>\n",
        ),
        ("3. a", "<ol>\n<li>a</li>\n</ol>\n"),
        (
            "#+BEGIN_QUOTE\na\n#+END_QUOTE",
            "<blockquote>\n<p>a</p>\n</blockquote>\n",
        ),
        (
            "#+BEGIN_SRC rust\n  fn f() {}\n#+END_SRC",
            "<pre><code class=\"language-rust\">fn f() {}\n</code></pre>\n",
        ),
        (
            "#+BEGIN_EXAMPLE\n<a>\n#+END_EXAMPLE",
            "<pre><code>&lt;a&gt;\n</code></pre>\n",
        ),
        ("a\n-----\nb", "<p>a</p>\n<hr />\n<p>b</p>\n"),
        (
            "*b* /i/ _u_ +s+ =v= ~c~",
            "<p><strong>b</strong> <em>i</em> <u>u</u> <del>s</del> <code>v</code> <code>c</code></p>\n",
        ),
        (
            "[[https://a.example/x y][the *link*]] and [[b]]",
            "<p><a href=\"https://a.example/x%20y\">the <strong>link</strong></a> and <a href=\"b\">b</a></p>\n",
        ),
        ("a\\\\\nb", "<p>a<br />\nb</p>\n"),
        ("\\star{}a\\star{} \\x{3C}", "<p>*a* &lt;</p>\n"),
        ("a\0b", "<p>a\u{FFFD}b</p>\n"),
        ("a\r\nb\rc", "<p>a\nb\nc</p>\n"),
    ];
    for (source, expected) in cases {
        assert_eq!(html(&registry, source), *expected, "{source:?}");
    }
}

#[test]
fn diagnostics_say_what_is_read_as_text() {
    let messages = |source: &str| -> Vec<String> {
        Org.parse(source)
            .diagnostics()
            .into_iter()
            .map(|diagnostic| {
                assert!(diagnostic.range.end <= source.len());
                diagnostic.message
            })
            .collect()
    };
    assert_eq!(messages("* a\n- b\n"), Vec::<String>::new());
    assert_eq!(messages("#+TITLE: x\n#+title:"), Vec::<String>::new());
    let as_text = "#+ lines other than #+TITLE outside lists and quotes, and #+BEGIN_SRC, \
                   #+BEGIN_EXAMPLE and #+BEGIN_QUOTE blocks, are read as text";
    assert_eq!(messages("#+AUTHOR: x"), [as_text]);
    assert_eq!(messages("- a\n  #+TITLE: x"), [as_text]);
    assert_eq!(messages("#+TITLEX: x"), [as_text]);
    assert_eq!(
        messages("#+BEGIN_SRC\nx"),
        ["#+BEGIN_SRC has no #+END_SRC; the line is read as text"]
    );
    assert_eq!(
        messages("1. a\n2. [@7] b"),
        ["a counter after the first item of a list is ignored"]
    );
    assert_eq!(
        messages("******* a"),
        ["a heading deeper than level 6 is read as level 6"]
    );
    let deep = format!("{}a{}", "*/".repeat(200), "/*".repeat(200));
    assert_eq!(
        messages(&deep),
        ["nesting deeper than 128 levels is read as text"]
    );
}

/// On a site page an Org heading's tags are introduced by a label only a
/// screen reader reads; its id and anchor are those of its text alone.
#[test]
fn a_site_page_labels_tags_for_screen_readers() {
    use liminal_dialect::html::{Links, Page, SiteOptions, render_into};
    let registry = registry();
    let source = "* TODO Order seeds :spring:garden:\n";
    let resolved = pipeline::graph(&registry, &Org, "g.org", source).expect("graph");
    let view = GraphView::new(&resolved.graph).expect("view");
    let document = view.documents().next().expect("one document");
    let mut page = Page::new(&registry, Links::Verbatim)
        .with_heading_ids()
        .with_site(SiteOptions::ALL);
    render_into(document, &mut page);
    assert_eq!(
        page.finish().html,
        "<div class=\"liminal-heading\"><h1 id=\"order-seeds\"><span class=\"org-keyword org-todo\">\
         TODO</span> Order seeds <span class=\"org-tags\"><span class=\"liminal-sr\">Tags:</span> \
         <span class=\"org-tag\">spring</span> <span class=\"org-tag\">garden</span></span></h1>\
         <a class=\"liminal-anchor\" href=\"#order-seeds\" aria-label=\"Link to this section: \
         Order seeds\">#</a></div>\n"
    );
}

/// A `#+TITLE:` line outside lists and quotes is a keyword that shows
/// nothing and is written back as it reads; one inside a list is text.
#[test]
fn a_title_line_is_a_keyword() {
    let registry = registry();
    assert_eq!(
        Org.parse("#+title:   The  garden \t\ntext\n#+TITLE:\n")
            .outline(),
        "org.keyword 0..22 TITLE=\"The  garden\"\nparagraph 25..29\n  text 25..29 \"text\"\n\
         org.keyword 30..38 TITLE=\"\"\n"
    );
    assert_eq!(
        html(&registry, "#+TITLE: T\ntext\n#+TITLE: U\n* H"),
        "<p>text</p>\n<h1>H</h1>\n"
    );
    // A title ends a paragraph, as a block does.
    assert_eq!(html(&registry, "a\n#+TITLE: T\nb"), "<p>a</p>\n<p>b</p>\n");
    assert_eq!(
        html(&registry, "- a\n  #+TITLE: T"),
        "<ul>\n<li>a\n#+TITLE: T</li>\n</ul>\n"
    );
    let source = "#+TITLE: The garden\n\n* Plan\n";
    let (once, losses) = emit(&registry, "#+Title:  The garden\n* Plan");
    assert_eq!((once.as_str(), losses), (source, Vec::<String>::new()));
    assert_eq!(Org.parse(source).canonical().as_deref(), Some(source));
    let resolved = pipeline::graph(&registry, &Org, "t.org", source).expect("graph");
    let view = GraphView::new(&resolved.graph).expect("view");
    assert_eq!(check(&view, &[&PROSE, &ORG, &CHESS]), Vec::<String>::new());
    // Markdown has no title line: the keyword is lost.
    let (markdown, losses) = {
        let document = view.documents().next().expect("one document");
        convert(&registry, document, &CommonMark).expect("CommonMark emits")
    };
    assert_eq!(markdown, "# Plan\n");
    assert_eq!(
        losses
            .iter()
            .map(|loss| loss.kind.as_str())
            .collect::<Vec<_>>(),
        ["org.keyword"]
    );
}

/// Every escape is an Org entity name, reads as its character and is what
/// the emitter writes for it.
#[test]
fn escapes_are_org_entities() {
    let registry = registry();
    for (name, c) in ESCAPES {
        assert!(name.chars().all(|c| c.is_ascii_alphabetic()), "{name}");
        let source = format!("a \\{name}{{}} b");
        let page = html(&registry, &source);
        assert_eq!(page, format!("<p>a {c} b</p>\n"), "{name}");
        let (text, losses) = emit_from(&registry, &CommonMark, &format!("\\{c}a"));
        assert!(losses.is_empty(), "{losses:?}");
        assert!(text.contains(&format!("\\{name}{{}}")), "{c}: {text:?}");
    }
}

/// Markdown text that Org would read as syntax is escaped, so it reads
/// back as the same text.
#[test]
fn text_that_looks_like_org_is_escaped() {
    let registry = registry();
    let sources = [
        "\\*not bold\\*, \\/not italic\\/, a \\_b\\_ c, \\=v\\= and \\~c\\~ and \\+s\\+",
        "\\* not a heading",
        "\\- not an item\n\\+ nor this\n1\\. nor this\n2\\) nor this",
        "\\# not a comment\n\\#+TITLE: not a keyword\n\\| not a table\n: not fixed width",
        "\\[\\[not a link\\]\\] and \\[x\\]",
        "back\\\\slash and \\\\\\\\ two",
        "&#32;leading and trailing&#32;\nlines&#9;",
        "-----\n\n\\-----",
        "TODO is not a keyword here",
        "# TODO not here either\n\n# DONE x :a:b:",
        "*a **b** c* and **a *b* c**",
        "[a *b* `c`](https://example.com/x?y=1#z)",
        "`` a`b ``, `x=y=z`, `a~b~ c`",
        "- a\n- b\n\n  c\n- d\n\n\n1. x\n1. y",
        "> a\n> - b\n> - c\n>\n> ```js\n> x\n> ```",
        "- ```\n  code\n  ```\n- > q",
    ];
    for source in sources {
        let (once, losses) = emit_from(&registry, &CommonMark, source);
        assert!(losses.is_empty(), "{source:?}: {losses:?}\n{once}");
        assert_eq!(
            html(&registry, &once),
            html_as(&registry, &CommonMark, source),
            "{source:?}\n--- org\n{once}"
        );
        let (twice, _) = emit(&registry, &once);
        assert_eq!(emit(&registry, &twice).0, twice, "{source:?}");
    }
}

/// What Org cannot write is reported, and the text written settles after
/// one more round.
#[test]
fn what_org_cannot_write_is_reported() {
    let registry = registry();
    let cases: &[(&str, &str)] = &[
        ("a*b*c", "this text's markup reads back differently"),
        ("![alt](x.png)", "image"),
        ("<div>\nx\n</div>", "html-block"),
        ("a <b>c</b>", "html-inline"),
        ("[a](b \"title\")", "link.title"),
        ("> > nested", "a quote inside a quote"),
        ("- # heading", "a heading inside a list or quote"),
        ("      a\n      b", "indentation common to every line"),
        ("- x\n  - a\n  + b", "two lists in a row in a list item"),
    ];
    for (source, expected) in cases {
        let (once, losses) = emit_from(&registry, &CommonMark, source);
        assert!(
            losses.iter().any(|loss| loss.contains(expected)),
            "{source:?}: {losses:?}\n{once}"
        );
        let (twice, _) = emit(&registry, &once);
        assert_eq!(emit(&registry, &twice).0, twice, "{source:?}");
    }
}
