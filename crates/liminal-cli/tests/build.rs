//! `lim build` end to end: `examples/site` becomes one graph and a site of
//! linked pages, the same bytes every time.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cir::view::GraphView;
use liminal_cir::workspace::{DebugGraphV2, validate_debug_graph_v2};
use liminal_cir::{document_node_id, shared_node_id};
use liminal_cli::{BuildOptions, Built, build_site};
use liminal_hir::reserved;
use liminal_id::SourceId;

/// The position after 17. Rd8#, as a position key.
const MATE: &str = "1n1Rkb1r/p4ppp/4q3/4p1B1/4P3/8/PPP2PPP/2K5 b k -";

fn repo() -> PathBuf {
    std::fs::canonicalize(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap()
}

fn site_root() -> Utf8PathBuf {
    Utf8PathBuf::from_path_buf(repo().join("examples/site")).unwrap()
}

/// A fresh, empty scratch directory for one test.
fn scratch(name: &str) -> Utf8PathBuf {
    let dir = Utf8PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("build-tests")
        .join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn build(root: &Utf8Path, out: &Utf8Path) -> Built {
    build_site(&BuildOptions {
        root: root.to_owned(),
        out: out.to_owned(),
        receipts: None,
    })
    .unwrap()
}

fn read(out: &Utf8Path, file: &str) -> String {
    std::fs::read_to_string(out.join(file)).unwrap_or_else(|error| panic!("{file}: {error}"))
}

/// Every file under `dir`, by relative path, with its bytes.
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(next) = stack.pop() {
        for entry in std::fs::read_dir(&next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let name = path.strip_prefix(dir).unwrap().to_str().unwrap().to_owned();
                files.insert(name, std::fs::read(&path).unwrap());
            }
        }
    }
    files
}

#[test]
fn the_mate_position_is_one_node_in_three_documents() {
    let out = scratch("mate");
    let built = build(&site_root(), &out);
    let view = GraphView::new(&built.graph).unwrap();
    let spelling = format!("chess.position:{MATE}");
    let same: Vec<_> = view
        .nodes()
        .filter(|node| node.str_attr("id") == Some(spelling.as_str()))
        .collect();
    assert_eq!(same.len(), 1);
    let position = view.node(shared_node_id(&spelling)).unwrap();
    assert!(position.is("chess.position"));
    assert!(position.is_shared());
    let parents: Vec<&str> = position
        .parents()
        .map(|parent| {
            assert!(parent.is(reserved::DOCUMENT));
            parent.str_attr(reserved::PATH).unwrap()
        })
        .collect();
    assert_eq!(
        parents,
        ["games/opera.pgn", "notes/opening.md", "positions/mate.fen"]
    );
    assert_eq!(view.documents().len(), 5);
}

#[test]
fn each_local_link_is_a_links_to_relation() {
    let out = scratch("links");
    let built = build(&site_root(), &out);
    assert_eq!(built.diagnostics, Vec::<String>::new());
    let view = GraphView::new(&built.graph).unwrap();
    let mut links: Vec<(String, String)> = view
        .relations()
        .filter(|relation| relation.kind() == reserved::LINKS_TO)
        .map(|relation| {
            let source = relation.source();
            assert!(source.is("link"));
            let from = source.document().unwrap().str_attr(reserved::PATH).unwrap();
            let to = relation.target().str_attr(reserved::PATH).unwrap();
            (from.to_owned(), to.to_owned())
        })
        .collect();
    links.sort();
    assert_eq!(
        links,
        [
            ("index.md", "games/opera.pgn"),
            ("index.md", "notes/opening.md"),
            ("index.md", "positions/mate.fen"),
            ("notes/opening.md", "index.md"),
            ("notes/opening.md", "positions/mate.fen"),
        ]
        .map(|(a, b)| (a.to_owned(), b.to_owned()))
    );
    let index = view
        .node(document_node_id(SourceId::from_name("index.md")))
        .unwrap();
    assert_eq!(index.incoming(reserved::LINKS_TO).count(), 1);
}

