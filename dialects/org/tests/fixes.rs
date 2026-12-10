//! Fixes found by dogfooding `org@0.1`: Org `file:` links, relative links
//! written from CommonMark, the escape of a line-leading `-`, one loss for
//! an HTML block, a code span over two lines, and `*` bullets.

use liminal_commonmark::CommonMark;
use liminal_dialect::emit::{LossWhat, convert};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_org::Org;

const NOTES: &str = include_str!("../../../examples/org/notes.org");

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&CommonMark);
    registry.register(&Org);
    registry
}

fn html_as(registry: &Registry, dialect: &'static dyn Dialect, source: &str) -> String {
    let page = pipeline::html(registry, dialect, "input", source)
        .unwrap_or_else(|error| panic!("{error} for {source:?}"));
    assert!(page.unrendered.is_empty(), "{:?}", page.unrendered);
    page.html
}

/// `source` read by `from` and written by `to`, with the losses as `kind`
/// or `kind: note` lines.
fn convert_text(
    registry: &Registry,
    from: &'static dyn Dialect,
    source: &str,
    to: &'static dyn Dialect,
) -> (String, Vec<String>) {
    let resolved = pipeline::graph(registry, from, "input", source).expect("graph");
    let view = GraphView::new(&resolved.graph).expect("view");
    let document = view.documents().next().expect("one document");
    let (text, losses) = convert(registry, document, to).expect("emits");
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

fn md_to_org(source: &str) -> (String, Vec<String>) {
    convert_text(&registry(), &CommonMark, source, &Org)
}

/// Assert that Org `source` is its own canonical form, with no loss.
fn assert_canonical(source: &str) {
    let (org, losses) = convert_text(&registry(), &Org, source, &Org);
    assert_eq!(losses, Vec::<String>::new(), "{source:?}\n{org}");
    assert_eq!(org, source, "{source:?}");
}

/// The `href`s of `html`, in order.
fn hrefs(html: &str) -> Vec<&str> {
    html.split("href=\"")
        .skip(1)
        .map(|rest| &rest[..rest.find('"').expect("a closing quote")])
        .collect()
}

/// Org's file link to a relative path, with no search, is read as that
/// path; other targets are read as written.
#[test]
fn a_relative_file_link_reads_as_its_path() {
    let registry = registry();
    let source = "- [[file:sub/page.org][page]]\n- [[file:nope.org][missing]]\n\
                  - [[sub/page.org][bare]]\n- [[file:./c.org][dot]]\n\
                  - [[file:a.org::*Sec][search]]\n- [[*Home][heading]]\n\
                  - [[file:/abs/x.org][abs]]\n- [[file:~/x.org][home]]\n\
                  - [[file://host/x][uri]]\n- [[file:][empty]]\n- [[file:sub/page.org]]\n";
    let html = html_as(&registry, &Org, source);
    assert_eq!(
        hrefs(&html),
        [
            "sub/page.org",
            "nope.org",
            "sub/page.org",
            "./c.org",
            "file:a.org::*Sec",
            "*Home",
            "file:/abs/x.org",
            "file:~/x.org",
            "file://host/x",
            "file:",
            "sub/page.org",
        ],
        "{html}"
    );
    // A link with no description shows its target as written.
    assert!(
        html.contains("<a href=\"sub/page.org\">file:sub/page.org</a>"),
        "{html}"
    );
    assert_eq!(Org.parse(source).diagnostics(), Vec::new());
    // Every one of them has a canonical form that reads back the same.
    let (canonical, losses) = convert_text(&registry, &Org, source, &Org);
    assert_eq!(losses, Vec::<String>::new(), "{canonical}");
    assert_eq!(html_as(&registry, &Org, &canonical), html, "{canonical}");
}

/// A relative CommonMark destination is written as an Org file link, so
/// Org does not read it as a search for a heading.
#[test]
fn a_relative_destination_is_written_as_a_file_link() {
    let (org, losses) = md_to_org("See [b](b.md) and [c](docs/c.md).\n");
    assert_eq!(org, "See [[file:b.md][b]] and [[file:docs/c.md][c]].\n");
    assert_eq!(losses, Vec::<String>::new());
    for (source, expected) in [
        ("[x](./d.md)", "[[./d.md][x]]\n"),
        ("[x](../d.md)", "[[../d.md][x]]\n"),
        ("[x](/d.md)", "[[/d.md][x]]\n"),
        ("[x](~/d.md)", "[[~/d.md][x]]\n"),
        ("[x](#top)", "[[#top][x]]\n"),
        ("[x](*Top)", "[[*Top][x]]\n"),
        ("[x](https://a.example/b)", "[[https://a.example/b][x]]\n"),
        ("[x](mailto:a@b.example)", "[[mailto:a@b.example][x]]\n"),
        ("[x](b.md#part)", "[[file:b.md#part][x]]\n"),
        // Read back as they are written, as Org links.
        ("[x](file:/d.md)", "[[file:/d.md][x]]\n"),
        ("[x](file:a.md::b)", "[[file:a.md::b][x]]\n"),
        (
            "[x](https://a.example/a::b)",
            "[[https://a.example/a::b][x]]\n",
        ),
    ] {
        let (org, losses) = md_to_org(source);
        assert_eq!(org, expected, "{source:?}");
        assert_eq!(losses, Vec::<String>::new(), "{source:?}");
    }
    // A destination that Org would read differently is a loss, and the
    // loss names the reason.
    for (source, says) in [
        ("[x](file:b.md)", "reads back without `file:`"),
        ("[x](docs/a.md::b)", "`::` starts a search"),
        ("[x](~x)", "a leading `~` names a home directory"),
    ] {
        let (org, losses) = md_to_org(source);
        assert!(
            losses
                .iter()
                .any(|loss| loss.starts_with("link: ") && loss.contains(says)),
            "{source:?}: {losses:?}\n{org}"
        );
    }
}

/// Org → CommonMark → Org keeps a file link's graph.
#[test]
fn a_file_link_survives_org_to_commonmark_and_back() {
    let registry = registry();
    let source = "See [[file:b.md][b]] and [[file:docs/c.md][c]].\n";
    let (md, losses) = convert_text(&registry, &Org, source, &CommonMark);
    assert_eq!(losses, Vec::<String>::new());
    assert_eq!(
        html_as(&registry, &CommonMark, &md),
        "<p>See <a href=\"b.md\">b</a> and <a href=\"docs/c.md\">c</a>.</p>\n"
    );
    let (org, losses) = convert_text(&registry, &CommonMark, &md, &Org);
    assert_eq!(losses, Vec::<String>::new());
    assert_eq!(org, source);
    assert_eq!(
        html_as(&registry, &Org, &org),
        html_as(&registry, &Org, source)
    );
}

/// A line-leading `-` is escaped only where Org reads syntax: a bullet
/// or a rule.
#[test]
fn a_leading_dash_is_escaped_only_where_it_is_syntax() {
    for source in [
        "Quote:\n--- Irving Chernev\n",
        "a\n-x\n",
        "a\n-- x\n",
        "a\n---\n",
        "a\n----\n",
        "a\n-----x\n",
    ] {
        assert_canonical(source);
    }
    let (canonical, losses) = convert_text(&registry(), &Org, NOTES, &Org);
    assert_eq!(losses, Vec::<String>::new());
    assert!(!canonical.contains("\\x{2D}"), "{canonical}");
    assert!(canonical.contains("\n--- Irving Chernev\n"), "{canonical}");
    // A bullet or a rule in the text is still escaped.
    let registry = registry();
    for source in ["\\- x", "\\-", "\\-----", "a\\\n\\- b", "\\-\tx"] {
        let (org, losses) = md_to_org(source);
        assert_eq!(losses, Vec::<String>::new(), "{source:?}");
        assert!(org.contains("\\x{2D}"), "{source:?}: {org}");
        assert_eq!(
            html_as(&registry, &Org, &org),
            html_as(&registry, &CommonMark, source),
            "{source:?}\n{org}"
        );
    }
}

/// An HTML block is one loss, not also a code block's.
#[test]
fn an_html_block_is_one_loss() {
    let (org, losses) = md_to_org("# T\n\n<!-- SPDX-License-Identifier: MIT -->\n\nx\n");
    assert_eq!(losses, ["html-block"]);
    assert!(
        org.contains("#+BEGIN_EXAMPLE\n<!-- SPDX-License-Identifier: MIT -->\n#+END_EXAMPLE\n"),
        "{org}"
    );
    let (_, losses) = md_to_org("   <div>\n   x\n</div>");
    assert_eq!(losses, ["html-block"]);
}

/// A code span over one line ending, which the reader accepts, is written
/// back.
#[test]
fn a_code_span_over_two_lines_is_written() {
    let registry = registry();
    for source in [
        "a ~e\nf~ g\n",
        "- a ~b\n  c~ d\n",
        "[[https://a.example][a ~b\nc~]]\n",
    ] {
        assert_canonical(source);
    }
    let html = html_as(&registry, &Org, "a ~e\nf~ g\n");
    assert_eq!(html, "<p>a <code>e\nf</code> g</p>\n");
    // A line ending before text that could start a block is still a
    // loss, reported and not written.
    let (org, losses) = convert_text(&registry, &Org, "a ~e\n+f~ g\n", &Org);
    assert!(
        losses
            .iter()
            .any(|loss| loss.starts_with("code: Org cannot write this code span")),
        "{losses:?}\n{org}"
    );
}

/// A list with `*` bullets is written with its bullets indented one
/// column, where Org reads `*` as a bullet.
#[test]
fn a_star_list_keeps_its_bullets() {
    let registry = registry();
    let (org, losses) = md_to_org("* a\n* b\n");
    assert_eq!(org, " * a\n * b\n");
    assert_eq!(losses, Vec::<String>::new());
    for source in [
        " * a\n * b\n",
        " * a\n\n   b\n\n * c\n",
        " * a\n   - b\n   - c\n",
        "#+BEGIN_QUOTE\n * a\n * b\n#+END_QUOTE\n",
    ] {
        assert_canonical(source);
    }
    let (org, losses) = md_to_org("* a\n\n  b\n* c\n  * d\n");
    assert_eq!(losses, Vec::<String>::new());
    assert_eq!(
        html_as(&registry, &Org, &org),
        html_as(&registry, &CommonMark, "* a\n\n  b\n* c\n  * d\n"),
        "{org}"
    );
}
