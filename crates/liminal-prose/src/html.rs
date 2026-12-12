//! The HTML backend of `prose@1`: the CommonMark dialect's syntax-tree
//! renderer, ported to read the graph. It writes the same bytes, and GFM's
//! kinds as cmark-gfm 0.29.0.gfm.14 writes them.
//!
//! A table or the footnotes at the top of a document can be written from
//! parts holding some of its rows or definitions each (see
//! [`HtmlBackend::pieces`]). On a page with heading ids (see
//! [`Page::with_heading_ids`]) a heading's id is made from its text as
//! the HTML shows it: the text of its literals and code, the number of a
//! footnote reference, a line ending for a line break, and raw HTML that
//! GFM's tag filter disables, which shows as text; an image's alternative
//! text and the tags of other raw HTML are not shown, so they do not
//! count. No heading takes a footnote's id.

use std::fmt::Write as _;

use liminal_dialect::html::{HtmlBackend, Page, Pieces, encode_uri, escape_href, escape_html};
use liminal_dialect::view::NodeRef;

use crate::footnotes;
use crate::kinds::{
    BLOCK_QUOTE, CODE, CODE_BLOCK, EMPH, FOOTNOTE_DEFINITION, FOOTNOTE_REFERENCE, FOOTNOTES,
    FRONT_MATTER, HARD_BREAK, HEADING, HTML_BLOCK, HTML_INLINE, IMAGE, ITEM, LINK, LIST, PARAGRAPH,
    SOFT_BREAK, STRIKE, STRONG, TABLE, TABLE_CELL, TABLE_ROW, THEMATIC_BREAK, UNDERLINE,
};
use crate::tagfilter::{tagfilter_block, tagfilter_inline};

/// Renders `prose@1` kinds as HTML.
#[derive(Debug)]
pub struct ProseHtml;

/// The `prose@1` HTML backend.
pub static PROSE_HTML: ProseHtml = ProseHtml;

/// Start a new line unless the output is already at one.
fn cr(page: &mut Page<'_>) {
    if !page.out.is_empty() && !page.out.ends_with('\n') {
        page.out.push('\n');
    }
}

fn container(node: NodeRef<'_>, page: &mut Page<'_>, open: &str, close: &str) {
    cr(page);
    page.out.push_str(open);
    cr(page);
    page.children(node);
    cr(page);
    page.out.push_str(close);
    cr(page);
}

fn inline(node: NodeRef<'_>, page: &mut Page<'_>, open: &str, close: &str) {
    page.out.push_str(open);
    page.children(node);
    page.out.push_str(close);
}

/// Close the current attribute and, if there is a title, open `title="`.
fn title(node: NodeRef<'_>, page: &mut Page<'_>) {
    if let Some(title) = node.str_attr("title")
        && !title.is_empty()
    {
        page.out.push_str("\" title=\"");
        escape_html(title, &mut page.out);
    }
}

/// The text of an image's descendants, for its `alt`: literals, with a
/// space for each line break.
fn alt_text(image: NodeRef<'_>) -> String {
    let mut out = String::new();
    let mut stack: Vec<NodeRef<'_>> = image.children().rev().collect();
    while let Some(node) = stack.pop() {
        if let Some(text) = node.literal() {
            out.push_str(text);
        } else if node.is(SOFT_BREAK) || node.is(HARD_BREAK) {
            out.push(' ');
        } else {
            stack.extend(node.children().rev());
        }
    }
    out
}

/// A paragraph renders without `<p>` directly inside an item of a tight
/// list.
fn tight(paragraph: NodeRef<'_>) -> bool {
    paragraph.parent().is_some_and(|item| {
        item.is(ITEM)
            && item
                .parent()
                .is_some_and(|list| list.bool_attr("tight") == Some(true))
    })
}

/// The HTML of a raw HTML node: its literal, through the tag filter if it
/// is marked `tagfilter`.
fn raw_html(node: NodeRef<'_>, page: &mut Page<'_>, block: bool) {
    let html = node.own_literal().unwrap_or("");
    if node.bool_attr("tagfilter") != Some(true) {
        page.out.push_str(html);
    } else if block {
        page.out.push_str(&tagfilter_block(html));
    } else {
        page.out.push_str(&tagfilter_inline(html));
    }
}

