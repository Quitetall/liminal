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
    let dialect = |name| compile_file(&example(name), CompileTarget::Tree, None).unwrap().dialect;
    assert_eq!(dialect("commonmark/hello.md"), "commonmark@0.31.2");
    assert_eq!(dialect("chess/opera.pgn"), "chess.pgn@1");
}

#[test]
fn every_example_reaches_the_graph() {
    for name in ["commonmark/hello.md", "mixed/chess-note.md", "chess/opera.pgn"] {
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
    let compiled = compile_file(&example("chess/opera.pgn"), CompileTarget::Html, Some("commonmark"))
        .expect("PGN text is also valid CommonMark");
    assert_eq!(compiled.dialect, "commonmark@0.31.2");
    let error = compile_file(&example("chess/opera.pgn"), CompileTarget::Html, Some("nope"));
    assert!(error.is_err());
}

#[test]
fn canonical_output_is_refused_where_the_dialect_has_none() {
    assert!(compile_file(&example("commonmark/hello.md"), CompileTarget::Canonical, None).is_err());
    assert!(text("chess/opera.pgn", CompileTarget::Canonical).contains("17. Rd8# 1-0"));
}
