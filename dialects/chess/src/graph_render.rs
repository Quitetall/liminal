//! HTML for the `chess@1` kinds, read from the graph.
//!
//! It was ported from the syntax-tree renderer that `render.rs` had before
//! HTML came from the graph only, and writes the same bytes
//! (`tests/graph_html.rs` pins them). A game or record shows a board for its final
//! position, and under it the first `chess.evaluation` that evaluates that
//! position, if the graph has one.

use std::fmt::Write as _;

use liminal_dialect::html::{HtmlBackend, Page};
use liminal_dialect::view::{NodeRef, RelationRef};
use liminal_dialect::{Found, HirValue};
use serde_json::{Map, Value};

use crate::render::{
    MAX_VARIATION_DEPTH, STYLE, board, escape, nag_glyph, record_line, write_evaluation,
};

const GAME: &str = "chess.game";
const TAG: &str = "chess.tag";
const LINE: &str = "chess.line";
const MOVE: &str = "chess.move";
const NAG: &str = "chess.nag";
const COMMENT: &str = "chess.comment";
const UNKNOWN: &str = "chess.unknown";
const RESULT: &str = "chess.result";
const RECORD: &str = "chess.record";
const EVALUATION: &str = "chess.evaluation";
const STARTS_FROM: &str = "chess.starts-from";
const POSITION_AFTER: &str = "chess.position-after";
const DESCRIBES: &str = "chess.describes";
const EVALUATES: &str = "chess.evaluates";

/// Attributes `liminal_effect::attach` adds to a result node beside the
/// receipt's output.
const RECEIPT_ATTRIBUTES: [&str; 3] = ["request", "runner", "gap"];

/// Renders `chess@1` kinds as HTML.
#[derive(Debug)]
pub struct ChessHtml;

/// The `chess@1` HTML backend.
pub static CHESS_HTML: ChessHtml = ChessHtml;

impl HtmlBackend for ChessHtml {
    /// Nothing here warns.
    fn may_warn(&self, _: NodeRef<'_>) -> bool {
        false
    }

    /// A game or a record renders as a section. Other kinds render only
    /// inside a game, so on their own they write nothing.
    fn node(&self, node: NodeRef<'_>, page: &mut Page<'_>) {
        match node.kind() {
            GAME => game(node, &mut page.out),
            RECORD => record(node, &mut page.out),
            _ => {}
        }
    }

    /// The style sheet, then each game or record. Every region writes the
    /// style sheet, as the syntax-tree renderer did for each block.
    fn region(&self, nodes: &[NodeRef<'_>], page: &mut Page<'_>) {
        page.out.push_str(STYLE);
        self.more(nodes, page);
    }
}

fn str_attr<'v>(node: NodeRef<'v>, name: &str) -> &'v str {
    node.str_attr(name).unwrap_or("")
}

fn json(value: &HirValue) -> Value {
    match value {
        HirValue::Null | HirValue::Reference(_) => Value::Null,
        HirValue::Bool(b) => Value::Bool(*b),
        HirValue::Integer(n) => Value::from(*n),
        HirValue::String(s) => Value::String(s.clone()),
        HirValue::List(items) => Value::Array(items.iter().map(json).collect()),
    }
}

/// Put `value` at the dotted `name` in `root`, making objects on the way.
fn insert_dotted(root: &mut Map<String, Value>, name: &str, value: Value) -> Option<()> {
    let mut parts: Vec<&str> = name.split('.').collect();
    let last = parts.pop()?;
    let mut object = root;
    for part in parts {
        if !object.get(part).is_some_and(Value::is_object) {
            object.insert(part.to_owned(), Value::Object(Map::new()));
        }
        object = object.get_mut(part)?.as_object_mut()?;
    }
    object.insert(last.to_owned(), value);
    Some(())
}

/// A receipt's output, rebuilt from the attributes of a result node:
/// dotted names become nested objects again.
fn output(node: NodeRef<'_>) -> Value {
    let mut root = Map::new();
    for (name, attribute) in node.attributes() {
        if RECEIPT_ATTRIBUTES.contains(&name) || name.starts_with("liminal.") {
            continue;
        }
        let _ = insert_dotted(&mut root, name, json(attribute));
    }
    Value::Object(root)
}

/// The evaluation of the board `fen`: the result of the request for that
/// FEN, move counters included, among the evaluations of the position that
/// `holder`'s relation `relation` points at. An evaluation of the same
/// position at another halfmove clock is not this board's: the clock
/// decides the fifty-move rule.
fn evaluation_of(fen: &str, holder: NodeRef<'_>, relation: &str) -> Option<Found> {
    let position = holder.out(relation).next()?.target();
    let wanted = crate::evaluation_request(fen).id;
    let evaluation = position
        .incoming(EVALUATES)
        .map(RelationRef::source)
        .filter(|source| source.is(EVALUATION))
        .find(|source| source.str_attr("request") == Some(wanted.as_str()))?;
    Some(Found {
        kind: EVALUATION.to_owned(),
        output: output(evaluation),
        runner: str_attr(evaluation, "runner").to_owned(),
        gap: evaluation.bool_attr("gap") == Some(true),
    })
}

