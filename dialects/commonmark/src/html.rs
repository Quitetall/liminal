//! Render a syntax tree the way the CommonMark spec's examples expect.
//!
//! `lim` renders HTML from the graph, with `liminal_prose::PROSE_HTML`. This
//! renderer stays for two uses: the emitter checks with it that what it
//! writes reads back as the same inlines, and `tests/spec.rs` holds the
//! parser to the specification's HTML with it, independently of the graph.
//! It renders a code block's text as code whatever its info string names.
//!
//! GFM's kinds render as cmark-gfm 0.29.0.gfm.14 renders them, and
//! [`to_html_gfm`] also applies GFM's tag filter to raw HTML. Footnotes are
//! written with `liminal_prose::footnotes`, as the graph's renderer writes
//! them.
//!
//! The superset's kinds, and the attributes an author writes, render as
//! the graph's renderer renders them, byte for byte: divs, alerts,
//! definition lists, spans and math as `docs/design/superset-plan.md`
//! section 7 says. A span that lowers to `underline` renders as `<u>`, as
//! the graph's does. An author's id is written as it is; this renderer
//! makes no heading ids.

use std::borrow::Cow;

use liminal_dialect::SyntaxNode as _;
use liminal_dialect::html::HtmlAttributes;
use liminal_prose::footnotes;

use crate::scan::{escape_href, escape_html};

use crate::{Alignment, Kind, Node};

/// What the author wrote about `node`, as its element's attributes.
fn attributes(node: &Node) -> HtmlAttributes<'_> {
    node.author_attributes()
        .map_or_default(HtmlAttributes::from_author)
}

/// The opening tag of `element` with `attributes`.
fn open_tag(element: &str, attributes: &HtmlAttributes<'_>) -> String {
    let mut open = format!("<{element}");
    attributes.write(&mut open);
    open.push('>');
    open
}

/// Render a parsed document as HTML, from its syntax tree.
#[must_use]
pub fn to_html(document: &Node) -> String {
    let mut renderer = Renderer {
        out: String::new(),
        tagfilter: false,
    };
    renderer.node(document, false);
    renderer.out
}

/// Render a document read as GFM ([`crate::parse_gfm`]) as HTML, from its
/// syntax tree: as [`to_html`], with GFM's tag filter applied to raw HTML.
#[must_use]
pub fn to_html_gfm(document: &Node) -> String {
    let mut renderer = Renderer {
        out: String::new(),
        tagfilter: true,
    };
    renderer.node(document, false);
    renderer.out
}

struct Renderer {
    out: String,
    /// Raw HTML goes through GFM's tag filter.
    tagfilter: bool,
}

impl Renderer {
    /// Start a new line unless the output is already at one.
    fn cr(&mut self) {
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
    }

    fn children(&mut self, node: &Node, tight: bool) {
        for child in &node.children {
            self.node(child, tight);
        }
    }

    fn container(&mut self, node: &Node, open: &str, close: &str, tight: bool) {
        self.cr();
        self.out.push_str(open);
        self.cr();
        self.children(node, tight);
        self.cr();
        self.out.push_str(close);
        self.cr();
    }

    fn inline(&mut self, node: &Node, open: &str, close: &str) {
        self.out.push_str(open);
        self.children(node, false);
        self.out.push_str(close);
    }

