//! The chess dialects for Liminal: `chess.pgn@1` (games) and `chess.fen@1`
//! (positions, as FEN or EPD lines).
//!
//! A PGN file becomes a tree of games, tags, lines, moves, comments and
//! variations. Every move is checked against the rules of chess and carries
//! its canonical SAN, its UCI form and the position after it. A move that is
//! not legal is reported and never guessed at.
//!
//! The rules engine is behind [`rules::Position`], the only place it is named.

mod emit;
mod fen;
mod graph_render;
mod pgn;
mod render;
pub mod rules;
mod stream;

use std::ops::Range;

use liminal_dialect::{
    Diagnostic, Dialect, EmbedLower, Form, HirDocument, HirError, HirValue, Link, Parsed, Part,
    Request, SourceBasis, SyntaxNode, lower_tree, lower_tree_part, parts_of,
};

pub use emit::{FEN_EMITTER, FenEmitter, PGN_EMITTER, PgnEmitter};
pub use graph_render::{CHESS_HTML, ChessHtml};
pub use rules::Played;

use liminal_dialect::emit::Emitter;
use liminal_dialect::schema::{AttrDecl, AttrType, KindDecl, RelationDecl, Role, Schema};

const fn attr(name: &'static str, ty: AttrType, required: bool) -> AttrDecl {
    AttrDecl { name, ty, required }
}

const fn kind(
    name: &'static str,
    attributes: &'static [AttrDecl],
    literal: bool,
    role: Role,
) -> KindDecl {
    KindDecl {
        name,
        attributes,
        literal,
        role,
        href: None,
    }
}

const fn derived(name: &'static str) -> RelationDecl {
    RelationDecl {
        name,
        derived: true,
    }
}

/// Any attribute, of any type: shared positions and evaluations carry
/// whatever their key or the receipt gave them.
const ANY: &[AttrDecl] = &[attr("*", AttrType::Any, false)];

/// `chess@1`: what the PGN and FEN dialects write into the graph.
///
/// Games, records and everything in a game are content. A position
/// (`chess.position`) is shared: one node per position, however many
/// moves, games and records reach it. An engine's evaluation
/// (`chess.evaluation`) is derived from a receipt. Every relation points
/// at a position or comes from an evaluation, so all of them are derived.
pub static CHESS: Schema = Schema {
    id: "chess@1",
    kinds: &[
        kind(
            "chess.game",
            &[attr("start", AttrType::String, false)],
            false,
            Role::Content,
        ),
        kind(
            "chess.tag",
            &[
                attr("name", AttrType::String, true),
                attr("value", AttrType::String, true),
            ],
            false,
            Role::Content,
        ),
        kind(
            "chess.line",
            &[attr("variation", AttrType::Bool, true)],
            false,
            Role::Content,
        ),
        kind(
            "chess.move",
            &[
                attr("written", AttrType::String, true),
                attr("number", AttrType::Integer, true),
                attr("color", AttrType::String, true),
                attr("ply", AttrType::Integer, true),
                attr("san", AttrType::String, false),
                attr("uci", AttrType::String, false),
                attr("fen", AttrType::String, false),
            ],
            false,
            Role::Content,
        ),
        kind(
            "chess.nag",
            &[attr("code", AttrType::Integer, true)],
            false,
            Role::Content,
        ),
        kind("chess.comment", &[], true, Role::Content),
        kind("chess.escape", &[], true, Role::Content),
        kind("chess.unknown", &[], true, Role::Content),
        kind(
            "chess.result",
            &[attr("value", AttrType::String, true)],
            false,
            Role::Content,
        ),
        kind(
            "chess.record",
            &[
                attr("fen", AttrType::String, true),
                attr("legal", AttrType::Bool, true),
                attr("operations", AttrType::String, true),
            ],
            false,
            Role::Content,
        ),
        kind("chess.position", ANY, false, Role::Shared),
        kind("chess.evaluation", ANY, false, Role::Derived),
    ],
    relations: &[
        derived("chess.starts-from"),
        derived("chess.position-after"),
        derived("chess.describes"),
        derived("chess.evaluates"),
    ],
    extensions: &[],
    html: &CHESS_HTML,
};