/// The opening tag of a table cell: `<th` or `<td`, with the column's
/// alignment.
fn cell_open(page: &mut Page<'_>, header: bool, align: &str) {
    cr(page);
    page.out.push_str(if header { "<th" } else { "<td" });
    if matches!(align, "left" | "center" | "right") {
        page.out.push_str(" align=\"");
        page.out.push_str(align);
        page.out.push('"');
    }
    page.out.push('>');
}

/// Writes a table as cmark-gfm writes it, from runs of its rows: the
/// header row in `<thead>`, the others in `<tbody>` (left out when there
/// are none), and every row with one cell per column of the table's
/// `align`, empty where the row has fewer.
#[derive(Default)]
struct TableWriter {
    /// The alignment of each column, once the table has started.
    align: Option<Vec<String>>,
    /// `<tbody>` is open.
    body: bool,
}

impl TableWriter {
    fn start(&mut self, node: NodeRef<'_>, page: &mut Page<'_>) {
        if self.align.is_some() {
            return;
        }
        let align = match node.attr("align") {
            Some(liminal_dialect::HirValue::List(values)) => values
                .iter()
                .map(|value| match value {
                    liminal_dialect::HirValue::String(name) => name.clone(),
                    _ => "none".to_owned(),
                })
                .collect(),
            _ => Vec::new(),
        };
        self.align = Some(align);
        cr(page);
        page.out.push_str("<table>");
    }
}

impl Pieces for TableWriter {
    fn piece(&mut self, node: NodeRef<'_>, page: &mut Page<'_>) -> bool {
        self.start(node, page);
        let align = self.align.as_deref().unwrap_or_default();
        for row in page.content_children(node) {
            if !row.is(TABLE_ROW) {
                page.node(row);
                continue;
            }
            let header = row.bool_attr("header") == Some(true);
            cr(page);
            if header {
                page.out.push_str("<thead>");
                cr(page);
            } else if !self.body {
                page.out.push_str("<tbody>");
                cr(page);
                self.body = true;
            }
            page.out.push_str("<tr>");
            let cells = page.content_children(row);
            for (column, align) in align.iter().enumerate() {
                cell_open(page, header, align);
                if let Some(cell) = cells.get(column) {
                    page.children(*cell);
                }
                page.out.push_str(if header { "</th>" } else { "</td>" });
            }
            cr(page);
            page.out.push_str("</tr>");
            if header {
                cr(page);
                page.out.push_str("</thead>");
            }
        }
        true
    }

    fn finish(&mut self, page: &mut Page<'_>) -> bool {
        if self.align.is_none() {
            cr(page);
            page.out.push_str("<table>");
        }
        if self.body {
            cr(page);
            page.out.push_str("</tbody>");
            cr(page);
        }
        cr(page);
        page.out.push_str("</table>");
        cr(page);
        true
    }
}

/// Writes the footnotes of a document, from runs of their definitions: a
/// section holding a numbered list.
#[derive(Default)]
struct FootnotesWriter {
    started: bool,
}

impl FootnotesWriter {
    fn start(&mut self, page: &mut Page<'_>) {
        if !self.started {
            self.started = true;
            cr(page);
            page.out.push_str(footnotes::SECTION_START);
        }
    }
}

impl Pieces for FootnotesWriter {
    fn piece(&mut self, node: NodeRef<'_>, page: &mut Page<'_>) -> bool {
        self.start(page);
        page.children(node);
        true
    }

    fn finish(&mut self, page: &mut Page<'_>) -> bool {
        self.start(page);
        cr(page);
        page.out.push_str(footnotes::SECTION_END);
        true
    }
}

/// Write `node` whole with `writer`.
fn whole(mut writer: impl Pieces, node: NodeRef<'_>, page: &mut Page<'_>) {
    while !(writer.piece(node, page) && writer.finish(page)) {}
}

