//! GFM's HTML that needs no GFM parsing: footnotes and tables written as
//! cmark-gfm 0.29.0.gfm.14 writes them, whole and in parts, and heading ids.
//!
//! The trees here are made by hand, so the renderers are held to
//! cmark-gfm's HTML whatever the parser does. Each tree renders the same
//! through the syntax tree (`to_html_gfm`), through the graph whole
//! (`pipeline::html_of`) and through the graph a part at a time
//! (`pipeline::html_by_parts`), where a long table or the footnotes are
//! written from pieces. The expected HTML is cmark-gfm's: for extensions.txt
//! examples 23 to 25 it is the vendored data's, and for the others it was
//! made with `cmark-gfm --unsafe -e table -e strikethrough -e autolink -e
//! tagfilter -e tasklist -e footnotes` from the Markdown shown with each.

use liminal_commonmark::{Alignment, Gfm, Kind, Node, to_html_gfm};
use liminal_dialect::html::{HtmlBackend, Links, Page, render_into};
use liminal_dialect::schema::check;
use liminal_dialect::view::GraphView;
use liminal_dialect::{
    Diagnostic, EmbedLower, HirDocument, HirError, Parsed, Part, Registry, SourceBasis,
    lower_tree_part, parts_of, pipeline,
};
use liminal_id::ContentHash;
use liminal_prose::{PROSE, PROSE_HTML};
use serde::Deserialize;

/// Part sizes that split every node as far as it goes, and a few that put
/// several nodes in a part.
const SIZES: [usize; 4] = [0, 1, 20, 300];

/// Lays hand-made nodes over a made-up source: one byte for each node and
/// for each byte of text, so that spans nest and come in order, and parts
/// split the tree as they would split a parsed one.
#[derive(Default)]
struct Tree {
    at: usize,
}

impl Tree {
    fn node(&mut self, kind: Kind, children: impl FnOnce(&mut Self) -> Vec<Node>) -> Node {
        let start = self.at;
        self.at += 1;
        let children = children(self);
        Node {
            kind,
            span: start..self.at,
            children,
            attrs: None,
        }
    }

    fn leaf(&mut self, kind: Kind) -> Node {
        self.node(kind, |_| Vec::new())
    }

    fn text(&mut self, text: &str) -> Node {
        let start = self.at;
        self.at += text.len().max(1);
        Node {
            kind: Kind::Text(text.to_owned()),
            span: start..self.at,
            children: Vec::new(),
            attrs: None,
        }
    }

    fn paragraph(&mut self, inlines: impl FnOnce(&mut Self) -> Vec<Node>) -> Node {
        self.node(Kind::Paragraph, inlines)
    }

    fn reference(&mut self, label: &str, number: u32, occurrence: u32) -> Node {
        self.leaf(Kind::FootnoteReference {
            label: label.to_owned(),
            number,
            occurrence,
        })
    }

    fn definition(
        &mut self,
        label: &str,
        number: u32,
        references: u32,
        blocks: impl FnOnce(&mut Self) -> Vec<Node>,
    ) -> Node {
        self.node(
            Kind::FootnoteDefinition {
                label: label.to_owned(),
                number,
                references,
            },
            blocks,
        )
    }

    fn code_block(&mut self, code: &str) -> Node {
        let start = self.at;
        self.at += code.len();
        Node {
            kind: Kind::CodeBlock {
                info: String::new(),
                literal: code.to_owned(),
                fenced: false,
                lines: vec![(0, start)],
            },
            span: start..self.at,
            children: Vec::new(),
            attrs: None,
        }
    }

    /// The document of `roots`, and a source as long as it.
    fn document(mut self, roots: impl FnOnce(&mut Self) -> Vec<Node>) -> (Node, String) {
        let root = self.node(Kind::Document, roots);
        let source = "x".repeat(self.at);
        (root, source)
    }
}

/// A hand-made tree, read as a dialect reads its own.
struct HandMade(Node);

impl Parsed for HandMade {
    fn outline(&self) -> String {
        liminal_commonmark::outline(&self.0)
    }

    fn diagnostics(&self) -> Vec<Diagnostic> {
        Vec::new()
    }

