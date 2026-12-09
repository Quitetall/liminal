//! The chess round trip through the graph (law L2).
//!
//! For PGN and FEN text `x`, with `G` the graph of a text and `emit` the
//! dialect's emitter:
//! - `emit(G(x))` equals `Parsed::canonical(x)`;
//! - `emit(G(emit(G(x))))` equals `emit(G(x))`;
//! - `G(x)` and `G(emit(G(x)))` have the same shared position nodes.
//!
//! The inputs are the examples, the games of `tests/games.rs`, damaged
//! copies of the Opera game, and 256 random games played legally from the
//! start, with comments, NAGs and variations.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use liminal_chess::rules::Position;
use liminal_chess::{CHESS, Fen, Pgn};
use liminal_dialect::emit::{Loss, LossWhat, convert};
use liminal_dialect::schema::check;
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_id::NodeId;
use proptest::prelude::*;

const OPERA: &str = include_str!("../../../examples/chess/opera.pgn");
const POSITIONS: &str = include_str!("../../../examples/chess/positions.fen");

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&Pgn);
    registry.register(&Fen);
    registry
}

/// One text written back out through its graph.
struct Emitted {
    text: String,
    losses: Vec<Loss>,
    positions: BTreeSet<NodeId>,
}

fn through_graph(registry: &Registry, dialect: &'static dyn Dialect, text: &str) -> Emitted {
    let resolved = pipeline::graph(registry, dialect, "input", text)
        .unwrap_or_else(|error| panic!("{error} for {text:?}"));
    let view =
        GraphView::new(&resolved.graph).unwrap_or_else(|error| panic!("{error} for {text:?}"));
    let problems = check(&view, &[&CHESS]);
    assert!(problems.is_empty(), "{problems:?} for {text:?}");
    let document = view.documents().next().expect("one document");
    let (emitted, losses) =
        convert(registry, document, dialect).unwrap_or_else(|error| panic!("{error}"));
    let positions = resolved
        .graph
        .nodes
        .iter()
        .filter_map(|node| view.node(node.id))
        .filter(|node| node.is("chess.position"))
        .map(liminal_dialect::view::NodeRef::id)
        .collect();
    Emitted {
        text: emitted,
        losses,
        positions,
    }
}

/// Check the law for `text` and return the losses of the first emission.
fn law(registry: &Registry, dialect: &'static dyn Dialect, text: &str) -> Vec<Loss> {
    let canonical = dialect
        .parse(text)
        .canonical()
        .expect("chess has a canonical form");
    let first = through_graph(registry, dialect, text);
    assert_eq!(
        first.text, canonical,
        "emit(G(x)) != canonical(x) for {text:?}"
    );
    let second = through_graph(registry, dialect, &first.text);
    assert_eq!(
        second.text, first.text,
        "emit is not idempotent for {text:?}"
    );
    assert_eq!(
        second.positions, first.positions,
        "the shared positions differ for {text:?}"
    );
    first.losses
}

/// The games of `tests/games.rs`.
fn games() -> Vec<String> {
    vec![
        OPERA.to_owned(),
        "1. e4 e5 2. Ke3 Nf6 *".to_owned(),
        "1. Nf3 Nf6 2. d3 d6 3. Nd2 *".to_owned(),
        "1. Nf3 Nf6 2. d3 d6 3. Nbd2 *".to_owned(),
        "1.e4 e5 2.Ng1-f3 Nc6 3.Bb5 a6 4.Ba4 Nf6 5.0-0 Be7 6.e2e4?? 1/2-1/2".to_owned(),
        "[FEN \"rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1\"]\n\n\
         1... c5 2. Nf3 *\n"
            .to_owned(),
        format!("{OPERA}\n[White \"A\"]\n\n1. d4 d5 0-1\n\n1. c4 *\n"),
        "1. e4 e5 2. Nf3 *\n\n1. e4 e5 2. Nc3 *\n\n1. Nf3 e5 2. e4 *\n".to_owned(),
    ]
}