/// A footnote definition: a list item holding its blocks, with links back
/// to its references at the end of its last paragraph, or after its last
/// block if that is not a paragraph.
fn footnote_definition(node: NodeRef<'_>, page: &mut Page<'_>) {
    let label = node.str_attr("label").unwrap_or("");
    let number = node.int_attr("number").unwrap_or(0);
    let references = node.int_attr("references").unwrap_or(1);
    cr(page);
    footnotes::definition_start(label, &mut page.out);
    let blocks = page.content_children(node);
    match blocks.split_last() {
        Some((last, before)) if last.is(PARAGRAPH) => {
            for block in before {
                page.node(*block);
            }
            cr(page);
            page.out.push_str("<p>");
            page.children(*last);
            page.out.push(' ');
            footnotes::backrefs(label, number, references, &mut page.out);
            page.out.push_str("</p>");
            cr(page);
        }
        _ => {
            for block in blocks {
                page.node(block);
            }
            footnotes::backrefs(label, number, references, &mut page.out);
            page.out.push('\n');
        }
    }
    page.out.push_str("</li>\n");
}

/// The text of a heading as its HTML shows it, for its id.
fn heading_text(heading: NodeRef<'_>, page: &Page<'_>) -> String {
    let mut text = String::new();
    let mut stack: Vec<NodeRef<'_>> = page.content_children(heading).into_iter().rev().collect();
    while let Some(node) = stack.pop() {
        if let Some(literal) = node.literal() {
            text.push_str(literal);
        } else if node.is(SOFT_BREAK) || node.is(HARD_BREAK) {
            text.push('\n');
        } else if node.is(FOOTNOTE_REFERENCE) {
            let _ = write!(text, "{}", node.int_attr("number").unwrap_or(0));
        } else if node.is(HTML_INLINE) {
            // GFM's tag filter shows a disallowed tag as text.
            if node.bool_attr("tagfilter") == Some(true) {
                text.push_str(node.own_literal().unwrap_or(""));
            }
        } else if !node.is(IMAGE) {
            stack.extend(page.content_children(node).into_iter().rev());
        }
    }
    text
}

