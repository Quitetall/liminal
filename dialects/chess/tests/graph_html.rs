//! The chess dialects through the graph: HTML rendered from the graph
//! (`pipeline::html_with`) for the examples, the games in `tests/games.rs`
//! and damaged copies of the Opera game, with and without receipts.
//!
//! The pages are pinned by their BLAKE3 digests in `tests/data/graph_html/`.
//! The digests were written while the syntax-tree renderer still existed and
//! this test checked every page against it byte for byte, so they pin the
//! tree renderer's output. After an intended change to the HTML, run the
//! test with `LIMINAL_BLESS=1` to write them again.

use std::collections::HashSet;
use std::fmt::Write as _;

use liminal_chess::rules::Position;
use liminal_chess::{CHESS, Fen, Pgn, position_key};
use liminal_commonmark::CommonMark;
use liminal_dialect::schema::{check, check_kind_ids};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Receipt, Registry, Request, pipeline};
use liminal_effect::{Declared, Status};
use liminal_id::ContentHash;
use serde_json::{Value, json};

const OPERA: &str = include_str!("../../../examples/chess/opera.pgn");
const POSITIONS: &str = include_str!("../../../examples/chess/positions.fen");
const NOTE: &str = include_str!("../../../examples/mixed/chess-note.md");

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&CommonMark);
    registry.register(&Pgn);
    registry.register(&Fen);
    registry
}

/// The document's requests, without duplicates, as `lim` collects them.
fn requests(registry: &Registry, dialect: &dyn Dialect, text: &str) -> Vec<Request> {
    let mut seen = HashSet::new();
    dialect
        .parse(text)
        .requests(&|name, body| registry.requests_embedded(name, body))
        .into_iter()
        .filter(|request| seen.insert(request.id.clone()))
        .collect()
}

/// The graph renderer's HTML, checking that every kind was rendered.
fn graph_html(
    registry: &Registry,
    dialect: &'static dyn Dialect,
    text: &str,
    receipts: Option<(&[Request], &[Receipt])>,
) -> String {
    let rendered = pipeline::html_with(registry, dialect, "input", text, receipts)
        .unwrap_or_else(|error| panic!("{error} for {text:?}"));
    assert!(
        rendered.unrendered.is_empty(),
        "{:?} for {text:?}",
        rendered.unrendered
    );
    rendered.html
}

/// Rendered pages of one test, each under a label, checked against the
/// digests in `tests/data/graph_html/<name>.txt`.
struct Pins {
    name: &'static str,
    pages: Vec<(String, String)>,
}

impl Pins {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            pages: Vec::new(),
        }
    }

    fn pin(&mut self, label: String, html: String) {
        self.pages.push((label, html));
    }

    /// Compare every page's digest with the file, or write the file when
    /// `LIMINAL_BLESS` is set.
    fn check(self) {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/graph_html")
            .join(format!("{}.txt", self.name));
        let mut actual = String::new();
        for (label, html) in &self.pages {
            let _ = writeln!(
                actual,
                "{label} {}",
                ContentHash::of(html.as_bytes()).to_hex()
            );
        }
        if std::env::var_os("LIMINAL_BLESS").is_some() {
            std::fs::create_dir_all(path.parent().expect("a parent"))
                .expect("create the directory");
            std::fs::write(&path, actual).expect("write the digests");
            return;
        }
        let expected = std::fs::read_to_string(&path).unwrap_or_else(|error| {
            panic!("{}: {error}; run with LIMINAL_BLESS=1", path.display())
        });
        let expected: Vec<&str> = expected.lines().collect();
        let actual: Vec<&str> = actual.lines().collect();
        for (index, (label, html)) in self.pages.iter().enumerate() {
            assert_eq!(
                actual.get(index),
                expected.get(index),
                "{}: the page {label} changed:\n{html}",
                path.display()
            );
        }
        assert_eq!(
            actual.len(),
            expected.len(),
            "{}: page count",
            path.display()
        );
    }
}

