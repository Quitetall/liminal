//! The bar for the chess dialects: the example games read without a
//! complaint, moves are checked and never guessed, and canonical PGN is
//! stable.

use liminal_chess::{Document, Kind, Node, parse_fen, parse_pgn};
use liminal_dialect::Parsed;

const OPERA: &str = include_str!("../../../examples/chess/opera.pgn");

fn main_line(game: &Node) -> &Node {
    game.children
        .iter()
        .find(|n| matches!(n.kind, Kind::Line { variation: false }))
        .expect("game has a main line")
}

fn moves(line: &Node) -> Vec<&liminal_chess::MoveData> {
    line.children
        .iter()
        .filter_map(|n| match &n.kind {
            Kind::Move(data) => Some(data),
            _ => None,
        })
        .collect()
}

fn canonical(document: &Document) -> String {
    document.canonical().expect("PGN has a canonical form")
}

#[test]
fn the_opera_game_ends_in_mate_on_the_known_position() {
    let document = parse_pgn(OPERA);
    assert_eq!(document.diagnostics, []);
    assert_eq!(document.nodes.len(), 1);
    let played = moves(main_line(&document.nodes[0]));
    assert_eq!(played.len(), 33);
    let last = played[32].played.as_ref().expect("the last move is legal");
    assert_eq!(last.san, "Rd8#");
    assert_eq!(last.uci, "d1d8");
    assert_eq!(
        last.fen,
        "1n1Rkb1r/p4ppp/4q3/4p1B1/4P3/8/PPP2PPP/2K5 b k - 1 17"
    );
    let castle = played[22].played.as_ref().expect("castling is legal");
    assert_eq!(
        (castle.san.as_str(), castle.uci.as_str()),
        ("O-O-O", "e1c1")
    );
}

#[test]
fn a_variation_starts_from_the_position_before_the_move_it_replaces() {
    let document = parse_pgn(OPERA);
    let line = main_line(&document.nodes[0]);
    let variation = line
        .children
        .iter()
        .find(|n| matches!(n.kind, Kind::Line { variation: true }))
        .expect("the game has a variation");
    let first = moves(variation)[0];
    assert_eq!(
        (first.number, first.white, first.written.as_str()),
        (4, false, "dxe5")
    );
    assert!(first.played.is_some());
}

#[test]
fn canonical_pgn_is_stable_and_means_the_same() {
    let first = canonical(&parse_pgn(OPERA));
    let again = parse_pgn(&first);
    assert_eq!(again.diagnostics, []);
    assert_eq!(canonical(&again), first);
    let fens = |document: &Document| -> Vec<String> {
        moves(main_line(&document.nodes[0]))
            .iter()
            .map(|m| m.played.as_ref().expect("legal").fen.clone())
            .collect()
    };
    assert_eq!(fens(&again), fens(&parse_pgn(OPERA)));
}

#[test]
fn an_illegal_move_is_reported_and_the_rest_of_the_line_is_not_checked() {
    let document = parse_pgn("1. e4 e5 2. Ke3 Nf6 *");
    assert_eq!(document.diagnostics.len(), 1);
    assert_eq!(document.diagnostics[0].range, 12..15);
    let played = moves(main_line(&document.nodes[0]));
    assert!(played[1].played.is_some());
    assert!(played[2].played.is_none());
    assert!(played[3].played.is_none());
}

#[test]
fn an_ambiguous_move_is_not_guessed() {
    let document = parse_pgn("1. Nf3 Nf6 2. d3 d6 3. Nd2 *");
    assert_eq!(document.diagnostics.len(), 1);
    assert!(document.diagnostics[0].message.contains("more than one"));
    assert!(moves(main_line(&document.nodes[0]))[4].played.is_none());
    let exact = parse_pgn("1. Nf3 Nf6 2. d3 d6 3. Nbd2 *");
    assert_eq!(exact.diagnostics, []);
}

#[test]
fn loose_spellings_are_read_and_written_back_canonically() {
    let document = parse_pgn("1.e4 e5 2.Ng1-f3 Nc6 3.Bb5 a6 4.Ba4 Nf6 5.0-0 Be7 6.e2e4?? 1/2-1/2");
    let played = moves(main_line(&document.nodes[0]));
    let sans: Vec<&str> = played
        .iter()
        .filter_map(|m| m.played.as_ref().map(|p| p.san.as_str()))
        .collect();
    assert_eq!(
        sans,
        [
            "e4", "e5", "Nf3", "Nc6", "Bb5", "a6", "Ba4", "Nf6", "O-O", "Be7"
        ]
    );
    // `e2e4` is not legal on move 6: the pawn is already on e4.
    assert_eq!(document.diagnostics.len(), 1);
    assert!(played[10].played.is_none());
}

#[test]
fn a_game_may_start_from_a_fen_tag_with_black_to_move() {
    let source = "[FEN \"rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1\"]\n\n1... c5 2. Nf3 *\n";
    let document = parse_pgn(source);
    assert_eq!(document.diagnostics, []);
    let played = moves(main_line(&document.nodes[0]));
    assert_eq!((played[0].number, played[0].white), (1, false));
    assert_eq!((played[1].number, played[1].white), (2, true));
    assert!(canonical(&document).contains("1... c5 2. Nf3 *"));
}

