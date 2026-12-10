//! Writing the `data@1` graph back out as JSON or CSV.
//!
//! The JSON emitter writes one value per document, indented by two spaces,
//! one member or element per line, with a final line break. Strings are
//! written with only the escapes JSON needs; numbers are written as their
//! lexeme when it is a number as RFC 8259 writes them, and otherwise as a
//! string holding the lexeme, reported as lost. An array's `columns` (a
//! CSV header no row fills) are not written, and reported as lost.
//!
//! The CSV emitter writes a table: a header of keys, then one record per
//! row, with LF line endings. A field is quoted when it holds a comma, a
//! quote or a line break, or when it is the only field of a record and
//! empty. The columns are the array's `columns`, then the keys of the rows
//! in order of first use; a key a row has twice is two columns. Rows that
//! lack a column, rows whose members are in a different order from the
//! columns, rows that are not objects and nested values are written as well
//! as CSV allows and reported with a note.
//!
//! Both accept any graph. A node of another schema is written as its text,
//! as a string.

use std::collections::HashMap;
use std::fmt::Write as _;

use liminal_dialect::HirValue;
use liminal_dialect::emit::{Coverage, Covered, Emission, Emitter};
use liminal_dialect::view::NodeRef;

use crate::json::valid_number;
use crate::kinds::{ARRAY, BOOL, MEMBER, NULL, NUMBER, OBJECT, STRING};

const LITERAL: &str = "literal";

const ALL: &[&str] = &["*"];

