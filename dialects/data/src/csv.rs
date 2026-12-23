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
//! members are keyed by the header. A cell past the header is keyed
//! `column N`, N its place counting from 1, or the next such name that no
//! header cell or earlier extra cell has. When no row has a cell for every
//! header column, the array keeps the header as its columns.

use std::collections::HashSet;
use std::fmt::Write as _;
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

/// `count` with `cell` or `cells`.
fn cells(count: usize) -> String {
    if count == 1 {
        "1 cell".to_owned()
    } else {
        format!("{count} cells")
    }
}

/// The keys of the header, and of the cells past it once a row has them.
struct Keys {
    names: Vec<String>,
    used: HashSet<String>,
    /// The `N` of the next `column N` to try.
    next: usize,
}

impl Keys {
    fn new(header: Vec<String>) -> Self {
        Self {
            used: header.iter().cloned().collect(),
            next: header.len() + 1,
            names: header,
        }
    }

    /// Make sure there is a key for each of `count` cells.
    fn extend_to(&mut self, count: usize) {
        while self.names.len() < count {
            self.next = self.next.max(self.names.len() + 1);
            let name = loop {
                let name = format!("column {}", self.next);
                self.next += 1;
                if !self.used.contains(&name) {
                    break name;
                }
            };
            self.used.insert(name.clone());
            self.names.push(name);
        }
    }
}

/// The diagnostic for a row of `count` cells under a header of `header`
/// cells, whose extra cells are keyed `extra`.
fn ragged(count: usize, header: usize, extra: &[String]) -> String {
    let mut message = format!(
        "this row has {} and the header has {}",
        cells(count),
        if header == 1 {
            cells(1)
        } else {
            header.to_string()
        }
    );
    if !extra.is_empty() {
        const LISTED: usize = 3;
        let quoted: Vec<String> = extra
            .iter()
            .take(LISTED)
            .map(|name| format!("\"{name}\""))
            .collect();
        let listed = match (quoted.as_slice(), extra.len()) {
            ([one], 1) => one.clone(),
            ([first @ .., last], n) if n <= LISTED => format!("{} and {last}", first.join(", ")),
            (all, n) => format!("{} and {} more", all.join(", "), n - LISTED),
        };
        let cells = if extra.len() == 1 {
            "the extra cell is"
        } else {
            "the extra cells are"
        };
        let _ = write!(message, "; {cells} keyed {listed}");
    }
    message
}

/// Parse a CSV document into one array of row objects, and diagnostics.
pub(crate) fn parse(source: &str) -> (Vec<Node>, Vec<Diagnostic>) {
    let mut diagnostics = Diagnostics::new(liminal_dialect::Code::Csv);
    let records = records(source, &mut diagnostics);
    let mut records = records.into_iter();
    let header: Vec<String> = records
        .next()
        .map_or_default(|record| record.cells.into_iter().map(|cell| cell.value).collect());
    let width = header.len();
    let mut keys = Keys::new(header);
    let mut filled = false;
    let mut rows = Vec::new();
    for record in records {
        let count = record.cells.len();
        filled |= count >= width;
        keys.extend_to(count);
        if count != width {
            let extra = keys.names.get(width..count).unwrap_or_default();
            diagnostics.push(record.span.clone(), ragged(count, width, extra));
        }
        let members = record
            .cells
            .into_iter()
            .zip(&keys.names)
            .map(|(cell, key)| Node {
                kind: Kind::Member { key: key.clone() },
                span: cell.span.clone(),
                children: vec![Node::leaf(Kind::String(cell.value), cell.span)],
            })
            .collect();
        rows.push(Node {
            kind: Kind::Object,
            span: record.span,
            children: members,
        });
    }
    let mut columns = keys.names;
    columns.truncate(if filled { 0 } else { width });
    let array = Node {
        kind: Kind::Array { columns },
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
        assert_eq!(parse(source).1, [] as [Diagnostic; 0]);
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
                "this row has 3 cells and the header has 2; the extra cell is keyed \"column 3\"",
                "this row has 1 cell and the header has 2"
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
        assert_eq!(diagnostics, [] as [Diagnostic; 0]);
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].children, [] as [Node; 0]);
    }
}
