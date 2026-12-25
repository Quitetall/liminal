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
//!
//! The superset's kinds render as `docs/design/superset-plan.md` section 7
//! says. What an author wrote about a node (`{#id .class key=value}`) is
//! written on its element by [`HtmlAttributes`]: the id, the classes, and
//! each pair as `data-KEY` unless its key is on the short safe list, so no
//! key becomes an event handler. An author's id is written on every page,
//! takes no slug, and is kept from every heading's slug.

use std::borrow::Cow;
use std::fmt::Write as _;

use liminal_dialect::html::{
    HtmlAttributes, HtmlBackend, NOWRAP, Page, Pieces, SCREEN_READER, encode_uri, escape_href,
    escape_html, keep_together,
};
use liminal_dialect::view::NodeRef;
use liminal_dialect::{Code, raw_html};

use crate::footnotes;
use crate::kinds::{
    ALERT, BLOCK_QUOTE, CITATION, CODE, CODE_BLOCK, DEFINITION, DEFINITION_ITEM, DEFINITION_LIST,
    DIV, EMPH, FOOTNOTE_DEFINITION, FOOTNOTE_REFERENCE, FOOTNOTES, FRONT_MATTER, HARD_BREAK,
    HEADING, HTML_BLOCK, HTML_INLINE, IMAGE, ITEM, LINK, LIST, MATH, PARAGRAPH, SOFT_BREAK, SPAN,
    STRIKE, STRONG, TABLE, TABLE_CELL, TABLE_ROW, TERM, THEMATIC_BREAK, UNDERLINE,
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

/// `["title"]` if `node` has a title of its own, which beats an author's
/// `title` pair; else nothing.
fn own_title(node: NodeRef<'_>) -> &'static [&'static str] {
    if node
        .str_attr("title")
        .is_some_and(|title| !title.is_empty())
    {
        &["title"]
    } else {
        &[]
    }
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

/// A paragraph renders without `<p>`, on lines of its own, directly inside
/// a definition of a tight definition item.
fn tight_definition(paragraph: NodeRef<'_>) -> bool {
    paragraph.parent().is_some_and(|definition| {
        definition.is(DEFINITION)
            && definition.parent().is_some_and(|item| {
                item.is(DEFINITION_ITEM) && item.bool_attr("tight") == Some(true)
            })
    })
}

/// An alert's type as its class names it (`markdown-alert-note`), and its
/// title, for the graph's `alert.type`; an unknown type is a note.
#[must_use]
pub fn alert_title(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "tip" => ("tip", "Tip"),
        "important" => ("important", "Important"),
        "warning" => ("warning", "Warning"),
        "caution" => ("caution", "Caution"),
        _ => ("note", "Note"),
    }
}

/// The opening of a div, alert or definition list, written on a line of
/// its own, and the closing tag to end it with.
fn open_block(node: NodeRef<'_>, page: &mut Page<'_>) -> &'static str {
    let mut attributes = HtmlAttributes::of(node);
    cr(page);
    if node.is(DEFINITION_LIST) {
        page.out.push_str("<dl>");
        cr(page);
        return "</dl>";
    }
    let title = node.is(ALERT).then(|| {
        let (kind, title) = alert_title(node.str_attr("type").unwrap_or(""));
        attributes.classes.splice(
            0..0,
            [
                Cow::Borrowed("markdown-alert"),
                Cow::Owned(format!("markdown-alert-{kind}")),
            ],
        );
        title
    });
    page.out.push_str("<div");
    attributes.write(&mut page.out);
    page.out.push('>');
    cr(page);
    if let Some(title) = title {
        page.out.push_str("<p class=\"markdown-alert-title\">");
        page.out.push_str(title);
        page.out.push_str("</p>");
        cr(page);
    }
    "</div>"
}

/// Writes a div, an alert or a definition list from runs of its children.
#[derive(Default)]
struct BlockWriter {
    /// The closing tag, once the block is open.
    close: Option<&'static str>,
}

impl Pieces for BlockWriter {
    fn piece(&mut self, node: NodeRef<'_>, page: &mut Page<'_>) -> bool {
        if self.close.is_none() {
            self.close = Some(open_block(node, page));
        }
        page.children(node);
        true
    }

    fn finish(&mut self, page: &mut Page<'_>) -> bool {
        cr(page);
        page.out.push_str(self.close.unwrap_or("</div>"));
        cr(page);
        true
    }
}

/// The element a span is written as: `kbd`, `mark` or `dfn` when that is
/// its first class, which is then not written, as pandoc does; else
/// `span`.
#[must_use]
pub fn span_element(attributes: &mut HtmlAttributes<'_>) -> &'static str {
    let element = match attributes.classes.first().map(|class| &**class) {
        Some("kbd") => "kbd",
        Some("mark") => "mark",
        Some("dfn") => "dfn",
        _ => return "span",
    };
    attributes.classes.remove(0);
    element
}

/// Math as MathJax and KaTeX's auto-render find it:
/// `<span class="math inline">\(…\)</span>`, or `math display` and
/// `\[…\]`, with the TeX escaped.
pub fn math_html(tex: &str, display: bool, out: &mut String) {
    out.push_str(if display {
        "<span class=\"math display\">\\["
    } else {
        "<span class=\"math inline\">\\("
    });
    escape_html(tex, out);
    out.push_str(if display { "\\]</span>" } else { "\\)</span>" });
}

/// The HTML of a raw HTML node: its literal, through the tag filter if it
/// is marked `tagfilter`.
fn raw_html(node: NodeRef<'_>, page: &mut Page<'_>, block: bool) {
    let html = written_html(node, block);
    let start = page.out.len();
    page.out.push_str(&html);
    // Each URL is noted, counted from the start of the node, so that a site
    // can check it and point it at a page as it does a Markdown link's.
    if let Some(source) = node.provenance() {
        let from = usize::try_from(source.range.start).unwrap_or(usize::MAX);
        for attribute in raw_html::attributes(&html) {
            if attribute.is_link() {
                let value = attribute.value;
                page.note_href(
                    start + value.start..start + value.end,
                    from.saturating_add(value.start)..from.saturating_add(value.end),
                );
            }
        }
    }
}

/// The raw HTML of `node` as a page writes it: with GFM's tag filter
/// applied if it asks for it.
fn written_html(node: NodeRef<'_>, block: bool) -> Cow<'_, str> {
    let html = node.own_literal().unwrap_or("");
    if node.bool_attr("tagfilter") != Some(true) {
        Cow::Borrowed(html)
    } else if block {
        tagfilter_block(html)
    } else {
        tagfilter_inline(html)
    }
}

/// The opening tag of a table cell: `<th` or `<td`, with the column's
/// alignment.
fn cell_open(page: &mut Page<'_>, header: bool, align: &str, cell: Option<NodeRef<'_>>) {
    cr(page);
    page.out.push_str(if header { "<th" } else { "<td" });
    if matches!(align, "left" | "center" | "right") {
        page.out.push_str(" align=\"");
        page.out.push_str(align);
        page.out.push('"');
    }
    if let Some(cell) = cell
        && page.site().nowrap
        && keep_together(&heading_text(cell, page))
    {
        page.out.push_str(" class=\"");
        page.out.push_str(NOWRAP);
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
        open_table(page, &HtmlAttributes::of(node));
    }
}

/// Open a table with `attributes`; on a site page, in a `<div>` that
/// scrolls sideways (see [`liminal_dialect::html::SiteOptions::table_scroll`]).
fn open_table(page: &mut Page<'_>, attributes: &HtmlAttributes<'_>) {
    cr(page);
    if page.site().table_scroll {
        page.out.push_str("<div class=\"liminal-table\">\n");
    }
    page.out.push_str("<table");
    attributes.write(&mut page.out);
    page.out.push('>');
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
                let cell = cells.get(column).copied();
                cell_open(page, header, align, cell);
                if let Some(cell) = cell {
                    page.children(cell);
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
            open_table(page, &HtmlAttributes::default());
        }
        if self.body {
            cr(page);
            page.out.push_str("</tbody>");
            cr(page);
        }
        cr(page);
        page.out.push_str("</table>");
        if page.site().table_scroll {
            page.out.push_str("\n</div>");
        }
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
            backrefs(page, label, number, references);
            page.out.push_str("</p>");
            cr(page);
        }
        _ => {
            for block in blocks {
                page.node(block);
            }
            backrefs(page, label, number, references);
            page.out.push('\n');
        }
    }
    page.out.push_str("</li>\n");
}

/// The language a code block's info string names: its first word.
fn language(info: &str) -> Option<&str> {
    info.split_ascii_whitespace().next()
}

/// Warn, as a site page does when it renders math, if `tex` would not be
/// rendered as math: `lim compile` writes TeX as it is written, and still
/// says what a site would show as code.
fn check_tex(node: NodeRef<'_>, tex: &str, display: bool, page: &mut Page<'_>) {
    let mut scratch = String::new();
    if let Some(why) = crate::math::mathml(tex, display, &mut scratch) {
        page.warn(
            node,
            Code::MathNotRendered,
            format!("TeX not rendered as math: {why}"),
        );
    }
}

/// The links back from a footnote's definition to its references (see
/// [`footnotes::backrefs`]), their `↩` asking for text on a site page.
fn backrefs(page: &mut Page<'_>, label: &str, number: i64, references: i64) {
    if page.site().text_symbols {
        footnotes::text_backrefs(label, number, references, &mut page.out);
    } else {
        footnotes::backrefs(label, number, references, &mut page.out);
    }
}

/// On a site page, a task's box is named by the task: ` aria-label="…"`,
/// the text of the item's first paragraph on one line, if it has one.
fn task_label(item: NodeRef<'_>, page: &mut Page<'_>) {
    if !page.site().labels {
        return;
    }
    let Some(first) = page.content_children(item).into_iter().next() else {
        return;
    };
    if !first.is(PARAGRAPH) {
        return;
    }
    let text = heading_text(first, page);
    let label = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if !label.is_empty() {
        page.out.push_str(" aria-label=\"");
        escape_html(&label, &mut page.out);
        page.out.push('"');
    }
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

/// A heading, with an id on a page that gives headings ids. On a site
/// page with heading anchors, a heading with an id is followed by a link to
/// itself, and the two are wrapped in a `<div>`: the link is outside the
/// heading so that it is not read as part of the heading's text, and its
/// `aria-label` names the section.
fn heading(node: NodeRef<'_>, page: &mut Page<'_>) {
    let level = node.int_attr("level").unwrap_or(1);
    let mut open = format!("<h{level}");
    let mut attributes = HtmlAttributes::of(node);
    if attributes.id.is_none() && page.heading_ids() {
        attributes.id = page.heading_id(&heading_text(node, page)).map(Cow::Owned);
    }
    attributes.write(&mut open);
    open.push('>');
    let anchor = attributes
        .id
        .filter(|id| page.site().heading_anchors && !id.is_empty());
    cr(page);
    if anchor.is_some() {
        page.out.push_str("<div class=\"liminal-heading\">");
    }
    page.out.push_str(&open);
    org_keyword(node, page);
    page.children(node);
    org_tags(node, page);
    let _ = write!(page.out, "</h{level}>");
    if let Some(id) = anchor {
        let text = heading_text(node, page);
        let label = text.split_whitespace().collect::<Vec<_>>().join(" ");
        page.out.push_str("<a class=\"liminal-anchor\" href=\"#");
        escape_href(&id, &mut page.out);
        page.out.push_str("\" aria-label=\"Link to this section: ");
        escape_html(&label, &mut page.out);
        page.out.push_str("\">#</a></div>");
    }
    cr(page);
}

/// Add the ids the tags of `html` give their elements to `ids`: an
/// element's `id`, and an `a`'s `name` if that is another.
fn html_ids(html: &str, ids: &mut Vec<String>) {
    let mut element = None;
    let mut given: Vec<Cow<'_, str>> = Vec::new();
    for attribute in raw_html::attributes(html) {
        if !attribute.is_id() {
            continue;
        }
        if element != Some(attribute.tag_start) {
            element = Some(attribute.tag_start);
            given.clear();
        }
        let id = raw_html::value(&html[attribute.value]);
        if !id.is_empty() && !given.contains(&id) {
            ids.push(id.clone().into_owned());
            given.push(id);
        }
    }
}

/// The `org.todo` attribute Org gives a heading: its `TODO` or `DONE`
/// keyword. Org's headings are prose headings, so this backend shows it.
const ORG_TODO: &str = "org.todo";

/// The `org.tags` attribute Org gives a heading: its tags, in order.
const ORG_TAGS: &str = "org.tags";

/// An Org heading's keyword, before its text, as a pill:
/// `<span class="org-keyword org-todo">TODO</span> `.
fn org_keyword(node: NodeRef<'_>, page: &mut Page<'_>) {
    let Some(keyword) = node
        .str_attr(ORG_TODO)
        .filter(|keyword| !keyword.is_empty())
    else {
        return;
    };
    page.out.push_str("<span class=\"org-keyword");
    match keyword {
        "TODO" => page.out.push_str(" org-todo"),
        "DONE" => page.out.push_str(" org-done"),
        _ => {}
    }
    page.out.push_str("\">");
    escape_html(keyword, &mut page.out);
    page.out.push_str("</span> ");
}

/// An Org heading's tags, after its text, each a pill. On a site page they
/// are introduced by "Tags:" for a screen reader.
fn org_tags(node: NodeRef<'_>, page: &mut Page<'_>) {
    let tags: Vec<&str> = match node.attr(ORG_TAGS) {
        Some(liminal_dialect::HirValue::List(values)) => values
            .iter()
            .filter_map(|value| match value {
                liminal_dialect::HirValue::String(tag) if !tag.is_empty() => Some(tag.as_str()),
                _ => None,
            })
            .collect(),
        _ => return,
    };
    if tags.is_empty() {
        return;
    }
    page.out.push_str(" <span class=\"org-tags\">");
    if page.site().labels {
        let _ = write!(page.out, "<span class=\"{SCREEN_READER}\">Tags:</span> ");
    }
    for (at, tag) in tags.iter().enumerate() {
        if at > 0 {
            page.out.push(' ');
        }
        page.out.push_str("<span class=\"org-tag\">");
        escape_html(tag, &mut page.out);
        page.out.push_str("</span>");
    }
    page.out.push_str("</span>");
}

/// The title a code block's info string gives after its first word, with
/// `title=`: `rust title=main.rs`, or `rust title="my file.rs"` with
/// spaces in double quotes. A built page shows it as the block's caption.
pub fn info_title(info: &str) -> Option<&str> {
    let first = info.split_ascii_whitespace().next()?;
    let rest = &info[info.find(first)? + first.len()..];
    let (at, _) = rest.match_indices("title=").find(|&(at, _)| {
        rest[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_whitespace())
    })?;
    let value = &rest[at + "title=".len()..];
    let title = match value.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"').map_or(quoted, |(title, _)| title),
        None => value.split_ascii_whitespace().next().unwrap_or(""),
    };
    (!title.is_empty()).then_some(title)
}

/// A code block: a region of another dialect if it holds one, else
/// `<pre><code>` with the info string's first word as its language. On a
/// site page (see [`liminal_dialect::html::SiteOptions`]) the code is highlighted, a block that
/// names its file is a figure with the name as its caption, and a `math`
/// block is display math.
fn code_block(node: NodeRef<'_>, page: &mut Page<'_>) {
    cr(page);
    let mut attributes = HtmlAttributes::of(node);
    if attributes.is_empty() {
        if page.region(node) {
            cr(page);
            return;
        }
    } else {
        // A region with attributes is wrapped in a div that has them.
        let mark = page.out.len();
        page.out.push_str("<div");
        attributes.write(&mut page.out);
        page.out.push_str(">\n");
        if page.region(node) {
            cr(page);
            page.out.push_str("</div>");
            cr(page);
            return;
        }
        page.out.truncate(mark);
    }
    let site = page.site();
    let info = node.str_attr("info").unwrap_or("");
    let language = language(info);
    let code = node.own_literal().unwrap_or("");
    if site.math && language == Some("math") {
        attributes
            .classes
            .splice(0..0, [Cow::Borrowed("math"), Cow::Borrowed("display")]);
        page.out.push_str("<div");
        attributes.write(&mut page.out);
        page.out.push('>');
        if let Some(why) = crate::math::mathml(code, true, &mut page.out) {
            page.warn(
                node,
                Code::MathNotRendered,
                format!("TeX not rendered as math: {why}"),
            );
        }
        page.out.push_str("</div>");
        cr(page);
        return;
    }
    if language == Some("math") {
        check_tex(node, code, true, page);
    }
    let caption = info_title(info).filter(|_| site.code_captions);
    if let Some(caption) = caption {
        page.out
            .push_str("<figure class=\"liminal-code\">\n<figcaption>");
        escape_html(caption, &mut page.out);
        page.out.push_str("</figcaption>\n");
    }
    page.out.push_str("<pre");
    attributes.write(&mut page.out);
    page.out.push('>');
    match language {
        Some(word) => {
            page.out.push_str("<code class=\"");
            if !word.starts_with("language-") {
                page.out.push_str("language-");
            }
            escape_html(word, &mut page.out);
            page.out.push_str("\">");
        }
        None => page.out.push_str("<code>"),
    }
    let highlighted = site.highlight
        && language.is_some_and(|word| {
            let name = word.strip_prefix("language-").unwrap_or(word);
            crate::highlight::highlight(name, code, &mut page.out)
        });
    if !highlighted {
        escape_html(code, &mut page.out);
    }
    page.out.push_str("</code></pre>");
    if caption.is_some() {
        page.out.push_str("\n</figure>");
    }
    cr(page);
}

impl HtmlBackend for ProseHtml {
    /// Only TeX math warns, when it cannot be rendered: inline math, and a
    /// code block in the language `math`.
    fn may_warn(&self, node: NodeRef<'_>) -> bool {
        node.is(MATH)
            || node.is(CODE_BLOCK) && language(node.str_attr("info").unwrap_or("")) == Some("math")
    }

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
                if let Some(task) = node.str_attr("task") {
                    page.out.push_str("<input type=\"checkbox\"");
                    if task == "checked" {
                        page.out.push_str(" checked=\"\"");
                    }
                    page.out.push_str(" disabled=\"\"");
                    task_label(node, page);
                    page.out.push_str(" /> ");
                }
                page.children(node);
                page.out.push_str("</li>");
                cr(page);
            }
            PARAGRAPH => {
                if tight(node) {
                    page.children(node);
                } else if tight_definition(node) {
                    cr(page);
                    page.children(node);
                    cr(page);
                } else {
                    cr(page);
                    inline(node, page, "<p>", "</p>");
                    cr(page);
                }
            }
            HEADING => heading(node, page),
            THEMATIC_BREAK => {
                cr(page);
                page.out.push_str("<hr />");
                cr(page);
            }
            CODE_BLOCK => code_block(node, page),
            HTML_BLOCK => {
                cr(page);
                raw_html(node, page, true);
                cr(page);
            }
            SOFT_BREAK => page.out.push('\n'),
            HARD_BREAK => page.out.push_str("<br />\n"),
            CODE => {
                let code = node.own_literal().unwrap_or("");
                let mut attributes = HtmlAttributes::of(node);
                if page.site().nowrap && keep_together(code) {
                    attributes.classes.push(Cow::Borrowed(NOWRAP));
                }
                page.out.push_str("<code");
                attributes.write(&mut page.out);
                page.out.push('>');
                escape_html(code, &mut page.out);
                page.out.push_str("</code>");
            }
            EMPH => inline(node, page, "<em>", "</em>"),
            STRONG => inline(node, page, "<strong>", "</strong>"),
            STRIKE => inline(node, page, "<del>", "</del>"),
            UNDERLINE => inline(node, page, "<u>", "</u>"),
            LINK => {
                let destination = node.str_attr("destination").unwrap_or("");
                page.out.push_str("<a href=\"");
                page.push_href(node, destination);
                title(node, page);
                page.out.push('"');
                HtmlAttributes::of(node).write_except(own_title(node), &mut page.out);
                page.out.push('>');
                page.children(node);
                page.out.push_str("</a>");
            }
            IMAGE => {
                let destination = node.str_attr("destination").unwrap_or("");
                page.out.push_str("<img src=\"");
                page.push_href(node, destination);
                page.out.push_str("\" alt=\"");
                escape_html(&alt_text(node), &mut page.out);
                title(node, page);
                page.out.push('"');
                HtmlAttributes::of(node).write_except(own_title(node), &mut page.out);
                if page.site().lazy_images {
                    page.out.push_str(" loading=\"lazy\" decoding=\"async\"");
                }
                page.out.push_str(" />");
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
                cell_open(page, false, "none", Some(node));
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
            DIV | ALERT | DEFINITION_LIST => whole(BlockWriter::default(), node, page),
            TERM => {
                cr(page);
                inline(node, page, "<dt>", "</dt>");
                cr(page);
            }
            DEFINITION => container(node, page, "<dd>", "</dd>"),
            SPAN => {
                let mut attributes = HtmlAttributes::of(node);
                let element = span_element(&mut attributes);
                page.out.push('<');
                page.out.push_str(element);
                attributes.write(&mut page.out);
                page.out.push('>');
                page.children(node);
                page.out.push_str("</");
                page.out.push_str(element);
                page.out.push('>');
            }
            MATH => {
                let tex = node.own_literal().unwrap_or("");
                let display = node.bool_attr("display") == Some(true);
                if page.site().math {
                    if let Some(why) = crate::math::math_span(tex, display, &mut page.out) {
                        page.warn(
                            node,
                            Code::MathNotRendered,
                            format!("TeX not rendered as math: {why}"),
                        );
                    }
                } else {
                    math_html(tex, display, &mut page.out);
                    check_tex(node, tex, display, page);
                }
            }
            CITATION => crate::cite::html(
                &mut page.out,
                &crate::cite::of(node),
                node.own_literal().unwrap_or(""),
            ),
            _ => page.children(node),
        }
    }

    /// The ids of the footnotes, each definition's and each of its
    /// references', every id an author wrote, and those raw HTML gives,
    /// each element's once.
    fn ids(&self, nodes: &[NodeRef<'_>], page: &Page<'_>) -> Vec<String> {
        // A footnote's references give the ids its definition lists too:
        // those count once.
        let mut footnote_ids = std::collections::BTreeSet::new();
        let mut ids = Vec::new();
        let mut stack: Vec<NodeRef<'_>> = nodes.to_vec();
        while let Some(node) = stack.pop() {
            if let Some(id) = node.str_attr(liminal_dialect::author::ID)
                && !id.is_empty()
            {
                ids.push(id.to_owned());
            }
            if node.is(FOOTNOTE_DEFINITION) {
                let mut found = Vec::new();
                footnotes::ids(
                    node.str_attr("label").unwrap_or(""),
                    node.int_attr("references").unwrap_or(1),
                    &mut found,
                );
                footnote_ids.extend(found);
            } else if node.is(FOOTNOTE_REFERENCE) {
                let mut id = String::from("fnref-");
                id.push_str(&encode_uri(node.str_attr("label").unwrap_or("")));
                let occurrence = node.int_attr("occurrence").unwrap_or(1);
                if occurrence > 1 {
                    let _ = write!(id, "-{occurrence}");
                }
                footnote_ids.insert(id);
            } else if node.is(HTML_BLOCK) || node.is(HTML_INLINE) {
                html_ids(&written_html(node, node.is(HTML_BLOCK)), &mut ids);
            }
            stack.extend(page.content_children(node));
        }
        ids.extend(footnote_ids);
        ids
    }

    fn pieces(&self, node: NodeRef<'_>) -> Option<Box<dyn Pieces>> {
        match node.kind() {
            TABLE => Some(Box::new(TableWriter::default())),
            FOOTNOTES => Some(Box::new(FootnotesWriter::default())),
            DIV | ALERT | DEFINITION_LIST => Some(Box::new(BlockWriter::default())),
            _ => None,
        }
    }
}