/// Up to `plies` legal moves from `fen`, in UCI, found by trying every
/// from-to pair in a fixed order.
fn legal_line(fen: &str, plies: usize) -> Vec<String> {
    const SQUARES: [&str; 64] = [
        "a1", "b1", "c1", "d1", "e1", "f1", "g1", "h1", "a2", "b2", "c2", "d2", "e2", "f2", "g2",
        "h2", "a3", "b3", "c3", "d3", "e3", "f3", "g3", "h3", "a4", "b4", "c4", "d4", "e4", "f4",
        "g4", "h4", "a5", "b5", "c5", "d5", "e5", "f5", "g5", "h5", "a6", "b6", "c6", "d6", "e6",
        "f6", "g6", "h6", "a7", "b7", "c7", "d7", "e7", "f7", "g7", "h7", "a8", "b8", "c8", "d8",
        "e8", "f8", "g8", "h8",
    ];
    let Some(mut position) = Position::from_fen(fen) else {
        return Vec::new();
    };
    let mut line = Vec::new();
    'ply: for _ in 0..plies {
        for from in SQUARES {
            for to in SQUARES {
                let uci = format!("{from}{to}");
                let mut next = position.clone();
                if next.play_uci(&uci).is_ok() {
                    position = next;
                    line.push(uci);
                    continue 'ply;
                }
            }
        }
        break;
    }
    line
}

/// The FEN a request asks about.
fn request_fen(request: &Request) -> String {
    request.input["fen"].as_str().unwrap_or_default().to_owned()
}

/// A receipt for `request` of one of several shapes, chosen by `variant`:
/// centipawns from the side to move with a legal line, mate from White's
/// side with no engine name, a partial result, a failure, a line with an
/// illegal move in it, and mate already on the board.
fn receipt(request: &Request, variant: usize) -> Receipt {
    let fen = request_fen(request);
    let line = legal_line(&fen, 3);
    let best = line.first().cloned().map_or(Value::Null, Value::String);
    let (status, output) = match variant % 6 {
        0 => (
            Status::Ok,
            json!({"score": {"cp": 37}, "pov": "side-to-move", "depth": 12,
                   "best": best, "pv": line, "engine": "Engine A"}),
        ),
        1 => (
            Status::Ok,
            json!({"score": {"mate": -2}, "pov": "white", "depth": 0,
                   "best": null, "pv": []}),
        ),
        2 => (
            Status::Gap,
            json!({"score": {"cp": -150}, "pov": "side-to-move", "depth": 7,
                   "best": best, "pv": line, "engine": "Engine B"}),
        ),
        3 => (Status::Failed, json!({"error": "engine crashed"})),
        4 => (
            Status::Ok,
            json!({"score": {"cp": 0}, "pov": "side-to-move", "depth": 3,
                   "best": "a1a1", "pv": [best, "z9z9"], "engine": "Engine <C>"}),
        ),
        _ => (
            Status::Ok,
            json!({"score": {"mate": 0}, "pov": "side-to-move", "depth": 0,
                   "best": null, "pv": [], "engine": "Engine D"}),
        ),
    };
    Receipt {
        request: request.id.clone(),
        status,
        output,
        runner: format!("runner {variant}"),
    }
}

/// Render `text` without receipts, and with receipts of every shape for
/// its requests, starting at each shape in turn, and pin each page.
fn pin_all_receipts(
    pins: &mut Pins,
    label: &str,
    registry: &Registry,
    dialect: &'static dyn Dialect,
    text: &str,
) {
    pins.pin(
        format!("{label}/none"),
        graph_html(registry, dialect, text, None),
    );
    let requests = requests(registry, dialect, text);
    for shift in 0..6 {
        let receipts: Vec<Receipt> = requests
            .iter()
            .enumerate()
            .map(|(index, request)| receipt(request, index + shift))
            .collect();
        let html = graph_html(registry, dialect, text, Some((&requests, &receipts)));
        assert_eq!(
            html,
            graph_html(registry, dialect, text, Some((&requests, &receipts))),
            "rendering twice differs for {text:?}"
        );
        pins.pin(format!("{label}/shift-{shift}"), html);
    }
}