impl HtmlBackend for ProseHtml {
    #[allow(clippy::too_many_lines)]
    fn node(&self, node: NodeRef<'_>, page: &mut Page<'_>) {
        match node.kind() {
            BLOCK_QUOTE => container(node, page, "<blockquote>", "</blockquote>"),
            LIST => {
                let ordered = node.bool_attr("ordered") == Some(true);
                let start = node.int_attr("start").unwrap_or(1);
                let open = match (ordered, start) {
                    (false, _) => "<ul>".to_owned(),
                    (true, 1) => "<ol>".to_owned(),
                    (true, n) => format!("<ol start=\"{n}\">"),
                };
                let close = if ordered { "</ol>" } else { "</ul>" };
                container(node, page, &open, close);
            }
            ITEM => {
                page.out.push_str("<li>");
                match node.str_attr("task") {
                    Some("checked") => {
                        page.out
                            .push_str("<input type=\"checkbox\" checked=\"\" disabled=\"\" /> ");
                    }
                    Some(_) => page
                        .out
                        .push_str("<input type=\"checkbox\" disabled=\"\" /> "),
                    None => {}
                }
                page.children(node);
                page.out.push_str("</li>");
                cr(page);
            }
            PARAGRAPH => {
                if tight(node) {
                    page.children(node);
                } else {
                    cr(page);
                    inline(node, page, "<p>", "</p>");
                    cr(page);
                }
            }
            HEADING => {
                let level = node.int_attr("level").unwrap_or(1);
                let mut open = format!("<h{level}");
                if page.heading_ids()
                    && let Some(id) = page.heading_id(&heading_text(node, page))
                {
                    open.push_str(" id=\"");
                    escape_html(&id, &mut open);
                    open.push('"');
                }
                open.push('>');
                cr(page);
                inline(node, page, &open, &format!("</h{level}>"));
                cr(page);
            }
            THEMATIC_BREAK => {
                cr(page);
                page.out.push_str("<hr />");
                cr(page);
            }
            CODE_BLOCK => {
                cr(page);
                if page.region(node) {
                    cr(page);
                    return;
                }
                let info = node.str_attr("info").unwrap_or("");
                match info.split_ascii_whitespace().next() {
                    Some(word) => {
                        page.out.push_str("<pre><code class=\"");
                        if !word.starts_with("language-") {
                            page.out.push_str("language-");
                        }
                        escape_html(word, &mut page.out);
                        page.out.push_str("\">");
                    }
                    None => page.out.push_str("<pre><code>"),
                }
                escape_html(node.own_literal().unwrap_or(""), &mut page.out);
                page.out.push_str("</code></pre>");
                cr(page);
            }
            HTML_BLOCK => {
                cr(page);
                raw_html(node, page, true);
                cr(page);
            }
            SOFT_BREAK => page.out.push('\n'),
            HARD_BREAK => page.out.push_str("<br />\n"),
            CODE => {
                page.out.push_str("<code>");
                escape_html(node.own_literal().unwrap_or(""), &mut page.out);
                page.out.push_str("</code>");
            }
            EMPH => inline(node, page, "<em>", "</em>"),
            STRONG => inline(node, page, "<strong>", "</strong>"),
            STRIKE => inline(node, page, "<del>", "</del>"),
            UNDERLINE => inline(node, page, "<u>", "</u>"),
            LINK => {
                let destination = node.str_attr("destination").unwrap_or("");
                let href = page.href(node, destination);
                let mut written = String::from("<a href=\"");
                escape_href(&href, &mut written);
                page.out.push_str(&written);
                title(node, page);
                page.out.push_str("\">");
                page.children(node);
                page.out.push_str("</a>");
            }
            IMAGE => {
                let destination = node.str_attr("destination").unwrap_or("");
                let href = page.href(node, destination);
                let mut written = String::from("<img src=\"");
                escape_href(&href, &mut written);
                written.push_str("\" alt=\"");
                escape_html(&alt_text(node), &mut written);
                page.out.push_str(&written);
                title(node, page);
                page.out.push_str("\" />");
            }
            HTML_INLINE => raw_html(node, page, false),
            TABLE => whole(TableWriter::default(), node, page),
            // Rows and cells outside a table, which only a hand-made graph
            // has.
            TABLE_ROW => {
                cr(page);
                page.out.push_str("<tr>");
                page.children(node);
                cr(page);
                page.out.push_str("</tr>");
                cr(page);
            }
            TABLE_CELL => {
                cell_open(page, false, "none");
                page.children(node);
                page.out.push_str("</td>");
            }
            FOOTNOTES => whole(FootnotesWriter::default(), node, page),
            FOOTNOTE_DEFINITION => footnote_definition(node, page),
            FOOTNOTE_REFERENCE => footnotes::reference(
                node.str_attr("label").unwrap_or(""),
                node.int_attr("number").unwrap_or(0),
                node.int_attr("occurrence").unwrap_or(1),
                &mut page.out,
            ),
            FRONT_MATTER => {}
            _ => page.children(node),
        }
    }

    /// The ids of the footnotes: each definition's, and each of its
    /// references'.
    fn ids(&self, nodes: &[NodeRef<'_>], page: &Page<'_>) -> Vec<String> {
        let mut ids = Vec::new();
        let mut stack: Vec<NodeRef<'_>> = nodes.to_vec();
        while let Some(node) = stack.pop() {
            if node.is(FOOTNOTE_DEFINITION) {
                footnotes::ids(
                    node.str_attr("label").unwrap_or(""),
                    node.int_attr("references").unwrap_or(1),
                    &mut ids,
                );
            } else if node.is(FOOTNOTE_REFERENCE) {
                let mut id = String::from("fnref-");
                id.push_str(&encode_uri(node.str_attr("label").unwrap_or("")));
                let occurrence = node.int_attr("occurrence").unwrap_or(1);
                if occurrence > 1 {
                    let _ = write!(id, "-{occurrence}");
                }
                ids.push(id);
            }
            stack.extend(page.content_children(node));
        }
        ids
    }

    fn pieces(&self, node: NodeRef<'_>) -> Option<Box<dyn Pieces>> {
        match node.kind() {
            TABLE => Some(Box::new(TableWriter::default())),
            FOOTNOTES => Some(Box::new(FootnotesWriter::default())),
            _ => None,
        }
    }
}