static SCHEMAS: [&Schema; 1] = [&CHESS];

/// One node of a parsed chess document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// What the node is, with its own data.
    pub kind: Kind,
    /// Byte range in the source.
    pub span: Range<usize>,
    /// Ordered children.
    pub children: Vec<Node>,
}

/// A move as written and, when it was legal, as played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveData {
    /// The move as written, without annotation suffixes.
    pub written: String,
    /// The move number.
    pub number: u16,
    /// Whether White made the move.
    pub white: bool,
    /// Count of moves in the line up to and including this one.
    pub ply: u32,
    /// The checked move, or `None` when it could not be played.
    pub played: Option<Played>,
}

/// The kind of a [`Node`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// One game. Its children are tags, then the main line, then the result.
    Game {
        /// The starting position as FEN, or `None` when it is unknown
        /// (an unsupported variant or a bad FEN tag).
        start: Option<String>,
    },
    /// A tag pair such as `[White "Morphy"]`.
    Tag {
        /// Tag name.
        name: String,
        /// Tag value, unescaped.
        value: String,
    },
    /// A sequence of moves: the main line or a variation.
    Line {
        /// A variation, written in parentheses.
        variation: bool,
    },
    /// A move.
    Move(MoveData),
    /// A numeric annotation glyph. `!` is 1, `?` is 2, and so on.
    Nag(u16),
    /// A comment.
    Comment(String),
    /// A game result: `1-0`, `0-1`, `1/2-1/2` or `*`.
    Result(String),
    /// A `%` escape line.
    Escape(String),
    /// Text that is not PGN.
    Unknown(String),
    /// A position from a FEN or EPD line.
    Position {
        /// The position as FEN, normalized when it is legal. An EPD record
        /// that gives no move counters (`hmvc`, `fmvn`) has only the four
        /// position fields. A record that is not legal is kept as written.
        fen: String,
        /// Whether it is a legal position.
        legal: bool,
        /// EPD operations after the position, verbatim.
        operations: String,
    },
}

impl Kind {
    /// The schema name of the kind, as used in dumps and in the graph.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Game { .. } => "chess.game",
            Kind::Tag { .. } => "chess.tag",
            Kind::Line { .. } => "chess.line",
            Kind::Move(_) => "chess.move",
            Kind::Nag(_) => "chess.nag",
            Kind::Comment(_) => "chess.comment",
            Kind::Result(_) => "chess.result",
            Kind::Escape(_) => "chess.escape",
            Kind::Unknown(_) => "chess.unknown",
            Kind::Position { .. } => "chess.record",
        }
    }
}

impl SyntaxNode for Node {
    fn span(&self) -> Range<usize> {
        self.span.clone()
    }

    fn children(&self) -> &[Self] {
        &self.children
    }

