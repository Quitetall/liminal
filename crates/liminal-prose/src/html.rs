//! The HTML backend of `prose@1`: the CommonMark dialect's syntax-tree
//! renderer, ported to read the graph. It writes the same bytes.

use liminal_dialect::html::{HtmlBackend, Page, escape_href, escape_html};
use liminal_dialect::view::NodeRef;

use crate::kinds::{
    BLOCK_QUOTE, CODE, CODE_BLOCK, EMPH, HARD_BREAK, HEADING, HTML_BLOCK, HTML_INLINE, IMAGE, ITEM,
    LINK, LIST, PARAGRAPH, SOFT_BREAK, STRIKE, STRONG, THEMATIC_BREAK, UNDERLINE,
};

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
                page.out.push_str(node.own_literal().unwrap_or(""));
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
            HTML_INLINE => page.out.push_str(node.own_literal().unwrap_or("")),
            _ => page.children(node),
        }
    }
}
