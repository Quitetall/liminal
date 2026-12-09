//! Output: the outline, HTML with board diagrams, and canonical PGN.

use std::fmt::Write as _;

use liminal_dialect::limits::MAX_NESTING;
use liminal_dialect::{Found, Results};
use serde_json::Value;

use crate::rules::Position;
use crate::{Kind, Node, position_key};

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// The deepest variation the recursive walks below descend into. The parser
/// nests variations at most [`MAX_NESTING`] deep, so a parsed tree never
/// reaches it; a tree built by hand that does is cut off there.
pub(crate) const MAX_VARIATION_DEPTH: usize = MAX_NESTING + 1;

/// The deepest node [`outline`] writes: a game, its main line, the
/// variations, and a leaf.
const MAX_OUTLINE_DEPTH: usize = MAX_VARIATION_DEPTH + 2;

/// One line per node: kind, source range, data.
pub(crate) fn outline(node: &Node, depth: usize, out: &mut String) {
    let _ = write!(
        out,
        "{:indent$}{} {}..{}",
        "",
        node.kind.name(),
        node.span.start,
        node.span.end,
        indent = depth * 2
    );
    let _ = match &node.kind {
        Kind::Game { start } => match start {
            Some(fen) if fen != START_FEN => write!(out, " start={fen:?}"),
            _ => Ok(()),
        },
        Kind::Tag { name, value } => write!(out, " {name}={value:?}"),
        Kind::Line { variation } => write!(out, "{}", if *variation { " variation" } else { "" }),
        Kind::Move(data) => {
            let dots = if data.white { "." } else { "..." };
            let _ = write!(out, " {}{dots} {}", data.number, data.written);
            match &data.played {
                Some(played) => write!(
                    out,
                    " san={} uci={} fen={:?}",
                    played.san, played.uci, played.fen
                ),
                None => write!(out, " NOT PLAYED"),
            }
        }
        Kind::Nag(code) => write!(out, " ${code}"),
        Kind::Result(value) => write!(out, " {value}"),
        Kind::Comment(text) | Kind::Escape(text) | Kind::Unknown(text) => write!(out, " {text:?}"),
        Kind::Position {
            fen,
            legal,
            operations,
        } => write!(out, " legal={legal} {fen:?} {operations:?}"),
    };
    out.push('\n');
    if depth >= MAX_OUTLINE_DEPTH {
        return;
    }
    for child in &node.children {
        outline(child, depth + 1, out);
    }
}

pub(crate) fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
}

/// The text of a move for output: canonical SAN when it was played.
fn move_text(data: &crate::MoveData) -> &str {
    data.played.as_ref().map_or(&data.written, |p| &p.san)
}

pub(crate) fn nag_glyph(code: u16) -> Option<&'static str> {
    Some(match code {
        1 => "!",
        2 => "?",
        3 => "!!",
        4 => "??",
        5 => "!?",
        6 => "?!",
        _ => return None,
    })
}

