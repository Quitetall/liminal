//! `lim compile` is deterministic: the same file gives the same bytes
//! across runs and path spellings, ids of non-shared nodes are the ones the
//! binary at 6641d1f2 gave, and HTML is unchanged from that binary.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

use camino::Utf8PathBuf;
use liminal_cli::{CompileTarget, compile_file};

fn root() -> PathBuf {
    std::fs::canonicalize(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap()
}

fn golden(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// `lim compile FILE --to graph`, run from the repository root.
fn graph(file: &str) -> Vec<u8> {
    let output = Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(root())
        .args(["compile", file, "--to", "graph"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

#[test]
fn the_graph_is_the_same_across_runs_and_spellings() {
    let first = graph("examples/mixed/chess-note.md");
    assert_eq!(first, graph("examples/mixed/chess-note.md"));
    assert_eq!(first, graph("./examples/mixed/chess-note.md"));
    let absolute = root().join("examples/mixed/chess-note.md");
    assert_eq!(first, graph(absolute.to_str().unwrap()));
}

/// Node and relation ids as listed in `golden/ids/<name>.ids.txt`.
fn golden_ids(name: &str) -> (BTreeSet<String>, BTreeSet<String>, usize) {
    let (mut nodes, mut relations, mut shared) = (BTreeSet::new(), BTreeSet::new(), 0);
    for line in golden(&format!("ids/{name}.ids.txt")).lines() {
        let fields: Vec<&str> = line.split(' ').collect();
        match fields[..] {
            ["node", _, _, "shared"] => shared += 1,
            ["node", id, _] => {
                nodes.insert(id.to_owned());
            }
            ["relation", id] => {
                relations.insert(id.to_owned());
            }
            _ => panic!("bad golden line {line:?}"),
        }
    }
    (nodes, relations, shared)
}

#[test]
fn ids_of_non_shared_nodes_equal_the_goldens() {
    for (path, name) in [
        ("examples/commonmark/hello.md", "hello.md"),
        ("examples/mixed/chess-note.md", "chess-note.md"),
    ] {
        let json: serde_json::Value = serde_json::from_slice(&graph(path)).unwrap();
        let (nodes, relations, shared) = golden_ids(name);
        let mut seen_nodes = BTreeSet::new();
        let mut seen_shared = 0;
        for node in json["nodes"].as_array().unwrap() {
            let id = node["id"].as_str().unwrap().to_owned();
            let payload: serde_json::Value =
                serde_json::from_str(node["payload"]["text"].as_str().unwrap()).unwrap();
            if payload["attributes"]["liminal.shared"]["bool"] == true {
                let spelling = payload["attributes"]["id"]["string"].as_str().unwrap();
                assert_eq!(
                    id,
                    liminal_cir::shared_node_id(spelling).as_uuid().to_string()
                );
                seen_shared += 1;
            } else {
                seen_nodes.insert(id);
            }
        }
        assert_eq!(seen_nodes, nodes, "{name}");
        assert_eq!(seen_shared, shared, "{name}");
        let seen_relations: BTreeSet<String> = json["relations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|relation| relation["id"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(seen_relations, relations, "{name}");
    }
}

#[test]
fn html_equals_the_goldens() {
    let examples = root().join("examples");
    // The two site examples and the paper are newer than the goldens; CI
    // checks them with `lim check --strict` instead.
    let skip = ["notes", "docs-site", "paper"].map(|name| examples.join(name));
    let mut stack = vec![examples.clone()];
    let mut seen = 0;
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                if !skip.contains(&path) {
                    stack.push(path);
                }
                continue;
            }
            let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !matches!(extension, "md" | "pgn" | "fen") {
                continue;
            }
            let relative = path.strip_prefix(&examples).unwrap().to_str().unwrap();
            let file = Utf8PathBuf::from_path_buf(path.clone()).unwrap();
            let compiled = compile_file(&file, CompileTarget::Html, None).unwrap();
            let html = String::from_utf8(compiled.output).unwrap();
            assert_eq!(html, golden(&format!("{relative}.html")), "{relative}");
            seen += 1;
        }
    }
    assert!(seen >= 4, "{seen}");
}

#[test]
fn a_file_no_dialect_claims_is_read_as_text() {
    let file = Utf8PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("unclaimed.xyz");
    std::fs::write(&file, "a\nb\n").unwrap();
    let compiled = compile_file(&file, CompileTarget::Html, None).unwrap();
    assert_eq!(compiled.dialect, "text@1");
    assert_eq!(
        compiled.diagnostics[0].to_string(),
        format!("{file}: warning[L0001]: no dialect claims this file; read as text@1")
    );
    assert_eq!(compiled.diagnostics.len(), 1);
}