#[test]
fn several_games_in_one_file_are_separate() {
    let source = format!("{OPERA}\n[White \"A\"]\n\n1. d4 d5 0-1\n\n1. c4 *\n");
    let document = parse_pgn(&source);
    assert_eq!(document.diagnostics, []);
    assert_eq!(document.nodes.len(), 3);
}

#[test]
fn equal_positions_have_equal_fen() {
    // After 1. e4 no black pawn can capture on e3, so no en passant square.
    let document = parse_fen("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1\n");
    assert_eq!(document.diagnostics, []);
    let Kind::Position { fen, .. } = &document.nodes[0].kind else {
        panic!("expected a position");
    };
    assert_eq!(
        fen,
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
    );
}

/// Cut the example at every character and add junk: the parser must accept
/// any text, keep its spans inside the source, and lower without error.
#[test]
fn damaged_games_parse_and_lower() {
    fn check(node: &Node, len: usize) {
        assert!(
            node.span.start <= node.span.end && node.span.end <= len,
            "{node:?}"
        );
        for child in &node.children {
            assert!(child.span.start >= node.span.start && child.span.end <= node.span.end);
            check(child, len);
        }
    }
    let mut inputs = Vec::new();
    for (at, _) in OPERA.char_indices() {
        inputs.push(OPERA[..at].to_owned());
        inputs.push(OPERA[at..].to_owned());
        inputs.push(format!("{}(\u{e9}{{[%{}", &OPERA[..at], &OPERA[at..]));
        inputs.push(format!(
            "{})) }} $ $99999999 ½-½ {}",
            &OPERA[at..],
            &OPERA[..at]
        ));
    }
    for input in &inputs {
        for document in [parse_pgn(input), parse_fen(input)] {
            for node in &document.nodes {
                check(node, input.len());
            }
            let basis = liminal_hir::SourceBasis {
                source: liminal_id::SourceId::from_name("game"),
                content_hash: liminal_id::ContentHash::of(input.as_bytes()),
            };
            document
                .lower(basis, input.len() as u64, &liminal_dialect::no_embed)
                .unwrap_or_else(|error| panic!("{error} for {input:?}"));
            let _ = document.html(&|_, _| None, &liminal_dialect::Results::none());
            let _ = document.canonical();
            let _ = document.outline();
        }
    }
}

/// Two games that pass through the same positions meet at one shared node
/// per position, however many moves reach it.
#[test]
fn games_that_reach_the_same_position_share_its_node() {
    use liminal_hir::{HirItemKind, HirReference, HirValue};
    let source = "1. e4 e5 2. Nf3 *\n\n1. e4 e5 2. Nc3 *\n\n1. Nf3 e5 2. e4 *\n";
    let document = parse_pgn(source);
    assert_eq!(document.diagnostics, []);
    let basis = liminal_hir::SourceBasis {
        source: liminal_id::SourceId::from_name("games"),
        content_hash: liminal_id::ContentHash::of(source.as_bytes()),
    };
    let hir = document
        .lower(basis, source.len() as u64, &liminal_dialect::no_embed)
        .expect("lowers");
    let positions: Vec<_> = hir
        .items
        .iter()
        .filter(|item| matches!(&item.kind, HirItemKind::NodeConstruction { name } if name == "chess.position"))
        .collect();
    // Start, after e4, after e4 e5, then Nf3 / Nc3; and Nf3, Nf3 e5. The
    // third game reaches game one's final position by another move order.
    assert_eq!(positions.len(), 7);
    let pointing_at = |key: &str| {
        let target = positions
            .iter()
            .find(|item| item.attributes.get("position") == Some(&HirValue::String(key.to_owned())))
            .expect("position exists")
            .id;
        hir.items
            .iter()
            .filter(|item| matches!(&item.kind, HirItemKind::RelationConstruction { target: HirReference::Resolved(id), .. } if *id == target))
            .count()
    };
    // Three games start from the starting position.
    assert_eq!(
        pointing_at("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq -"),
        3
    );
    // Games one and three end on the same position.
    assert_eq!(
        pointing_at("rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq -"),
        2
    );
}

/// Variations nest at most 128 deep. A deeper one is read, up to its
/// closing parenthesis, as unknown text, and the file gets one diagnostic.
#[test]
fn variations_deeper_than_the_cap_are_read_as_text() {
    fn depth(node: &Node) -> usize {
        node.children.iter().map(depth).max().map_or(0, |d| d + 1)
    }
    let deep = format!("1. e4 {} e5 *", "(1. d4 ".repeat(200) + &")".repeat(200));
    let document = parse_pgn(&deep);
    let messages: Vec<&str> = document
        .diagnostics
        .iter()
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(
        messages,
        ["nesting deeper than 128 levels is read as text"]
    );
    // Game, main line, 128 variations, then the unknown text.
    assert_eq!(depth(&document.nodes[0]), 130);
    let mut line = main_line(&document.nodes[0]);
    while let Some(inner) = line
        .children
        .iter()
        .find(|child| matches!(child.kind, Kind::Line { .. }))
    {
        line = inner;
    }
    let unknown = line.children.last().expect("the deepest line has text");
    let Kind::Unknown(text) = &unknown.kind else {
        panic!("expected unknown text, got {unknown:?}");
    };
    assert_eq!(text, &("(1. d4 ".repeat(72) + &")".repeat(72)));
    // The main line goes on after the deep variation closes.
    let played = moves(main_line(&document.nodes[0]));
    assert_eq!(played.len(), 2);
    assert!(played.iter().all(|m| m.played.is_some()));
}
