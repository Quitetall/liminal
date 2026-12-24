//! HTML for the `data@1` graph.
//!
//! An array of objects with only scalar values is a `<table>` when each
//! row's keys, in order, are a prefix of one column list: the array's
//! `columns` (a CSV header), then the keys of its rows in order of first
//! use. A short row gets empty cells. Any other object is a `<dl>` of keys
//! and values, any other array an `<ol>`. A scalar at the top of a document
//! is a paragraph. On a site page a table scrolls sideways in a `<div
//! class="liminal-table">`, and a cell holding a short value with a hyphen
//! or slash, such as a date, is kept on one line (see
//! [`liminal_dialect::html::SiteOptions`]).

use liminal_dialect::html::{HtmlBackend, NOWRAP, Page, Pieces, escape_html, keep_together};
use liminal_dialect::view::NodeRef;

use crate::emit::columns;
use crate::kinds::{ARRAY, BOOL, MEMBER, NULL, NUMBER, OBJECT, STRING};

/// Renders `data@1` nodes.
#[derive(Debug)]
pub struct DataHtml;

/// The `data@1` HTML backend.
pub static DATA_HTML: DataHtml = DataHtml;

fn is_scalar(node: NodeRef<'_>) -> bool {
    node.is(STRING) || node.is(NUMBER) || node.is(BOOL) || node.is(NULL)
}

/// The keys of an object whose members all hold one scalar value, or `None`.
fn flat_keys<'v>(page: &Page<'_>, object: NodeRef<'v>) -> Option<Vec<&'v str>> {
    if !object.is(OBJECT) {
        return None;
    }
    let mut keys = Vec::new();
    for member in page.content_children(object) {
        if !member.is(MEMBER) {
            return None;
        }
        let values = page.content_children(member);
        if values.len() > 1 || !values.iter().all(|value| is_scalar(*value)) {
            return None;
        }
        keys.push(member.str_attr("key")?);
    }
    Some(keys)
}

/// Whether a member's value is a string or number a site keeps on one line,
/// such as a date (see [`keep_together`]).
fn one_line(page: &Page<'_>, member: NodeRef<'_>) -> bool {
    page.content_children(member)
        .first()
        .and_then(|value| value.own_literal())
        .is_some_and(keep_together)
}

/// Write a member's value, or nothing if it has none.
fn member_value(page: &mut Page<'_>, member: NodeRef<'_>) {
    for value in page.content_children(member) {
        page.node(value);
    }
}

/// Writes an array or an object from runs of its children, so that a long
/// one is never in memory whole (see [`Pieces`]).
///
/// An array is written as a table until a row does not fit one; then it is
/// taken off the page and written again as a list. The table's head and the
/// empty cells of short rows need the keys of every row, so they are put in
/// at the end.
struct Writer {
    form: Form,
    /// Where the node starts in the page, once it has.
    start: Option<usize>,
    /// The column keys so far.
    keys: Vec<String>,
    /// For each row of a table, where its cells end in the page and how
    /// many it has.
    rows: Vec<(usize, usize)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Table,
    List,
    Object,
}

impl Writer {
    fn new(node: NodeRef<'_>) -> Self {
        Self {
            form: if node.is(ARRAY) {
                Form::Table
            } else {
                Form::Object
            },
            start: None,
            keys: Vec::new(),
            rows: Vec::new(),
        }
    }

    /// Take the table off the page, to be written as a list.
    fn restart_as_list(&mut self, page: &mut Page<'_>) -> bool {
        page.out.truncate(self.start.take().unwrap_or(0));
        self.keys.clear();
        self.rows.clear();
        self.form = Form::List;
        false
    }

    /// Whether a table row may have these keys: they and the column keys
    /// agree, and any past the last column become columns.
    fn fits(&mut self, row: Vec<&str>) -> bool {
        for (index, key) in row.into_iter().enumerate() {
            match self.keys.get(index) {
                Some(column) if column == key => {}
                Some(_) => return false,
                None => self.keys.push(key.to_owned()),
            }
        }
        true
    }