const fn covered(kind: &'static str, attributes: &'static [&'static str]) -> Covered {
    Covered { kind, attributes }
}

static JSON_COVERAGE: Coverage = Coverage {
    dialect: "json@rfc8259",
    kinds: &[
        covered(OBJECT, ALL),
        covered(MEMBER, ALL),
        covered(ARRAY, ALL),
        covered(STRING, ALL),
        covered(NUMBER, ALL),
        covered(BOOL, ALL),
        covered(NULL, ALL),
        covered(LITERAL, &[]),
    ],
};

static CSV_COVERAGE: Coverage = Coverage {
    dialect: "csv@rfc4180",
    kinds: &[
        covered(ARRAY, &["columns"]),
        covered(OBJECT, &[]),
        covered(MEMBER, &["key"]),
        covered(STRING, &[]),
        covered(LITERAL, &[]),
    ],
};

/// Writes `data@1` documents as JSON.
#[derive(Debug)]
pub struct JsonEmitter;

/// The `json@rfc8259` emitter.
pub static JSON_EMITTER: JsonEmitter = JsonEmitter;

/// Writes `data@1` documents as CSV.
#[derive(Debug)]
pub struct CsvEmitter;

/// The `csv@rfc4180` emitter.
pub static CSV_EMITTER: CsvEmitter = CsvEmitter;

/// An array's `columns` attribute: the CSV header it keeps.
pub(crate) fn columns(array: NodeRef<'_>) -> Vec<&str> {
    match array.attr("columns") {
        Some(HirValue::List(items)) => items
            .iter()
            .filter_map(|item| match item {
                HirValue::String(name) => Some(name.as_str()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Append `text` as a JSON string.
fn string(text: &str, buf: &mut String) {
    buf.push('"');
    let mut run = 0;
    for (i, c) in text.char_indices() {
        let escaped = match c {
            '"' => "\\\"",
            '\\' => "\\\\",
            '\n' => "\\n",
            '\r' => "\\r",
            '\t' => "\\t",
            '\u{8}' => "\\b",
            '\u{c}' => "\\f",
            c if u32::from(c) < 0x20 => "",
            _ => continue,
        };
        buf.push_str(&text[run..i]);
        if escaped.is_empty() {
            let _ = write!(buf, "\\u{:04x}", u32::from(c));
        } else {
            buf.push_str(escaped);
        }
        run = i + c.len_utf8();
    }
    buf.push_str(&text[run..]);
    buf.push('"');
}

fn newline(buf: &mut String, indent: Option<usize>) {
    if let Some(level) = indent {
        buf.push('\n');
        for _ in 0..level {
            buf.push_str("  ");
        }
    }
}

/// Write `node` as JSON. `indent` is the nesting level for indented output,
/// or `None` for output on one line.
fn json(out: &mut Emission<'_>, buf: &mut String, node: NodeRef<'_>, indent: Option<usize>) {
    let inner = indent.map(|level| level + 1);
    match node.kind() {
        OBJECT | ARRAY => {
            let object = node.is(OBJECT);
            if !object && !columns(node).is_empty() {
                out.lose(
                    node,
                    "the header row is not written; JSON keeps only the keys of the rows",
                );
            }
            let children = out.content_children(node);
            let (open, close) = if object { ('{', '}') } else { ('[', ']') };
            buf.push(open);
            for (i, child) in children.iter().enumerate() {
                if i > 0 {
                    buf.push(',');
                    if indent.is_none() {
                        buf.push(' ');
                    }
                }
                newline(buf, inner);
                if object {
                    if child.is(MEMBER) {
                        string(child.str_attr("key").unwrap_or(""), buf);
                        buf.push_str(": ");
                        member_value(out, buf, *child, inner);
                    } else {
                        out.lose(
                            *child,
                            "a value in an object without a key is written with an empty key",
                        );
                        buf.push_str("\"\": ");
                        json(out, buf, *child, inner);
                    }
                } else {
                    json(out, buf, *child, inner);
                }
            }
            if !children.is_empty() {
                newline(buf, indent);
            }
            buf.push(close);
        }
        MEMBER => {
            out.lose(node, "a member outside an object is written as its value");
            member_value(out, buf, node, indent);
        }
        STRING => string(node.own_literal().unwrap_or(""), buf),
        NUMBER => match node.own_literal() {
            Some(lexeme) if valid_number(lexeme) => buf.push_str(lexeme),
            Some(lexeme) if !lexeme.is_empty() => {
                out.lose(node, "a number JSON cannot write is written as a string");
                string(lexeme, buf);
            }
            _ => {
                out.lose(node, "a number with no text is written as null");
                buf.push_str("null");
            }
        },
        BOOL => buf.push_str(if node.bool_attr("value") == Some(true) {
            "true"
        } else {
            "false"
        }),
        NULL => buf.push_str("null"),
        _ => match node.literal() {
            Some(text) => string(text, buf),
            None => string(&node.text(), buf),
        },
    }
}

fn member_value(
    out: &mut Emission<'_>,
    buf: &mut String,
    member: NodeRef<'_>,
    indent: Option<usize>,
) {
    let values = out.content_children(member);
    if let Some(value) = values.first() {
        if values.len() > 1 {
            out.lose(member, "only the first value of a member is written");
        }
        json(out, buf, *value, indent);
    } else {
        out.lose(member, "a member with no value is written as null");
        buf.push_str("null");
    }
}

impl Emitter for JsonEmitter {
    fn coverage(&self) -> &'static Coverage {
        &JSON_COVERAGE
    }

    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>) {
        let roots = out.content_children(document);
        let mut buf = String::new();
        match roots.as_slice() {
            [] => return,
            [root] => json(out, &mut buf, *root, Some(0)),
            [_, second, ..] => {
                out.lose(*second, "several top-level values are written as one array");
                buf.push('[');
                for (i, root) in roots.iter().enumerate() {
                    if i > 0 {
                        buf.push(',');
                    }
                    newline(&mut buf, Some(1));
                    json(out, &mut buf, *root, Some(1));
                }
                buf.push_str("\n]");
            }
        }
        buf.push('\n');
        out.text.push_str(&buf);
    }
}

/// The text of one CSV cell.
fn cell(out: &mut Emission<'_>, value: Option<NodeRef<'_>>, member: NodeRef<'_>) -> String {
    let Some(value) = value else {
        out.lose(member, "a member with no value is written as an empty cell");
        return String::new();
    };
    match value.kind() {
        STRING | NUMBER => value.own_literal().unwrap_or("").to_owned(),
        BOOL => if value.bool_attr("value") == Some(true) {
            "true"
        } else {
            "false"
        }
        .to_owned(),
        NULL => String::new(),
        OBJECT | ARRAY | MEMBER => {
            out.lose(value, "a nested value is written as JSON text in one cell");
            let mut buf = String::new();
            json(out, &mut buf, value, None);
            buf
        }
        _ => value.literal().map_or_else(|| value.text(), str::to_owned),
    }
}

/// Append one CSV field.
fn field(text: &str, alone: bool, buf: &mut String) {
    let quote = (alone && text.is_empty())
        || text
            .bytes()
            .any(|b| matches!(b, b',' | b'"' | b'\r' | b'\n'));
    if quote {
        buf.push('"');
        buf.push_str(&text.replace('"', "\"\""));
        buf.push('"');
    } else {
        buf.push_str(text);
    }
}

fn record<'a>(fields: impl ExactSizeIterator<Item = &'a str>, buf: &mut String) {
    let alone = fields.len() == 1;
    for (i, text) in fields.enumerate() {
        if i > 0 {
            buf.push(',');
        }
        field(text, alone, buf);
    }
    buf.push('\n');
}

/// One row: its cells as (key, text), in order.
fn row(out: &mut Emission<'_>, node: NodeRef<'_>) -> Vec<(String, String)> {
    if !node.is(OBJECT) {
        out.lose(
            node,
            "a row that is not an object is written as one cell named value",
        );
        let text = cell(out, Some(node), node);
        return vec![("value".to_owned(), text)];
    }
    let mut cells = Vec::new();
    for member in out.content_children(node) {
        if member.is(MEMBER) {
            let values = out.content_children(member);
            if values.len() > 1 {
                out.lose(member, "only the first value of a member is written");
            }
            let text = cell(out, values.first().copied(), member);
            cells.push((member.str_attr("key").unwrap_or("").to_owned(), text));
        } else {
            out.lose(
                member,
                "a value in an object without a key is written with an empty key",
            );
            let text = cell(out, Some(member), member);
            cells.push((String::new(), text));
        }
    }
    cells
}

impl Emitter for CsvEmitter {
    fn coverage(&self) -> &'static Coverage {
        &CSV_COVERAGE
    }

    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>) {
        let roots = out.content_children(document);
        let (table, nodes, header) = match roots.as_slice() {
            [] => return,
            [root] if root.is(ARRAY) => (*root, out.content_children(*root), columns(*root)),
            [first, ..] => {
                out.lose(
                    *first,
                    "values that are not in one array are written as rows",
                );
                (*first, roots.clone(), Vec::new())
            }
        };
        let rows: Vec<Vec<(String, String)>> = nodes.iter().map(|node| row(out, *node)).collect();

        // The header the array keeps, then columns in order of first use;
        // the n-th use of a key in a row is the n-th column with that key.
        let mut columns: Vec<&str> = Vec::new();
        let mut by_key: HashMap<&str, Vec<usize>> = HashMap::new();
        for name in header {
            by_key.entry(name).or_default().push(columns.len());
            columns.push(name);
        }
        let mut placed: Vec<Vec<usize>> = Vec::with_capacity(rows.len());
        for cells in &rows {
            let mut seen: HashMap<&str, usize> = HashMap::new();
            let mut used: Vec<usize> = Vec::with_capacity(cells.len());
            for (key, _) in cells {
                let nth = seen.entry(key.as_str()).or_insert(0);
                let list = by_key.entry(key.as_str()).or_default();
                if list.len() == *nth {
                    list.push(columns.len());
                    columns.push(key);
                }
                used.push(list[*nth]);
                *nth += 1;
            }
            placed.push(used);
        }
        // Each cell has its own column, so a row with fewer cells than
        // there are columns lacks one.
        if placed.iter().any(|used| used.len() < columns.len()) {
            out.lose(
                table,
                "the rows do not all have the same keys; missing cells are written empty",
            );
        }
        for (index, (used, node)) in placed.iter().zip(&nodes).enumerate() {
            if used.windows(2).any(|pair| pair[0] > pair[1]) {
                out.lose(
                    *node,
                    format!(
                        "row {} has its members in a different order; they are written in column order",
                        index + 1
                    ),
                );
            }
        }
        if columns.is_empty() {
            if !rows.is_empty() {
                out.lose(table, "the rows have no keys; they are not written");
            }
            return;
        }
        let mut buf = String::new();
        record(columns.iter().copied(), &mut buf);
        for (cells, used) in rows.iter().zip(&placed) {
            let mut line = vec![""; columns.len()];
            for ((_, text), &column) in cells.iter().zip(used) {
                line[column] = text;
            }
            record(line.into_iter(), &mut buf);
        }
        out.text.push_str(&buf);
    }
}