    /// `tight` is set for the direct children of an item in a tight list.
    #[allow(clippy::too_many_lines)] // found by clippy 1.97; left as it is in this change
    fn node(&mut self, node: &Node, tight: bool) {
        match &node.kind {
            Kind::Span if crate::lower::is_underline(node) => self.inline(node, "<u>", "</u>"),
            Kind::Document => self.children(node, false),
            Kind::Div => {
                let open = open_tag("div", &attributes(node));
                self.container(node, &open, "</div>", false);
            }
            Kind::Alert(kind) => self.alert(node, kind.name()),
            Kind::DefinitionList => self.container(node, "<dl>", "</dl>", false),
            Kind::DefinitionItem { tight } => self.children(node, *tight),
            Kind::Term => {
                self.cr();
                self.inline(node, "<dt>", "</dt>");
                self.cr();
            }
            Kind::Definition => {
                self.cr();
                self.out.push_str("<dd>");
                self.cr();
                for child in &node.children {
                    if tight && child.kind == Kind::Paragraph {
                        self.cr();
                        self.children(child, false);
                        self.cr();
                    } else {
                        self.node(child, false);
                    }
                }
                self.cr();
                self.out.push_str("</dd>");
                self.cr();
            }
            Kind::Span => {
                let mut attributes = attributes(node);
                let element = liminal_prose::span_element(&mut attributes);
                let open = open_tag(element, &attributes);
                self.inline(node, &open, &format!("</{element}>"));
            }
            Kind::BlockQuote => self.container(node, "<blockquote>", "</blockquote>", false),
            Kind::List {
                ordered,
                start,
                tight,
                ..
            } => {
                let open = match (ordered, start) {
                    (false, _) => "<ul>".to_owned(),
                    (true, 1) => "<ol>".to_owned(),
                    (true, n) => format!("<ol start=\"{n}\">"),
                };
                let close = if *ordered { "</ol>" } else { "</ul>" };
                self.container(node, &open, close, *tight);
            }
            Kind::Item => {
                self.out.push_str("<li>");
                self.children(node, tight);
                self.out.push_str("</li>");
                self.cr();
            }
            Kind::Paragraph => {
                if tight {
                    self.children(node, false);
                } else {
                    self.cr();
                    self.inline(node, "<p>", "</p>");
                    self.cr();
                }
            }
            Kind::Heading { level } => {
                self.cr();
                let open = open_tag(&format!("h{level}"), &attributes(node));
                self.inline(node, &open, &format!("</h{level}>"));
                self.cr();
            }
            Kind::ThematicBreak => {
                self.cr();
                self.out.push_str("<hr />");
                self.cr();
            }
            Kind::CodeBlock { info, literal, .. } => {
                self.cr();
                let open = open_tag("pre", &attributes(node));
                self.out.push_str(&open);
                match info.split_ascii_whitespace().next() {
                    Some(word) => {
                        self.out.push_str("<code class=\"");
                        if !word.starts_with("language-") {
                            self.out.push_str("language-");
                        }
                        escape_html(word, &mut self.out);
                        self.out.push_str("\">");
                    }
                    None => self.out.push_str("<code>"),
                }
                escape_html(literal, &mut self.out);
                self.out.push_str("</code></pre>");
                self.cr();
            }
            Kind::HtmlBlock(literal) => {
                self.cr();
                if self.tagfilter {
                    self.out.push_str(&liminal_prose::tagfilter_block(literal));
                } else {
                    self.out.push_str(literal);
                }
                self.cr();
            }
            Kind::Text(text) => escape_html(text, &mut self.out),
            Kind::SoftBreak => self.out.push('\n'),
            Kind::HardBreak => self.out.push_str("<br />\n"),
            Kind::Code(code) => {
                let open = open_tag("code", &attributes(node));
                self.out.push_str(&open);
                escape_html(code, &mut self.out);
                self.out.push_str("</code>");
            }
            Kind::Emph => self.inline(node, "<em>", "</em>"),
            Kind::Strong => self.inline(node, "<strong>", "</strong>"),
            Kind::Link { destination, title } => {
                self.out.push_str("<a href=\"");
                escape_href(destination, &mut self.out);
                self.title(title);
                self.out.push('"');
                let taken: &[&str] = if title.is_empty() { &[] } else { &["title"] };
                attributes(node).write_except(taken, &mut self.out);
                self.out.push('>');
                self.children(node, false);
                self.out.push_str("</a>");
            }
            Kind::Image { destination, title } => {
                self.out.push_str("<img src=\"");
                escape_href(destination, &mut self.out);
                self.out.push_str("\" alt=\"");
                let mut alt = String::new();
                plain_text(node, &mut alt);
                escape_html(&alt, &mut self.out);
                self.title(title);
                self.out.push('"');
                let taken: &[&str] = if title.is_empty() { &[] } else { &["title"] };
                attributes(node).write_except(taken, &mut self.out);
                self.out.push_str(" />");
            }
            Kind::HtmlInline(literal) => {
                if self.tagfilter {
                    self.out.push_str(&liminal_prose::tagfilter_inline(literal));
                } else {
                    self.out.push_str(literal);
                }
            }
            Kind::Table { alignments } => {
                let open = open_tag("table", &attributes(node));
                self.table(node, &open, alignments);
            }
            // Rows and cells outside a table, which only a hand-made tree
            // has.
            Kind::TableRow { .. } => {
                self.cr();
                self.out.push_str("<tr>");
                self.children(node, false);
                self.cr();
                self.out.push_str("</tr>");
                self.cr();
            }
            Kind::TableCell => {
                self.cell_open(false, Alignment::None);
                self.children(node, false);
                self.out.push_str("</td>");
            }
            Kind::TaskItem { checked } => {
                self.out.push_str(if *checked {
                    "<li><input type=\"checkbox\" checked=\"\" disabled=\"\" /> "
                } else {
                    "<li><input type=\"checkbox\" disabled=\"\" /> "
                });
                self.children(node, tight);
                self.out.push_str("</li>");
                self.cr();
            }
            // A citation writes its cites.
            Kind::FrontMatter(_) | Kind::Cite(_) => {}
            Kind::Strike => self.inline(node, "<del>", "</del>"),
            Kind::Footnotes => {
                self.cr();
                self.out.push_str(footnotes::SECTION_START);
                self.children(node, false);
                self.cr();
                self.out.push_str(footnotes::SECTION_END);
            }
            Kind::FootnoteDefinition {
                label,
                number,
                references,
            } => self.footnote_definition(node, label, i64::from(*number), i64::from(*references)),
            Kind::FootnoteReference {
                label,
                number,
                occurrence,
            } => footnotes::reference(
                label,
                i64::from(*number),
                i64::from(*occurrence),
                &mut self.out,
            ),
            Kind::Math { display, tex } => liminal_prose::math_html(tex, *display, &mut self.out),
            Kind::Citation(text) => {
                let cites: Vec<_> = node
                    .children
                    .iter()
                    .filter_map(|child| match &child.kind {
                        Kind::Cite(cite) => Some(crate::cite::view(cite)),
                        _ => None,
                    })
                    .collect();
                liminal_prose::cite::html(&mut self.out, &cites, text);
            }
        }
    }