    fn form(&self) -> Form<'_> {
        let text = |value: &str| HirValue::String(value.to_owned());
        let mut literal = None;
        let attributes = match &self.kind {
            Kind::Game { start } => start.iter().map(|fen| ("start", text(fen))).collect(),
            Kind::Tag { name, value } => vec![("name", text(name)), ("value", text(value))],
            Kind::Line { variation } => vec![("variation", HirValue::Bool(*variation))],
            Kind::Move(data) => {
                let mut attributes = vec![
                    ("written", text(&data.written)),
                    ("number", HirValue::Integer(i64::from(data.number))),
                    ("color", text(if data.white { "white" } else { "black" })),
                    ("ply", HirValue::Integer(i64::from(data.ply))),
                ];
                if let Some(played) = &data.played {
                    attributes.push(("san", text(&played.san)));
                    attributes.push(("uci", text(&played.uci)));
                    attributes.push(("fen", text(&played.fen)));
                }
                attributes
            }
            Kind::Nag(code) => vec![("code", HirValue::Integer(i64::from(*code)))],
            Kind::Result(value) => vec![("value", text(value))],
            Kind::Comment(value) | Kind::Escape(value) | Kind::Unknown(value) => {
                literal = Some(value.as_str());
                Vec::new()
            }
            Kind::Position {
                fen,
                legal,
                operations,
            } => vec![
                ("fen", text(fen)),
                ("legal", HirValue::Bool(*legal)),
                ("operations", text(operations)),
            ],
        };
        Form::Node {
            name: self.kind.name(),
            attributes,
            literal,
        }
    }

    /// A game, a move and a FEN record each point at a position. A position
    /// is one shared node, so two games that reach it meet there.
    fn links(&self) -> Vec<Link> {
        let (relation, fen) = match &self.kind {
            Kind::Game { start: Some(fen) } => ("chess.starts-from", fen),
            Kind::Move(MoveData {
                played: Some(played),
                ..
            }) => ("chess.position-after", &played.fen),
            Kind::Position {
                fen, legal: true, ..
            } => ("chess.describes", fen),
            _ => return Vec::new(),
        };
        let key = position_key(fen);
        vec![Link {
            relation,
            name: "chess.position",
            attributes: vec![("position", HirValue::String(key.clone()))],
            key,
        }]
    }
}

/// What makes two positions the same: piece placement, side to move,
/// castling rights and the en passant square (given only when a capture
/// there is legal). The move counters are not part of it.
#[must_use]
pub fn position_key(fen: &str) -> String {
    fen.split(' ').take(4).collect::<Vec<_>>().join(" ")
}

/// A parsed PGN or FEN document.
#[derive(Debug, Clone)]
pub struct Document {
    /// The games or positions, in source order.
    pub nodes: Vec<Node>,
    /// Problems found, in source order.
    pub diagnostics: Vec<Diagnostic>,
}

/// Parse PGN text into games.
#[must_use]
pub fn parse_pgn(source: &str) -> Document {
    let (nodes, diagnostics) = pgn::parse(source);
    Document { nodes, diagnostics }
}

/// Parse lines of FEN or EPD into positions.
#[must_use]
pub fn parse_fen(source: &str) -> Document {
    let (nodes, diagnostics) = fen::parse(source);
    Document { nodes, diagnostics }
}

impl Parsed for Document {
    fn outline(&self) -> String {
        let mut out = String::new();
        for node in &self.nodes {
            render::outline(node, 0, &mut out);
        }
        out
    }

    fn diagnostics(&self) -> Vec<Diagnostic> {
        self.diagnostics.clone()
    }

    fn lower(
        &self,
        basis: SourceBasis,
        source_len: u64,
        embed: &EmbedLower<'_>,
    ) -> Result<HirDocument, HirError> {
        lower_tree(&self.nodes, basis, source_len, embed)
    }

    fn parts(&self, size: usize) -> Vec<Part> {
        parts_of(&self.nodes, size)
    }

    fn lower_part(
        &self,
        part: &Part,
        basis: SourceBasis,
        source_len: u64,
        embed: &EmbedLower<'_>,
    ) -> Result<HirDocument, HirError> {
        lower_tree_part(&self.nodes, part, basis, source_len, embed)
    }

    fn canonical(&self) -> Option<String> {
        Some(render::canonical(&self.nodes))
    }

    /// One evaluation per distinct position and move counters the document
    /// shows: where each game's main line ends, and each legal FEN record.
    fn requests(&self, _embed: &liminal_dialect::EmbedRequests<'_>) -> Vec<Request> {
        let mut positions = Vec::new();
        for node in &self.nodes {
            match &node.kind {
                Kind::Position {
                    fen, legal: true, ..
                } => positions.push(fen.clone()),
                Kind::Game { start } => {
                    let last = node
                        .children
                        .iter()
                        .filter(|child| matches!(child.kind, Kind::Line { variation: false }))
                        .flat_map(|line| line.children.iter().rev())
                        .find_map(|item| match &item.kind {
                            Kind::Move(data) => Some(data.played.as_ref().map(|p| p.fen.clone())),
                            _ => None,
                        });
                    match last {
                        Some(Some(fen)) => positions.push(fen),
                        // The line ends on a move that was not played.
                        Some(None) => {}
                        None => positions.extend(start.clone()),
                    }
                }
                _ => {}
            }
        }
        // The halfmove clock decides the fifty-move rule, so the same
        // position at another clock is another request.
        let mut seen = std::collections::HashSet::new();
        positions
            .iter()
            .map(|fen| full_fen(fen))
            .filter(|fen| seen.insert(fen.clone()))
            .map(|fen| evaluation_request(&fen))
            .collect()
    }
}

