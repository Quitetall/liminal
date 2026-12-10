//! A CSV parser (RFC 4180) that keeps spans.
//!
//! Fields are separated by `,` and records by CRLF, LF or a lone CR. A field
//! that starts with `"` is quoted: it runs to the next `"` not doubled, and
//! may hold commas and line breaks. Departures are kept as text and
//! reported: a quote inside an unquoted field, text after a closing quote,
//! and a quoted field that is never closed (it runs to the end of the text).
//! Empty lines are skipped.
//!
//! The first record is the header. The rest become rows: objects whose
//! members are keyed by the header.

use std::ops::Range;

use liminal_dialect::Diagnostic;

use crate::{Diagnostics, Kind, Node};

struct Cell {
    span: Range<usize>,
    value: String,
}

struct Record {
    span: Range<usize>,
    cells: Vec<Cell>,
}

/// Parse a CSV document into one array of row objects, and diagnostics.
pub(crate) fn parse(source: &str) -> (Vec<Node>, Vec<Diagnostic>) {
    let mut diagnostics = Diagnostics::default();
    let records = records(source, &mut diagnostics);
    let mut records = records.into_iter();
    let header: Vec<String> = records
        .next()
        .map(|record| record.cells.into_iter().map(|cell| cell.value).collect())
        .unwrap_or_default();
    let mut rows = Vec::new();
    for record in records {
        let count = record.cells.len();
        if count != header.len() {
            diagnostics.push(
                record.span.clone(),
                format!(
                    "this row has {count} cells and the header has {}",
                    header.len()
                ),
            );
        }
        let members = record
            .cells
            .into_iter()
            .enumerate()
            .map(|(index, cell)| {
                let key = header
                    .get(index)
                    .cloned()
                    .unwrap_or_else(|| format!("column {}", index + 1));
                Node {
                    kind: Kind::Member { key },
                    span: cell.span.clone(),
                    children: vec![Node::leaf(Kind::String(cell.value), cell.span)],
                }
            })
            .collect();
        rows.push(Node {
            kind: Kind::Object,
            span: record.span,
            children: members,
        });
    }
    let array = Node {
        kind: Kind::Array,
        span: 0..source.len(),
        children: rows,
    };
    (vec![array], diagnostics.finish())
}

/// The length of the line break at `at`, if there is one.
fn line_break(b: &[u8], at: usize) -> Option<usize> {
    match b.get(at)? {
        b'\r' if b.get(at + 1) == Some(&b'\n') => Some(2),
        b'\r' | b'\n' => Some(1),
        _ => None,
    }
}

fn records(source: &str, diagnostics: &mut Diagnostics) -> Vec<Record> {
    let b = source.as_bytes();
    let mut pos = liminal_dialect::text_start(source);
    let mut records = Vec::new();
    while pos < b.len() {
        if let Some(len) = line_break(b, pos) {
            pos += len;
            continue;
        }
        let start = pos;
        let mut cells = Vec::new();
        loop {
            let cell = if b[pos..].first() == Some(&b'"') {
                quoted(source, &mut pos, diagnostics)
            } else {
                unquoted(source, &mut pos, diagnostics)
            };
            cells.push(cell);
            if b.get(pos) == Some(&b',') {
                pos += 1;
            } else {
                break;
            }
        }
        records.push(Record {
            span: start..pos,
            cells,
        });
        pos += line_break(b, pos).unwrap_or(0);
    }
    records
}

fn ends_field(b: u8) -> bool {
    matches!(b, b',' | b'\r' | b'\n')
}

fn unquoted(source: &str, pos: &mut usize, diagnostics: &mut Diagnostics) -> Cell {
    let b = source.as_bytes();
    let start = *pos;
    while *pos < b.len() && !ends_field(b[*pos]) {
        *pos += 1;
    }
    let span = start..*pos;
    if let Some(quote) = source[span.clone()].find('"') {
        diagnostics.push(
            start + quote..start + quote + 1,
            "a quote inside an unquoted field is kept as text",
        );
    }
    Cell {
        value: source[span.clone()].to_owned(),
        span,
    }
}

fn quoted(source: &str, pos: &mut usize, diagnostics: &mut Diagnostics) -> Cell {
    let b = source.as_bytes();
    let start = *pos;
    *pos += 1;
    let mut value = String::new();
    loop {
        let Some(quote) = source[*pos..].find('"') else {
            value.push_str(&source[*pos..]);
            *pos = b.len();
            diagnostics.push(
                start..start + 1,
                "quoted field is not closed; it runs to the end of the text",
            );
            break;
        };
        value.push_str(&source[*pos..*pos + quote]);
        *pos += quote + 1;
        if b.get(*pos) == Some(&b'"') {
            value.push('"');
            *pos += 1;
        } else {
            break;
        }
    }
    let after = *pos;
    while *pos < b.len() && !ends_field(b[*pos]) {
        *pos += 1;
    }
    if *pos > after {
        value.push_str(&source[after..*pos]);
        diagnostics.push(
            after..*pos,
            "text after a closing quote is kept as part of the field",
        );
    }
    Cell {
        span: start..*pos,
        value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(source: &str) -> Vec<Vec<(String, String)>> {
        let (nodes, _) = parse(source);
        nodes[0]
            .children
            .iter()
            .map(|row| {
                row.children
                    .iter()
                    .map(|member| {
                        let Kind::Member { key } = &member.kind else {
                            panic!("not a member")
                        };
                        let Kind::String(value) = &member.children[0].kind else {
                            panic!("not a string")
                        };
                        (key.clone(), value.clone())
                    })
                    .collect()
            })
            .collect()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn records_split_on_every_line_break() {
        let source = "a,b\r\n1,2\n3,4\r5,\"x\r\ny\"\n\n";
        assert!(parse(source).1.is_empty());
        assert_eq!(
            rows(source),
            [
                pairs(&[("a", "1"), ("b", "2")]),
                pairs(&[("a", "3"), ("b", "4")]),
                pairs(&[("a", "5"), ("b", "x\r\ny")]),
            ]
        );
    }

    #[test]
    fn quotes_are_doubled_inside_quoted_fields() {
        assert_eq!(
            rows("q\n\"say \"\"hi\"\", then go\"\n"),
            [pairs(&[("q", "say \"hi\", then go")])]
        );
    }

    #[test]
    fn ragged_rows_are_reported() {
        let (_, diagnostics) = parse("a,b\n1,2,3\n4\n");
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(
            messages,
            [
                "this row has 3 cells and the header has 2",
                "this row has 1 cells and the header has 2"
            ]
        );
        assert_eq!(
            rows("a,b\n1,2,3\n4\n"),
            [
                pairs(&[("a", "1"), ("b", "2"), ("column 3", "3")]),
                pairs(&[("a", "4")]),
            ]
        );
    }

    #[test]
    fn stray_quotes_are_kept() {
        let (_, diagnostics) = parse("a\nx\"y\n\"p\"q\n\"open");
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(
            messages,
            [
                "a quote inside an unquoted field is kept as text",
                "text after a closing quote is kept as part of the field",
                "quoted field is not closed; it runs to the end of the text",
            ]
        );
        assert_eq!(
            rows("a\nx\"y\n\"p\"q\n\"open"),
            [
                pairs(&[("a", "x\"y")]),
                pairs(&[("a", "pq")]),
                pairs(&[("a", "open")])
            ]
        );
    }

    #[test]
    fn an_empty_text_is_an_empty_array() {
        let (nodes, diagnostics) = parse("");
        assert!(diagnostics.is_empty());
        assert_eq!(nodes.len(), 1);
        assert!(nodes[0].children.is_empty());
    }
}