/// Positions as FEN and EPD, legal and not, with and without operations.
fn records() -> Vec<String> {
    vec![
        POSITIONS.to_owned(),
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1\n".to_owned(),
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 bm c5; id \"x\";\n".to_owned(),
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq -\n".to_owned(),
        "  6k1/5ppp/8/8/8/8/5PPP/3R2K1   w - -   0 1  \r\n\r\nnot a position\n".to_owned(),
        "8/8/8/8/8/8/8/8 w - - 0 1\nx y z w 5 q\n7k/8 w\n".to_owned(),
    ]
}

#[test]
fn examples_and_games_round_trip_through_the_graph() {
    let registry = registry();
    for text in games() {
        let losses = law(&registry, &Pgn, &text);
        assert_eq!(losses, [], "{text:?}");
    }
    for text in records() {
        let losses = law(&registry, &Fen, &text);
        assert_eq!(losses, [], "{text:?}");
    }
}

/// Spellings the emitter must not write in a way that reads back
/// differently: move numbers run together, a bare number with a suffix,
/// and a word starting with `%` that a wrapped line would put first.
#[test]
fn awkward_spellings_round_trip() {
    let registry = registry();
    let long = "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 d6 8. c3";
    for text in [
        "1.2.e4 e5 *".to_owned(),
        "1. e4 5? e5 *".to_owned(),
        format!("{long} %odd Nb8 *"),
    ] {
        let losses = law(&registry, &Pgn, &text);
        assert_eq!(losses, [], "{text:?}");
    }
    // `%odd` would start the second line; it stays on the first.
    let canonical = Pgn
        .parse(&format!("{long} %odd Nb8 *"))
        .canonical()
        .expect("canonical");
    assert!(
        canonical.contains(&format!("{long} %odd\n9. Nb8 *\n")),
        "{canonical}"
    );
}

#[test]
fn escapes_unknown_text_and_closing_braces_are_reported_as_lost() {
    let registry = registry();
    let text = "% an escape line\n[Event \"All kinds\"]\n[Event \"Again\"]\n\n\
         1. e4 {a comment} e5 $1 2. Nf3 (2. Nc3 $14 {alt} Nf6 (2... d6 $200)) 2... Nc6 ?! \
         junk $ 3. Bb5 () ;a } here\n *\n";
    let losses = law(&registry, &Pgn, text);
    let what: Vec<(&str, &LossWhat)> = losses
        .iter()
        .map(|loss| (loss.kind.as_str(), &loss.what))
        .collect();
    let note = |text: &str| LossWhat::Note(text.to_owned());
    assert_eq!(
        what,
        [
            ("chess.escape", &LossWhat::Kind),
            ("chess.tag", &note("a second `Event` tag is not written")),
            ("chess.unknown", &LossWhat::Kind),
            ("chess.line", &note("an empty variation is not written")),
            (
                "chess.comment",
                &note("a `}` in a comment is written as `)`")
            ),
        ]
    );
}

#[test]
fn a_game_record_document_loses_what_the_other_dialect_cannot_carry() {
    let registry = registry();
    let resolved = pipeline::graph(&registry, &Fen, "input", POSITIONS).expect("graph");
    let view = GraphView::new(&resolved.graph).expect("view");
    let document = view.documents().next().expect("document");
    let (text, losses) = convert(&registry, document, &Pgn).expect("pgn emits");
    assert_eq!(text, "");
    assert_eq!(losses.len(), 3);
    assert!(losses.iter().all(|loss| loss.what == LossWhat::Kind));
}

/// Every prefix and suffix of the Opera game, and copies with stray
/// brackets, braces and results spliced in, as `tests/games.rs` damages it.
#[test]
fn damaged_games_round_trip_through_the_graph() {
    let registry = registry();
    for (at, _) in OPERA.char_indices() {
        for text in [
            OPERA[..at].to_owned(),
            OPERA[at..].to_owned(),
            format!("{}(\u{e9}{{[%{}", &OPERA[..at], &OPERA[at..]),
            format!("{})) }} $ $99999999 ½-½ {}", &OPERA[at..], &OPERA[..at]),
        ] {
            law(&registry, &Pgn, &text);
            law(&registry, &Fen, &text);
        }
    }
}