/// `fen` with its move counters; a position written without them (EPD)
/// gets `0 1`.
fn full_fen(fen: &str) -> String {
    if fen.split(' ').count() >= 6 {
        fen.to_owned()
    } else {
        format!("{} 0 1", position_key(fen))
    }
}

/// Search depth of a position evaluation.
pub const EVALUATION_DEPTH: u32 = 12;

/// The request to evaluate the position `fen` with a UCI engine: one
/// thread, a fixed depth, a fresh hash table, so the same engine gives the
/// same answer. The engine is given the whole FEN, move counters included,
/// since the halfmove clock decides the fifty-move rule. The result is
/// about the shared position node, which has no counters.
#[must_use]
pub fn evaluation_request(fen: &str) -> Request {
    let fen = full_fen(fen);
    Request::new(
        "chess.eval",
        format!("chess.position:{}", position_key(&fen)),
        serde_json::json!({ "fen": fen, "depth": EVALUATION_DEPTH }),
        liminal_effect::Declared {
            determinism: "BitExact".to_owned(),
            effect: "Pure".to_owned(),
            partiality: "Atomic".to_owned(),
        },
        "chess.evaluation",
        "chess.evaluates",
    )
}

/// The `chess.pgn@1` dialect.
#[derive(Debug)]
pub struct Pgn;

impl Dialect for Pgn {
    fn id(&self) -> &'static str {
        "chess.pgn@1"
    }

    fn summary(&self) -> &'static str {
        "Chess games in Portable Game Notation, every move checked against the rules"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["pgn"]
    }

    fn embed_names(&self) -> &'static [&'static str] {
        &["pgn"]
    }

    fn parse(&self, source: &str) -> Box<dyn Parsed> {
        Box::new(parse_pgn(source))
    }

    /// A few games at a time, each whole.
    fn stream<'r>(
        &self,
        input: Box<dyn std::io::Read + 'r>,
        size: usize,
    ) -> Option<Box<dyn liminal_dialect::stream::Stream + 'r>> {
        Some(Box::new(stream::Games::new(input, size, None)))
    }

    fn schemas(&self) -> &'static [&'static Schema] {
        &SCHEMAS
    }

    fn emitter(&self) -> Option<&'static dyn Emitter> {
        Some(&PGN_EMITTER)
    }
}

/// The `chess.fen@1` dialect.
#[derive(Debug)]
pub struct Fen;

impl Dialect for Fen {
    fn id(&self) -> &'static str {
        "chess.fen@1"
    }

    fn summary(&self) -> &'static str {
        "Chess positions, one FEN or EPD record per line"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["fen", "epd"]
    }

    fn embed_names(&self) -> &'static [&'static str] {
        &["fen", "epd"]
    }

    fn parse(&self, source: &str) -> Box<dyn Parsed> {
        Box::new(parse_fen(source))
    }

    /// A few lines at a time, each whole.
    fn stream<'r>(
        &self,
        input: Box<dyn std::io::Read + 'r>,
        size: usize,
    ) -> Option<Box<dyn liminal_dialect::stream::Stream + 'r>> {
        Some(Box::new(stream::Records::new(input, size, None)))
    }

    fn schemas(&self) -> &'static [&'static Schema] {
        &SCHEMAS
    }

    fn emitter(&self) -> Option<&'static dyn Emitter> {
        Some(&FEN_EMITTER)
    }
}