    /// The table's head, and the cells its short rows do not have.
    fn finish_table(&mut self, page: &mut Page<'_>) {
        let start = self.start.unwrap_or(0);
        let width = self.keys.len();
        let body = if self.rows.iter().any(|&(_, cells)| cells < width) {
            let written = page.out.split_off(start);
            let mut body = String::with_capacity(written.len());
            let mut from = 0;
            for &(end, cells) in &self.rows {
                body.push_str(&written[from..end - start]);
                for _ in cells..width {
                    body.push_str("<td></td>");
                }
                from = end - start;
            }
            body.push_str(&written[from..]);
            Some(body)
        } else {
            None
        };
        // On a site page a table scrolls sideways in a `<div>` of its own,
        // as a prose table does.
        let scroll = page.site().table_scroll;
        let mut head = String::from(if scroll {
            "<div class=\"liminal-table\">\n<table>\n<thead>\n<tr>"
        } else {
            "<table>\n<thead>\n<tr>"
        });
        for key in &self.keys {
            head.push_str("<th>");
            escape_html(key, &mut head);
            head.push_str("</th>");
        }
        head.push_str("</tr>\n</thead>\n<tbody>\n");
        match body {
            Some(body) => {
                page.out.push_str(&head);
                page.out.push_str(&body);
            }
            None => page.out.insert_str(start, &head),
        }
        page.out.push_str("</tbody>\n</table>\n");
        if scroll {
            page.out.push_str("</div>\n");
        }
    }
}

impl Pieces for Writer {
    fn piece(&mut self, node: NodeRef<'_>, page: &mut Page<'_>) -> bool {
        if self.start.is_none() {
            self.start = Some(page.out.len());
            match self.form {
                Form::Table => self.keys = columns(node).into_iter().map(str::to_owned).collect(),
                Form::List => page.out.push_str("<ol>\n"),
                Form::Object => page.out.push_str("<dl>\n"),
            }
        }
        for item in page.content_children(node) {
            match self.form {
                Form::Table => {
                    if !flat_keys(page, item).is_some_and(|keys| self.fits(keys)) {
                        return self.restart_as_list(page);
                    }
                    page.out.push_str("<tr>");
                    let members = page.content_children(item);
                    for member in &members {
                        if page.site().nowrap && one_line(page, *member) {
                            page.out.push_str("<td class=\"");
                            page.out.push_str(NOWRAP);
                            page.out.push_str("\">");
                        } else {
                            page.out.push_str("<td>");
                        }
                        member_value(page, *member);
                        page.out.push_str("</td>");
                    }
                    self.rows.push((page.out.len(), members.len()));
                    page.out.push_str("</tr>\n");
                }
                Form::List => {
                    page.out.push_str("<li>");
                    page.node(item);
                    page.out.push_str("</li>\n");
                }
                Form::Object => page.node(item),
            }
        }
        true
    }

    fn finish(&mut self, page: &mut Page<'_>) -> bool {
        match self.form {
            // Nothing to be columns: no rows, or only empty objects.
            Form::Table if self.keys.is_empty() => return self.restart_as_list(page),
            Form::Table => self.finish_table(page),
            Form::List => page.out.push_str("</ol>\n"),
            Form::Object => page.out.push_str("</dl>\n"),
        }
        true
    }
}

impl HtmlBackend for DataHtml {
    /// Nothing here warns.
    fn may_warn(&self, _: NodeRef<'_>) -> bool {
        false
    }

    fn node(&self, node: NodeRef<'_>, page: &mut Page<'_>) {
        match node.kind() {
            ARRAY | OBJECT => {
                let mut writer = Writer::new(node);
                while !(writer.piece(node, page) && writer.finish(page)) {}
            }
            MEMBER => {
                page.out.push_str("<dt>");
                page.escape_text(node.str_attr("key").unwrap_or(""));
                page.out.push_str("</dt>\n<dd>");
                member_value(page, node);
                page.out.push_str("</dd>\n");
            }
            BOOL => page.out.push_str(if node.bool_attr("value") == Some(true) {
                "true"
            } else {
                "false"
            }),
            NULL => page.out.push_str("null"),
            _ => page.children(node),
        }
    }

    fn more(&self, nodes: &[NodeRef<'_>], page: &mut Page<'_>) {
        for node in nodes {
            if is_scalar(*node) {
                page.out.push_str("<p>");
                page.node(*node);
                page.out.push_str("</p>\n");
            } else {
                page.node(*node);
            }
        }
    }

    fn pieces(&self, node: NodeRef<'_>) -> Option<Box<dyn Pieces>> {
        (node.is(ARRAY) || node.is(OBJECT)).then(|| Box::new(Writer::new(node)) as Box<dyn Pieces>)
    }
}