/// A small deterministic generator, so one proptest seed gives one game.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % n as u64).unwrap_or(0)
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

const WORDS: [&str; 8] = [
    "good",
    "bad",
    "the",
    "idea",
    "is",
    "<b>",
    "&amp;",
    "\u{e9}t\u{e9}",
];

/// Up to `plies` random legal moves from `position`, written loosely: move
/// numbers present, glued or missing, annotation suffixes, NAGs, comments
/// of either form and variations up to three deep. Every position reached
/// is pushed to `seen`.
fn random_line(
    rng: &mut Rng,
    mut position: Position,
    plies: usize,
    depth: usize,
    out: &mut String,
    seen: &mut Vec<String>,
) {
    let mut need_number = true;
    for _ in 0..plies {
        let moves = position.legal_uci();
        if moves.is_empty() {
            break;
        }
        let before = position.clone();
        let white = position.white_to_move();
        let number = position.move_number();
        let played = position
            .play_uci(&moves[rng.below(moves.len())])
            .expect("a legal move plays");
        seen.push(played.fen.clone());
        if white || need_number {
            let dots = if white { "." } else { "..." };
            match rng.below(4) {
                0 => {}
                1 => {
                    let _ = write!(out, "{number}{dots}");
                }
                _ => {
                    let _ = write!(out, "{number}{dots} ");
                }
            }
        }
        need_number = false;
        out.push_str(&played.san);
        if rng.below(6) == 0 {
            out.push_str(rng.pick(&["!", "?", "!!", "??", "!?", "?!"]));
        }
        out.push_str(rng.pick(&[" ", " ", " ", "\n", "  \t"]));
        match rng.below(12) {
            0 => {
                let _ = write!(out, "${} ", rng.below(256));
            }
            1 => {
                let count = rng.below(4);
                let words: Vec<&str> = (0..count).map(|_| rng.pick(&WORDS)).collect();
                let _ = write!(out, "{{ {} }} ", words.join(rng.pick(&[" ", "\n", "  "])));
                need_number = true;
            }
            2 => {
                let _ = writeln!(out, "; {}", rng.pick(&WORDS));
                need_number = true;
            }
            3 if depth < 3 => {
                out.push('(');
                let length = 1 + rng.below(4);
                random_line(rng, before, length, depth + 1, out, seen);
                out.push_str(") ");
                need_number = true;
            }
            _ => {}
        }
    }
}

fn random_game(seed: u64, plies: usize) -> (String, Vec<String>) {
    let mut rng = Rng(seed | 1);
    let mut text = String::new();
    if rng.below(2) == 0 {
        text.push_str("[Event \"Random\"]\n[White \"A \\\"B\\\"\"]\n[Opening \"x\"]\n\n");
    }
    let mut reached = Vec::new();
    random_line(
        &mut rng,
        Position::start(),
        plies,
        0,
        &mut text,
        &mut reached,
    );
    text.push_str(rng.pick(&["1-0", "0-1", "1/2-1/2", "*", ""]));
    text.push('\n');
    (text, reached)
}

/// The positions of a game as FEN and EPD lines, some with operations.
fn random_records(seed: u64, positions: &[String]) -> String {
    let mut rng = Rng(seed.rotate_left(17) | 1);
    let mut text = String::new();
    for fen in positions.iter().take(20) {
        match rng.below(3) {
            0 => text.push_str(fen),
            1 => text.push_str(&liminal_chess::position_key(fen)),
            _ => {
                text.push_str(&liminal_chess::position_key(fen));
                text.push_str(" bm e4; id \"p\";");
            }
        }
        text.push_str(rng.pick(&["\n", "\r\n", "\n\n"]));
    }
    text
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn random_games_round_trip_through_the_graph(seed in any::<u64>(), plies in 0usize..60) {
        let registry = registry();
        let (game, positions) = random_game(seed, plies);
        let losses = law(&registry, &Pgn, &game);
        prop_assert!(losses.is_empty(), "{losses:?} for {game:?}");
        let records = random_records(seed, &positions);
        let losses = law(&registry, &Fen, &records);
        prop_assert!(losses.is_empty(), "{losses:?} for {records:?}");
    }
}
