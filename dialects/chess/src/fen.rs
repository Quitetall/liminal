//! FEN and EPD: one position per line.

use liminal_dialect::Diagnostic;

use crate::rules::Position;
use crate::{Kind, Node};

/// Parse each non-blank line as a FEN record (six fields) or an EPD record
/// (four fields, then operations).
pub(crate) fn parse(source: &str) -> (Vec<Node>, Vec<Diagnostic>) {
    let mut nodes = Vec::new();
    let mut diagnostics = Vec::new();
    let mut line_start = liminal_dialect::text_start(source);
    for line in source[line_start..].split_inclusive('\n') {
        let text = line.trim();
        let start = line_start + (line.len() - line.trim_start().len());
        line_start += line.len();
        if text.is_empty() {
            continue;
        }
        let span = start..start + text.len();
        let fields: Vec<&str> = text.split_ascii_whitespace().collect();
        let is_fen = fields.len() == 6
            && fields[4].bytes().all(|b| b.is_ascii_digit())
            && fields[5].bytes().all(|b| b.is_ascii_digit());
        let taken = if is_fen { 6 } else { fields.len().min(4) };
        let written = fields[..taken].join(" ");
        let operations = fields[taken..].join(" ");
        let position = Position::from_fen(&written);
        if position.is_none() {
            diagnostics.push(Diagnostic {
                range: span.clone(),
                message: "this is not a legal position".to_owned(),
            });
        }
        nodes.push(Node {
            kind: Kind::Position {
                legal: position.is_some(),
                fen: position.map_or(written, |p| p.fen()),
                operations,
            },
            span,
            children: Vec::new(),
        });
    }
    (nodes, diagnostics)
}
