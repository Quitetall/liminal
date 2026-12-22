//! Defects found by dogfooding the chess dialects, each pinned by a test:
//! castling rights for an inner rook, the move counters in effect requests,
//! malformed counters, comments in canonical PGN, FEN diagnostics, the
//! HTML of games and receipts, hand-typed `e.p.`, result disagreements and
//! control characters in HTML.

use liminal_chess::{Fen, Kind, Node, Pgn, parse_fen, parse_pgn};
use liminal_dialect::{Dialect, Parsed, Receipt, Registry, Request, pipeline};
use liminal_effect::Status;
use serde_json::json;

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&Pgn);
    registry.register(&Fen);
    registry
}

fn requests(dialect: &dyn Dialect, text: &str) -> Vec<Request> {
    let registry = registry();
    dialect
        .parse(text)
        .requests(&|name, body| registry.requests_embedded(name, body))
}

fn request_fens(dialect: &dyn Dialect, text: &str) -> Vec<String> {
    requests(dialect, text)
        .iter()
        .map(|request| request.input["fen"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn html(dialect: &'static dyn Dialect, text: &str) -> String {
    pipeline::html(&registry(), dialect, "input", text)
        .expect("renders")
        .html
}

fn html_with(dialect: &'static dyn Dialect, text: &str, receipts: &[Receipt]) -> String {
    let asked = requests(dialect, text);
    pipeline::html_with(
        &registry(),
        dialect,
        "input",
        text,
        Some((&asked, receipts)),
    )
    .expect("renders")
    .html
}

fn messages(document: &liminal_chess::Document) -> Vec<String> {
    document
        .diagnostics
        .iter()
        .map(|d| d.message.clone())
        .collect()
}

fn records(document: &liminal_chess::Document) -> Vec<(String, bool, String)> {
    document
        .nodes
        .iter()
        .filter_map(|node| match &node.kind {
            Kind::Position {
                fen,
                legal,
                operations,
            } => Some((fen.clone(), *legal, operations.clone())),
            _ => None,
        })
        .collect()
}

fn game_start(document: &liminal_chess::Document) -> Option<String> {
    document.nodes.iter().find_map(|node| match &node.kind {
        Kind::Game { start } => start.clone(),
        _ => None,
    })
}

fn moves(node: &Node, out: &mut Vec<(String, bool)>) {
    if let Kind::Move(data) = &node.kind {
        out.push((data.written.clone(), data.played.is_some()));
    }
    for child in &node.children {
        moves(child, out);
    }
}

fn comments(node: &Node, out: &mut Vec<String>) {
    if let Kind::Comment(text) = &node.kind {
        out.push(text.clone());
    }
    for child in &node.children {
        comments(child, out);
    }
}

fn all_comments(document: &liminal_chess::Document) -> Vec<String> {
    let mut out = Vec::new();
    for node in &document.nodes {
        comments(node, &mut out);
    }
    out
}

// 1. Castling rights for an inner rook (finding 68).

const INNER: &str = "4k3/8/8/8/8/8/8/RR2K3 w B - 0 1\n4k3/8/8/8/8/8/8/RR2K3 w Q - 0 1\n";

#[test]
fn a_castling_right_for_an_inner_rook_keeps_its_letter() {
    let document = parse_fen(INNER);
    assert_eq!(
        document.canonical().expect("canonical"),
        INNER,
        "{:?}",
        records(&document)
    );
    assert_eq!(requests(&Fen, INNER).len(), 2);
    let subjects: Vec<String> = requests(&Fen, INNER)
        .iter()
        .map(|r| r.subject.clone())
        .collect();
    assert_ne!(subjects[0], subjects[1]);
}

#[test]
fn a_chess960_game_starts_from_its_inner_rook_right() {
    for (right, legal) in [("B", true), ("Q", false)] {
        let pgn = format!(
            "[Variant \"Chess960\"]\n[SetUp \"1\"]\n\
             [FEN \"4k3/8/8/8/8/8/8/RR2K3 w {right} - 0 1\"]\n\n1. O-O-O *\n"
        );
        let document = parse_pgn(&pgn);
        assert_eq!(
            game_start(&document).as_deref(),
            Some(format!("4k3/8/8/8/8/8/8/RR2K3 w {right} - 0 1").as_str())
        );
        let mut played = Vec::new();
        moves(&document.nodes[0], &mut played);
        assert_eq!(played, [("O-O-O".to_owned(), legal)]);
    }
}

#[test]
fn standard_and_outermost_rights_are_written_as_kq() {
    let text = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w HAha - 0 1\n\
                1r2k1r1/8/8/8/8/8/8/1R2K1R1 w GBgb - 0 1\n";
    let document = parse_fen(text);
    let fens: Vec<String> = records(&document).into_iter().map(|r| r.0).collect();
    assert_eq!(
        fens,
        [
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "1r2k1r1/8/8/8/8/8/8/1R2K1R1 w KQkq - 0 1",
        ]
    );
}

// 2. Effect requests keep the move counters (findings 79 and 77).

#[test]
fn a_request_carries_the_records_move_counters() {
    assert_eq!(
        request_fens(&Fen, "8/8/8/4k3/8/8/4K3/4R3 w - - 99 120\n"),
        ["8/8/8/4k3/8/8/4K3/4R3 w - - 99 120"]
    );
    assert_eq!(
        request_fens(
            &Fen,
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - hmvc 12; fmvn 40;\n"
        ),
        ["rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 12 40"]
    );
    // A game's final position, with its own counters.
    assert_eq!(
        request_fens(&Pgn, "1. Nf3 Nf6 2. Ng1 Ng8 *\n"),
        ["rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 4 3"]
    );
}

#[test]
fn requests_for_one_position_at_two_clocks_are_two() {
    let text = "8/8/8/4k3/8/8/4K3/4R3 w - - 0 1\n8/8/8/4k3/8/8/4K3/4R3 w - - 99 120\n\
                8/8/8/4k3/8/8/4K3/4R3 w - - 99 120\n";
    let asked = requests(&Fen, text);
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0].subject, asked[1].subject);
}

#[test]
fn each_board_shows_the_evaluation_of_its_own_clock() {
    let text = "8/8/8/4k3/8/8/4K3/4R3 w - - 0 1\n8/8/8/4k3/8/8/4K3/4R3 w - - 99 120\n";
    let asked = requests(&Fen, text);
    let receipt = |request: &Request, cp: i64| Receipt {
        request: request.id.clone(),
        status: Status::Ok,
        output: json!({"score": {"cp": cp}, "pov": "side-to-move", "depth": 12,
                       "best": null, "pv": [], "engine": "E"}),
        runner: "test".to_owned(),
    };
    let receipts = [receipt(&asked[0], 466), receipt(&asked[1], 0)];
    let page = html_with(&Fen, text, &receipts);
    let shown: Vec<&str> = page
        .lines()
        .filter(|line| line.starts_with("<p class=\"chess-evaluation\">"))
        .collect();
    assert_eq!(
        shown,
        [
            "<p class=\"chess-evaluation\">E, depth 12: <strong>+4.66</strong></p>",
            "<p class=\"chess-evaluation\">E, depth 12: <strong>0.00</strong></p>",
        ]
    );
}

// 3. Malformed counters and trailing text (findings 76 and 91).

const START: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR";

#[test]
fn malformed_counters_are_reported_and_never_invented() {
    for (tail, field) in [
        ("b KQkq - 7 40x", "fullmove"),
        ("b KQkq e3 7", "fullmove"),
        ("b KQkq - -3 40", "halfmove"),
    ] {
        let text = format!("{START} {tail}\n");
        let document = parse_fen(&text);
        let found = messages(&document);
        assert_eq!(found.len(), 1, "{text}: {found:?}");
        assert!(found[0].contains(field), "{text}: {found:?}");
        for (fen, _, operations) in records(&document) {
            let shown = format!("{fen} {operations}");
            assert!(!shown.contains(" 0 1"), "{text}: {shown}");
        }
        let page = html(&Fen, &text);
        assert!(!page.contains(" 0 1"), "{text}: {page}");
    }
}

#[test]
fn trailing_text_after_a_fen_is_reported() {
    let text =
        "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4 ; Scholar setup\n";
    let document = parse_fen(text);
    assert_eq!(messages(&document).len(), 1, "{:?}", messages(&document));
    let page = html(&Fen, text);
    assert!(!page.contains("0 1 4 4"), "{page}");
    assert!(page.contains("- 4 4 ; Scholar setup"), "{page}");
}

#[test]
fn an_epd_record_renders_as_four_fields_and_its_operations() {
    let text = format!("{START} b KQkq - bm e5;\n");
    let page = html(&Fen, &text);
    assert!(!page.contains("0 1 bm e5;"), "{page}");
    assert!(
        page.contains(&format!("<code>{START} b KQkq - bm e5;</code>")),
        "{page}"
    );
    assert_eq!(messages(&parse_fen(&text)), [] as [String; 0]);
}

// 4. Canonical PGN does not wrap inside comments (finding 80).

#[test]
fn canonical_pgn_keeps_comments_as_written() {
    let long = "[Event \"x\"]\n[Result \"*\"]\n\n1. e4 { a comment long enough that the \
                canonical writer has to wrap it onto the next line } *\n";
    let mut clocked = String::from("[Event \"x\"]\n\n");
    for _ in 0..9 {
        clocked.push_str(
            "Nf3 {[%clk 0:01:58]} Nf6 {[%clk 0:01:57]} Ng1 {[%clk 0:01:56]} Ng8 {[%clk 0:01:55]} ",
        );
    }
    clocked.push_str("*\n");
    let crlf = "1. e4 {a\r\nb   c} e5 *\n";
    for text in [long, clocked.as_str(), crlf] {
        let source = parse_pgn(text);
        let canonical = source.canonical().expect("canonical");
        let again = parse_pgn(&canonical);
        assert_eq!(
            all_comments(&source),
            all_comments(&again),
            "{text:?} -> {canonical:?}"
        );
        assert_eq!(again.canonical().expect("canonical"), canonical);
    }
}

// 5. FEN diagnostics name what is wrong, and are capped (findings 70, 92).

#[test]
fn fen_diagnostics_say_what_is_wrong() {
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR";
    let text = format!(
        "rnbqkbnr/pppppppp/9/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1\n\
         {start} x KQkq - 0 1\n\
         {start} w KQkq\n\
         # comment\n\
         {start} w KQkq - 0 0\n\
         {start} w KQkq - 99999999999999999999 1\n\
         xx/yy w - - 0 1\n\
         {start} b KQkq - 0 1 trailing\n\
         8/8/8/8/8/8/8/8 w - - 0 1\n"
    );
    assert_eq!(
        messages(&parse_fen(&text)),
        [
            "rank 6 has 9 squares, not 8",
            "the side to move must be `w` or `b`, not `x`",
            "the en passant field is missing",
            "this is not a FEN record",
            "the fullmove number must be at least 1",
            "the halfmove clock 99999999999999999999 is out of range; it is at most 100",
            "this is not a FEN record",
            "unexpected text after the fullmove number: `trailing`",
            "this is not a legal position",
        ]
    );
}

#[test]
fn fen_diagnostics_are_capped() {
    let text = "xx/yy w - - 0 1\n".repeat(1000);
    let found = messages(&parse_fen(&text));
    assert_eq!(found.len(), 101);
    assert_eq!(found[100], "more problems follow; they are not reported");
    let games = "1. Ke2 *\n\n".repeat(200);
    let found = messages(&parse_pgn(&games));
    assert_eq!(found.len(), 101);
    assert_eq!(found[100], "more problems follow; they are not reported");
}

// 6. Chess HTML: glyphs against their move, unplayed moves marked, no
// empty tag table (finding 69).

#[test]
fn glyphs_attach_and_unplayed_moves_are_marked() {
    let page = html(&Pgn, "1. e4 { [%clk 0:02:00] } e5 $1 2. Ke3 Nc6 *\n");
    assert!(page.contains(">e5</span>! 2."), "{page}");
    assert!(
        page.contains("<span class=\"chess-move chess-unplayed\" title=\"not checked against the rules\">Ke3</span>"),
        "{page}"
    );
    assert!(page.contains("chess-unplayed\" title=\"not checked against the rules\">Nc6</span>"));
    assert!(!page.contains("chess-tags"), "{page}");
    let tagged = html(&Pgn, "[White \"A\"]\n\n1. e4 $14 $1 *\n");
    assert!(tagged.contains("<table class=\"chess-tags\">"));
    assert!(tagged.contains(">e4</span> $14 !"), "{tagged}");
}

// 7. Hand-typed `e.p.` (finding 72).

#[test]
fn a_hand_typed_en_passant_mark_is_dropped() {
    let document = parse_pgn("1. e4 Nf6 2. e5 d5 3. exd6 e.p. exd6 *\n");
    assert!(document.diagnostics.is_empty(), "{:?}", messages(&document));
    let mut played = Vec::new();
    moves(&document.nodes[0], &mut played);
    assert_eq!(played.len(), 6);
    assert!(played.iter().all(|(_, legal)| *legal), "{played:?}");
    // After a move that is not en passant, it is still not a move.
    let document = parse_pgn("1. e4 e.p. e5 *\n");
    assert_eq!(document.diagnostics.len(), 1);
}

// 8. A result that disagrees with the game (finding 73).

#[test]
fn a_result_that_disagrees_is_reported() {
    let document = parse_pgn("[Event \"x\"]\n[Result \"1-0\"]\n\n1. f3 e5 2. g4 Qh4# 0-1\n");
    assert_eq!(
        messages(&document),
        [
            "the game ends in checkmate, so its result is `0-1`, not `1-0`",
            "the game ends `0-1`, but its Result tag says `1-0`",
        ]
    );
    let document = parse_pgn("1. f3 e5 2. g4 Qh4# 1-0\n");
    assert_eq!(
        messages(&document),
        ["the game ends in checkmate, so its result is `0-1`, not `1-0`"]
    );
    for agreeing in [
        "[Result \"0-1\"]\n\n1. f3 e5 2. g4 Qh4# 0-1\n",
        "[Result \"*\"]\n\n1. e4 *\n",
        "1. f3 e5 2. g4 Qh4# *\n",
    ] {
        assert!(parse_pgn(agreeing).diagnostics.is_empty(), "{agreeing}");
    }
}

// 9. Receipts that cannot be true are not shown (finding 93).

#[test]
fn a_receipt_that_cannot_be_true_is_not_shown() {
    let text = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1\n";
    let asked = requests(&Fen, text);
    let with = |output: serde_json::Value| {
        let receipt = Receipt {
            request: asked[0].id.clone(),
            status: Status::Ok,
            output,
            runner: "x".to_owned(),
        };
        html_with(&Fen, text, &[receipt])
    };
    for (output, why) in [
        (
            json!({"score": {"mate": 0}, "pov": "side-to-move", "depth": 1,
                   "best": "e2e4", "pv": ["e2e4"], "engine": "B"}),
            "checkmated, and it is not",
        ),
        (
            json!({"score": {"cp": 30}, "pov": "side-to-move", "depth": 1,
                   "best": "e7e5", "pv": [], "engine": "B"}),
            "best move",
        ),
        (
            json!({"score": {"cp": 30}, "pov": "side-to-move", "depth": 1,
                   "best": "e2e4", "pv": ["e2e4", "a1a8"], "engine": "B"}),
            "move 2 of its line",
        ),
        (
            json!({"score": {"cp": 30}, "pov": "side-to-move", "depth": -3,
                   "best": null, "pv": [], "engine": "B"}),
            "negative",
        ),
    ] {
        let page = with(output);
        assert!(!page.contains("class=\"chess-evaluation\""), "{page}");
        assert!(!page.contains("checkmated</strong>"), "{page}");
        assert!(
            page.contains(
                "<p class=\"chess-evaluation-rejected\">The evaluation from B is not shown: "
            ),
            "{page}"
        );
        assert!(page.contains(why), "{why} in {page}");
    }
    let page = with(
        json!({"score": {"cp": 30}, "pov": "side-to-move", "depth": 1,
                           "best": "e2e4", "pv": ["e2e4", "e7e5"], "engine": "B"}),
    );
    assert!(
        page.contains(
            "<p class=\"chess-evaluation\">B, depth 1: <strong>+0.30</strong>. Best move"
        )
    );
}

// 10. No control characters in the HTML (findings 18, 84).

#[test]
fn control_characters_do_not_reach_the_html() {
    for (dialect, text) in [
        (
            &Pgn as &'static dyn Dialect,
            "[Event \"\0\u{1}\"]\n\n1. e4 {\0\u{7f}} e5 *\n",
        ),
        (
            &Fen,
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1 \0\n",
        ),
    ] {
        let page = html(dialect, text);
        assert!(!page.contains(['\0', '\u{1}', '\u{7f}']), "{page:?}");
        assert!(page.contains('\u{fffd}'));
    }
}

// 11. FEN that python-chess refuses.

/// FEN writes a run of empty squares as one digit, so a rank never has two
/// digits in a row. Such a record is kept as written and not called legal.
#[test]
fn a_rank_with_two_digits_in_a_row_is_not_fen() {
    let text = "rnbqkbnr/pppppppp/8/8/8/3P4/PPP11PPP/RNBQKBNR b KQkq - 0 1";
    let document = parse_fen(text);
    let problem = "rank 2 has two digits in a row; empty squares next to each other are one digit";
    assert_eq!(messages(&document), [problem]);
    assert_eq!(
        records(&document),
        [(text.to_owned(), false, String::new())]
    );
    let game = parse_pgn(&format!("[FEN \"{text}\"]\n\n1... e5 *\n"));
    assert_eq!(game_start(&game), None);
    assert!(
        messages(&game)[0].contains(problem),
        "{:?}",
        messages(&game)
    );
}

/// `Q 3` after the position is a FEN record whose halfmove clock is not a
/// number, not an EPD operation. An operation the EPD standard names is
/// read as one even without its `;`.
#[test]
fn a_halfmove_clock_that_is_not_a_number_is_reported() {
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq -";
    for clock in ["Q", "x1"] {
        let text = format!("{start} {clock} 3");
        let document = parse_fen(&text);
        assert_eq!(
            messages(&document),
            [format!("the halfmove clock `{clock}` is not a number")]
        );
        assert_eq!(records(&document), [(text, false, String::new())]);
    }
    for operations in ["dm 3", "c0 3", "hmvc 4; fmvn 3;", "foo 3;", "bm e4"] {
        let document = parse_fen(&format!("{start} {operations}"));
        assert_eq!(messages(&document), Vec::<String>::new(), "{operations}");
        assert_eq!(records(&document)[0].2, operations);
        assert!(records(&document)[0].1);
    }
}

/// An empty `FEN` tag is not a legal position, and says so; it panicked
/// (found by the `parse_chess` fuzz target).
#[test]
fn an_empty_fen_tag_is_not_a_position() {
    for tag in ["[FEN \"\"]", "[FEN \" \"]\n\n1. e4 *\n"] {
        let game = parse_pgn(tag);
        assert_eq!(game_start(&game), None, "{tag}");
        assert!(
            messages(&game)[0].contains("this is not a FEN record"),
            "{tag}: {:?}",
            messages(&game)
        );
    }
}

/// A game's diagnostics are in source order, as `Parsed::diagnostics`
/// promises: a variation left open is reported where it opens, before the
/// problems inside it, and so whole and in parts. It was reported last
/// (found by the `pipeline` fuzz target, comparing a Markdown page's
/// diagnostics whole and in parts).
#[test]
fn a_variation_left_open_is_reported_in_source_order() {
    let text = "1. e4 (1. d4 Qh5 *\n";
    let document = parse_pgn(text);
    let starts: Vec<usize> = document.diagnostics.iter().map(|d| d.range.start).collect();
    assert_eq!(starts.len(), 2, "{:?}", messages(&document));
    assert!(starts.is_sorted(), "{:?}", document.diagnostics);
    let mut stream = Pgn
        .stream(Box::new(text.as_bytes()), 1)
        .expect("PGN streams");
    let mut streamed = Vec::new();
    while let Some(piece) = stream.next_piece().expect("reads") {
        streamed.extend(piece.diagnostics.into_iter().map(|d| d.range.start));
    }
    assert_eq!(
        streamed,
        starts.iter().map(|&s| s as u64).collect::<Vec<_>>()
    );
}
