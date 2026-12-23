//! Output: the outline, canonical PGN, and the pieces of HTML the graph
//! renderer (`graph_render.rs`) shares: board diagrams, the style sheet and
//! evaluations.

use std::fmt::Write as _;

use liminal_dialect::Found;
use liminal_dialect::limits::MAX_NESTING;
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

/// Append `text` to `out` escaped for HTML, as
/// `liminal_dialect::html::escape_html` does.
pub(crate) fn escape(text: &str, out: &mut String) {
    liminal_dialect::html::escape_html(text, out);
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

/// The names of the pieces, in the order a position is told in words.
const PIECE_NAMES: [(char, &str, &str); 6] = [
    ('k', "king", "kings"),
    ('q', "queen", "queens"),
    ('r', "rook", "rooks"),
    ('b', "bishop", "bishops"),
    ('n', "knight", "knights"),
    ('p', "pawn", "pawns"),
];

/// The position of `fen` in words, for a board's `aria-label`: whose move
/// it is, each side's pieces by kind with their squares, and the FEN:
/// `Chess position, White to move. White: king e1; rooks a1, h1. Black:
/// king e8. FEN: 4k3/8/8/8/8/8/8/R3K2R w - - 0 1`.
fn board_label(fen: &str) -> String {
    let mut fields = fen.split(' ');
    let placement = fields.next().unwrap_or_default();
    // (piece letter, file, rank) of every piece.
    let mut pieces: Vec<(char, u8, u8)> = Vec::new();
    for (rank, row) in (b'1'..=b'8').rev().zip(placement.split('/')) {
        let mut file = b'a';
        for c in row.chars() {
            if let Some(empty) = c.to_digit(10) {
                file = file.saturating_add(u8::try_from(empty).unwrap_or(8));
            } else {
                if file <= b'h' {
                    pieces.push((c, file, rank));
                }
                file = file.saturating_add(1);
            }
        }
    }
    let mut label = String::from("Chess position");
    match fields.next() {
        Some("w") => label.push_str(", White to move"),
        Some("b") => label.push_str(", Black to move"),
        _ => {}
    }
    label.push('.');
    for (side, white) in [("White", true), ("Black", false)] {
        let mut kinds = Vec::new();
        for (letter, one, many) in PIECE_NAMES {
            let mut squares: Vec<(u8, u8)> = pieces
                .iter()
                .filter(|(c, _, _)| {
                    c.to_ascii_lowercase() == letter && c.is_ascii_uppercase() == white
                })
                .map(|&(_, file, rank)| (file, rank))
                .collect();
            squares.sort_unstable();
            if squares.is_empty() {
                continue;
            }
            let names: Vec<String> = squares
                .iter()
                .map(|&(file, rank)| format!("{}{}", char::from(file), char::from(rank)))
                .collect();
            let name = if names.len() == 1 { one } else { many };
            kinds.push(format!("{name} {}", names.join(", ")));
        }
        if !kinds.is_empty() {
            let _ = write!(label, " {side}: {}.", kinds.join("; "));
        }
    }
    let _ = write!(label, " FEN: {fen}");
    label
}

/// A board diagram for the piece placement of `fen`: an image to
/// assistive technology, labelled with the position in words. Its colours
/// are CSS variables (`--chess-light`, `--chess-dark`, `--chess-piece`)
/// with the classic colours as fallbacks, so a page can theme it.
pub(crate) fn board(fen: &str, out: &mut String) {
    let placement = fen.split(' ').next().unwrap_or_default();
    out.push_str("<table class=\"chess-board\" role=\"img\" aria-label=\"");
    escape(&board_label(fen), out);
    out.push_str("\">\n");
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
                    // U+265F alone is also an emoji, which a browser
                    // may draw in colour: U+FE0E asks for text.
                    'p' => "♟\u{fe0e}",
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
.chess-board .light { background: var(--chess-light, #f0d9b5); color: var(--chess-piece, #000); }\n\
.chess-board .dark { background: var(--chess-dark, #b58863); color: var(--chess-piece, #000); }\n\
.chess-comment { color: var(--chess-muted, #666); font-style: italic; }\n\
.chess-variation { color: var(--chess-muted, #555); }\n\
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
/// not legal (a receipt with one is not shown; see [`receipt_problem`]).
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

/// Why a receipt's output cannot be true of the position `fen`: a mate in
/// none where the side to move is not checkmated, a best move or a line
/// with a move that is not legal, or a negative depth.
fn receipt_problem(fen: &str, output: &Value) -> Option<String> {
    let position = Position::from_fen(fen)?;
    let depth = &output["depth"];
    if depth.as_i64().is_some_and(|d| d < 0) || depth.as_f64().is_some_and(|d| d < 0.0) {
        return Some(format!("its depth {depth} is negative"));
    }
    if output["score"]["mate"].as_i64() == Some(0) && !position.is_checkmate() {
        return Some("it says the side to move is checkmated, and it is not".to_owned());
    }
    match &output["best"] {
        Value::Null => {}
        Value::String(uci) if position.clone().play_uci(uci).is_ok() => {}
        best => {
            return Some(format!(
                "its best move {best} is not legal in this position"
            ));
        }
    }
    match &output["pv"] {
        Value::Null => {}
        Value::Array(moves) => {
            let mut line = position;
            for (index, uci) in moves.iter().enumerate() {
                let legal = uci.as_str().is_some_and(|uci| line.play_uci(uci).is_ok());
                if !legal {
                    return Some(format!(
                        "move {} of its line, {uci}, is not legal there",
                        index + 1
                    ));
                }
            }
        }
        pv => return Some(format!("its line {pv} is not a list of moves")),
    }
    None
}

/// The evaluation `found` of the position `fen`, as a paragraph under its
/// board. A receipt that cannot be true of the position is not shown; a
/// paragraph says why instead.
pub(crate) fn write_evaluation(fen: &str, found: &Found, out: &mut String) {
    let output = &found.output;
    let engine = output["engine"].as_str().unwrap_or(&found.runner);
    if let Some(problem) = receipt_problem(fen, output) {
        out.push_str("<p class=\"chess-evaluation-rejected\">The evaluation from ");
        escape(engine, out);
        out.push_str(" is not shown: ");
        escape(&problem, out);
        out.push_str(".</p>\n");
        return;
    }
    let white_to_move = fen.split(' ').nth(1) != Some("b");
    let Some(score) = score_text(output, white_to_move) else {
        return;
    };
    out.push_str("<p class=\"chess-evaluation\">");
    escape(engine, out);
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
                tokens.push(comment_token(text));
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

/// A comment as one movetext token, its text as it was read, so that
/// reading the token back gives the same comment: lines are never broken
/// inside it, and its own line breaks are kept. A `}` would end the comment
/// early and PGN has no escape for it, so it is written as `)`.
pub(crate) fn comment_token(text: &str) -> String {
    format!("{{{}}}", text.replace('}', ")"))
}

/// Movetext tokens joined by spaces into lines of at most 80 columns,
/// then a newline. Lines are broken only between tokens, never inside one,
/// so a comment is written whole and a line holding a long one may be
/// longer. A token that starts with `%` is never put at the start of a
/// line, where it would read back as an escape line.
pub(crate) fn write_movetext(tokens: &[String], out: &mut String) {
    let mut column = 0;
    for token in tokens {
        let first_line = token.split(['\n', '\r']).next().unwrap_or_default();
        let width = first_line.chars().count();
        if column > 0 && column + 1 + width > 80 && !token.starts_with('%') {
            out.push('\n');
            column = 0;
        } else if column > 0 {
            out.push(' ');
            column += 1;
        }
        out.push_str(token);
        // A token with a line break in it ends on a new line.
        column = match token.rfind(['\n', '\r']) {
            Some(at) => token[at + 1..].chars().count(),
            None => column + width,
        };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_board_is_labelled_with_its_position_in_words() {
        assert_eq!(
            board_label("4k3/8/8/8/8/8/8/R3K2R w - - 0 1"),
            "Chess position, White to move. White: king e1; rooks a1, h1. Black: king e8. \
             FEN: 4k3/8/8/8/8/8/8/R3K2R w - - 0 1"
        );
        let start = board_label(START_FEN);
        assert!(start.starts_with(
            "Chess position, White to move. White: king e1; queen d1; rooks a1, h1; \
             bishops c1, f1; knights b1, g1; pawns a2, b2, c2, d2, e2, f2, g2, h2. \
             Black: king e8; queen d8;"
        ));
        assert!(start.ends_with(&format!("FEN: {START_FEN}")));
        // A placement alone, or one that overflows a rank, still reads.
        assert_eq!(
            board_label("8/8/8/8/8/8/8/K7Q"),
            "Chess position. White: king a1. FEN: 8/8/8/8/8/8/8/K7Q"
        );
    }

    #[test]
    fn a_board_is_an_image_with_themeable_squares() {
        let mut out = String::new();
        board("4k3/8/8/8/8/8/8/4K3 b - - 0 1", &mut out);
        assert!(out.starts_with(
            "<table class=\"chess-board\" role=\"img\" aria-label=\"Chess position, Black to move. \
             White: king e1. Black: king e8. FEN: 4k3/8/8/8/8/8/8/4K3 b - - 0 1\">\n<tr>"
        ));
        assert!(STYLE.contains("background: var(--chess-light, #f0d9b5)"));
        assert!(STYLE.contains("background: var(--chess-dark, #b58863)"));
        assert!(STYLE.contains("color: var(--chess-piece, #000)"));
    }
}