    /// A GitHub alert: a div with GitHub's classes and a title paragraph.
    fn alert(&mut self, node: &Node, kind: &str) {
        let (kind, title) = liminal_prose::alert_title(kind);
        let mut attributes = attributes(node);
        attributes.classes.splice(
            0..0,
            [
                Cow::Borrowed("markdown-alert"),
                Cow::Owned(format!("markdown-alert-{kind}")),
            ],
        );
        self.cr();
        self.out.push_str(&open_tag("div", &attributes));
        self.cr();
        self.out.push_str("<p class=\"markdown-alert-title\">");
        self.out.push_str(title);
        self.out.push_str("</p>");
        self.cr();
        self.children(node, false);
        self.cr();
        self.out.push_str("</div>");
        self.cr();
    }

    /// A footnote definition: a list item holding its blocks, with links
    /// back to its references at the end of its last paragraph, or after
    /// its last block if that is not a paragraph.
    fn footnote_definition(&mut self, node: &Node, label: &str, number: i64, references: i64) {
        self.cr();
        footnotes::definition_start(label, &mut self.out);
        match node.children.split_last() {
            Some((last, before)) if last.kind == Kind::Paragraph => {
                for block in before {
                    self.node(block, false);
                }
                self.cr();
                self.out.push_str("<p>");
                self.children(last, false);
                self.out.push(' ');
                footnotes::backrefs(label, number, references, &mut self.out);
                self.out.push_str("</p>");
                self.cr();
            }
            _ => {
                self.children(node, false);
                footnotes::backrefs(label, number, references, &mut self.out);
                self.out.push('\n');
            }
        }
        self.out.push_str("</li>\n");
    }

    /// The opening tag of a table cell: `<th` or `<td`, with the column's
    /// alignment.
    fn cell_open(&mut self, header: bool, alignment: Alignment) {
        self.cr();
        self.out.push_str(if header { "<th" } else { "<td" });
        if alignment != Alignment::None {
            self.out.push_str(" align=\"");
            self.out.push_str(alignment.name());
            self.out.push('"');
        }
        self.out.push('>');
    }

    /// A table as cmark-gfm writes it: the header row in `<thead>`, the
    /// others in `<tbody>`, and every row with one cell per column, empty
    /// where the row has fewer.
    fn table(&mut self, node: &Node, open: &str, alignments: &[Alignment]) {
        self.cr();
        self.out.push_str(open);
        let mut body = false;
        for row in &node.children {
            let Kind::TableRow { header } = row.kind else {
                self.node(row, false);
                continue;
            };
            self.cr();
            if header {
                self.out.push_str("<thead>");
                self.cr();
            } else if !body {
                self.out.push_str("<tbody>");
                self.cr();
                body = true;
            }
            self.out.push_str("<tr>");
            for (column, &alignment) in alignments.iter().enumerate() {
                self.cell_open(header, alignment);
                if let Some(cell) = row.children.get(column) {
                    self.children(cell, false);
                }
                self.out.push_str(if header { "</th>" } else { "</td>" });
            }
            self.cr();
            self.out.push_str("</tr>");
            if header {
                self.cr();
                self.out.push_str("</thead>");
            }
        }
        if body {
            self.cr();
            self.out.push_str("</tbody>");
            self.cr();
        }
        self.cr();
        self.out.push_str("</table>");
        self.cr();
    }

    /// Close the current attribute and, if there is a title, open `title="`.
    fn title(&mut self, title: &str) {
        if !title.is_empty() {
            self.out.push_str("\" title=\"");
            escape_html(title, &mut self.out);
        }
    }
}

/// The text of a node's descendants, for an image's `alt`.
fn plain_text(node: &Node, out: &mut String) {
    for child in &node.children {
        match &child.kind {
            Kind::Text(text) | Kind::Code(text) | Kind::HtmlInline(text) => out.push_str(text),
            Kind::SoftBreak | Kind::HardBreak => out.push(' '),
            _ => plain_text(child, out),
        }
    }
}