/// Games from `tests/games.rs`, and one with every kind a line can hold.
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
        "% an escape line\n[Event \"All kinds\"]\n[Site \"<here> & \\\"there\\\"\"]\n\n\
         1. e4 {a comment <b>} e5 $1 2. Nf3 (2. Nc3 $14 {alt} Nf6 (2... d6 $200)) 2... Nc6 ?! \
         junk 3. Bb5 $6 *\n"
            .to_owned(),
        "[Variant \"Atomic\"]\n\n1. e4 *\n".to_owned(),
        "[FEN \"not a fen\"]\n\n1. e4 *\n".to_owned(),
        "[White \"No moves\"]\n\n*\n".to_owned(),
        String::new(),
    ]
}

fn positions() -> Vec<String> {
    vec![
        POSITIONS.to_owned(),
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1\n".to_owned(),
        "8/8/8/8/8/8/8/8 w - - 0 1\nnot a position\n\
         rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - bm e4; id \"start\";\n"
            .to_owned(),
    ]
}

fn notes() -> Vec<String> {
    vec![
        NOTE.to_owned(),
        format!(
            "# Two games\n\n```pgn\n{OPERA}```\n\n> ```pgn\n> 1. e4 e5 *\n> ```\n\n\
             - ```fen\n  {}\n  ```\n\n```fen\n```\n\n```pgn\n```\n\n```text\nnot chess\n```\n",
            POSITIONS.lines().nth(1).unwrap_or_default()
        ),
    ]
}

#[test]
fn games_render_from_the_graph() {
    let registry = registry();
    let mut pins = Pins::new("games");
    for (index, game) in games().iter().enumerate() {
        pin_all_receipts(&mut pins, &format!("game-{index}"), &registry, &Pgn, game);
    }
    pins.check();
}

#[test]
fn positions_render_from_the_graph() {
    let registry = registry();
    let mut pins = Pins::new("positions");
    for (index, text) in positions().iter().enumerate() {
        pin_all_receipts(
            &mut pins,
            &format!("positions-{index}"),
            &registry,
            &Fen,
            text,
        );
    }
    pins.check();
}

#[test]
fn chess_in_markdown_renders_from_the_graph() {
    let registry = registry();
    let mut pins = Pins::new("notes");
    for (index, text) in notes().iter().enumerate() {
        pin_all_receipts(
            &mut pins,
            &format!("note-{index}"),
            &registry,
            &CommonMark,
            text,
        );
    }
    pins.check();
}

/// The receipts reach the HTML at all, so the pages pinned above are not
/// all pages without evaluations.
#[test]
fn receipts_show_in_the_graph_html() {
    let registry = registry();
    let requests = requests(&registry, &Fen, POSITIONS);
    assert_eq!(requests.len(), 3);
    let receipts: Vec<Receipt> = requests.iter().map(|request| receipt(request, 0)).collect();
    let html = graph_html(&registry, &Fen, POSITIONS, Some((&requests, &receipts)));
    assert_eq!(html.matches("<p class=\"chess-evaluation\">").count(), 3);
    assert!(html.contains("Engine A, depth 12: <strong>"));
}

