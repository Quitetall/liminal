//! HTML for the `data@1` graph.
//!
//! An array of objects with only scalar values is a `<table>` when each
//! row's keys, in order, are a prefix of one column list: the array's
//! `columns` (a CSV header), then the keys of its rows in order of first
//! use. A short row gets empty cells. Any other object is a `<dl>` of keys
//! and values, any other array an `<ol>`. A scalar at the top of a document
//! is a paragraph.

use liminal_dialect::html::{HtmlBackend, Page};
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

/// The column keys if `array` renders as a table.
fn table_keys<'v>(page: &Page<'_>, array: NodeRef<'v>) -> Option<Vec<&'v str>> {
    let mut keys = columns(array);
    for row in page.content_children(array) {
        for (index, key) in flat_keys(page, row)?.into_iter().enumerate() {
            match keys.get(index) {
                Some(column) if *column == key => {}
                Some(_) => return None,
                None => keys.push(key),
            }
        }
    }
    (!keys.is_empty()).then_some(keys)
}

/// Write a member's value, or nothing if it has none.
fn member_value(page: &mut Page<'_>, member: NodeRef<'_>) {
    for value in page.content_children(member) {
        page.node(value);
    }
}

fn table(page: &mut Page<'_>, array: NodeRef<'_>, keys: &[&str]) {
    page.out.push_str("<table>\n<thead>\n<tr>");
    for key in keys {
        page.out.push_str("<th>");
        page.escape_text(key);
        page.out.push_str("</th>");
    }
    page.out.push_str("</tr>\n</thead>\n<tbody>\n");
    for row in page.content_children(array) {
        page.out.push_str("<tr>");
        let members = page.content_children(row);
        for member in &members {
            page.out.push_str("<td>");
            member_value(page, *member);
            page.out.push_str("</td>");
        }
        for _ in members.len()..keys.len() {
            page.out.push_str("<td></td>");
        }
        page.out.push_str("</tr>\n");
    }
    page.out.push_str("</tbody>\n</table>\n");
}

impl HtmlBackend for DataHtml {
    fn node(&self, node: NodeRef<'_>, page: &mut Page<'_>) {
        match node.kind() {
            ARRAY => {
                if let Some(keys) = table_keys(page, node) {
                    table(page, node, &keys);
                    return;
                }
                page.out.push_str("<ol>\n");
                for item in page.content_children(node) {
                    page.out.push_str("<li>");
                    page.node(item);
                    page.out.push_str("</li>\n");
                }
                page.out.push_str("</ol>\n");
            }
            OBJECT => {
                page.out.push_str("<dl>\n");
                for member in page.content_children(node) {
                    page.node(member);
                }
                page.out.push_str("</dl>\n");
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

    fn region(&self, nodes: &[NodeRef<'_>], page: &mut Page<'_>) {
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
}