    fn lower(
        &self,
        basis: SourceBasis,
        source_len: u64,
        embed: &EmbedLower<'_>,
    ) -> Result<HirDocument, HirError> {
        liminal_commonmark::lower_with(&self.0, basis, source_len, embed)
    }

    fn parts(&self, size: usize) -> Vec<Part> {
        parts_of(&self.0.children, size)
    }

    fn lower_part(
        &self,
        part: &Part,
        basis: SourceBasis,
        source_len: u64,
        embed: &EmbedLower<'_>,
    ) -> Result<HirDocument, HirError> {
        lower_tree_part(&self.0.children, part, basis, source_len, embed)
    }
}

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&Gfm);
    registry
}

/// The Human IR of a hand-made tree as the source `name`.
fn hir_of(registry: &Registry, name: &str, root: &Node, source: &str) -> HirDocument {
    pipeline::lower_parsed(
        registry,
        Box::new(HandMade(root.clone())),
        name,
        source,
        None,
    )
    .expect("lowers")
    .hir
}

/// `f` of a view of the graph of `hir`, the Human IR of the source `name`.
fn with_view<R>(
    name: &str,
    hir: &HirDocument,
    source: &str,
    f: impl FnOnce(&GraphView<'_>) -> R,
) -> R {
    let basis = pipeline::workspace_basis([(name, ContentHash::of(source.as_bytes()))]);
    let resolved = pipeline::resolve(&Gfm, name, hir, &basis).expect("resolves");
    f(&GraphView::new(&resolved.graph).expect("a view"))
}

/// `root` renders as `expected` through the tree, through the graph whole
/// and through the graph in parts of every size, and its graph matches
/// `prose@1` with nothing left unrendered.
fn renders(name: &str, (root, source): (Node, String), expected: &str) {
    assert_eq!(to_html_gfm(&root), expected, "{name}: through the tree");
    let registry = registry();
    let hir = hir_of(&registry, name, &root, &source);
    let problems: Vec<String> = with_view(name, &hir, &source, |view| check(view, &[&PROSE]));
    assert_eq!(problems, Vec::<String>::new(), "{name}: schema");
    let whole = pipeline::html_of(&registry, &Gfm, name, &source, hir).expect("renders");
    let parsed = HandMade(root);
    assert_eq!(whole.html, expected, "{name}: through the graph");
    assert!(
        whole.unrendered.is_empty(),
        "{name}: {:?}",
        whole.unrendered
    );
    for size in SIZES {
        let (parts, _) = pipeline::html_by_parts(&registry, &Gfm, name, &source, &parsed, size)
            .expect("renders in parts");
        assert_eq!(parts.html, expected, "{name}: in parts of {size}");
    }
}

/// One vendored extensions.txt example.
#[derive(Deserialize)]
struct Example {
    #[serde(rename = "example")]
    number: u32,
    html: String,
    cmark_gfm: Option<String>,
}

/// cmark-gfm's HTML for extensions.txt example `number`.
fn extension_html(number: u32) -> String {
    let examples: Vec<Example> =
        serde_json::from_str(include_str!("data/gfm-extensions-0.29.json")).expect("parses");
    let example = examples
        .into_iter()
        .find(|example| example.number == number)
        .expect("the example exists");
    example.cmark_gfm.unwrap_or(example.html)
}

/// extensions.txt example 23: references in text, definitions holding a
/// paragraph, a block quote and code, one that ends in code, a reference
/// with no definition (text) and an unused definition (dropped).
#[test]
fn footnotes_of_many_kinds() {
    let tree = Tree::default().document(|t| {
        vec![
            t.paragraph(|t| {
                vec![
                    t.text("This is some text!"),
                    t.reference("1", 1, 1),
                    t.text(". Other text."),
                    t.reference("footnote", 2, 1),
                    t.text("."),
                ]
            }),
            t.paragraph(|t| {
                vec![
                    t.text("Here's a thing"),
                    t.reference("other-note", 3, 1),
                    t.text("."),
                ]
            }),
            t.paragraph(|t| {
                vec![
                    t.text("And another thing"),
                    t.reference("codeblock-note", 4, 1),
                    t.text("."),
                ]
            }),
            t.paragraph(|t| vec![t.text("This doesn't have a referent[^nope].")]),
            t.paragraph(|t| vec![t.text("Hi!")]),
            t.node(Kind::Footnotes, |t| {
                vec![
                    t.definition("1", 1, 1, |t| {
                        vec![t.paragraph(|t| {
                            vec![
                                t.text("Some "),
                                t.node(Kind::Emph, |t| vec![t.text("bolded")]),
                                t.text(" footnote definition."),
                            ]
                        })]
                    }),
                    t.definition("footnote", 2, 1, |t| {
                        vec![
                            t.node(Kind::BlockQuote, |t| {
                                vec![t.paragraph(|t| {
                                    vec![t.text("Blockquotes can be in a footnote.")]
                                })]
                            }),
                            t.code_block("as well as code blocks\n"),
                            t.paragraph(|t| vec![t.text("or, naturally, simple paragraphs.")]),
                        ]
                    }),
                    t.definition("other-note", 3, 1, |t| {
                        vec![t.paragraph(|t| {
                            vec![t.text("no code block here (spaces are stripped away)")]
                        })]
                    }),
                    t.definition("codeblock-note", 4, 1, |t| {
                        vec![t.code_block("this is now a code block (8 spaces indentation)\n")]
                    }),
                ]
            }),
        ]
    });
    renders("extensions-23.md", tree, &extension_html(23));
}

/// extensions.txt example 24: one footnote referenced three times.
#[test]
fn a_footnote_referenced_three_times() {
    let label = "a-footnote";
    let tree = Tree::default().document(|t| {
        vec![
            t.paragraph(|t| {
                vec![
                    t.text("This is some text. It has a footnote"),
                    t.reference(label, 1, 1),
                    t.text("."),
                ]
            }),
            t.paragraph(|t| {
                vec![
                    t.text("This footnote is referenced"),
                    t.reference(label, 1, 2),
                    t.text(" multiple times, in lots of different places."),
                    t.reference(label, 1, 3),
                ]
            }),
            t.node(Kind::Footnotes, |t| {
                vec![t.definition(label, 1, 3, |t| {
                    vec![t.paragraph(|t| {
                        vec![t.text("This footnote definition should have three backrefs.")]
                    })]
                })]
            }),
        ]
    });
    renders("extensions-24.md", tree, &extension_html(24));
}

/// extensions.txt example 25: a label is percent-encoded and escaped.
#[test]
fn labels_are_href_escaped() {
    let label = "\"><script>alert(1)</script>";
    let tree = Tree::default().document(|t| {
        vec![
            t.paragraph(|t| vec![t.text("Hello"), t.reference(label, 1, 1)]),
            t.node(Kind::Footnotes, |t| {
                vec![t.definition(label, 1, 1, |t| {
                    vec![t.paragraph(|t| vec![t.text("pwned")])]
                })]
            }),
        ]
    });
    renders("extensions-25.md", tree, &extension_html(25));
}

/// The backrefs go after the last block, on a line of their own, when it is
/// not a paragraph: a list, an HTML block, a block quote, or nothing.
/// References use the definition's label as it is written.
///
/// ```markdown
/// Text[^1] and[^2] and[^3] and[^Foo] and[^foo].
///
/// [^1]:
///     - a
///     - b
///
/// [^2]: <div>
///     x
///     </div>
///
/// [^3]:
///
/// [^fOO]: > quoted
/// ```
#[test]
fn backrefs_after_a_block_that_is_not_a_paragraph() {
    let tree = Tree::default().document(|t| {
        vec![
            t.paragraph(|t| {
                vec![
                    t.text("Text"),
                    t.reference("1", 1, 1),
                    t.text(" and"),
                    t.reference("2", 2, 1),
                    t.text(" and"),
                    t.reference("3", 3, 1),
                    t.text(" and"),
                    t.reference("fOO", 4, 1),
                    t.text(" and"),
                    t.reference("fOO", 4, 2),
                    t.text("."),
                ]
            }),
            t.node(Kind::Footnotes, |t| {
                vec![
                    t.definition("1", 1, 1, |t| {
                        vec![t.node(
                            Kind::List {
                                ordered: false,
                                start: 1,
                                tight: true,
                                marker: b'-',
                            },
                            |t| {
                                vec![
                                    t.node(Kind::Item, |t| {
                                        vec![t.paragraph(|t| vec![t.text("a")])]
                                    }),
                                    t.node(Kind::Item, |t| {
                                        vec![t.paragraph(|t| vec![t.text("b")])]
                                    }),
                                ]
                            },
                        )]
                    }),
                    t.definition("2", 2, 1, |t| {
                        vec![t.leaf(Kind::HtmlBlock("<div>\nx\n</div>\n".to_owned()))]
                    }),
                    t.definition("3", 3, 1, |_| Vec::new()),
                    t.definition("fOO", 4, 2, |t| {
                        vec![t.node(Kind::BlockQuote, |t| {
                            vec![t.paragraph(|t| vec![t.text("quoted")])]
                        })]
                    }),
                ]
            }),
        ]
    });
    let backref = |n: u32| {
        format!(
            "<a href=\"#fnref-{n}\" class=\"footnote-backref\" data-footnote-backref \
             data-footnote-backref-idx=\"{n}\" aria-label=\"Back to reference {n}\">\u{21a9}</a>"
        )
    };
    let reference = |label: &str, id: &str, n: u32| {
        format!(
            "<sup class=\"footnote-ref\"><a href=\"#fn-{label}\" id=\"fnref-{id}\" \
             data-footnote-ref>{n}</a></sup>"
        )
    };
    let expected = format!(
        "<p>Text{} and{} and{} and{} and{}.</p>\n\
         <section class=\"footnotes\" data-footnotes>\n<ol>\n\
         <li id=\"fn-1\">\n<ul>\n<li>a</li>\n<li>b</li>\n</ul>\n{}\n</li>\n\
         <li id=\"fn-2\">\n<div>\nx\n</div>\n{}\n</li>\n\
         <li id=\"fn-3\">\n{}\n</li>\n\
         <li id=\"fn-fOO\">\n<blockquote>\n<p>quoted</p>\n</blockquote>\n\
         <a href=\"#fnref-fOO\" class=\"footnote-backref\" data-footnote-backref \
         data-footnote-backref-idx=\"4\" aria-label=\"Back to reference 4\">\u{21a9}</a> \
         <a href=\"#fnref-fOO-2\" class=\"footnote-backref\" data-footnote-backref \
         data-footnote-backref-idx=\"4-2\" aria-label=\"Back to reference 4-2\">\u{21a9}\
         <sup class=\"footnote-ref\">2</sup></a>\n</li>\n\
         </ol>\n</section>\n",
        reference("1", "1", 1),
        reference("2", "2", 2),
        reference("3", "3", 3),
        reference("fOO", "fOO", 4),
        reference("fOO", "fOO-2", 4),
        backref(1),
        backref(2),
        backref(3),
    );
    renders("blocks.md", tree, &expected);
}

/// A table with alignments and a short row, and one with only its header.
///
/// ```markdown
/// | a | b | c |
/// |:-|--|--:|
/// | 1 |
/// | 2 | 3 | 4 |
///
/// | a |
/// |---|
/// ```
#[test]
fn tables_render_as_cmark_gfm() {
    let cell = |t: &mut Tree, text: &str| t.node(Kind::TableCell, |t| vec![t.text(text)]);
    let tree = Tree::default().document(|t| {
        vec![
            t.node(
                Kind::Table {
                    alignments: vec![Alignment::Left, Alignment::None, Alignment::Right],
                },
                |t| {
                    vec![
                        t.node(Kind::TableRow { header: true }, |t| {
                            vec![cell(t, "a"), cell(t, "b"), cell(t, "c")]
                        }),
                        t.node(Kind::TableRow { header: false }, |t| vec![cell(t, "1")]),
                        t.node(Kind::TableRow { header: false }, |t| {
                            vec![cell(t, "2"), cell(t, "3"), cell(t, "4")]
                        }),
                    ]
                },
            ),
            t.node(
                Kind::Table {
                    alignments: vec![Alignment::None],
                },
                |t| vec![t.node(Kind::TableRow { header: true }, |t| vec![cell(t, "a")])],
            ),
        ]
    });
    let expected = "<table>\n<thead>\n<tr>\n<th align=\"left\">a</th>\n<th>b</th>\n\
                    <th align=\"right\">c</th>\n</tr>\n</thead>\n<tbody>\n<tr>\n\
                    <td align=\"left\">1</td>\n<td></td>\n<td align=\"right\"></td>\n</tr>\n\
                    <tr>\n<td align=\"left\">2</td>\n<td>3</td>\n<td align=\"right\">4</td>\n\
                    </tr>\n</tbody>\n</table>\n\
                    <table>\n<thead>\n<tr>\n<th>a</th>\n</tr>\n</thead>\n</table>\n";
    renders("tables.md", tree, expected);
}

/// A long table and many footnotes, with text before and between them, are
/// written from pieces of every size and come out as they do whole.
#[test]
fn long_tables_and_footnotes_render_the_same_in_parts() {
    const ROWS: u32 = 200;
    let tree = Tree::default().document(|t| {
        let mut roots = vec![t.paragraph(|t| {
            (1..=ROWS)
                .map(|n| t.reference(&format!("n{n}"), n, 1))
                .collect()
        })];
        roots.push(t.node(
            Kind::Table {
                alignments: vec![Alignment::Center, Alignment::None],
            },
            |t| {
                let mut rows = vec![t.node(Kind::TableRow { header: true }, |t| {
                    vec![
                        t.node(Kind::TableCell, |t| vec![t.text("n")]),
                        t.node(Kind::TableCell, |t| vec![t.text("<n>")]),
                    ]
                })];
                for n in 0..ROWS {
                    rows.push(t.node(Kind::TableRow { header: false }, |t| {
                        (0..n % 3)
                            .map(|_| {
                                t.node(Kind::TableCell, |t| {
                                    vec![t.node(Kind::Emph, |t| vec![t.text(&n.to_string())])]
                                })
                            })
                            .collect()
                    }));
                }
                rows
            },
        ));
        roots.push(t.paragraph(|t| vec![t.text("Between.")]));
        roots.push(t.node(Kind::Footnotes, |t| {
            (1..=ROWS)
                .map(|n| {
                    t.definition(&format!("n{n}"), n, 1, |t| {
                        if n % 2 == 0 {
                            vec![t.paragraph(|t| vec![t.text("even")])]
                        } else {
                            vec![t.code_block("odd\n")]
                        }
                    })
                })
                .collect()
        }));
        roots
    });
    let expected = to_html_gfm(&tree.0);
    assert!(expected.contains("<td align=\"center\"><em>199</em></td>\n<td></td>\n</tr>"));
    assert_eq!(expected.matches("<li id=\"fn-n").count(), 200);
    renders("long.md", tree, &expected);
}

/// The prose backend writes tables and footnotes from pieces, and nothing
/// else.
#[test]
fn tables_and_footnotes_have_pieces_writers() {
    let registry = registry();
    let markdown = "a\n\n> b\n";
    let resolved = pipeline::graph(&registry, &Gfm, "a.md", markdown).expect("a graph");
    let view = GraphView::new(&resolved.graph).expect("a view");
    for node in view.nodes() {
        assert!(PROSE_HTML.pieces(node).is_none(), "{}", node.kind());
    }
    let (root, source) = Tree::default().document(|t| {
        vec![
            t.node(
                Kind::Table {
                    alignments: vec![Alignment::None],
                },
                |t| vec![t.node(Kind::TableRow { header: true }, |_| Vec::new())],
            ),
            t.node(Kind::Footnotes, |t| {
                vec![t.definition("a", 1, 1, |_| Vec::new())]
            }),
        ]
    });
    let hir = hir_of(&registry, "b.md", &root, &source);
    with_view("b.md", &hir, &source, |view| {
        let document = view.documents().next().expect("a document");
        let roots: Vec<_> = document.children().collect();
        assert_eq!(roots.len(), 2);
        for root in roots {
            assert!(PROSE_HTML.pieces(root).is_some(), "{}", root.kind());
        }
    });
}

/// The HTML of `markdown` read as gfm on a page with heading ids.
fn with_heading_ids(markdown: &str) -> String {
    let registry = registry();
    let resolved = pipeline::graph(&registry, &Gfm, "page.md", markdown).expect("a graph");
    let view = GraphView::new(&resolved.graph).expect("a view");
    let document = view.documents().next().expect("a document");
    let mut page = Page::new(&registry, Links::Verbatim).with_heading_ids();
    render_into(document, &mut page);
    page.finish().html
}

/// Headings get GitHub's ids on a page that asks for them, and only there:
/// the slug of the text the HTML shows, made unique, and none when the
/// slug is empty.
#[test]
fn headings_get_ids_on_a_page_that_asks() {
    let markdown = "# Hello, World!\n\n## Hello, World!\n\n### Hello, World!-1\n\n# !!!\n\n\
                    # `Code` and *emph* ![alt](x.png) <b>raw</b>\n\nSetext\nheading\n===\n\n\
                    > ## Quoted *heading*\n";
    let html = with_heading_ids(markdown);
    assert_eq!(
        html,
        "<h1 id=\"hello-world\">Hello, World!</h1>\n\
         <h2 id=\"hello-world-1\">Hello, World!</h2>\n\
         <h3 id=\"hello-world-1-1\">Hello, World!-1</h3>\n\
         <h1>!!!</h1>\n\
         <h1 id=\"code-and-emph--raw\"><code>Code</code> and <em>emph</em> \
         <img src=\"x.png\" alt=\"alt\" /> <b>raw</b></h1>\n\
         <h1 id=\"setextheading\">Setext\nheading</h1>\n\
         <blockquote>\n<h2 id=\"quoted-heading\">Quoted <em>heading</em></h2>\n</blockquote>\n"
    );
    let plain = pipeline::html(&registry(), &Gfm, "page.md", markdown).expect("renders");
    assert!(!plain.html.contains(" id="), "{}", plain.html);
}

/// A footnote reference in a heading counts as its number, as the HTML
/// shows it.
#[test]
fn a_footnote_reference_in_a_heading_is_its_number() {
    let (root, source) = Tree::default().document(|t| {
        vec![
            t.node(Kind::Heading { level: 1 }, |t| {
                vec![t.text("Foo"), t.reference("1", 1, 1)]
            }),
            t.node(Kind::Footnotes, |t| {
                vec![t.definition("1", 1, 1, |t| vec![t.paragraph(|t| vec![t.text("n")])])]
            }),
        ]
    });
    let registry = registry();
    let hir = hir_of(&registry, "f.md", &root, &source);
    let html = with_view("f.md", &hir, &source, |view| {
        let mut page = Page::new(&registry, Links::Verbatim).with_heading_ids();
        render_into(view.documents().next().expect("a document"), &mut page);
        page.finish().html
    });
    assert!(
        html.starts_with("<h1 id=\"foo1\">Foo<sup class=\"footnote-ref\">"),
        "{html}"
    );
}

/// A heading's id is not one a footnote has: `# fn 1` on a page with
/// footnote 1 gets `fn-1-1`, so that `#fn-1` still leads to the note.
#[test]
fn heading_ids_leave_footnote_ids_alone() {
    let html = with_heading_ids(
        "# fn 1\n\nText[^1] and[^1].\n\n## fnref 1\n\n## fnref 1 2\n\n### fn 1\n\n[^1]: The note.\n",
    );
    for part in [
        "<h1 id=\"fn-1-1\">fn 1</h1>",
        "<h2 id=\"fnref-1-1\">fnref 1</h2>",
        "<h2 id=\"fnref-1-2-1\">fnref 1 2</h2>",
        "<h3 id=\"fn-1-2\">fn 1</h3>",
        "<li id=\"fn-1\">",
    ] {
        assert!(html.contains(part), "{part} in {html}");
    }
    for id in ["fn-1", "fnref-1", "fnref-1-2"] {
        assert_eq!(
            html.matches(&format!(" id=\"{id}\"")).count(),
            1,
            "{id} in {html}"
        );
    }
}

/// Raw HTML GFM's tag filter disables shows as text, so its text counts
/// in a heading's id.
#[test]
fn a_disabled_tag_counts_in_a_heading_id() {
    let html = with_heading_ids(
        "# <title>x</title> y\n\n# <script>alert</script> z\n\n# <textarea> t\n\n# <b>q</b>\n",
    );
    for part in [
        "<h1 id=\"titlextitle-y\">&lt;title>x&lt;/title> y</h1>",
        "<h1 id=\"scriptalertscript-z\">",
        "<h1 id=\"textarea-t\">",
        "<h1 id=\"q\"><b>q</b></h1>",
    ] {
        assert!(html.contains(part), "{part} in {html}");
    }
}
