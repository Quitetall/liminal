//! Writing the `chess@1` graph back out: games as PGN, positions as FEN.
//!
//! The PGN emitter writes what `Parsed::canonical` writes for the same
//! games: the Seven Tag Roster first, moves in canonical SAN, lines of at
//! most 80 columns. The FEN emitter writes one record per line. Each reads
//! only the graph, so a document converted from another dialect is written
//! the same way.
//!
//! Neither writes `chess.escape` or `chess.unknown` nodes; the coverage
//! leaves them out, so a conversion reports them as lost.

use std::fmt::Write as _;

use liminal_dialect::emit::{Coverage, Covered, Emission, Emitter};
use liminal_dialect::view::NodeRef;

use crate::render::{MAX_VARIATION_DEPTH, record_line};

const GAME: &str = "chess.game";
const TAG: &str = "chess.tag";
const LINE: &str = "chess.line";
const MOVE: &str = "chess.move";
const NAG: &str = "chess.nag";
const COMMENT: &str = "chess.comment";
const RESULT: &str = "chess.result";
const RECORD: &str = "chess.record";
const LITERAL: &str = "literal";

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// The tags every game is written with, in this order.
const ROSTER: [&str; 7] = ["Event", "Site", "Date", "Round", "White", "Black", "Result"];

/// The widest line of movetext.
const COLUMNS: usize = 80;

const ALL: &[&str] = &["*"];

static PGN_COVERAGE: Coverage = Coverage {
    dialect: "chess.pgn@1",
    kinds: &[
        Covered {
            kind: GAME,
            attributes: ALL,
        },
        Covered {
            kind: TAG,
            attributes: ALL,
        },
        Covered {
            kind: LINE,
            attributes: ALL,
        },
        Covered {
            kind: MOVE,
            attributes: ALL,
        },
        Covered {
            kind: NAG,
            attributes: ALL,
        },
        Covered {
            kind: COMMENT,
            attributes: &[],
        },
        Covered {
            kind: RESULT,
            attributes: ALL,
        },
        Covered {
            kind: LITERAL,
            attributes: &[],
        },
    ],
};

static FEN_COVERAGE: Coverage = Coverage {
    dialect: "chess.fen@1",
    kinds: &[Covered {
        kind: RECORD,
        attributes: ALL,
    }],
};

/// Writes `chess.game` nodes as PGN.
#[derive(Debug)]
pub struct PgnEmitter;

/// The `chess.pgn@1` emitter.
pub static PGN_EMITTER: PgnEmitter = PgnEmitter;

/// Writes `chess.record` nodes as FEN or EPD lines.
#[derive(Debug)]
pub struct FenEmitter;

/// The `chess.fen@1` emitter.
pub static FEN_EMITTER: FenEmitter = FenEmitter;

impl Emitter for PgnEmitter {
    fn coverage(&self) -> &'static Coverage {
        &PGN_COVERAGE
    }

    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>) {
        for node in out.content_children(document) {
            if node.is(GAME) {
                game(node, out);
            }
        }
    }
}

impl Emitter for FenEmitter {
    fn coverage(&self) -> &'static Coverage {
        &FEN_COVERAGE
    }

    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>) {
        for node in out.content_children(document) {
            if node.is(RECORD) {
                record_line(
                    node.str_attr("fen").unwrap_or(""),
                    node.bool_attr("legal") == Some(true),
                    node.str_attr("operations").unwrap_or(""),
                    &mut out.text,
                );
            }
        }
    }
}

fn str_attr<'v>(node: NodeRef<'v>, name: &str) -> &'v str {
    node.str_attr(name).unwrap_or("")
}

fn write_tag(name: &str, value: &str, out: &mut String) {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    let _ = writeln!(out, "[{name} \"{escaped}\"]");
}

fn game(node: NodeRef<'_>, out: &mut Emission<'_>) {
    if !out.text.is_empty() {
        out.text.push('\n');
    }
    let children = out.content_children(node);
    let tags: Vec<NodeRef<'_>> = children.iter().copied().filter(|c| c.is(TAG)).collect();
    let result = children
        .iter()
        .find(|child| child.is(RESULT))
        .map_or("*", |child| str_attr(*child, "value"));

    for name in ROSTER {
        let mut named = tags.iter().filter(|tag| str_attr(**tag, "name") == name);
        let found = named.next().map(|tag| str_attr(*tag, "value"));
        for extra in named {
            out.lose(*extra, format!("a second `{name}` tag is not written"));
        }
        let default = match name {
            "Date" => "????.??.??",
            "Result" => result,
            _ => "?",
        };
        write_tag(name, found.unwrap_or(default), &mut out.text);
    }
    for tag in &tags {
        let name = str_attr(*tag, "name");
        if !ROSTER.contains(&name) {
            write_tag(name, str_attr(*tag, "value"), &mut out.text);
        }
    }
    if let Some(start) = node.str_attr("start")
        && start != START_FEN
        && !tags
            .iter()
            .any(|tag| str_attr(*tag, "name").eq_ignore_ascii_case("FEN"))
    {
        out.lose(node, "the starting position has no FEN tag to carry it");
    }
    out.text.push('\n');

    let mut tokens = Vec::new();
    for child in &children {
        if child.is(LINE) {
            line_tokens(*child, 0, &mut tokens, out);
        }
    }
    tokens.push(result.to_owned());
    let mut column = 0;
    for token in &tokens {
        let width = token.chars().count();
        if column > 0 && column + 1 + width > COLUMNS {
            out.text.push('\n');
            column = 0;
        } else if column > 0 {
            out.text.push(' ');
            column += 1;
        }
        out.text.push_str(token);
        column += width;
    }
    out.text.push('\n');
}

/// The movetext tokens of a line: move numbers where PGN needs them, moves
/// in canonical SAN (as written when not played), NAGs, comments and
/// variations in parentheses.
fn line_tokens(line: NodeRef<'_>, depth: usize, tokens: &mut Vec<String>, out: &mut Emission<'_>) {
    let mut need_number = true;
    for item in out.content_children(line) {
        match item.kind() {
            MOVE => {
                let number = item.int_attr("number").unwrap_or(0);
                if item.str_attr("color") == Some("white") {
                    tokens.push(format!("{number}."));
                } else if need_number {
                    tokens.push(format!("{number}..."));
                }
                need_number = false;
                let text = item
                    .str_attr("san")
                    .or_else(|| item.str_attr("written"))
                    .unwrap_or("");
                tokens.push(text.to_owned());
            }
            NAG => tokens.push(format!("${}", item.int_attr("code").unwrap_or(0))),
            COMMENT => {
                let text = item.own_literal().unwrap_or("");
                if text.contains('}') {
                    out.lose(item, "a `}` in a comment is written as `)`");
                }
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
            LINE => {
                if depth >= MAX_VARIATION_DEPTH {
                    out.lose(item, "a variation nested this deep is not written");
                    continue;
                }
                let at = tokens.len();
                line_tokens(item, depth + 1, tokens, out);
                if tokens.len() == at {
                    out.lose(item, "an empty variation is not written");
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