/// A board diagram for the piece placement of `fen`.
pub(crate) fn board(fen: &str, out: &mut String) {
    let placement = fen.split(' ').next().unwrap_or_default();
    out.push_str("<table class=\"chess-board\">\n");
    for (row, rank) in placement.split('/').enumerate() {
        out.push_str("<tr>");
        let mut file = 0;
        let mut cell = |piece: &str, out: &mut String| {
            let shade = if (row + file) % 2 == 0 {
                "light"
            } else {
                "dark"
            };
            let _ = write!(out, "<td class=\"{shade}\">{piece}</td>");
            file += 1;
        };
        for c in rank.chars() {
            if let Some(empty) = c.to_digit(10) {
                for _ in 0..empty {
                    cell("", out);
                }
                continue;
            }
            cell(
                match c {
                    'K' => "♔",
                    'Q' => "♕",
                    'R' => "♖",
                    'B' => "♗",
                    'N' => "♘",
                    'P' => "♙",
                    'k' => "♚",
                    'q' => "♛",
                    'r' => "♜",
                    'b' => "♝",
                    'n' => "♞",
                    'p' => "♟",
                    _ => "?",
                },
                out,
            );
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</table>\n");
}

pub(crate) const STYLE: &str = "<style>\n\
.chess-board { border-collapse: collapse; font-size: 2em; line-height: 1; }\n\
.chess-board td { width: 1.2em; height: 1.2em; text-align: center; padding: 0; }\n\
.chess-board .light { background: #f0d9b5; color: #000; }\n\
.chess-board .dark { background: #b58863; color: #000; }\n\
.chess-comment { color: #666; font-style: italic; }\n\
.chess-variation { color: #555; }\n\
.chess-evaluation { font-size: 0.9em; }\n\
</style>\n";

/// Plies of the engine's line shown under a board.
const LINE_PLIES: usize = 10;

/// A score from White's point of view: `+0.32`, `-1.50`, `White mates in 2`.
/// `output` is a `chess.evaluation` result: its `score` is `{"cp": n}` or
/// `{"mate": n}` for the side `pov` names (`side-to-move` or `white`).
#[allow(clippy::comparison_chain)] // found by clippy 1.97; left as it is in this change
fn score_text(output: &Value, white_to_move: bool) -> Option<String> {
    let flip = output["pov"] == "side-to-move" && !white_to_move;
    let sign = if flip { -1 } else { 1 };
    if let Some(cp) = output["score"]["cp"].as_i64() {
        let cp = cp * sign;
        let sign = if cp < 0 {
            "-"
        } else if cp > 0 {
            "+"
        } else {
            ""
        };
        let cp = cp.unsigned_abs();
        return Some(format!("{sign}{}.{:02}", cp / 100, cp % 100));
    }
    let mate = output["score"]["mate"].as_i64()?;
    if mate == 0 {
        // The side to move has no moves and is in check.
        let mated = if white_to_move { "White" } else { "Black" };
        return Some(format!("{mated} is checkmated"));
    }
    let side = if mate * sign > 0 { "White" } else { "Black" };
    Some(format!("{side} mates in {}", mate.unsigned_abs()))
}

/// The engine's line as numbered SAN, stopping at the first move that is
/// not legal.
fn line_text(fen: &str, pv: &[Value]) -> String {
    let Some(mut position) = Position::from_fen(fen) else {
        return String::new();
    };
    let mut out = String::new();
    for (index, uci) in pv
        .iter()
        .filter_map(Value::as_str)
        .take(LINE_PLIES)
        .enumerate()
    {
        let white = position.white_to_move();
        let number = position.move_number();
        let Ok(played) = position.play_uci(uci) else {
            break;
        };
        if !out.is_empty() {
            out.push(' ');
        }
        if white {
            let _ = write!(out, "{number}. ");
        } else if index == 0 {
            let _ = write!(out, "{number}... ");
        }
        out.push_str(&played.san);
    }
    out
}

/// The engine's evaluation of the position `fen`, if `results` has one.
fn evaluation(fen: &str, results: &Results, out: &mut String) {
    let subject = format!("chess.position:{}", position_key(fen));
    let Some(found) = results.about(&subject, "chess.evaluation") else {
        return;
    };
    write_evaluation(fen, found, out);
}

/// The evaluation `found` of the position `fen`, as a paragraph under its
/// board.
pub(crate) fn write_evaluation(fen: &str, found: &Found, out: &mut String) {
    let output = &found.output;
    let white_to_move = fen.split(' ').nth(1) != Some("b");
    let Some(score) = score_text(output, white_to_move) else {
        return;
    };
    out.push_str("<p class=\"chess-evaluation\">");
    escape(output["engine"].as_str().unwrap_or(&found.runner), out);
    if let Some(depth) = output["depth"].as_u64().filter(|&depth| depth > 0) {
        let _ = write!(out, ", depth {depth}");
    }
    out.push_str(": <strong>");
    escape(&score, out);
    out.push_str("</strong>");
    let best = output["best"].as_str().and_then(|uci| {
        let mut position = Position::from_fen(fen)?;
        position.play_uci(uci).ok()
    });
    if let Some(best) = best {
        out.push_str(". Best move <span class=\"chess-move\">");
        escape(&best.san, out);
        out.push_str("</span>");
    }
    let line = line_text(fen, output["pv"].as_array().map_or(&[], Vec::as_slice));
    if !line.is_empty() {
        out.push_str(". Line: ");
        escape(&line, out);
    }
    if found.gap {
        out.push_str(" (incomplete)");
    }
    out.push_str("</p>\n");
}

fn line_html(line: &Node, depth: usize, out: &mut String) {
    let mut need_number = true;
    let mut first = true;
    for item in &line.children {
        if !first {
            out.push(' ');
        }
        first = false;
        match &item.kind {
            Kind::Move(data) => {
                if data.white {
                    let _ = write!(out, "{}. ", data.number);
                } else if need_number {
                    let _ = write!(out, "{}... ", data.number);
                }
                need_number = false;
                out.push_str("<span class=\"chess-move\"");
                if let Some(played) = &data.played {
                    let _ = write!(
                        out,
                        " data-uci=\"{}\" data-fen=\"{}\"",
                        played.uci, played.fen
                    );
                }
                out.push('>');
                escape(move_text(data), out);
                out.push_str("</span>");
            }
            Kind::Nag(code) => match nag_glyph(*code) {
                Some(glyph) => out.push_str(glyph),
                None => {
                    let _ = write!(out, "${code}");
                }
            },
            Kind::Comment(text) => {
                out.push_str("<span class=\"chess-comment\">");
                escape(text, out);
                out.push_str("</span>");
                need_number = true;
            }
            Kind::Line { .. } => {
                out.push_str("<span class=\"chess-variation\">(");
                if depth < MAX_VARIATION_DEPTH {
                    line_html(item, depth + 1, out);
                }
                out.push_str(")</span>");
                need_number = true;
            }
            Kind::Unknown(text) => {
                out.push_str("<span class=\"chess-unknown\">");
                escape(text, out);
                out.push_str("</span>");
            }
            _ => first = true,
        }
    }
}

/// HTML for a list of games or positions. Under each board goes the
/// engine's evaluation of it, when `results` has one.
pub(crate) fn html(nodes: &[Node], results: &Results) -> String {
    let mut out = String::from(STYLE);
    for node in nodes {
        match &node.kind {
            Kind::Game { start } => {
                out.push_str("<section class=\"chess-game\">\n<table class=\"chess-tags\">\n");
                let mut final_fen = start.clone();
                for child in &node.children {
                    if let Kind::Tag { name, value } = &child.kind {
                        out.push_str("<tr><th>");
                        escape(name, &mut out);
                        out.push_str("</th><td>");
                        escape(value, &mut out);
                        out.push_str("</td></tr>\n");
                    }
                }
                out.push_str("</table>\n<p class=\"chess-moves\">");
                let mut wrote_line = false;
                for child in &node.children {
                    match &child.kind {
                        Kind::Line { .. } => {
                            line_html(child, 0, &mut out);
                            wrote_line = true;
                            let last_played =
                                child.children.iter().rev().find_map(|n| match &n.kind {
                                    Kind::Move(data) => {
                                        Some(data.played.as_ref().map(|p| p.fen.clone()))
                                    }
                                    _ => None,
                                });
                            if let Some(fen) = last_played {
                                final_fen = fen;
                            }
                        }
                        Kind::Result(value) => {
                            if wrote_line {
                                out.push(' ');
                            }
                            escape(value, &mut out);
                        }
                        _ => {}
                    }
                }
                out.push_str("</p>\n");
                if let Some(fen) = final_fen {
                    board(&fen, &mut out);
                    evaluation(&fen, results, &mut out);
                }
                out.push_str("</section>\n");
            }
            Kind::Position {
                fen,
                legal,
                operations,
            } => {
                out.push_str("<section class=\"chess-position\">\n");
                if *legal {
                    board(fen, &mut out);
                    evaluation(fen, results, &mut out);
                }
                out.push_str("<p><code>");
                escape(fen, &mut out);
                if !operations.is_empty() {
                    out.push(' ');
                    escape(operations, &mut out);
                }
                out.push_str("</code></p>\n</section>\n");
            }
            _ => {}
        }
    }
    out
}

/// Movetext tokens of a line for PGN export.
fn line_tokens(line: &Node, depth: usize, tokens: &mut Vec<String>) {
    let mut need_number = true;
    for item in &line.children {
        match &item.kind {
            Kind::Move(data) => {
                if data.white {
                    tokens.push(format!("{}.", data.number));
                } else if need_number {
                    tokens.push(format!("{}...", data.number));
                }
                need_number = false;
                tokens.push(move_text(data).to_owned());
            }
            Kind::Nag(code) => tokens.push(format!("${code}")),
            Kind::Comment(text) => {
                // A `}` would end the comment early; PGN has no escape for it.
                let text = text.replace('}', ")");
                let words: Vec<&str> = text.split_whitespace().collect();
                match words.as_slice() {
                    [] => tokens.push("{}".to_owned()),
                    [only] => tokens.push(format!("{{{only}}}")),
                    [first, middle @ .., last] => {
                        tokens.push(format!("{{{first}"));
                        tokens.extend(middle.iter().map(|w| (*w).to_owned()));
                        tokens.push(format!("{last}}}"));
                    }
                }
                need_number = true;
            }
            Kind::Line { .. } => {
                if depth >= MAX_VARIATION_DEPTH {
                    continue;
                }
                let at = tokens.len();
                line_tokens(item, depth + 1, tokens);
                if tokens.len() == at {
                    continue;
                }
                tokens[at].insert(0, '(');
                if let Some(last) = tokens.last_mut() {
                    last.push(')');
                }
                need_number = true;
            }
            _ => {}
        }
    }
}

/// Movetext tokens joined by spaces into lines of at most 80 columns,
/// then a newline. A token that starts with `%` is never put at the start
/// of a line, where it would read back as an escape line; its line may be
/// longer.
pub(crate) fn write_movetext(tokens: &[String], out: &mut String) {
    let mut column = 0;
    for token in tokens {
        let width = token.chars().count();
        if column > 0 && column + 1 + width > 80 && !token.starts_with('%') {
            out.push('\n');
            column = 0;
        } else if column > 0 {
            out.push(' ');
            column += 1;
        }
        out.push_str(token);
        column += width;
    }
    out.push('\n');
}

/// A FEN or EPD record as one line. A legal record with EPD operations is
/// written as EPD, the four position fields and then the operations: its
/// move counters were not in the source, and written as six fields the
/// line would read back as four fields with the counters as operations.
pub(crate) fn record_line(fen: &str, legal: bool, operations: &str, out: &mut String) {
    if operations.is_empty() {
        out.push_str(fen);
    } else {
        out.push_str(&if legal {
            position_key(fen)
        } else {
            fen.to_owned()
        });
        out.push(' ');
        out.push_str(operations);
    }
    out.push('\n');
}

/// Canonical PGN: the Seven Tag Roster first, moves in canonical SAN, lines
/// of at most 80 columns. Escape lines and unknown text are dropped.
/// Positions are written one per line by [`record_line`].
pub(crate) fn canonical(nodes: &[Node]) -> String {
    const ROSTER: [&str; 7] = ["Event", "Site", "Date", "Round", "White", "Black", "Result"];
    let mut out = String::new();
    for node in nodes {
        match &node.kind {
            Kind::Position {
                fen,
                legal,
                operations,
            } => record_line(fen, *legal, operations, &mut out),
            Kind::Game { .. } => {
                if !out.is_empty() {
                    out.push('\n');
                }
                let tags: Vec<(&str, &str)> = node
                    .children
                    .iter()
                    .filter_map(|child| match &child.kind {
                        Kind::Tag { name, value } => Some((name.as_str(), value.as_str())),
                        _ => None,
                    })
                    .collect();
                let result = node
                    .children
                    .iter()
                    .find_map(|child| match &child.kind {
                        Kind::Result(value) => Some(value.as_str()),
                        _ => None,
                    })
                    .unwrap_or("*");
                let mut write_tag = |name: &str, value: &str| {
                    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
                    let _ = writeln!(out, "[{name} \"{escaped}\"]");
                };
                for name in ROSTER {
                    let found = tags.iter().find(|(n, _)| *n == name).map(|&(_, v)| v);
                    let default = match name {
                        "Date" => "????.??.??",
                        "Result" => result,
                        _ => "?",
                    };
                    write_tag(name, found.unwrap_or(default));
                }
                for &(name, value) in &tags {
                    if !ROSTER.contains(&name) {
                        write_tag(name, value);
                    }
                }
                out.push('\n');
                let mut tokens = Vec::new();
                for child in &node.children {
                    if matches!(child.kind, Kind::Line { .. }) {
                        line_tokens(child, 0, &mut tokens);
                    }
                }
                tokens.push(result.to_owned());
                write_movetext(&tokens, &mut out);
            }
            _ => {}
        }
    }
    out
}
