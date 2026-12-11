//! The HTML backend of `prose@1`: the CommonMark dialect's syntax-tree
//! renderer, ported to read the graph. It writes the same bytes, and GFM's
//! kinds as cmark-gfm 0.29.0.gfm.14 writes them.

use liminal_dialect::html::{HtmlBackend, Page, escape_href, escape_html};
use liminal_dialect::view::NodeRef;

use crate::kinds::{
    BLOCK_QUOTE, CODE, CODE_BLOCK, EMPH, FRONT_MATTER, HARD_BREAK, HEADING, HTML_BLOCK,
    HTML_INLINE, IMAGE, ITEM, LINK, LIST, PARAGRAPH, SOFT_BREAK, STRIKE, STRONG, TABLE, TABLE_CELL,
    TABLE_ROW, THEMATIC_BREAK, UNDERLINE,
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

/// A table as cmark-gfm writes it: the header row in `<thead>`, the others
/// in `<tbody>`, and every row with one cell per column of `align`, empty
/// where the row has fewer.
fn table(node: NodeRef<'_>, page: &mut Page<'_>) {
    let align: Vec<&str> = match node.attr("align") {
        Some(liminal_dialect::HirValue::List(values)) => values
            .iter()
            .map(|value| match value {
                liminal_dialect::HirValue::String(name) => name.as_str(),
                _ => "none",
            })
            .collect(),
        _ => Vec::new(),
    };
    cr(page);
    page.out.push_str("<table>");
    let mut body = false;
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
        } else if !body {
            page.out.push_str("<tbody>");
            cr(page);
            body = true;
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
    if body {
        cr(page);
        page.out.push_str("</tbody>");
        cr(page);
    }
    cr(page);
    page.out.push_str("</table>");
    cr(page);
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
                cr(page);
                inline(node, page, &format!("<h{level}>"), &format!("</h{level}>"));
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
            TABLE => table(node, page),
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
            FRONT_MATTER => {}
            // The footnote kinds render their children in place until the
            // footnote HTML lands (track `render` of docs/build/gfm-plan.md).
            _ => page.children(node),
        }
    }
}