/// The board of `fen` and the evaluation of its position, if any.
fn board_and_evaluation(fen: &str, holder: NodeRef<'_>, relation: &str, out: &mut String) {
    board(fen, out);
    if let Some(found) = evaluation_of(fen, holder, relation) {
        write_evaluation(fen, &found, out);
    }
}

fn game(node: NodeRef<'_>, out: &mut String) {
    out.push_str("<section class=\"chess-game\">\n");
    let mut tags = node.children().filter(|child| child.is(TAG)).peekable();
    if tags.peek().is_some() {
        out.push_str("<table class=\"chess-tags\">\n");
        for tag in tags {
            out.push_str("<tr><th>");
            escape(str_attr(tag, "name"), out);
            out.push_str("</th><td>");
            escape(str_attr(tag, "value"), out);
            out.push_str("</td></tr>\n");
        }
        out.push_str("</table>\n");
    }
    out.push_str("<p class=\"chess-moves\">");
    // The final position: the FEN, and the node and relation that lead to
    // its shared node.
    let mut last = node.str_attr("start").map(|fen| (fen, node, STARTS_FROM));
    let mut wrote_line = false;
    for child in node.children() {
        match child.kind() {
            LINE => {
                line(child, 0, out);
                wrote_line = true;
                // A last move that was not played clears the board.
                if let Some(last_move) = child.children().rev().find(|item| item.is(MOVE)) {
                    last = last_move
                        .str_attr("fen")
                        .map(|fen| (fen, last_move, POSITION_AFTER));
                }
            }
            RESULT => {
                if wrote_line {
                    out.push(' ');
                }
                escape(str_attr(child, "value"), out);
            }
            _ => {}
        }
    }
    out.push_str("</p>\n");
    if let Some((fen, holder, relation)) = last {
        board_and_evaluation(fen, holder, relation, out);
    }
    out.push_str("</section>\n");
}

/// The glyph of a NAG node, such as `!` for 1, if it has one.
fn glyph(item: NodeRef<'_>) -> Option<&'static str> {
    item.is(NAG)
        .then(|| item.int_attr("code"))
        .flatten()
        .and_then(|code| u16::try_from(code).ok())
        .and_then(nag_glyph)
}

fn line(line_node: NodeRef<'_>, depth: usize, out: &mut String) {
    let mut need_number = true;
    let mut first = true;
    // Whether the last thing written was a move, so a glyph after it is
    // written against it, as in `e5!`.
    let mut after_move = false;
    for item in line_node.children() {
        let attach = after_move && glyph(item).is_some();
        if !first && !attach {
            out.push(' ');
        }
        first = false;
        after_move = item.is(MOVE);
        match item.kind() {
            MOVE => {
                let number = item.int_attr("number").unwrap_or(0);
                if item.str_attr("color") == Some("white") {
                    let _ = write!(out, "{number}. ");
                } else if need_number {
                    let _ = write!(out, "{number}... ");
                }
                need_number = false;
                if let (Some(uci), Some(fen)) = (item.str_attr("uci"), item.str_attr("fen")) {
                    out.push_str("<span class=\"chess-move\" data-uci=\"");
                    escape(uci, out);
                    out.push_str("\" data-fen=\"");
                    escape(fen, out);
                    out.push_str("\">");
                } else {
                    // Not played: illegal, or after a move that was not.
                    out.push_str(
                        "<span class=\"chess-move chess-unplayed\" \
                         title=\"not checked against the rules\">",
                    );
                }
                let text = item
                    .str_attr("san")
                    .or_else(|| item.str_attr("written"))
                    .unwrap_or("");
                escape(text, out);
                out.push_str("</span>");
            }
            NAG => match glyph(item) {
                Some(glyph) => {
                    out.push_str(glyph);
                    // A second glyph, as in `$1 $3`, stays apart.
                    after_move = false;
                }
                None => {
                    let _ = write!(out, "${}", item.int_attr("code").unwrap_or(0));
                }
            },
            COMMENT => {
                out.push_str("<span class=\"chess-comment\">");
                escape(item.own_literal().unwrap_or(""), out);
                out.push_str("</span>");
                need_number = true;
            }
            LINE => {
                out.push_str("<span class=\"chess-variation\">(");
                if depth < MAX_VARIATION_DEPTH {
                    line(item, depth + 1, out);
                }
                out.push_str(")</span>");
                need_number = true;
            }
            UNKNOWN => {
                out.push_str("<span class=\"chess-unknown\">");
                escape(item.own_literal().unwrap_or(""), out);
                out.push_str("</span>");
            }
            _ => first = true,
        }
    }
}

fn record(node: NodeRef<'_>, out: &mut String) {
    out.push_str("<section class=\"chess-position\">\n");
    let fen = str_attr(node, "fen");
    if node.bool_attr("legal") == Some(true) {
        board_and_evaluation(fen, node, DESCRIBES, out);
    }
    // The record as the FEN emitter writes it: a legal record with EPD
    // operations is its four position fields and the operations.
    let mut text = String::new();
    record_line(
        fen,
        node.bool_attr("legal") == Some(true),
        str_attr(node, "operations"),
        &mut text,
    );
    out.push_str("<p><code>");
    escape(text.trim_end_matches('\n'), out);
    out.push_str("</code></p>\n</section>\n");
}