/// Two receipts about one position: the page shows the result of the
/// board's own request, the one for its FEN with its move counters, in
/// whichever order the requests come. A result for other work about the
/// same position (here a deeper search) is not that board's.
#[test]
fn of_two_results_for_one_position_the_boards_own_is_shown() {
    let registry = registry();
    for (dialect, text) in [
        (&Pgn as &'static dyn Dialect, OPERA),
        (&Fen, POSITIONS),
        (&CommonMark, NOTE),
    ] {
        let asked = requests(&registry, dialect, text);
        let first = &asked[0];
        let deeper = Request::new(
            "chess.eval",
            first.subject.clone(),
            json!({ "fen": request_fen(first), "depth": 20 }),
            Declared {
                determinism: "BitExact".to_owned(),
                effect: "Pure".to_owned(),
                partiality: "Atomic".to_owned(),
            },
            "chess.evaluation",
            "chess.evaluates",
        );
        assert_ne!(deeper.id, first.id);
        let receipts = vec![receipt(first, 0), receipt(&deeper, 2)];
        for order in [
            vec![first.clone(), deeper.clone()],
            vec![deeper.clone(), first.clone()],
        ] {
            let html = graph_html(&registry, dialect, text, Some((&order, &receipts)));
            assert!(html.contains("Engine A"), "Engine A in {html}");
            assert!(!html.contains("Engine B"), "no Engine B in {html}");
        }
    }
}

/// Cut the Opera game at every character and add junk, as `tests/games.rs`
/// does: every damaged copy renders, and the pages are pinned, one digest
/// for the eight pages of each cut.
#[test]
fn damaged_games_render_from_the_graph() {
    let registry = registry();
    let mut pins = Pins::new("damaged");
    for (at, _) in OPERA.char_indices() {
        let inputs = [
            OPERA[..at].to_owned(),
            OPERA[at..].to_owned(),
            format!("{}(\u{e9}{{[%{}", &OPERA[..at], &OPERA[at..]),
            format!(
                "{})) }} $ $99999999 \u{bd}-\u{bd} {}",
                &OPERA[at..],
                &OPERA[..at]
            ),
        ];
        let mut pages = String::new();
        for input in &inputs {
            pages.push_str(&graph_html(&registry, &Pgn, input, None));
            pages.push('\0');
            pages.push_str(&graph_html(&registry, &Fen, input, None));
            pages.push('\0');
        }
        pins.pin(format!("cut-{at}"), pages);
    }
    pins.check();
}

/// Every graph the chess dialects make matches the `chess@1` schema, and
/// the kind names of every schema here have distinct kind ids.
#[test]
fn chess_graphs_match_the_schema() {
    let registry = registry();
    assert_eq!(check_kind_ids(registry.schemas()), Ok(()));
    let mut cases: Vec<(&'static dyn Dialect, String)> = Vec::new();
    cases.extend(
        games()
            .into_iter()
            .map(|g| (&Pgn as &'static dyn Dialect, g)),
    );
    cases.extend(
        positions()
            .into_iter()
            .map(|p| (&Fen as &'static dyn Dialect, p)),
    );
    cases.extend(
        notes()
            .into_iter()
            .map(|n| (&CommonMark as &'static dyn Dialect, n)),
    );
    for (dialect, text) in cases {
        let asked = requests(&registry, dialect, &text);
        let receipts: Vec<Receipt> = asked
            .iter()
            .enumerate()
            .map(|(index, request)| receipt(request, index))
            .collect();
        let lowered = pipeline::lower(
            &registry,
            dialect,
            "input",
            &text,
            Some((&asked, &receipts)),
        )
        .expect("lowers");
        let basis = pipeline::workspace_basis([("input", ContentHash::of(text.as_bytes()))]);
        let resolved = pipeline::resolve(dialect, "input", &lowered.hir, &basis).expect("resolves");
        let view = GraphView::new(&resolved.graph).expect("views");
        let problems = check(&view, registry.schemas());
        assert!(problems.is_empty(), "{problems:?} for {text:?}");
        // Every evaluation is about a position.
        for node in view.nodes().filter(|node| node.is("chess.evaluation")) {
            let about = node
                .out("chess.evaluates")
                .next()
                .expect("an evaluation evaluates something")
                .target();
            assert!(about.is("chess.position") && about.is_shared());
            let key = about.str_attr("position").expect("a position has a key");
            assert_eq!(position_key(key), key);
        }
    }
}

#[test]
fn the_chess_dialects_share_one_schema() {
    for dialect in [&Pgn as &dyn Dialect, &Fen] {
        let ids: Vec<&str> = dialect.schemas().iter().map(|schema| schema.id).collect();
        assert_eq!(ids, [CHESS.id]);
    }
    let registry = registry();
    let schema = registry.schema_for_kind("chess.move").expect("declared");
    assert_eq!(schema.id, "chess@1");
    assert_eq!(
        registry.schema_for_kind("chess.position").map(|s| s.id),
        Some("chess@1")
    );
}