#[test]
fn pages_link_to_pages_and_back() {
    let out = scratch("pages");
    let built = build(&site_root(), &out);
    let pages: Vec<&str> = built.pages.iter().map(|p| p.as_str()).collect();
    assert_eq!(
        pages,
        [
            "games/opera.html",
            "index.html",
            "notes/opening.html",
            "positions/mate.html",
            "readme.html",
        ]
    );
    assert!(built.assets.is_empty());

    let index = read(&out, "index.html");
    assert!(index.contains("<title>A small chess site</title>"));
    assert!(index.contains("<a href=\"notes/opening.html\">Notes on the opening</a> follow"));
    assert!(index.contains("<a href=\"games/opera.html\">The game score</a>"));
    assert!(index.contains("<a href=\"positions/mate.html\">The final position</a>"));
    assert!(!index.contains(".md\""));
    assert!(index.contains(
        "<nav class=\"liminal-backlinks\">\n<h2>Linked from</h2>\n<ul>\n\
         <li><a href=\"notes/opening.html\">Notes on the opening</a></li>\n</ul>\n</nav>"
    ));

    let opening = read(&out, "notes/opening.html");
    assert!(opening.contains("<a href=\"../index.html\">Index</a></nav>"));
    assert!(opening.contains("<a href=\"../positions/mate.html#board\">position page</a>"));
    assert!(opening.contains("<a href=\"../index.html\">index</a>"));
    assert!(!opening.contains(".md\""));
    assert!(!opening.contains(".fen#"));
    assert!(opening.contains(
        "<nav class=\"liminal-backlinks\">\n<h2>Linked from</h2>\n<ul>\n\
         <li><a href=\"../index.html\">A small chess site</a></li>\n</ul>\n</nav>"
    ));
    assert!(opening.contains("<table class=\"chess-board\">"));

    let mate = read(&out, "positions/mate.html");
    assert!(mate.contains("<a href=\"../index.html\">A small chess site</a>"));
    assert!(mate.contains("<a href=\"../notes/opening.html\">Notes on the opening</a>"));
    assert!(mate.contains(&format!(
        "<section class=\"liminal-shared\">\n<h2>Shared with other pages</h2>\n<ul>\n\
         <li><code>chess.position:{MATE}</code>: \
         <a href=\"../games/opera.html\">games/opera.pgn</a>, \
         <a href=\"../notes/opening.html\">Notes on the opening</a></li>\n</ul>\n</section>"
    )));
}

#[test]
fn the_index_lists_every_page_and_the_shared_position() {
    let out = scratch("index");
    build(&site_root(), &out);
    let index = read(&out, "index.html");
    for (href, path, dialect) in [
        ("games/opera.html", "games/opera.pgn", "chess.pgn@1"),
        ("index.html", "index.md", "commonmark@0.31.2"),
        (
            "notes/opening.html",
            "notes/opening.md",
            "commonmark@0.31.2",
        ),
        ("positions/mate.html", "positions/mate.fen", "chess.fen@1"),
        ("readme.html", "readme.txt", "text@1"),
    ] {
        assert!(
            index.contains(&format!(
                "<tr><td><a href=\"{href}\">{path}</a></td><td>{dialect}</td>"
            )),
            "{path}"
        );
    }
    assert!(index.contains("<h2>Shared across files</h2>"));
    assert!(index.contains(&format!(
        "<li><code>chess.position:{MATE}</code>: \
         <a href=\"games/opera.html\">games/opera.pgn</a>, \
         <a href=\"notes/opening.html\">Notes on the opening</a>, \
         <a href=\"positions/mate.html\">positions/mate.fen</a></li>"
    )));
}

#[test]
fn graph_json_is_a_valid_v2_graph() {
    let out = scratch("graph");
    let built = build(&site_root(), &out);
    let graph: DebugGraphV2 = serde_json::from_str(&read(&out, "graph.json")).unwrap();
    assert_eq!(validate_debug_graph_v2(&graph), Ok(()));
    assert_eq!(graph.schema_version, 2);
    assert_eq!(graph.sources.len(), 5);
    assert_eq!(graph.nodes, built.graph.nodes);
    assert_eq!(graph.relations, built.graph.relations);
    assert_eq!(graph.basis, built.graph.basis);
}

#[test]
fn a_broken_local_link_is_a_diagnostic() {
    let root = scratch("broken-src");
    std::fs::write(
        root.join("a.md"),
        "# A\n\nSee [b](b.md), [gone](gone.md#x), [up](../../up.md) and [web](https://example.com/).\n",
    )
    .unwrap();
    std::fs::write(root.join("b.md"), "# B\n").unwrap();
    let out = scratch("broken-out");
    let built = build(&root, &out);
    assert_eq!(
        built.diagnostics,
        [
            format!("{}:3:16: broken local link to gone.md#x", root.join("a.md")),
            format!(
                "{}:3:35: broken local link to ../../up.md",
                root.join("a.md")
            ),
        ]
    );
    let a = read(&out, "a.html");
    assert!(a.contains("<a href=\"b.html\">b</a>"));
    assert!(a.contains("<a href=\"gone.md#x\">gone</a>"));
    assert!(a.contains("<a href=\"https://example.com/\">web</a>"));
}

