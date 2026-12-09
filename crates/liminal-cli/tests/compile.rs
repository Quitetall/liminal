//! `lim compile` end to end: each example file goes through its dialect to
//! every output.

use camino::Utf8PathBuf;
use liminal_cli::{CompileTarget, compile_file};

fn example(name: &str) -> Utf8PathBuf {
    Utf8PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

fn text(name: &str, target: CompileTarget) -> String {
    let compiled = compile_file(&example(name), target, None).expect("example compiles");
    assert_eq!(compiled.diagnostics, Vec::<String>::new(), "{name}");
    String::from_utf8(compiled.output).expect("output is UTF-8")
}

#[test]
fn the_extension_picks_the_dialect() {
    let dialect = |name| {
        compile_file(&example(name), CompileTarget::Tree, None)
            .unwrap()
            .dialect
    };
    assert_eq!(dialect("commonmark/hello.md"), "commonmark@0.31.2");
    assert_eq!(dialect("chess/opera.pgn"), "chess.pgn@1");
}

#[test]
fn every_example_reaches_the_graph() {
    for name in [
        "commonmark/hello.md",
        "mixed/chess-note.md",
        "chess/opera.pgn",
    ] {
        for target in [CompileTarget::Html, CompileTarget::Tree, CompileTarget::Hir] {
            assert!(!text(name, target).is_empty(), "{name}");
        }
        let graph = text(name, CompileTarget::Graph);
        assert!(graph.contains("\"nodes\""), "{name}");
    }
}

#[test]
fn a_pgn_block_in_markdown_is_rendered_by_the_chess_dialect() {
    let html = text("mixed/chess-note.md", CompileTarget::Html);
    assert!(html.contains("<h1>A chess note</h1>"));
    assert_eq!(html.matches("<table class=\"chess-board\">").count(), 2);
    assert!(html.contains("data-uci=\"h5f7\""));
    assert!(html.contains(">Qxf7#</span>"));
    assert!(!html.contains("language-pgn"));
}

#[test]
fn a_file_can_be_read_as_a_named_dialect() {
    let compiled = compile_file(
        &example("chess/opera.pgn"),
        CompileTarget::Html,
        Some("commonmark"),
    )
    .expect("PGN text is also valid CommonMark");
    assert_eq!(compiled.dialect, "commonmark@0.31.2");
    let error = compile_file(
        &example("chess/opera.pgn"),
        CompileTarget::Html,
        Some("nope"),
    );
    assert!(error.is_err());
}

/// `--to canonical` converts a file to its own dialect through the graph,
/// and is refused when that would lose something. A dialect with no emitter
/// has no canonical form; every dialect `lim` registers has one, so that
/// case is tested on the function itself, in `src/compile.rs`.
#[test]
fn canonical_output_is_refused_where_the_dialect_has_none() {
    let hello = text("commonmark/hello.md", CompileTarget::Canonical);
    assert!(hello.starts_with("# "), "{hello}");
    assert!(text("chess/opera.pgn", CompileTarget::Canonical).contains("17. Rd8# 1-0"));

    // A PGN escape line does not reach the graph's emitter: refused.
    let escaped = Utf8PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("escaped.pgn");
    std::fs::write(&escaped, "% an escape line\n1. e4 e5 *\n").unwrap();
    let error = compile_file(&escaped, CompileTarget::Canonical, None)
        .expect_err("an escape line is lost")
        .to_string();
    assert!(error.contains("chess.escape"), "{error}");
}

/// A `pgn` block and a `fen` block in one Markdown file lower into the same
/// document: the game's moves keep their place in the Markdown source, and
/// the position both blocks show is one node.
#[test]
fn embedded_chess_reaches_the_graph_and_shares_positions() {
    let name = "mixed/chess-note.md";
    let source = std::fs::read_to_string(example(name)).unwrap();
    let hir: serde_json::Value = serde_json::from_str(&text(name, CompileTarget::Hir)).unwrap();
    let items = hir["items"].as_array().unwrap();
    let named = |kind: &str| -> Vec<&serde_json::Value> {
        items
            .iter()
            .filter(|item| item["kind"]["node-construction"]["name"] == kind)
            .collect()
    };
    assert_eq!(named("chess.game").len(), 1);
    assert_eq!(named("chess.record").len(), 1);
    let last_move = *named("chess.move").last().unwrap();
    let range = &last_move["range"];
    let index = |name: &str| usize::try_from(range[name].as_u64().unwrap()).unwrap();
    let (start, end) = (index("start"), index("end"));
    assert_eq!(&source[start..end], "Qxf7#");

    let mate = "r1bqkb1r/pppp1Qpp/2n2n2/4p3/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq -";
    let shared: Vec<_> = named("chess.position")
        .into_iter()
        .filter(|item| item["attributes"]["position"]["string"] == mate)
        .collect();
    assert_eq!(shared.len(), 1);
    let relations: Vec<&str> = items
        .iter()
        .filter(|item| {
            item["kind"]["relation-construction"]["target"]["resolved"] == shared[0]["id"]
        })
        .map(|item| {
            item["kind"]["relation-construction"]["kind"]
                .as_str()
                .unwrap()
        })
        .collect();
    assert_eq!(relations, ["chess.position-after", "chess.describes"]);

    // The graph resolves with no complaint (no duplicate or dangling ids).
    let graph: serde_json::Value = serde_json::from_str(&text(name, CompileTarget::Graph)).unwrap();
    // Every node but the document is contained once, and every relation
    // item became a relation.
    let explicit = items
        .iter()
        .filter(|item| item["kind"]["relation-construction"].is_object())
        .count();
    let nodes = graph["nodes"].as_array().unwrap().len();
    assert_eq!(
        graph["relations"].as_array().unwrap().len(),
        nodes - 1 + explicit
    );
}

/// The effect round trip: the document's requests, done by the direct
/// runner with a real engine, recorded in the graph. Needs `stockfish`.
#[test]
fn positions_are_evaluated_once_and_recorded_in_the_graph() {
    use liminal_cli::{compile_file_with, requests_for, run_directly};
    let note = example("mixed/chess-note.md");
    let requests = requests_for(&note, None).unwrap();
    // The PGN block and the FEN block show the same position: one request.
    assert_eq!(requests.requests.len(), 1);
    assert_eq!(requests.requests[0].kind, "chess.eval");

    let positions = requests_for(&example("chess/positions.fen"), None).unwrap();
    assert_eq!(positions.requests.len(), 3);
    let Ok(receipts) = run_directly(&positions.requests, "stockfish") else {
        eprintln!("skipped: no `stockfish` on PATH");
        return;
    };
    let again = run_directly(&positions.requests, "stockfish").unwrap();
    assert_eq!(
        receipts, again,
        "a fixed-depth, one-thread search repeats exactly"
    );
    // White mates on the back rank in the third position.
    assert_eq!(receipts.receipts[2].output["score"]["mate"], 1);
    assert_eq!(receipts.receipts[2].output["best"], "d1d8");

    let file = Utf8PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("receipts.json");
    std::fs::write(&file, serde_json::to_string(&receipts).unwrap()).unwrap();
    let compiled = compile_file_with(
        &example("chess/positions.fen"),
        CompileTarget::Hir,
        None,
        Some(&file),
    )
    .unwrap();
    assert_eq!(compiled.diagnostics, Vec::<String>::new());
    let hir: serde_json::Value = serde_json::from_slice(&compiled.output).unwrap();
    let evaluations = hir["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["kind"]["node-construction"]["name"] == "chess.evaluation")
        .count();
    assert_eq!(evaluations, 3);

    // The same receipts do not apply to another file's positions.
    let other = compile_file_with(&note, CompileTarget::Graph, None, Some(&file)).unwrap();
    assert_eq!(other.diagnostics.len(), 2);
}

/// Results show in the HTML under the board they are about, scored from
/// White's side and with the engine's moves in SAN. The receipts are written
/// by hand, so no engine is needed.
#[test]
fn evaluations_show_under_their_boards() {
    use liminal_cli::{compile_file_with, requests_for};
    let positions = example("chess/positions.fen");
    let requests = requests_for(&positions, None).unwrap().requests;
    let output = |score: serde_json::Value, best: &str, pv: &[&str]| {
        serde_json::json!({
            "score": score, "pov": "side-to-move", "depth": 12,
            "best": best, "pv": pv, "engine": "Test Engine",
        })
    };
    let receipts = serde_json::json!({
        "version": 1,
        "receipts": [
            // Black to move in the second position: -0.20 for Black is +0.20.
            {"request": requests[1].id, "status": "ok", "runner": "test",
             "output": output(serde_json::json!({"cp": -20}), "g8f6", &["g8f6", "d2d3"])},
            {"request": requests[2].id, "status": "ok", "runner": "test",
             "output": output(serde_json::json!({"mate": 1}), "d1d8", &["d1d8"])},
            {"request": "no-longer-asked", "status": "ok", "runner": "test", "output": {}},
        ],
    });
    let file = Utf8PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("hand-receipts.json");
    std::fs::write(&file, receipts.to_string()).unwrap();

    let compiled = compile_file_with(&positions, CompileTarget::Html, None, Some(&file)).unwrap();
    let html = String::from_utf8(compiled.output).unwrap();
    let shown: Vec<&str> = html
        .lines()
        .filter(|line| line.starts_with("<p class=\"chess-evaluation\">"))
        .collect();
    assert_eq!(
        shown,
        [
            "<p class=\"chess-evaluation\">Test Engine, depth 12: <strong>+0.20</strong>. \
             Best move <span class=\"chess-move\">Nf6</span>. Line: 3... Nf6 4. d3</p>",
            "<p class=\"chess-evaluation\">Test Engine, depth 12: <strong>White mates in 1\
             </strong>. Best move <span class=\"chess-move\">Rd8#</span>. Line: 1. Rd8#</p>",
        ]
    );
    // Each sits under its own board, after the first position's, which has
    // no receipt.
    let second_board = html
        .match_indices("<table class=\"chess-board\">")
        .nth(1)
        .unwrap()
        .0;
    assert!(html.find(shown[0]).unwrap() > second_board);
    assert_eq!(
        compiled.diagnostics,
        [
            format!("{positions}: requests with no receipt yet: 1"),
            format!("{positions}: receipts for work this file no longer asks for: 1"),
        ]
    );

    // A position that is mated is said to be, in an embedded PGN block too.
    let note = example("mixed/chess-note.md");
    let request = &requests_for(&note, None).unwrap().requests[0];
    let mated = serde_json::json!({"version": 1, "receipts": [{
        "request": request.id, "status": "ok", "runner": "test",
        "output": {"score": {"mate": 0}, "pov": "side-to-move", "depth": 0,
                   "best": null, "pv": [], "engine": "Test Engine"},
    }]});
    std::fs::write(&file, mated.to_string()).unwrap();
    let compiled = compile_file_with(&note, CompileTarget::Html, None, Some(&file)).unwrap();
    let html = String::from_utf8(compiled.output).unwrap();
    assert_eq!(
        html.matches("<strong>Black is checkmated</strong>").count(),
        2,
        "the PGN block's final position and the FEN block's are the same"
    );
}

/// Every example whose dialect has a schema renders from the graph with no
/// kind left unrendered, and `lim compile --to html` writes exactly that
/// HTML.
#[test]
fn examples_render_from_the_graph() {
    use liminal_dialect::pipeline;
    let registry = liminal_cli::dialects();
    let root = example("");
    let mut files = Vec::new();
    let mut directories = vec![root.clone()];
    while let Some(directory) = directories.pop() {
        for entry in directory.read_dir_utf8().unwrap() {
            let path = entry.unwrap().into_path();
            if path.is_dir() {
                directories.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files.sort();
    let mut rendered = Vec::new();
    for path in files {
        // `/`-separated on every platform, as the registry and `text` expect.
        let name = path
            .strip_prefix(&root)
            .unwrap()
            .components()
            .map(|part| part.as_str())
            .collect::<Vec<_>>()
            .join("/");
        // A file no dialect claims, such as hello.md's expected HTML, is
        // not an example of any dialect.
        let Some((dialect, false)) = registry.for_file_name_or_fallback(&name) else {
            continue;
        };
        if dialect.schemas().is_empty() {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        let page = pipeline::html(&registry, dialect, &name, &source).unwrap();
        assert!(page.unrendered.is_empty(), "{name}: {:?}", page.unrendered);
        assert_eq!(page.html, text(&name, CompileTarget::Html), "{name}");
        rendered.push(name);
    }
    for name in [
        "chess/opera.pgn",
        "chess/positions.fen",
        "commonmark/hello.md",
        "mixed/chess-note.md",
    ] {
        assert!(rendered.iter().any(|done| done == name), "{name}");
    }
}
