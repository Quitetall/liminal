//! `lim compile` end to end: each example file goes through its dialect to
//! every output.

use camino::Utf8PathBuf;
use liminal_cli::{CompileTarget, compile_file};
use liminal_dialect::Problem;

fn example(name: &str) -> Utf8PathBuf {
    Utf8PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

/// Problems as `lim` prints them.
fn said(problems: &[Problem]) -> Vec<String> {
    problems.iter().map(ToString::to_string).collect()
}

fn text(name: &str, target: CompileTarget) -> String {
    let compiled = compile_file(&example(name), target, None).expect("example compiles");
    assert!(
        compiled.diagnostics.is_empty(),
        "{name}: {:?}",
        compiled.diagnostics
    );
    String::from_utf8(compiled.output).expect("output is UTF-8")
}

#[test]
fn the_extension_picks_the_dialect() {
    let dialect = |name, chosen| {
        compile_file(&example(name), CompileTarget::Tree, chosen)
            .unwrap()
            .dialect
    };
    // Markdown is GitHub Flavored unless strict CommonMark is asked for.
    assert_eq!(dialect("commonmark/hello.md", None), "gfm@0.29");
    assert_eq!(
        dialect("commonmark/hello.md", Some("commonmark")),
        "commonmark@0.31.2"
    );
    assert_eq!(dialect("chess/opera.pgn", None), "chess.pgn@1");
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
    assert_eq!(
        html.matches("<table class=\"chess-board\" role=\"img\"")
            .count(),
        2
    );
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
    let Ok(receipts) = run_directly(&positions.requests, "stockfish", None) else {
        eprintln!("skipped: no `stockfish` on PATH");
        return;
    };
    let again = run_directly(&positions.requests, "stockfish", None).unwrap();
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
    assert!(
        compiled.diagnostics.is_empty(),
        "{:?}",
        compiled.diagnostics
    );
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
        .match_indices("<table class=\"chess-board\" role=\"img\"")
        .nth(1)
        .unwrap()
        .0;
    assert!(html.find(shown[0]).unwrap() > second_board);
    assert_eq!(
        said(&compiled.diagnostics),
        [
            format!("{positions}: warning[L0601]: requests with no receipt yet: 1"),
            format!(
                "{positions}: warning[L0603]: receipts for work this file no longer asks for: 1"
            ),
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

/// `html` without the output `lim compile` shows under code blocks marked
/// `run`, which it reads from the workspace's kept output.
fn without_kept_output(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find("<div class=\"liminal-run") {
        out.push_str(&rest[..at]);
        let end = rest[at..]
            .find("</div>\n")
            .map_or(rest.len(), |end| at + end + "</div>\n".len());
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Every example whose dialect has a schema renders from the graph with no
/// kind left unrendered, and `lim compile --to html` writes exactly that
/// HTML, with the kept output of blocks marked `run` added.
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
        let compiled = text(&name, CompileTarget::Html);
        if name == "notes/snippets/scripts.md" {
            assert!(
                compiled.contains(
                    "</code></pre>\n<div class=\"liminal-run\">\n\
                     <pre class=\"liminal-run-stdout\"><samp>2025 2\n2026 2\n</samp></pre>\n</div>\n<p>"
                ),
                "{compiled}"
            );
        }
        assert_eq!(page.html, without_kept_output(&compiled), "{name}");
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

/// `lim ARGS`, run in `dir`.
fn lim_in(dir: &std::path::Path, args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

fn stderr(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A fresh scratch directory holding `files`.
fn scratch(name: &str, files: &[(&str, &[u8])]) -> std::path::PathBuf {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (file, bytes) in files {
        std::fs::write(dir.join(file), bytes).unwrap();
    }
    dir
}

/// A file that was not read exactly as written has no canonical form: the
/// diagnostics are listed, nothing is written, and the exit status is 2,
/// as for a refused conversion. So is a file whose emitter cannot write
/// what was read.
#[test]
fn canonical_output_is_refused_when_reading_lost_something() {
    let deep = "[".repeat(130) + "1" + &"]".repeat(130) + "\n";
    let dir = scratch(
        "canonical-read-loss",
        &[
            ("d.json", deep.as_bytes()),
            (
                "deep.org",
                b"* L1\n****** L6\n******* L7\n******** L8 child of L7\n",
            ),
            ("q.md", (">".repeat(130) + " x\n").as_bytes()),
            ("a.org", b"a ~e\n+f~ g\n"),
        ],
    );
    for (file, says) in [
        ("d.json", "nesting deeper than 128 levels is read as text"),
        (
            "deep.org",
            "a heading deeper than level 6 is read as level 6",
        ),
        ("q.md", "nesting deeper than 128 levels is read as text"),
        ("a.org", "Org cannot write this code span"),
    ] {
        let output = lim_in(&dir, &["compile", file, "--to", "canonical"]);
        assert_eq!(output.status.code(), Some(3), "{file}: {}", stderr(&output));
        assert!(output.stdout.is_empty(), "{file}");
        assert!(
            stderr(&output).contains(says),
            "{file}: {}",
            stderr(&output)
        );
        assert!(
            stderr(&output).contains(&format!("{file}: error[L0504]: no canonical form")),
            "{file}: {}",
            stderr(&output)
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The words a POSIX shell reads in `command`: split at spaces, with
/// single quotes around a word's spaces and `\'` for a quote.
fn shell_words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            '\\' if !quoted => word.get_or_insert_default().extend(chars.next()),
            ' ' if !quoted => words.extend(word.take()),
            _ => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

/// The help of a canonical form refused for loss gives a `lim convert`
/// command that runs as written: with the file, in single quotes if its
/// name is not plain, and with `--dialect` when the file's name would not
/// choose the dialect it was read as.
#[test]
fn the_help_of_a_lossy_refusal_runs() {
    let org = b"a ~e\n+f~ g\n";
    let dir = scratch(
        "canonical-lossy-help",
        &[
            ("a.org", org),
            ("a.txt", org),
            ("my notes.org", org),
            ("don't.org", org),
            ("-x.org", org),
        ],
    );
    // The arguments, the path as the help writes it, and as a shell reads
    // it back.
    for (args, quoted, word) in [
        (
            &["compile", "a.org", "--to", "canonical"][..],
            "a.org",
            "a.org",
        ),
        (
            &["compile", "a.txt", "--dialect", "org", "--to", "canonical"],
            "a.txt",
            "a.txt",
        ),
        (
            &["compile", "my notes.org", "--to", "canonical"],
            "'my notes.org'",
            "my notes.org",
        ),
        (
            &["compile", "don't.org", "--to", "canonical"],
            r"'don'\''t.org'",
            "don't.org",
        ),
        (
            &["compile", "--to", "canonical", "--", "-x.org"],
            "./-x.org",
            "./-x.org",
        ),
    ] {
        let output = lim_in(&dir, args);
        assert_eq!(
            output.status.code(),
            Some(3),
            "{args:?}: {}",
            stderr(&output)
        );
        let said = stderr(&output);
        let command = said
            .lines()
            .find_map(|line| line.strip_prefix("  help: `"))
            .and_then(|help| help.split_once('`'))
            .map_or_else(|| panic!("{args:?}: {said}"), |(command, _)| command);
        assert!(
            command.starts_with(&format!("lim convert {quoted} ")),
            "{command}"
        );
        let words = shell_words(command);
        assert_eq!(words[2], word, "{command}");
        let words: Vec<&str> = words.iter().skip(1).map(String::as_str).collect();
        let converted = lim_in(&dir, &words);
        assert_eq!(
            converted.status.code(),
            Some(0),
            "{command}: {}",
            stderr(&converted)
        );
        assert!(!converted.stdout.is_empty(), "{command}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// One leading byte order mark is not part of the text, in every dialect.
#[test]
fn a_byte_order_mark_is_not_part_of_the_text() {
    let start = b"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1\n";
    let with_bom = |bytes: &[u8]| [&b"\xef\xbb\xbf"[..], bytes].concat();
    let dir = scratch(
        "compile-bom",
        &[
            ("bom.md", &with_bom(b"# Hello\n")),
            ("bom.org", &with_bom(b"* TODO Heading :tag:\nbody\n")),
            ("bom.fen", &with_bom(start)),
            ("plain.fen", start),
        ],
    );
    let compile = |args: &[&str]| {
        let output = lim_in(&dir, args);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{args:?}: {}",
            stderr(&output)
        );
        assert!(output.stderr.is_empty(), "{args:?}: {}", stderr(&output));
        String::from_utf8(output.stdout).unwrap()
    };
    assert_eq!(compile(&["compile", "bom.md"]), "<h1>Hello</h1>\n");
    assert!(compile(&["compile", "bom.org"]).starts_with("<h1>"));
    assert!(!compile(&["compile", "bom.md", "--to", "canonical"]).contains('\u{FEFF}'));
    let tree = compile(&["compile", "bom.fen", "--to", "tree"]);
    assert!(tree.contains("legal=true"), "{tree}");
    assert_eq!(
        compile(&["effects", "requests", "bom.fen"]),
        compile(&["effects", "requests", "plain.fen"])
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A byte order mark is skipped, not removed: source byte ranges are
/// offsets into the file, and the graph's content hash is the file's.
#[test]
fn ranges_and_hashes_with_a_byte_order_mark_are_those_of_the_file() {
    let samples: [(&str, &[u8]); 7] = [
        ("a.md", b"# Hello\n\nworld *x*\n"),
        ("a.org", b"* TODO H :t:\nbody ~c~\n"),
        ("a.csv", b"a,b\n1,2\n3\n"),
        ("a.json", b"{\"a\": [1, 2]}\n"),
        (
            "a.fen",
            b"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1\nnot a position\n",
        ),
        ("a.pgn", b"[Event \"x\"]\n\n1. e4 e5 *\n"),
        ("a.txt", b"one\n\ntwo\n"),
    ];
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for (name, bytes) in samples {
        files.push((name.to_owned(), bytes.to_vec()));
        files.push((
            format!("bom-{name}"),
            [&b"\xef\xbb\xbf"[..], bytes].concat(),
        ));
    }
    let borrowed: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    let dir = scratch("compile-bom-ranges", &borrowed);
    let run = |args: &[&str]| {
        let output = lim_in(&dir, args);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{args:?}: {}",
            stderr(&output)
        );
        let diagnostics = stderr(&output).replace("bom-", "");
        (String::from_utf8(output.stdout).unwrap(), diagnostics)
    };
    // Each `start..end` in a tree line.
    let ranges = |tree: &str| -> Vec<(usize, usize)> {
        tree.split_whitespace()
            .filter_map(|word| word.split_once(".."))
            .filter_map(|(start, end)| Some((start.parse().ok()?, end.parse().ok()?)))
            .collect()
    };
    for (name, _) in samples {
        let bom = format!("bom-{name}");
        let (plain_tree, plain_diagnostics) = run(&["compile", name, "--to", "tree"]);
        let (bom_tree, bom_diagnostics) = run(&["compile", &bom, "--to", "tree"]);
        assert_eq!(
            bom_diagnostics, plain_diagnostics,
            "{name}: same lines and columns"
        );
        let (plain, shifted) = (ranges(&plain_tree), ranges(&bom_tree));
        assert!(!plain.is_empty(), "{name}: {plain_tree}");
        assert_eq!(
            plain.len(),
            shifted.len(),
            "{name}:\n{plain_tree}\n{bom_tree}"
        );
        for (&(start, end), &(bom_start, bom_end)) in plain.iter().zip(&shifted) {
            assert_eq!(bom_end, end + 3, "{name}:\n{bom_tree}");
            assert!(
                bom_start == start + 3 || (start == 0 && bom_start == 0),
                "{name}: {start}..{end} became {bom_start}..{bom_end}\n{bom_tree}"
            );
        }
        assert_eq!(
            run(&["compile", &bom]).0,
            run(&["compile", name]).0,
            "{name}"
        );
        let bytes = std::fs::read(dir.join(&bom)).unwrap();
        let hash = liminal_id::ContentHash::of(&bytes).to_hex();
        let graph = run(&["compile", &bom, "--to", "graph"]).0;
        assert!(
            graph.contains(&format!("\"content_hash\": \"{hash}\"")),
            "{name}: the graph's content hash is the file's"
        );
    }
    let (pgn, _) = run(&["compile", "bom-a.pgn", "--to", "tree"]);
    assert!(
        pgn.starts_with("chess.game 3..26\n  chess.tag 3..14 "),
        "{pgn}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A U+FEFF that is text, not a byte order mark, survives canonical: when
/// the written text would start with it, a byte order mark goes first, so
/// the file reads back as the same text.
#[test]
fn a_leading_feff_that_is_text_is_kept_by_canonical() {
    let bom = "\u{feff}";
    let samples = [
        ("a.md", "x\n\ny\n"),
        ("a.org", "x\n\ny\n"),
        ("a.txt", "x\n\ny\n"),
        ("a.csv", "name,age\nx,1\n"),
    ];
    let files: Vec<(String, Vec<u8>)> = samples
        .iter()
        .map(|(name, text)| {
            (
                format!("in-{name}"),
                format!("{bom}{bom}{text}").into_bytes(),
            )
        })
        .collect();
    let borrowed: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    let dir = scratch("compile-feff-text", &borrowed);
    let run = |args: &[&str]| {
        let output = lim_in(&dir, args);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{args:?}: {}",
            stderr(&output)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    for (name, _) in samples {
        let input = format!("in-{name}");
        let canonical = run(&["compile", &input, "--to", "canonical"]);
        assert!(
            canonical.starts_with(&format!("{bom}{bom}")),
            "{name}: {canonical:?}"
        );
        std::fs::write(dir.join(name), &canonical).unwrap();
        assert_eq!(
            run(&["compile", name, "--to", "canonical"]),
            canonical,
            "{name}: canonical reads back as itself"
        );
        let tree = run(&["compile", name, "--to", "tree"]);
        assert!(
            tree.contains("\"\\u{feff}"),
            "{name}: the U+FEFF is text\n{tree}"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A file that is not UTF-8 is refused with where, or with what it is.
#[test]
fn a_file_that_is_not_utf8_is_refused_plainly() {
    let dir = scratch(
        "compile-not-utf8",
        &[
            ("u.json", b"\xff\xfe[\x001\x00]\x00"),
            ("b.json", b"\xfe\xff\x00[\x001\x00]"),
            ("l.md", b"caf\xe9\n"),
            ("a.md", b"# Title\n\nline two \xff here\n"),
        ],
    );
    for (file, message) in [
        (
            "u.json",
            "u.json is UTF-16; lim reads UTF-8 only, re-encode it\n",
        ),
        (
            "b.json",
            "b.json is UTF-16; lim reads UTF-8 only, re-encode it\n",
        ),
        (
            "l.md",
            "l.md:1:4: not UTF-8 (byte 0xE9); lim reads UTF-8 only\n",
        ),
        (
            "a.md",
            "a.md:3:10: not UTF-8 (byte 0xFF); lim reads UTF-8 only\n",
        ),
    ] {
        for args in [
            &["compile", file][..],
            &["convert", file, "--to", "text"],
            &["effects", "requests", file],
        ] {
            let output = lim_in(&dir, args);
            assert_eq!(output.status.code(), Some(1), "{args:?}");
            assert!(output.stdout.is_empty(), "{args:?}");
            assert_eq!(stderr(&output), message, "{args:?}");
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Finding 53: what a guest dialect finds wrong in an embedded region is
/// reported at the host file's line and column, by every output and by
/// `lim convert`. The host carries the region's text as written, so a
/// guest's diagnostic does not refuse the host's canonical form.
#[test]
fn diagnostics_of_an_embedded_region_are_reported_in_the_host() {
    let game = "1. e4 e5 2. Ke3 *\n";
    let org = format!("* Game\n#+BEGIN_SRC pgn\n{game}#+END_SRC\n");
    let md = format!("# Game\n\n```pgn\n{game}```\n");
    let dir = scratch(
        "embedded-diagnostics",
        &[
            ("g.org", org.as_bytes()),
            ("g.md", md.as_bytes()),
            ("g.pgn", game.as_bytes()),
        ],
    );
    let illegal = "`Ke3` is not legal in this position; \
                   the moves after it in this line are not checked\n";
    for (file, at) in [("g.org", "g.org:3:13"), ("g.md", "g.md:4:13")] {
        for target in ["html", "tree", "hir", "graph", "canonical"] {
            let output = lim_in(&dir, &["compile", file, "--to", target]);
            assert_eq!(output.status.code(), Some(0), "{file} {target}");
            assert!(!output.stdout.is_empty(), "{file} {target}");
            assert_eq!(
                stderr(&output),
                format!("{at}: error[L0110]: {illegal}"),
                "{file} {target}"
            );
        }
        for to in ["org", "commonmark"] {
            let output = lim_in(&dir, &["convert", file, "--to", to]);
            assert_eq!(output.status.code(), Some(0), "{file} {to}");
            assert_eq!(
                stderr(&output),
                format!("{at}: error[L0110]: {illegal}"),
                "{file} {to}"
            );
        }
    }
    let output = lim_in(&dir, &["compile", "g.pgn"]);
    assert_eq!(
        stderr(&output),
        format!("g.pgn:1:13: error[L0110]: {illegal}")
    );
    let output = lim_in(&dir, &["compile", "g.pgn", "--to", "canonical"]);
    assert_eq!(
        output.status.code(),
        Some(3),
        "the guest's own file is refused"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Two receipts that answer one request differently: the first is used, and
/// the file says that the other is not. A repeat of the same receipt is
/// nothing to report.
#[test]
fn a_second_receipt_for_a_request_is_reported() {
    use liminal_cli::{BuildOptions, Markdown, build_site, compile_file_with, requests_for};
    let dir = Utf8PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("conflicting-receipts");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let start = dir.join("src").join("start.fen");
    std::fs::write(
        &start,
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1\n",
    )
    .unwrap();
    let id = requests_for(&start, None).unwrap().requests[0].id.clone();
    let receipt = |engine: &str, cp: i64, best: &str| {
        serde_json::json!({
            "request": id, "status": "ok", "runner": engine,
            "output": {"score": {"cp": cp}, "pov": "side-to-move", "depth": 1,
                       "best": best, "pv": [best], "engine": engine},
        })
    };
    let (a, b) = (receipt("A", 10, "e2e4"), receipt("B", 20, "d2d4"));
    let file = dir.join("receipts.json");
    for (receipts, conflicts) in [(vec![a.clone(), b], true), (vec![a.clone(), a], false)] {
        let receipts = serde_json::json!({"version": 1, "receipts": receipts});
        std::fs::write(&file, receipts.to_string()).unwrap();
        let expected: Vec<String> = conflicts
            .then(|| {
                format!(
                    "{start}: warning[L0604]: receipts not used, because an earlier one answers \
                     the same request differently: 1"
                )
            })
            .into_iter()
            .collect();
        for target in [CompileTarget::Html, CompileTarget::Graph] {
            let compiled = compile_file_with(&start, target, None, Some(&file)).unwrap();
            assert_eq!(said(&compiled.diagnostics), expected, "{target:?}");
        }
        let built = build_site(&BuildOptions {
            styles: Vec::new(),
            default_style: true,
            root: dir.join("src"),
            out: dir.join("site"),
            graph: false,
            receipts: Some(file.clone()),
            markdown: Markdown::CommonMark,
            exclude: Vec::new(),
            config: liminal_cli::Config::default(),
        })
        .unwrap();
        assert_eq!(said(&built.diagnostics), expected);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