/// A page saved with a byte order mark reads as one saved without: its
/// heading is a heading and titles the page, and link positions do not
/// count the mark as a column.
#[test]
fn a_byte_order_mark_is_not_part_of_a_page() {
    let root = scratch("bom-src");
    std::fs::write(root.join("index.md"), "\u{feff}# Hello\n\n[x](gone.md)\n").unwrap();
    let out = scratch("bom-out");
    let built = build(&root, &out);
    assert_eq!(
        built.diagnostics,
        [format!(
            "{}:3:1: broken local link to gone.md",
            root.join("index.md")
        )]
    );
    let index = read(&out, "index.html");
    assert!(index.contains("<title>Hello</title>"), "{index}");
    assert!(index.contains("<h1>Hello</h1>"), "{index}");
    assert!(!index.contains('\u{feff}'), "{index}");
}

/// Run `lim build DIR --out OUT` in `cwd`.
fn lim_build(cwd: &Path, dir: &str, out: &str) {
    let output = Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(cwd)
        .args(["build", dir, "--out", out])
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
}

#[test]
fn builds_are_byte_identical_across_runs_and_spellings() {
    let first = scratch("same-1");
    let second = scratch("same-2");
    let third = scratch("same-3");
    let repo = repo();
    lim_build(&repo, "examples/site", first.as_str());
    lim_build(&repo, "./examples/site", second.as_str());
    let elsewhere = scratch("same-cwd");
    let absolute = repo.join("examples/site");
    lim_build(
        elsewhere.as_std_path(),
        absolute.to_str().unwrap(),
        third.as_str(),
    );
    let one = tree(first.as_std_path());
    assert!(one.contains_key(".liminal-site"));
    assert!(one.contains_key("graph.json"));
    assert_eq!(one.len(), 7);
    assert_eq!(one, tree(second.as_std_path()));
    assert_eq!(one, tree(third.as_std_path()));
}

#[test]
fn an_unmarked_directory_with_files_is_not_written_into() {
    let out = scratch("unmarked");
    std::fs::write(out.join("keep.txt"), "mine\n").unwrap();
    let error = build_site(&BuildOptions {
        root: site_root(),
        out: out.clone(),
        receipts: None,
    })
    .unwrap_err();
    assert!(error.to_string().contains("refusing to write"), "{error}");
    assert_eq!(read(&out, "keep.txt"), "mine\n");

    let marked = scratch("marked");
    build(&site_root(), &marked);
    std::fs::write(marked.join("stale.html"), "old\n").unwrap();
    build(&site_root(), &marked);
    assert!(!marked.join("stale.html").exists());
    assert!(marked.join("index.html").exists());
}

#[test]
fn assets_hidden_files_and_the_output_inside_the_root() {
    let root = scratch("assets");
    std::fs::write(root.join("a.md"), "# A\n\n![logo](img/logo.bin)\n").unwrap();
    std::fs::create_dir_all(root.join("img")).unwrap();
    std::fs::write(root.join("img/logo.bin"), [0xff, 0x00, 0xfe]).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join(".git/HEAD"), "ref\n").unwrap();
    std::fs::create_dir_all(root.join("target")).unwrap();
    std::fs::write(root.join("target/x.md"), "# X\n").unwrap();
    std::fs::write(root.join("notes.xyz"), "plain\n").unwrap();
    let out = root.join("site");
    let built = build(&root, &out);
    let pages: Vec<&str> = built.pages.iter().map(|p| p.as_str()).collect();
    assert_eq!(pages, ["a.html", "notes.html"]);
    let assets: Vec<&str> = built.assets.iter().map(|p| p.as_str()).collect();
    assert_eq!(assets, ["img/logo.bin"]);
    assert_eq!(
        built.diagnostics,
        [format!(
            "{}: no dialect claims this file; read as text@1",
            root.join("notes.xyz")
        )]
    );
    assert_eq!(
        std::fs::read(out.join("img/logo.bin")).unwrap(),
        [0xff, 0x00, 0xfe]
    );
    // A second build into the output inside the root does not read it.
    let again = build(&root, &out);
    assert_eq!(again.pages, built.pages);
    assert!(
        build_site(&BuildOptions {
            root: root.clone(),
            out: root.clone(),
            receipts: None,
        })
        .is_err()
    );
}
