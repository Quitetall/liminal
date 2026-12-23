//! `lim build` end to end: `examples/site` becomes one graph and a site of
//! linked pages, the same bytes every time. Headings get GitHub's ids, and
//! with `--markdown gfm` Markdown files are read as GFM, whose front matter
//! titles its page.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cir::view::GraphView;
use liminal_cir::workspace::{DebugGraphV2, validate_debug_graph_v2};
use liminal_cir::{document_node_id, shared_node_id};
use liminal_cli::{BuildOptions, Built, Markdown, build_site};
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
    build_with(root, out, Markdown::CommonMark)
}

fn options(root: &Utf8Path, out: &Utf8Path) -> BuildOptions {
    BuildOptions {
        styles: Vec::new(),
        default_style: true,
        root: root.to_owned(),
        out: out.to_owned(),
        graph: false,
        receipts: None,
        markdown: Markdown::CommonMark,
        exclude: Vec::new(),
        config: liminal_cli::Config::default(),
    }
}

fn build_with(root: &Utf8Path, out: &Utf8Path, markdown: Markdown) -> Built {
    build_site(&BuildOptions {
        markdown,
        ..options(root, out)
    })
    .unwrap()
}

/// The problems found, as `lim` prints them.
fn said(built: &Built) -> Vec<String> {
    built.diagnostics.iter().map(ToString::to_string).collect()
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
                // `/`-separated on every system.
                let name = path
                    .strip_prefix(dir)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .replace('\\', "/");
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
    let graph = built.graph().unwrap();
    let view = GraphView::new(&graph).unwrap();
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
    assert_eq!(said(&built), Vec::<String>::new());
    let graph = built.graph().unwrap();
    let view = GraphView::new(&graph).unwrap();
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
    assert_eq!(built.assets, [] as [Utf8PathBuf; 0]);

    let index = read(&out, "index.html");
    assert!(index.contains("<title>A small chess site</title>"));
    assert!(index.contains("<a href=\"notes/opening.html\">Notes on the opening</a> follow"));
    assert!(index.contains("<a href=\"games/opera.html\">The game score</a>"));
    assert!(index.contains("<a href=\"positions/mate.html\">The final position</a>"));
    assert!(!index.contains(".md\""));
    assert!(index.contains(
        "<section class=\"liminal-backlinks\" aria-labelledby=\"liminal-linked-from\">\n\
         <h2 id=\"liminal-linked-from\">Linked from</h2>\n<ul>\n\
         <li><a href=\"notes/opening.html\">Notes on the opening</a></li>\n</ul>\n</section>"
    ));

    let opening = read(&out, "notes/opening.html");
    assert!(opening.contains(
        "<nav class=\"liminal-nav\" aria-label=\"Breadcrumbs\">\n<ol>\n\
         <li><a href=\"../index.html\">Index</a></li>\n<li><a href=\"index.html\">notes</a></li>\n\
         </ol>\n</nav>"
    ));
    assert!(opening.contains("<a href=\"../positions/mate.html\">position page</a>"));
    assert!(opening.contains("<a href=\"../index.html\">index</a>"));
    assert!(!opening.contains(".md\""));
    assert!(!opening.contains(".fen#"));
    assert!(opening.contains(
        "<section class=\"liminal-backlinks\" aria-labelledby=\"liminal-linked-from\">\n\
         <h2 id=\"liminal-linked-from\">Linked from</h2>\n<ul>\n\
         <li><a href=\"../index.html\">A small chess site</a></li>\n</ul>\n</section>"
    ));
    assert!(opening.contains("<table class=\"chess-board\" role=\"img\""));

    // A page of data, without a heading of its own, is headed with its
    // title; a document is not.
    let opera = read(&out, "games/opera.html");
    assert!(opera.contains("<main id=\"liminal-main\">\n<h1>A Night at the Opera</h1>\n"));
    assert!(!opening.contains("<h1>Notes on the opening</h1>\n<div"));
    let mate = read(&out, "positions/mate.html");
    assert!(mate.contains("<a href=\"../index.html\">A small chess site</a>"));
    assert!(mate.contains("<a href=\"../notes/opening.html\">Notes on the opening</a>"));
    assert!(mate.contains(&format!(
        "<section class=\"liminal-shared\" aria-labelledby=\"liminal-shared\">\n\
         <h2 id=\"liminal-shared\">Shared with other pages</h2>\n<ul>\n\
         <li><code>chess.position:{MATE}</code>: \
         <a href=\"../games/opera.html\">A Night at the Opera</a>, \
         <a href=\"../notes/opening.html\">Notes on the opening</a></li>\n</ul>\n</section>"
    )));
}

#[test]
fn the_index_lists_every_page_and_the_shared_position() {
    // The site's own index.md is its index, with nothing added.
    let out = scratch("index");
    build(&site_root(), &out);
    let index = read(&out, "index.html");
    assert!(!index.contains("liminal-index"));
    assert!(!index.contains("chess.pgn@1"));
    // Without one, the site writes an index that lists every page by
    // title, folder by folder, then the nodes shared across files.
    let out = scratch("index-made");
    let built = build_site(&BuildOptions {
        exclude: vec!["index.md".to_owned()],
        ..options(&site_root(), &out)
    })
    .unwrap();
    let said = said(&built);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].ends_with("link to a file left out of the build: ../index.md"));
    let index = read(&out, "index.html");
    assert!(index.contains("<main id=\"liminal-main\">\n<h1>Index</h1>\n"));
    assert!(index.contains(
        "<h2 id=\"pages\">Pages</h2>\n<ul class=\"liminal-list\">\n\
         <li><a href=\"readme.html\">Readme</a></li>\n</ul>\n\
         <h3><a href=\"games/index.html\">games/</a></h3>\n<ul class=\"liminal-list\">\n\
         <li><a href=\"games/opera.html\">A Night at the Opera</a></li>\n</ul>\n\
         <h3><a href=\"notes/index.html\">notes/</a></h3>\n<ul class=\"liminal-list\">\n\
         <li><a href=\"notes/opening.html\">Notes on the opening</a></li>\n</ul>\n"
    ));
    assert!(index.contains("<h2 id=\"shared-across-files\">Shared across files</h2>"));
    assert!(index.contains(&format!(
        "<li><code>chess.position:{MATE}</code>: \
         <a href=\"games/opera.html\">A Night at the Opera</a>, \
         <a href=\"notes/opening.html\">Notes on the opening</a>, \
         <a href=\"positions/mate.html\">Mate</a></li>"
    )));
    let main = index.find("<main").unwrap();
    let end = index.find("</main>").unwrap();
    assert!(main < index.find("Shared across files").unwrap());
    assert!(index.find("Shared across files").unwrap() < end);
    // Each folder without an index page has one too.
    let games = read(&out, "games/index.html");
    assert!(games.contains(
        "<h1>games</h1>\n<ul class=\"liminal-list\">\n\
         <li><a href=\"opera.html\">A Night at the Opera</a></li>\n</ul>\n</main>"
    ));
}

/// With `graph`, the site holds the merged graph as `graph.json`: valid v2
/// debug JSON, written compactly on one line.
#[test]
fn graph_json_is_a_valid_v2_graph() {
    let out = scratch("graph");
    let built = build_site(&BuildOptions {
        styles: Vec::new(),
        default_style: true,
        root: site_root(),
        out: out.clone(),
        graph: true,
        receipts: None,
        markdown: Markdown::CommonMark,
        exclude: Vec::new(),
        config: liminal_cli::Config::default(),
    })
    .unwrap();
    let text = read(&out, "graph.json");
    assert_eq!(text.matches('\n').count(), 1, "graph.json is one line");
    assert!(text.ends_with("}\n"));
    let graph: DebugGraphV2 = serde_json::from_str(&text).unwrap();
    assert_eq!(validate_debug_graph_v2(&graph), Ok(()));
    assert_eq!(graph.schema_version, 2);
    assert_eq!(graph.sources.len(), 5);
    let merged = built.graph().unwrap();
    assert_eq!(graph.nodes, merged.nodes);
    assert_eq!(graph.relations, merged.relations);
    assert_eq!(graph.basis, merged.basis);
}

/// Without `--graph` the site has no `graph.json`, and nothing else in it
/// changes or refers to the graph: the site is the `--graph` site without
/// that one file. A rebuild without `--graph` removes the old one.
#[test]
fn graph_json_is_written_only_when_asked() {
    let repo = repo();
    let plain = scratch("graph-plain");
    let with = scratch("graph-with");
    lim_build(&repo, "examples/site", plain.as_str());
    lim_build_with(&repo, "examples/site", with.as_str(), &["--graph"]);
    let plain_files = tree(plain.as_std_path());
    let mut with_files = tree(with.as_std_path());
    assert!(!plain_files.contains_key("graph.json"));
    assert!(with_files.remove("graph.json").is_some());
    assert_eq!(plain_files, with_files);
    for (name, bytes) in &plain_files {
        let text = String::from_utf8_lossy(bytes);
        assert!(!text.contains("graph.json"), "{name} names graph.json");
    }

    lim_build(&repo, "examples/site", with.as_str());
    assert_eq!(tree(with.as_std_path()), plain_files);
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
        said(&built),
        [
            format!(
                "{}:3:16: error[L0301]: broken local link to gone.md#x",
                root.join("a.md")
            ),
            format!(
                "{}:3:35: error[L0303]: local link leaves the directory being built: ../../up.md",
                root.join("a.md")
            ),
        ]
    );
    let a = read(&out, "a.html");
    assert!(a.contains("<a href=\"b.html\">b</a>"));
    assert!(a.contains("<a href=\"gone.md#x\">gone</a>"));
    assert!(a.contains("<a href=\"https://example.com/\">web</a>"));
}

/// A link that climbs out of the directory being built and back in through
/// its own name, as generated docs often write `../../docs/x.md`, names the
/// page, as it does on GitHub.
#[test]
fn a_link_back_in_through_the_root_name_finds_its_page() {
    let parent = scratch("reenter");
    let root = parent.join("docs");
    std::fs::create_dir_all(root.join("gen")).unwrap();
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(
        root.join("gen/a.md"),
        "# A\n\n[b](../../docs/sub/b.md#b) and [up](../../README.md)\n",
    )
    .unwrap();
    std::fs::write(root.join("sub/b.md"), "# B\n").unwrap();
    std::fs::write(parent.join("README.md"), "# Up\n").unwrap();
    let out = scratch("reenter-out");
    let built = build(&root, &out);
    assert_eq!(
        said(&built),
        [format!(
            "{}:3:32: error[L0303]: local link leaves the directory being built: ../../README.md",
            root.join("gen/a.md")
        )]
    );
    let a = read(&out, "gen/a.html");
    assert!(a.contains("<a href=\"../sub/b.html#b\">b</a>"), "{a}");
    assert!(read(&out, "sub/b.html").contains("Linked from"));
}

/// An SVG image, a stylesheet or a script, which no dialect claims, is
/// copied as it is, so `<img src="d.svg">` shows the image.
#[test]
fn svg_css_and_js_files_are_assets() {
    let root = scratch("web-assets");
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\"/>\n";
    std::fs::write(root.join("a.md"), "# A\n\n![d](d.svg) [s](S.CSS)\n").unwrap();
    std::fs::write(root.join("d.svg"), svg).unwrap();
    std::fs::write(root.join("S.CSS"), "p {}\n").unwrap();
    std::fs::write(root.join("x.js"), "1;\n").unwrap();
    let out = scratch("web-assets-out");
    let built = build(&root, &out);
    assert_eq!(said(&built), Vec::<String>::new());
    assert_eq!(built.pages.len(), 1);
    assert_eq!(built.assets.len(), 3);
    assert_eq!(read(&out, "d.svg"), svg);
    assert!(!out.join("d.svg.html").exists());
    let a = read(&out, "a.html");
    assert!(
        a.contains("<img src=\"d.svg\" alt=\"d\" loading=\"lazy\" decoding=\"async\" />"),
        "{a}"
    );
    assert!(a.contains("<a href=\"S.CSS\">s</a>"), "{a}");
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
        said(&built),
        [format!(
            "{}:3:1: error[L0301]: broken local link to gone.md",
            root.join("index.md")
        )]
    );
    let index = read(&out, "index.html");
    assert!(index.contains("<title>Hello</title>"), "{index}");
    assert!(index.contains("<h1 id=\"hello\">Hello</h1>"), "{index}");
    assert!(!index.contains('\u{feff}'), "{index}");
}

/// A page whose lines end in a lone `\r`, as old Mac files do, is placed
/// by those lines, as CommonMark reads them, and so is one with `\r\n`.
#[test]
fn a_lone_carriage_return_ends_a_line() {
    let root = scratch("cr-src");
    std::fs::write(root.join("cr.md"), "# Old\r\r\u{e9} [x](gone.md)\r").unwrap();
    std::fs::write(root.join("crlf.md"), "# New\r\n\r\n\u{e9} [x](gone.md)\r\n").unwrap();
    let out = scratch("cr-out");
    let built = build(&root, &out);
    assert_eq!(
        said(&built),
        [
            format!(
                "{}:3:3: error[L0301]: broken local link to gone.md",
                root.join("cr.md")
            ),
            format!(
                "{}:3:3: error[L0301]: broken local link to gone.md",
                root.join("crlf.md")
            ),
        ]
    );
}

/// Run `lim build DIR --out OUT` in `cwd`.
fn lim_build(cwd: &Path, dir: &str, out: &str) {
    lim_build_with(cwd, dir, out, &[]);
}

/// Run `lim build DIR --out OUT` with more arguments in `cwd`, quietly:
/// it says nothing unless there is a problem.
fn lim_build_with(cwd: &Path, dir: &str, out: &str, more: &[&str]) {
    let output = Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(cwd)
        .args(["build", "--quiet", dir, "--out", out])
        .args(more)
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
    let graph = ["--graph"];
    lim_build_with(&repo, "examples/site", first.as_str(), &graph);
    lim_build_with(&repo, "./examples/site", second.as_str(), &graph);
    let elsewhere = scratch("same-cwd");
    let absolute = repo.join("examples/site");
    lim_build_with(
        elsewhere.as_std_path(),
        absolute.to_str().unwrap(),
        third.as_str(),
        &graph,
    );
    let one = tree(first.as_std_path());
    assert!(one.contains_key(".liminal-site"));
    assert!(one.contains_key("graph.json"));
    assert!(one.contains_key("404.html"));
    assert!(one.contains_key("search-index.json"));
    assert!(one.contains_key("games/index.html"));
    assert_eq!(one.len(), 14);
    assert_eq!(one, tree(second.as_std_path()));
    assert_eq!(one, tree(third.as_std_path()));
}

#[test]
fn an_unmarked_directory_with_files_is_not_written_into() {
    let out = scratch("unmarked");
    std::fs::write(out.join("keep.txt"), "mine\n").unwrap();
    let error = build_site(&BuildOptions {
        styles: Vec::new(),
        default_style: true,
        root: site_root(),
        out: out.clone(),
        graph: false,
        receipts: None,
        markdown: Markdown::CommonMark,
        exclude: Vec::new(),
        config: liminal_cli::Config::default(),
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
    assert_eq!(pages, ["a.html"]);
    let assets: Vec<&str> = built.assets.iter().map(|p| p.as_str()).collect();
    assert_eq!(assets, ["img/logo.bin", "notes.xyz"]);
    // A file no dialect claims is copied as it is, and is not a problem.
    assert!(built.diagnostics.is_empty(), "{:?}", built.diagnostics);
    assert_eq!(read(&out, "notes.xyz"), "plain\n");
    assert_eq!(
        std::fs::read(out.join("img/logo.bin")).unwrap(),
        [0xff, 0x00, 0xfe]
    );
    // A second build into the output inside the root does not read it.
    let again = build(&root, &out);
    assert_eq!(again.pages, built.pages);
    assert!(
        build_site(&BuildOptions {
            styles: Vec::new(),
            default_style: true,
            root: root.clone(),
            out: root.clone(),
            graph: false,
            receipts: None,
            markdown: Markdown::CommonMark,
            exclude: Vec::new(),
            config: liminal_cli::Config::default(),
        })
        .is_err()
    );
}

fn build_err(root: &Utf8Path, out: &Utf8Path) -> String {
    let error = build_site(&BuildOptions {
        styles: Vec::new(),
        default_style: true,
        root: root.to_owned(),
        out: out.to_owned(),
        graph: false,
        receipts: None,
        markdown: Markdown::CommonMark,
        exclude: Vec::new(),
        config: liminal_cli::Config::default(),
    })
    .unwrap_err();
    format!("{error:#}")
}

/// Every `href="…"` of a page, in order.
/// The `href`s of a page from its `<main>` on, leaving out the frame's
/// breadcrumbs and sidebar.
fn hrefs(html: &str) -> Vec<&str> {
    let main = &html[html.find("<main").unwrap_or(0)..];
    main[..main.find("</main>").unwrap_or(main.len())]
        .split("href=\"")
        .skip(1)
        .map(|rest| &rest[..rest.find('"').unwrap()])
        .collect()
}

/// Findings 1, 33, 57 and 86: page links are percent-encoded per path
/// segment, a source link written encoded stays encoded, and a link keeps
/// its query. Windows has no file names with a `?`, so that page is left out
/// there.
#[test]
fn generated_hrefs_are_percent_encoded() {
    let question = cfg!(not(windows));
    let root = scratch("encode-src");
    std::fs::create_dir_all(root.join("with space")).unwrap();
    std::fs::write(root.join("c#1.md"), "# Issue 1\n").unwrap();
    if question {
        std::fs::write(root.join("what?.md"), "# Q\n").unwrap();
    }
    std::fs::write(root.join("100%.md"), "# P\n").unwrap();
    std::fs::write(root.join("café.md"), "# C\n").unwrap();
    std::fs::write(root.join("with space/s p.md"), "# S\n\n[a](../a.md)\n").unwrap();
    std::fs::write(root.join("b.md"), "# B\n").unwrap();
    let mut links = "[issue](c%231.md) [q](b.md?x=1) [s](with%20space/s%20p.md)".to_owned();
    if question {
        links.push_str(" [w](what%3F.md)");
    }
    std::fs::write(root.join("a.md"), format!("{links}\n")).unwrap();
    let out = scratch("encode-out");
    let built = build(&root, &out);
    assert_eq!(said(&built), Vec::<String>::new());
    assert!(out.join("c#1.html").is_file());
    assert!(out.join("with space/s p.html").is_file());
    let index = read(&out, "index.html");
    let index_hrefs = hrefs(&index);
    let mut expected = vec![
        "c%231.html",
        "100%25.html",
        "with%20space/s%20p.html",
        "caf%C3%A9.html",
    ];
    expected.extend(question.then_some("what%3F.html"));
    for href in expected {
        assert!(index_hrefs.contains(&href), "{href} in {index_hrefs:?}");
    }
    let a = read(&out, "a.html");
    let mut expected = vec!["c%231.html", "b.html?x=1", "with%20space/s%20p.html"];
    expected.extend(question.then_some("what%3F.html"));
    expected.push("with%20space/s%20p.html");
    assert_eq!(hrefs(&a), expected);
    let c = read(&out, "c#1.html");
    assert!(c.contains("<li><a href=\"a.html\">A</a></li>"), "{c}");
    let s = read(&out, "with space/s p.html");
    assert!(s.contains("<a href=\"../a.html\">a</a>"), "{s}");
}

/// Findings 4, 55 and 7: a title is the heading's text, with line breaks as
/// spaces and raw HTML tags left out.
#[test]
fn titles_are_the_heading_text() {
    let root = scratch("titles-src");
    std::fs::write(root.join("a.md"), "Foo\nbar\n===\n").unwrap();
    std::fs::write(root.join("h.md"), "Foo\\\nbar  \nbaz\n===\n").unwrap();
    std::fs::write(root.join("t.md"), "# Title with <b>bold</b> & more\n").unwrap();
    std::fs::write(
        root.join("fm.md"),
        "---\ntitle: T\ntags: [a]\n---\n\n# Real\n",
    )
    .unwrap();
    let out = scratch("titles-out");
    build(&root, &out);
    for (page, title) in [
        ("a.html", "Foo bar"),
        ("h.html", "Foo bar baz"),
        ("t.html", "Title with bold &amp; more"),
        ("fm.html", "title: T tags: [a]"),
    ] {
        let html = read(&out, page);
        assert!(
            html.contains(&format!("<title>{title}</title>")),
            "{page}: {html}"
        );
    }
    let index = read(&out, "index.html");
    assert!(
        index.contains("<a href=\"fm.html\">title: T tags: [a]</a>"),
        "{index}"
    );
    assert!(
        index.contains("<a href=\"t.html\">Title with bold &amp; more</a>"),
        "{index}"
    );
}

/// Finding 88: the output inside the root is skipped however the root is
/// spelled, here through a symbolic link.
#[cfg(unix)]
#[test]
fn a_symlinked_root_does_not_read_its_own_site() {
    let dir = scratch("symlink-root");
    let src = dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("a.md"), "a\n").unwrap();
    std::os::unix::fs::symlink(&src, dir.join("link")).unwrap();
    let out = src.join("site");
    assert_eq!(said(&build(&src, &out)), Vec::<String>::new());
    for _ in 0..2 {
        let built = build(&dir.join("link"), &out);
        assert_eq!(said(&built), Vec::<String>::new());
        assert_eq!(built.pages.len(), 1);
    }
    assert!(!out.join("site").exists());
    // A directory holding the marker of an earlier build is skipped too.
    let other = src.join("old");
    build(&src, &other);
    let built = build(&src, &out);
    assert_eq!(said(&built), Vec::<String>::new());
    assert_eq!(built.pages.len(), 1);
}

/// Findings 2, 6 and 56: a fragment that matches no id of its page is a
/// diagnostic. A heading's id counts, as does any `id` in raw HTML, and
/// fragments are matched exactly, case and all.
#[test]
fn an_unmatched_fragment_is_a_diagnostic() {
    let root = scratch("fragment-src");
    std::fs::write(
        root.join("a.md"),
        "See [top](#top-section) and [b](b.md#part).\n\n## Top section\n\n\
         [here](b.md#here) [t](#top) [i](#in-a) <span id=\"in-a\"></span> \
         [n](#nowhere) [P](b.md#Part)\n",
    )
    .unwrap();
    std::fs::write(root.join("b.md"), "# B\n\n## Part\n\n<a id=\"here\"></a>\n").unwrap();
    let out = scratch("fragment-out");
    let built = build(&root, &out);
    let a = root.join("a.md");
    assert_eq!(
        said(&built),
        [
            format!("{a}:5:64: error[L0302]: link fragment #nowhere matches nothing in a.md"),
            format!("{a}:5:78: error[L0302]: link fragment #Part matches nothing in b.md"),
        ]
    );
    assert!(read(&out, "a.html").contains("<h2 id=\"top-section\">Top section</h2>"));
    assert!(read(&out, "b.html").contains("<h2 id=\"part\">Part</h2>"));
}

/// Headings of every dialect get GitHub's ids in pages: the slug of the
/// heading's text, unique on the page, and none when the slug is empty.
/// `lim compile` writes no ids.
#[test]
fn headings_get_github_ids_in_every_dialect() {
    let root = scratch("ids-src");
    let markdown = "# Hello, World!\n\n## Hello, World!\n\n## Hello, World!-1\n\n## !!!\n\n\
                    ### `lim build` *and* Caf\u{e9}\n";
    std::fs::write(root.join("a.md"), markdown).unwrap();
    std::fs::write(
        root.join("b.org"),
        "* Org heading\n** TODO Second :tag:\n* Org heading\n",
    )
    .unwrap();
    let out = scratch("ids-out");
    let built = build(&root, &out);
    assert_eq!(said(&built), Vec::<String>::new());
    let a = read(&out, "a.html");
    for heading in [
        "<h1 id=\"hello-world\">Hello, World!</h1>",
        "<h2 id=\"hello-world-1\">Hello, World!</h2>",
        "<h2 id=\"hello-world-1-1\">Hello, World!-1</h2>",
        "<h2>!!!</h2>",
        "<h3 id=\"lim-build-and-caf\u{e9}\"><code>lim build</code> <em>and</em> Caf\u{e9}</h3>",
    ] {
        assert!(a.contains(heading), "{heading} in {a}");
    }
    let b = read(&out, "b.html");
    for heading in [
        "<h1 id=\"org-heading\">Org heading</h1>",
        "<h2 id=\"second\"><span class=\"org-keyword org-todo\">TODO</span> Second \
         <span class=\"org-tags\"><span class=\"liminal-sr\">Tags:</span> \
         <span class=\"org-tag\">tag</span></span></h2>",
        "<h1 id=\"org-heading-1\">Org heading</h1>",
    ] {
        assert!(b.contains(heading), "{heading} in {b}");
    }
    let file = root.join("a.md");
    let compiled =
        liminal_cli::compile_file(&file, liminal_cli::CompileTarget::Html, None).unwrap();
    let html = String::from_utf8(compiled.output).unwrap();
    assert!(html.starts_with("<h1>Hello, World!</h1>"), "{html}");
}

/// With `--markdown gfm`, Markdown files are read as GFM: front matter is
/// not shown, and its `title` titles the page; without one, the first
/// heading does.
#[test]
fn front_matter_titles_gfm_pages() {
    let root = scratch("gfm-titles-src");
    std::fs::write(
        root.join("fm.md"),
        "---\ntitle: T\ntags: [a]\n---\n\n# Real\n",
    )
    .unwrap();
    std::fs::write(
        root.join("quoted.md"),
        "---\ntitle: \"Quoted: yes\" # a comment\n---\nbody\n",
    )
    .unwrap();
    std::fs::write(root.join("none.md"), "---\nid: x\n---\n\n# Heading title\n").unwrap();
    std::fs::write(root.join("plain.markdown"), "# Plain\n").unwrap();
    let out = scratch("gfm-titles-out");
    let built = build_with(&root, &out, Markdown::Gfm);
    assert_eq!(said(&built), Vec::<String>::new());
    for (page, title) in [
        ("fm.html", "T"),
        ("quoted.html", "Quoted: yes"),
        ("none.html", "Heading title"),
        ("plain.html", "Plain"),
    ] {
        let html = read(&out, page);
        assert!(
            html.contains(&format!("<title>{title}</title>")),
            "{page}: {html}"
        );
    }
    let fm = read(&out, "fm.html");
    assert!(
        fm.contains(
            "<main id=\"liminal-main\">\n<div class=\"liminal-heading\"><h1 id=\"real\">Real</h1>\
             <a class=\"liminal-anchor\" href=\"#real\" aria-label=\"Link to this section: Real\">#</a></div>\n</main>"
        ),
        "{fm}"
    );
    assert!(!fm.contains("tags"), "{fm}");
    let index = read(&out, "index.html");
    for (href, title) in [
        ("fm.html", "T"),
        ("none.html", "Heading title"),
        ("plain.html", "Plain"),
    ] {
        assert!(
            index.contains(&format!("<li><a href=\"{href}\">{title}</a></li>")),
            "{href} in {index}"
        );
    }
}

/// `lim build --markdown gfm` reads Markdown as GFM, `--markdown gfmx` as
/// the superset, and `--markdown` takes only `commonmark`, `gfm` and
/// `gfmx`.
#[test]
fn the_markdown_option_chooses_the_dialect() {
    let root = scratch("markdown-option-src");
    std::fs::write(
        root.join("a.md"),
        "---\ntitle: From front matter\n---\n# H {#custom}\n",
    )
    .unwrap();
    let cwd = repo();
    // GFM is the default, and `--markdown gfm` says so explicitly.
    for (name, more) in [
        ("markdown-option-default", &[][..]),
        ("markdown-option-gfm", &["--markdown", "gfm"][..]),
    ] {
        let gfm = scratch(name);
        lim_build_with(&cwd, root.as_str(), gfm.as_str(), more);
        let page = read(&gfm, "a.html");
        assert!(page.contains("<title>From front matter</title>"), "{page}");
        assert!(page.contains("H {#custom}</h1>"), "{page}");
    }
    let commonmark = scratch("markdown-option-commonmark");
    lim_build_with(
        &cwd,
        root.as_str(),
        commonmark.as_str(),
        &["--markdown", "commonmark"],
    );
    let page = read(&commonmark, "a.html");
    assert!(page.contains("<hr />"), "{page}");
    // The superset reads front matter as GFM does.
    let gfmx = scratch("markdown-option-gfmx");
    lim_build_with(&cwd, root.as_str(), gfmx.as_str(), &["--markdown", "gfmx"]);
    let page = read(&gfmx, "a.html");
    assert!(page.contains("<title>From front matter</title>"), "{page}");
    assert!(page.contains("<h1 id=\"custom\">H</h1>"), "{page}");
    let refused = Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(&cwd)
        .args(["build", root.as_str(), "--out"])
        .arg(scratch("markdown-option-org").as_str())
        .args(["--markdown", "org"])
        .output()
        .unwrap();
    assert_eq!(refused.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(
        stderr.contains("[possible values: gfm, commonmark, gfmx]"),
        "{stderr}"
    );
}

/// A GFM page's footnotes and tables in a site: a link to a footnote's
/// `#fn-` id resolves, and the page renders as `lim compile` renders it,
/// with heading ids.
#[test]
fn gfm_footnotes_and_tables_in_a_site() {
    let root = scratch("gfm-footnotes-src");
    std::fs::write(
        root.join("a.md"),
        "# Notes\n\nText[^n] and [the note](#fn-n), [back](#fnref-n), [gone](#fn-x).\n\n\
         | a | b |\n|:-|-:|\n| 1 | 2 |\n\n[^n]: The note.\n",
    )
    .unwrap();
    let out = scratch("gfm-footnotes-out");
    let built = build_with(&root, &out, Markdown::Gfm);
    assert_eq!(
        said(&built),
        [format!(
            "{}:3:51: error[L0302]: link fragment #fn-x matches nothing in a.md",
            root.join("a.md")
        )]
    );
    let page = read(&out, "a.html");
    assert!(page.contains("<h1 id=\"notes\">Notes</h1>"), "{page}");
    assert!(page.contains("<li id=\"fn-n\">"), "{page}");
    assert!(
        page.contains("id=\"fnref-n\" data-footnote-ref>1</a></sup>"),
        "{page}"
    );
    assert!(page.contains("<th align=\"left\">a</th>"), "{page}");
}

/// Findings 8 and 38: every collision is listed at once, with a hint.
/// `report.json` beside `report.md` moves to `report.json.html`, which
/// `report.json.md` writes too. A collision does not stop the build: the
/// file is written from the source the problem names.
#[test]
fn every_collision_is_listed() {
    let root = scratch("collide-src");
    for dir in ["x", "y"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
        std::fs::write(root.join(dir).join("report.md"), "# R\n").unwrap();
        std::fs::write(root.join(dir).join("report.json"), "{\"r\":1}\n").unwrap();
        std::fs::write(root.join(dir).join("report.json.md"), "# J\n").unwrap();
    }
    let out = scratch("collide-out");
    let built = build(&root, &out);
    let said = said(&built);
    for dir in ["x", "y"] {
        let line = format!(
            "error[L0402]: {dir}/report.json and {dir}/report.json.md would both be written to \
             {dir}/report.json.html; the build writes the one from {dir}/report.json"
        );
        assert!(said.contains(&line), "{said:#?}");
    }
    assert!(
        built.diagnostics.iter().all(|problem| problem
            .help
            .as_deref()
            .is_some_and(|help| help.contains("rename"))),
        "{said:#?}"
    );
    assert!(out.join("index.html").exists());
    assert!(read(&out, "x/report.html").contains("R</h1>"));
    assert!(!read(&out, "x/report.json.html").contains("J</h1>"));
}

/// An input file named `graph.json` collides with the merged graph only
/// with `--graph`, and the hint then says that `--graph` writes it.
#[test]
fn a_graph_json_input_collides_only_with_graph() {
    let root = scratch("graph-collide-src");
    std::fs::write(root.join("a.md"), "# A\n").unwrap();
    std::fs::write(root.join("graph.json"), b"\xff\xfe").unwrap();
    let out = scratch("graph-collide-out");
    let built = build_site(&BuildOptions {
        styles: Vec::new(),
        default_style: true,
        root: root.clone(),
        out: out.clone(),
        graph: true,
        receipts: None,
        markdown: Markdown::CommonMark,
        exclude: Vec::new(),
        config: liminal_cli::Config::default(),
    })
    .unwrap();
    // The input is also not UTF-8, which is a warning of its own.
    assert_eq!(
        said(&built)[0],
        "error[L0402]: graph.json and the merged graph would both be written to graph.json; the \
         build writes the one from graph.json"
    );
    let help = built.diagnostics[0].help.as_deref().unwrap_or_default();
    assert!(
        help.contains("--graph writes the merged graph to graph.json"),
        "{help}"
    );
    assert_eq!(std::fs::read(out.join("graph.json")).unwrap(), b"\xff\xfe");
    assert!(out.join("index.html").exists());

    let out = scratch("graph-collide-plain");
    build(&root, &out);
    assert_eq!(std::fs::read(out.join("graph.json")).unwrap(), b"\xff\xfe");
    let other = scratch("graph-collide-other");
    std::fs::write(other.join("r.md"), "# R\n").unwrap();
    std::fs::write(other.join("r.json"), "{}\n").unwrap();
    std::fs::write(other.join("r.json.md"), "# J\n").unwrap();
    let built = build(&other, &scratch("graph-collide-other-out"));
    let problem = &built.diagnostics[0];
    assert!(
        problem.message.contains("would both be written"),
        "{problem}"
    );
    assert!(
        !problem
            .help
            .as_deref()
            .unwrap_or_default()
            .contains("--graph"),
        "{problem:?}"
    );
}

/// Finding 9: a file a dialect claims that is not UTF-8 gets a note.
#[test]
fn a_non_utf8_page_is_noted() {
    let root = scratch("latin1-src");
    std::fs::write(root.join("latin1.md"), b"# Caf\xe9\n").unwrap();
    let out = scratch("latin1-out");
    let built = build(&root, &out);
    assert_eq!(
        said(&built),
        [format!(
            "{}: warning[L0002]: not UTF-8; copied as an asset, not rendered",
            root.join("latin1.md")
        )]
    );
    assert!(out.join("latin1.md").is_file());
}

/// Findings 43 and 61: the messages for a symbolic link as the output and
/// a missing directory.
#[cfg(unix)]
#[test]
fn messages_for_a_linked_out_and_a_missing_root() {
    let dir = scratch("messages");
    std::fs::create_dir_all(dir.join("s")).unwrap();
    std::fs::write(dir.join("s/a.md"), "# a\n").unwrap();
    std::fs::create_dir_all(dir.join("real")).unwrap();
    std::os::unix::fs::symlink(dir.join("real"), dir.join("out")).unwrap();
    let error = build_err(&dir.join("s"), &dir.join("out"));
    assert!(
        error.contains("out: error[L0406]: the output directory is a symbolic link\n  help: give --out the real directory"),
        "{error}"
    );
    let error = build_err(&dir.join("missing"), &dir.join("o"));
    assert!(error.ends_with("missing does not exist"), "{error}");
    let error = build_err(&dir.join("s/a.md"), &dir.join("o"));
    assert!(error.ends_with("a.md is not a directory"), "{error}");
}

/// Finding 53: a guest dialect's diagnostic for an embedded region is
/// listed at the host page's line and column.
#[test]
fn diagnostics_of_an_embedded_region_are_listed() {
    let root = scratch("embedded-src");
    std::fs::write(
        root.join("g.md"),
        "# Game\n\n```pgn\n1. e4 e5 2. Ke3 *\n```\n",
    )
    .unwrap();
    let out = scratch("embedded-out");
    let built = build(&root, &out);
    assert_eq!(
        said(&built),
        [format!(
            "{}:4:13: error[L0110]: `Ke3` is not legal in this position; \
             the moves after it in this line are not checked",
            root.join("g.md")
        )]
    );
}

/// Finding 80: `lim build` adds its links in one pass. It used to add each
/// with `add_relation`, which moves every relation after the new one, so n
/// links cost O(n m). This counts those moves rather than timing the build,
/// which a busy machine makes unreliable.
#[test]
fn links_are_added_without_moving_the_other_relations() {
    const LINKS: usize = 500;
    let root = scratch("many-links");
    std::fs::write(root.join("g.md"), "# G\n").unwrap();
    std::fs::write(
        root.join("f.md"),
        format!("# T\n\n{}", "word *x* [l](g.md) ".repeat(LINKS)),
    )
    .unwrap();
    let before = liminal_cir::workspace::relations_moved();
    let built = build(&root, &scratch("many-links-out"));
    let moved = liminal_cir::workspace::relations_moved() - before;
    let graph = built.graph().unwrap();
    let view = GraphView::new(&graph).unwrap();
    let links = view
        .relations()
        .filter(|relation| relation.kind() == reserved::LINKS_TO)
        .count();
    assert_eq!(links, LINKS);
    assert!(
        moved < LINKS as u64,
        "{moved} relations moved for {LINKS} links"
    );
}

/// Pages that share a node list at most 20 of the others, and the index
/// lists them all, so the size of a site of N such pages grows with N, not
/// N².
#[test]
fn pages_that_share_a_node_list_some_of_the_others() {
    let root = scratch("many-shared-src");
    let position = "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2\n";
    for n in 0..30 {
        std::fs::write(root.join(format!("p{n:02}.fen")), position).unwrap();
    }
    let out = scratch("many-shared-out");
    build(&root, &out);
    let listed = |page: &str| {
        let html = read(&out, page);
        let item = html
            .lines()
            .find(|line| line.starts_with("<li><code>chess.position:"))
            .unwrap()
            .to_owned();
        hrefs(&item)
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let page = listed("p05.html");
    assert_eq!(page.len(), 21, "20 pages and the index: {page:?}");
    assert_eq!(
        page[..6],
        [
            "p00.html", "p01.html", "p02.html", "p03.html", "p04.html", "p06.html"
        ]
    );
    assert_eq!(page[20], "index.html");
    assert!(read(&out, "p05.html").contains(" and <a href=\"index.html\">9 more</a></li>"));
    assert_eq!(listed("index.html").len(), 30, "the index lists every page");
}

/// With `--markdown gfmx`, an author's id is a page's id: it beats a
/// heading's slug (`# B` then `# X {#b}` gives `b-1` and `b`), a link
/// from another page to it resolves, and one given twice is reported at
/// each element that has it, as is one a footnote also has.
#[test]
fn explicit_ids_in_a_gfmx_site() {
    let root = scratch("gfmx-ids-src");
    std::fs::write(
        root.join("a.md"),
        "# B\n\n# X {#b}\n\n::: {#choice .decision status=done}\nText[^1]\n:::\n\n\
         [d]{#twice} and [e]{#twice} and [f]{#fn-1}\n\n[^1]: Note.\n",
    )
    .unwrap();
    std::fs::write(
        root.join("c.md"),
        "[to](a.md#choice) [slug](a.md#b-1) [none](a.md#nope)\n",
    )
    .unwrap();
    let out = scratch("gfmx-ids-out");
    let built = build_with(&root, &out, Markdown::Gfmx);
    let (a, c) = (root.join("a.md"), root.join("c.md"));
    assert_eq!(
        said(&built),
        [
            format!("{a}:9:1: error[L0401]: id #twice is given to more than one element of a.html"),
            format!(
                "{a}:9:17: error[L0401]: id #twice is given to more than one element of a.html"
            ),
            format!("{a}:9:33: error[L0401]: id #fn-1 is given to more than one element of a.html"),
            format!("{c}:1:36: error[L0302]: link fragment #nope matches nothing in a.md"),
        ]
    );
    let page = read(&out, "a.html");
    assert!(
        page.contains(
            "<h1 id=\"b-1\">B</h1><a class=\"liminal-anchor\" href=\"#b-1\" aria-label=\"Link to this section: B\">#</a></div>\n\
             <div class=\"liminal-heading\"><h1 id=\"b\">X</h1>"
        ),
        "{page}"
    );
    assert!(
        page.contains("<div id=\"choice\" class=\"decision\" data-status=\"done\">\n<p>Text"),
        "{page}"
    );
}

/// An id that holds a line ending is reported with the line ending
/// escaped, so it cannot print a line that looks like another diagnostic.
#[test]
fn a_duplicate_id_is_printed_on_one_line() {
    let root = scratch("gfmx-ids-newline-src");
    std::fs::write(
        root.join("a.md"),
        "[x]{id=\"a\n./other.md:1:1: fake\"}\n\n[y]{id=\"a\n./other.md:1:1: fake\"}\n",
    )
    .unwrap();
    let out = scratch("gfmx-ids-newline-out");
    let built = build_with(&root, &out, Markdown::Gfmx);
    let a = root.join("a.md");
    assert_eq!(
        said(&built),
        [
            format!(
                "{a}:1:1: error[L0401]: id #a\\n./other.md:1:1: fake is given to more than one element of a.html"
            ),
            format!(
                "{a}:4:1: error[L0401]: id #a\\n./other.md:1:1: fake is given to more than one element of a.html"
            ),
        ]
    );
}

/// Files that would write the same page each get one: the document keeps
/// `X.html` and the others keep their extension, and links follow them.
#[test]
fn same_name_files_each_get_a_page() {
    let root = scratch("same-name-src");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    let files = [
        (
            "index.md",
            "# Index\n\n[data](r.json) [doc](r.md) [q](sub/q.json)\n",
        ),
        ("r.md", "# R\n\n[back](index.md)\n"),
        ("r.json", "{\"r\": 1}\n"),
        ("sub/q.json", "{\"q\": 1}\n"),
        ("sub/q.md", "# Q\n"),
        ("t.json", "{\"t\": 1}\n"),
        ("t.csv", "a,b\n1,2\n"),
        ("u.md", "# U md\n"),
        ("u.org", "* U org\n"),
    ];
    for (name, text) in files {
        std::fs::write(root.join(name), text).unwrap();
    }
    let out = scratch("same-name-out");
    let built = build(&root, &out);
    assert!(built.diagnostics.is_empty(), "{:?}", built.diagnostics);
    let mut pages: Vec<String> = built.pages.iter().map(ToString::to_string).collect();
    pages.sort();
    assert_eq!(
        pages,
        [
            "index.html",
            "r.html",
            "r.json.html",
            "sub/q.html",
            "sub/q.json.html",
            "t.html",
            "t.json.html",
            "u.html",
            "u.org.html",
        ]
    );
    assert!(
        read(&out, "r.html").contains("<h1"),
        "the document keeps r.html"
    );
    assert!(
        read(&out, "u.html").contains("U md"),
        "the first by name keeps u.html"
    );
    assert!(read(&out, "u.org.html").contains("U org"));
    let index = read(&out, "index.html");
    let links = hrefs(&index);
    for href in ["r.json.html", "r.html", "sub/q.json.html"] {
        assert!(links.contains(&href), "{href} in {links:?}");
    }
    assert!(read(&out, "sub/q.json.html").contains("<a href=\"../index.html\">Index</a>"));
}

/// `--exclude` leaves out what it matches, by name at any depth or by
/// path from the directory read, and names a pattern that matches nothing.
#[test]
fn exclude_leaves_out_what_it_matches() {
    let root = scratch("exclude-src");
    for dir in ["a/generated", "b/generated", "drafts"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    let files = [
        ("index.md", "# Index\n"),
        ("a/generated/w.md", "# W\n"),
        ("a/generated/w.json", "{}\n"),
        ("b/generated/v.json", "{}\n"),
        ("b/keep.json", "{}\n"),
        ("drafts/d.md", "# D\n"),
        ("logo.png", "png"),
    ];
    for (name, text) in files {
        std::fs::write(root.join(name), text).unwrap();
    }
    let out = scratch("exclude-out");
    let built = build_site(&BuildOptions {
        styles: Vec::new(),
        default_style: true,
        root: root.clone(),
        out: out.clone(),
        graph: false,
        receipts: None,
        markdown: Markdown::Gfm,
        exclude: vec![
            "**/generated/*.json".to_owned(),
            "drafts".to_owned(),
            "*.png".to_owned(),
            "nothing/*".to_owned(),
        ],
        config: liminal_cli::Config::default(),
    })
    .unwrap();
    assert_eq!(
        said(&built),
        [format!(
            "{root}: warning[L0404]: --exclude nothing/* matched no file or directory"
        )]
    );
    let mut pages: Vec<String> = built.pages.iter().map(ToString::to_string).collect();
    pages.sort();
    assert_eq!(pages, ["a/generated/w.html", "b/keep.html", "index.html"]);
    assert!(built.assets.is_empty(), "{:?}", built.assets);
    assert!(!out.join("drafts").exists());
    assert!(!read(&out, "index.html").contains("drafts"));
}

/// `lim build --exclude` may be given more than once.
#[test]
fn the_exclude_option_repeats() {
    let root = scratch("exclude-cli-src");
    std::fs::write(root.join("a.md"), "# A\n").unwrap();
    std::fs::write(root.join("a.json"), "{}\n").unwrap();
    std::fs::write(root.join("b.json"), "{}\n").unwrap();
    let out = scratch("exclude-cli-out");
    lim_build_with(
        &repo(),
        root.as_str(),
        out.as_str(),
        &["--exclude", "a.json", "--exclude", "./b.json"],
    );
    assert!(out.join("a.html").is_file());
    assert!(!out.join("a.json.html").exists());
    assert!(!out.join("b.html").exists());
}

/// Every page carries the default stylesheet and a viewport, links its
/// directories in breadcrumbs (to their `index.html`, else their README's
/// page), and lists its own directory's pages and subdirectories in a
/// sidebar, marking itself.
#[test]
fn pages_have_style_breadcrumbs_and_a_sidebar() {
    let root = scratch("frame-src");
    std::fs::create_dir_all(root.join("guide/setup")).unwrap();
    std::fs::write(root.join("README.md"), "# Home\n").unwrap();
    std::fs::write(root.join("guide/README.md"), "# Guide\n").unwrap();
    std::fs::write(root.join("guide/usage.md"), "# Usage & more\n").unwrap();
    std::fs::write(root.join("guide/setup/install.md"), "# Install\n").unwrap();
    let out = scratch("frame-out");
    let built = build_with(&root, &out, Markdown::Gfm);
    assert!(built.diagnostics.is_empty(), "{:?}", built.diagnostics);

    let usage = read(&out, "guide/usage.html");
    assert!(
        usage.contains("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">")
    );
    assert!(
        usage.starts_with("<!DOCTYPE html>\n<html lang=\"en\">\n"),
        "{usage}"
    );
    assert!(
        usage.contains("<link rel=\"stylesheet\" href=\"../_liminal/site-"),
        "{usage}"
    );
    assert!(!usage.contains("<style>"), "{usage}");
    assert!(
        usage.contains(
            "<a class=\"liminal-skip\" href=\"#liminal-main\">Skip to content</a>\n\
         <header class=\"liminal-header\">\n\
         <nav class=\"liminal-nav\" aria-label=\"Breadcrumbs\">\n<ol>\n\
         <li><a href=\"../index.html\">Index</a></li>\n<li><a href=\"README.html\">guide</a></li>\n\
         </ol>\n</nav>\n</header>\n"
        ),
        "{usage}"
    );
    assert!(usage.contains(
        "<nav class=\"liminal-pages\" aria-label=\"Pages\">\n<details>\n<summary>guide</summary>\n\
         <p class=\"liminal-label\" aria-hidden=\"true\">guide</p>\n<ul>\n\
         <li><a href=\"README.html\">Guide</a></li>\n\
         <li><a href=\"usage.html\" aria-current=\"page\">Usage &amp; more</a></li>\n\
         <li class=\"liminal-dir\"><a href=\"setup/index.html\">setup/</a></li>\n</ul>\n</details>\n</nav>"
    ), "{usage}");
    // The sidebar comes before the page's own heading, with none of its own.
    let main = usage.find("<main id=\"liminal-main\">").unwrap();
    assert!(!usage[..main].contains("<h1") && !usage[..main].contains("<h2"));
    assert!(
        usage.contains(
            "<nav class=\"liminal-pager\" aria-label=\"Previous and next pages\">\n\
         <a rel=\"prev\" href=\"README.html\"><span>Previous</span> Guide</a>\n\
         <a rel=\"next\" href=\"setup/install.html\"><span>Next</span> Install</a>\n</nav>"
        ),
        "{usage}"
    );

    let install = read(&out, "guide/setup/install.html");
    assert!(install.contains(
        "<li><a href=\"../../index.html\">Index</a></li>\n<li><a href=\"../README.html\">guide</a></li>\n\
         <li><a href=\"index.html\">setup</a></li>\n</ol>"
    ), "{install}");

    let index = read(&out, "index.html");
    assert!(
        index.contains(
            "<li><a href=\"README.html\">Home</a></li>\n\
         <li class=\"liminal-dir\"><a href=\"guide/README.html\">guide/</a></li>"
        ),
        "{index}"
    );
    assert!(
        index.ends_with("</section>\n</main>\n</div>\n</div>\n</div>\n</body>\n</html>\n"),
        "{index}"
    );
}

/// `--style` links a stylesheet of the directory, or a URL, from every
/// page; `--no-default-style` leaves the default one out; a path the site
/// does not copy is a problem.
#[test]
fn style_options_link_stylesheets() {
    let root = scratch("style-src");
    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::write(root.join("theme.css"), "body { color: red }\n").unwrap();
    std::fs::write(root.join("docs/a.md"), "# A\n").unwrap();
    let out = scratch("style-out");
    let built = build_site(&BuildOptions {
        styles: vec![
            "./theme.css".to_owned(),
            "https://example.com/x.css".to_owned(),
            "missing.css".to_owned(),
        ],
        default_style: false,
        root: root.clone(),
        out: out.clone(),
        graph: false,
        receipts: None,
        markdown: Markdown::Gfm,
        exclude: Vec::new(),
        config: liminal_cli::Config::default(),
    })
    .unwrap();
    assert_eq!(
        said(&built),
        [format!(
            "{root}: error[L0403]: --style missing.css names no file the site copies"
        )]
    );
    assert_eq!(built.problems_in_no_file, 1);
    let a = read(&out, "docs/a.html");
    assert!(!a.contains("rel=\"stylesheet\" href=\"../_liminal/"), "{a}");
    assert!(a.contains("<link rel=\"stylesheet\" href=\"../theme.css\">\n<link rel=\"stylesheet\" href=\"https://example.com/x.css\">\n<script"), "{a}");
    let made: Vec<String> = out
        .join("_liminal")
        .read_dir()
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        made.iter().all(|name| name.starts_with("site-")
            && Path::new(name).extension().is_some_and(|kind| kind == "js")),
        "{made:?}"
    );
    assert_eq!(read(&out, "theme.css"), "body { color: red }\n");

    let cli_out = scratch("style-cli-out");
    lim_build_with(
        &repo(),
        root.as_str(),
        cli_out.as_str(),
        &["--style", "theme.css", "--no-default-style"],
    );
    assert!(
        read(&cli_out, "docs/a.html").contains("<link rel=\"stylesheet\" href=\"../theme.css\">")
    );
}

fn build_config(root: &Utf8Path, out: &Utf8Path, config: liminal_cli::Config) -> Built {
    build_site(&BuildOptions {
        styles: Vec::new(),
        default_style: true,
        root: root.to_owned(),
        out: out.to_owned(),
        graph: false,
        receipts: None,
        markdown: Markdown::Gfm,
        exclude: Vec::new(),
        config,
    })
    .unwrap()
}

/// What no dialect claims is copied as it is: HTML, YAML, TOML, assembly,
/// images, and files without an extension such as `CNAME` and `LICENSE`.
/// The files a web host reads are copied though `.txt` is claimed, and
/// `.nojekyll` and `.well-known` are read though their names start with a
/// dot. `LICENSE` beside `LICENSE.md` is no collision.
#[test]
fn what_no_dialect_claims_is_copied_as_it_is() {
    let root = scratch("copied");
    let files: &[(&str, &[u8])] = &[
        (
            "index.md",
            b"# Home\n\n[license](LICENSE) [raw](raw.html)\n",
        ),
        ("raw.html", b"<p>as written</p>\n"),
        ("data.yaml", b"a: 1\n"),
        ("Other.toml", b"x = 1\n"),
        ("boot.S", b"mov r0, r1\n"),
        ("logo.png", b"\x89PNG\r\n"),
        ("CNAME", b"example.com\n"),
        ("LICENSE", b"Apache-2.0\n"),
        ("LICENSE.md", b"# License\n"),
        ("robots.txt", b"User-agent: *\n"),
        ("notes.txt", b"a text page\n"),
        (".nojekyll", b""),
        (".well-known/security.txt", b"Contact: x\n"),
        (".hidden", b"left out\n"),
        ("_redirects", b"/a /b\n"),
    ];
    for (name, bytes) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    let out = scratch("copied-out");
    let built = build(&root, &out);
    assert_eq!(said(&built), Vec::<String>::new());
    let pages: Vec<&str> = built.pages.iter().map(|p| p.as_str()).collect();
    assert_eq!(pages, ["LICENSE.html", "index.html", "notes.html"]);
    let assets: Vec<&str> = built.assets.iter().map(|p| p.as_str()).collect();
    assert_eq!(
        assets,
        [
            ".nojekyll",
            ".well-known/security.txt",
            "CNAME",
            "LICENSE",
            "Other.toml",
            "_redirects",
            "boot.S",
            "data.yaml",
            "logo.png",
            "raw.html",
            "robots.txt",
        ]
    );
    for (name, bytes) in files {
        if ["index.md", "LICENSE.md", "notes.txt", ".hidden"].contains(name) {
            continue;
        }
        assert_eq!(std::fs::read(out.join(name)).unwrap(), *bytes, "{name}");
    }
    assert!(!out.join(".hidden").exists());
    assert!(read(&out, "LICENSE.html").contains("<h1"));
    let index = read(&out, "index.html");
    assert!(index.contains("<a href=\"LICENSE\">license</a>"), "{index}");
    assert!(index.contains("<a href=\"raw.html\">raw</a>"), "{index}");
}

/// `[build] pages` makes pages of files no dialect claims, as plain text;
/// `[build] copy` copies files a dialect claims as they are.
#[test]
fn pages_and_copy_patterns_choose() {
    let root = scratch("chosen");
    std::fs::create_dir_all(root.join("raw")).unwrap();
    std::fs::write(root.join("index.md"), "# Home\n").unwrap();
    std::fs::write(root.join("build.log"), "line <1>\n").unwrap();
    std::fs::write(root.join("raw/a.md"), "# Not a page\n").unwrap();
    std::fs::write(root.join("raw/b.json"), "{}\n").unwrap();
    let mut config = liminal_cli::Config::default();
    config.build.pages = vec!["*.log".to_owned()];
    config.build.copy = vec!["raw/*".to_owned()];
    let out = scratch("chosen-out");
    let built = build_config(&root, &out, config);
    assert_eq!(said(&built), Vec::<String>::new());
    let pages: Vec<&str> = built.pages.iter().map(|p| p.as_str()).collect();
    assert_eq!(pages, ["build.html", "index.html"]);
    let assets: Vec<&str> = built.assets.iter().map(|p| p.as_str()).collect();
    assert_eq!(assets, ["raw/a.md", "raw/b.json"]);
    assert!(read(&out, "build.html").contains("line &lt;1&gt;"));
    assert_eq!(read(&out, "raw/a.md"), "# Not a page\n");
}

/// A copied file and a page that would be written to one path are a
/// problem of `lim build` and of `lim check`. The build writes the page,
/// and the rest of the site.
#[test]
fn a_copied_file_and_a_page_collide() {
    let root = scratch("copy-collide");
    std::fs::write(root.join("a.md"), "# A\n").unwrap();
    std::fs::write(root.join("a.html"), "<p>a</p>\n").unwrap();
    std::fs::write(root.join("b.md"), "# B\n").unwrap();
    let out = scratch("copy-collide-out");
    let said_by = "error[L0402]: a.html and a.md would both be written to a.html; the build \
                   writes the one from a.md";
    let built = build(&root, &out);
    assert_eq!(said(&built), [said_by]);
    // The file left out is not counted as copied.
    assert_eq!(built.assets, [] as [Utf8PathBuf; 0]);
    assert!(read(&out, "a.html").contains("A</h1>"));
    assert!(!read(&out, "a.html").contains("<p>a</p>"));
    assert!(read(&out, "b.html").contains("B</h1>"));
    let checked = liminal_cli::check_site(&BuildOptions {
        styles: Vec::new(),
        default_style: true,
        root: root.clone(),
        out: Utf8PathBuf::new(),
        graph: false,
        receipts: None,
        markdown: Markdown::Gfm,
        exclude: Vec::new(),
        config: liminal_cli::Config::default(),
    })
    .unwrap();
    assert_eq!(said(&checked), [said_by]);
}

/// A file a dialect claims that is larger than 8 MiB is copied as it is,
/// with a warning, not read; a large file no dialect claims is copied
/// without one, and neither is held in memory.
#[test]
fn a_large_file_is_copied_not_rendered() {
    let root = scratch("large");
    std::fs::write(root.join("index.md"), "# Home\n").unwrap();
    for name in ["big.md", "big.S"] {
        let file = std::fs::File::create(root.join(name)).unwrap();
        file.set_len((8 << 20) + 1).unwrap();
    }
    let out = scratch("large-out");
    let built = build(&root, &out);
    assert_eq!(
        said(&built),
        [format!(
            "{}: warning[L0004]: 9 MiB is more than the 8 MiB a page may be; copied as an \
             asset, not rendered",
            root.join("big.md")
        )]
    );
    let assets: Vec<&str> = built.assets.iter().map(|p| p.as_str()).collect();
    assert_eq!(assets, ["big.S", "big.md"]);
    assert_eq!(
        std::fs::metadata(out.join("big.md")).unwrap().len(),
        (8 << 20) + 1
    );
    assert!(!out.join("big.html").exists());
}

/// A copied file is never executable, whatever its source's mode.
#[cfg(unix)]
#[test]
fn copied_files_are_not_executable() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = scratch("not-executable");
    std::fs::write(root.join("index.md"), "# Home\n").unwrap();
    std::fs::write(root.join("run.sh"), "#!/bin/sh\necho hi\n").unwrap();
    std::fs::set_permissions(root.join("run.sh"), std::fs::Permissions::from_mode(0o4755)).unwrap();
    let out = scratch("not-executable-out");
    build(&root, &out);
    assert_eq!(read(&out, "run.sh"), "#!/bin/sh\necho hi\n");
    let mode = std::fs::metadata(out.join("run.sh"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o7111, 0, "{mode:o}");
}

/// A copied file is never readable by more users than its source.
#[cfg(unix)]
#[test]
fn copied_files_keep_their_privacy() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = scratch("private-copy");
    std::fs::write(root.join("index.md"), "# Home\n").unwrap();
    std::fs::write(root.join("notes.dat"), "mine\n").unwrap();
    std::fs::set_permissions(
        root.join("notes.dat"),
        std::fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    let out = scratch("private-copy-out");
    build(&root, &out);
    let mode = std::fs::metadata(out.join("notes.dat"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o077, 0, "{mode:o}");
}

/// Settings read from `text`, as the root's `Liminal.toml`.
fn settings(root: &Utf8Path, text: &str) -> liminal_cli::Config {
    std::fs::write(root.join("Liminal.toml"), text).unwrap();
    liminal_cli::Config::parse(&root.join("Liminal.toml"), text).unwrap()
}

/// Every file under `dir` whose bytes hold `word`.
fn holding(dir: &Utf8Path, word: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(next) = stack.pop() {
        for entry in std::fs::read_dir(&next).unwrap() {
            let path = Utf8PathBuf::from_path_buf(entry.unwrap().path()).unwrap();
            if path.is_dir() {
                stack.push(path);
            } else if String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains(word) {
                found.push(path.into_string());
            }
        }
    }
    found
}

/// A draft is left out of everything the site writes: its page, the
/// graph, the search index, the sitemap, the feed, the index and the
/// frame of every page. With drafts on, it is in them.
#[test]
fn a_draft_is_in_no_file_of_the_site() {
    let root = scratch("draft-src");
    std::fs::create_dir_all(root.join("notes")).unwrap();
    std::fs::write(root.join("a.md"), "# A\n\n[the draft](notes/d.md)\n").unwrap();
    std::fs::write(
        root.join("notes/d.md"),
        "---\ndraft: true\ndate: 2026-01-01\n---\n# Zanzibarquux\n\nSecret zanzibarquux text.\n\n\
         [a](../a.md)\n",
    )
    .unwrap();
    std::fs::write(root.join("notes/e.md"), "# E\n").unwrap();
    let config = settings(
        &root,
        "[site]\nbase_url = \"https://e.com/\"\nfeed = true\n",
    );
    let out = scratch("draft-out");
    let built = build_site(&BuildOptions {
        graph: true,
        config: config.clone(),
        markdown: Markdown::Gfm,
        ..options(&root, &out)
    })
    .unwrap();
    assert_eq!(
        said(&built),
        [format!(
            "{}:3:1: warning[L0301]: link to a draft, which the site leaves out: notes/d.md",
            root.join("a.md")
        )]
    );
    assert!(out.join("graph.json").is_file());
    assert!(out.join("feed.xml").is_file());
    assert_eq!(holding(&out, "anzibarquux"), Vec::<String>::new());
    let graph = built.graph().unwrap();
    let view = GraphView::new(&graph).unwrap();
    assert_eq!(view.documents().len(), 2);

    let mut config = config;
    config.build.drafts = Some(true);
    let out = scratch("draft-out-on");
    let built = build_site(&BuildOptions {
        graph: true,
        config,
        markdown: Markdown::Gfm,
        ..options(&root, &out)
    })
    .unwrap();
    assert_eq!(said(&built), Vec::<String>::new());
    let found = holding(&out, "anzibarquux");
    for name in [
        "notes/d.html",
        "graph.json",
        "search-index.json",
        "feed.xml",
        "a.html",
    ] {
        // Compared with `/` separators, as Windows spells them either way.
        let want = out.join(name).as_str().replace('\\', "/");
        assert!(
            found.iter().any(|file| file.replace('\\', "/") == want),
            "{name}: {found:?}"
        );
    }
}

/// `[site] head` and `footer` name files inside the root that the site
/// may show: a link out of the root, or to a hidden file such as `.env`,
/// is refused with a problem, and nothing of the file is written.
#[cfg(unix)]
#[test]
fn partials_are_only_files_the_site_may_show() {
    use std::os::unix::fs::symlink;
    let root = scratch("partial-src");
    let outside = scratch("partial-outside");
    std::fs::write(outside.join("id_rsa"), "PRIVATE-KEY-OUTSIDE").unwrap();
    std::fs::write(root.join(".env"), "TOKEN=SECRET-IN-ENV").unwrap();
    std::fs::create_dir_all(root.join("parts")).unwrap();
    symlink(outside.join("id_rsa"), root.join("parts/out.html")).unwrap();
    symlink(root.join(".env"), root.join("parts/env.html")).unwrap();
    std::fs::write(root.join("parts/foot.html"), "<p>Footer text</p>\n").unwrap();
    std::fs::write(root.join("a.md"), "# A\n").unwrap();
    let config = settings(
        &root,
        "[site]\nhead = \"parts/out.html\"\nfooter = \"parts/env.html\"\n",
    );
    let out = scratch("partial-out");
    let built = build_site(&BuildOptions {
        config,
        markdown: Markdown::Gfm,
        ..options(&root, &out)
    })
    .unwrap();
    assert_eq!(
        said(&built),
        [
            "Liminal.toml:2:1: error[L0409]: `[site] head` names parts/out.html, which leads \
             out of the directory being built",
            "Liminal.toml:3:1: error[L0409]: `[site] footer` names parts/env.html, which leads \
             to a file or directory whose name starts with `.`",
        ]
        .map(|line| format!("{root}/{line}"))
    );
    assert_eq!(holding(&out, "SECRET"), Vec::<String>::new());
    assert_eq!(holding(&out, "PRIVATE"), Vec::<String>::new());

    // A path through a hidden directory is refused as the settings are read.
    let text = "[site]\nhead = \".git/config\"\nfooter = \"parts/foot.html\"\n";
    let config = settings(&root, text);
    assert_eq!(
        config
            .problems
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        [format!(
            "{root}/Liminal.toml:2:1: error[L0704]: `[site] head` names a file or directory \
             whose name starts with `.`: .git/config"
        )]
    );
    let out = scratch("partial-out-2");
    build_site(&BuildOptions {
        config,
        markdown: Markdown::Gfm,
        ..options(&root, &out)
    })
    .unwrap();
    let a = read(&out, "a.html");
    assert!(
        a.contains("<footer class=\"liminal-footer\">\n<p>Footer text</p>\n</footer>"),
        "{a}"
    );
    assert!(!out.join("parts/foot.html").exists());
}

/// The links in a head or footer partial are written from the root of the
/// site, and each page writes them relative to itself: a source names its
/// page. A URL elsewhere, a fragment alone, and a path that climbs out of
/// the root are kept as written, as is a tag in a comment.
#[test]
fn partial_links_are_relative_to_each_page() {
    let root = scratch("partial-links-src");
    std::fs::create_dir_all(root.join("parts")).unwrap();
    std::fs::create_dir_all(root.join("guide/deep")).unwrap();
    std::fs::write(
        root.join("parts/head.html"),
        "<link rel=\"stylesheet\" href=\"theme.css\">\n<link rel=\"icon\" href=\"/icon.svg?v=2\">\n",
    )
    .unwrap();
    std::fs::write(
        root.join("parts/foot.html"),
        "<p><a href=\"changelog.md#latest\">Changes</a> <a href='./guide/'>Guide</a> \
         <a href=\"/\">Home</a> <a href=\"https://e.com/x.md\">Out</a> <a href=\"#top\">Top</a> \
         <a href=\"../up.md\">Up</a> <img src=\"img/logo%20one.png\" alt=\"\"> \
         <!-- <a href=\"changelog.md\"> --></p>",
    )
    .unwrap();
    std::fs::write(root.join("theme.css"), "p {}\n").unwrap();
    std::fs::write(root.join("icon.svg"), "<svg/>").unwrap();
    std::fs::write(root.join("changelog.md"), "# Changes\n\n## Latest\n").unwrap();
    std::fs::write(root.join("a.md"), "# A\n").unwrap();
    std::fs::write(root.join("guide/deep/b.md"), "# B\n").unwrap();
    let config = settings(
        &root,
        "[site]\nhead = \"parts/head.html\"\nfooter = \"parts/foot.html\"\n",
    );
    let out = scratch("partial-links-out");
    let built = build_site(&BuildOptions {
        config,
        markdown: Markdown::Gfm,
        ..options(&root, &out)
    })
    .unwrap();
    assert_eq!(said(&built), Vec::<String>::new());
    let footer = |up: &str, guide: &str, home: &str| {
        format!(
            "<p><a href=\"{up}changelog.html#latest\">Changes</a> <a href='{guide}'>Guide</a> \
             <a href=\"{home}\">Home</a> <a href=\"https://e.com/x.md\">Out</a> \
             <a href=\"#top\">Top</a> <a href=\"../up.md\">Up</a> \
             <img src=\"{up}img/logo%20one.png\" alt=\"\"> <!-- <a href=\"changelog.md\"> --></p>"
        )
    };
    let a = read(&out, "a.html");
    assert!(
        a.contains("<link rel=\"stylesheet\" href=\"theme.css\">"),
        "{a}"
    );
    assert!(
        a.contains("<link rel=\"icon\" href=\"icon.svg?v=2\">"),
        "{a}"
    );
    assert!(a.contains(&footer("", "guide/", "./")), "{a}");
    let b = read(&out, "guide/deep/b.html");
    assert!(
        b.contains("<link rel=\"stylesheet\" href=\"../../theme.css\">"),
        "{b}"
    );
    assert!(
        b.contains("<link rel=\"icon\" href=\"../../icon.svg?v=2\">"),
        "{b}"
    );
    assert!(b.contains(&footer("../../", "../", "../../")), "{b}");
}

/// A date in front matter that is not a date is a warning in its file,
/// and the feed holds no markup from it.
#[test]
fn a_feed_date_cannot_write_markup() {
    let root = scratch("feed-date-src");
    std::fs::write(
        root.join("a.md"),
        "---\ndate: 2026-01-01T10:00:00.1</updated><x>\ntitle: \"]]> <b>\"\n---\n# A\n",
    )
    .unwrap();
    std::fs::write(
        root.join("b.md"),
        "---\ndate: 2026-01-02\ntitle: \"]]> <b>\"\n---\n# B\n",
    )
    .unwrap();
    let config = settings(
        &root,
        "[site]\nbase_url = \"https://e.com/\"\nfeed = true\n",
    );
    let out = scratch("feed-date-out");
    let built = build_site(&BuildOptions {
        config,
        markdown: Markdown::Gfm,
        ..options(&root, &out)
    })
    .unwrap();
    assert_eq!(
        said(&built),
        [format!(
            "{}:2:7: warning[L0410]: front matter `date` must be a date, not \
             \"2026-01-01T10:00:00.1</updated><x>\"",
            root.join("a.md")
        )]
    );
    let feed = read(&out, "feed.xml");
    assert!(
        !feed.contains("<x>") && !feed.contains("<b>") && !feed.contains("]]>"),
        "{feed}"
    );
    assert!(feed.contains("<title>]]&gt; &lt;b&gt;</title>"), "{feed}");
    assert_eq!(feed.matches("<entry>").count(), 1, "{feed}");
}

/// A page of the site's own for a missing page, `404.md` at the root,
/// becomes `404.html` and nothing else: no sidebar, previous or next link,
/// index, backlink, sitemap, feed or search index lists it.
#[test]
fn a_page_for_a_missing_page_is_only_404_html() {
    let root = scratch("not-found-src");
    std::fs::write(root.join("index.md"), "# Home\n\n[guide](guide.md)\n").unwrap();
    std::fs::write(root.join("guide.md"), "# Guide\n").unwrap();
    std::fs::write(
        root.join("404.md"),
        "---\ndate: 2026-01-01\n---\n# Lostpagequux\n\nGo [home](index.md) or to the [guide](guide.md).\n",
    )
    .unwrap();
    let config = settings(
        &root,
        "[site]\nbase_url = \"https://e.com/docs/\"\nfeed = true\n",
    );
    let out = scratch("not-found-out");
    let built = build_site(&BuildOptions {
        config,
        markdown: Markdown::Gfm,
        ..options(&root, &out)
    })
    .unwrap();
    assert_eq!(said(&built), Vec::<String>::new());
    let page = read(&out, "404.html");
    assert!(page.contains(">Lostpagequux</h1>"), "{page}");
    assert!(
        page.contains("<base href=\"https://e.com/docs/\">"),
        "{page}"
    );
    assert!(page.contains("<a href=\"index.html\">home</a>"), "{page}");
    assert!(
        !page.contains("rel=\"prev\"") && !page.contains("rel=\"next\""),
        "{page}"
    );
    // Only the page itself names it.
    assert_eq!(
        holding(&out, "Lostpagequux"),
        [out.join("404.html").into_string()]
    );
    assert!(!read(&out, "sitemap.xml").contains("404"));
    let guide = read(&out, "guide.html");
    assert!(!guide.contains("404.html"), "{guide}");
    assert!(guide.contains("Linked from"), "{guide}");
}

/// A page of data is titled by what it says of itself, where its dialect
/// lets it: a PGN game's `Event` (or its players), a JSON object's `title`.
/// An Org file's `#+TITLE:` titles its page. Any other page without a
/// title is named for its file, never by its path, so a sidebar lists a
/// folder's pages by title alone.
#[test]
fn pages_of_data_and_org_are_titled_without_their_path() {
    let root = scratch("data-titles-src");
    for dir in ["chess", "reading", "data", "garden"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    let opera = std::fs::read_to_string(repo().join("examples/chess/opera.pgn")).unwrap();
    std::fs::write(root.join("chess/opera.pgn"), &opera).unwrap();
    std::fs::write(
        root.join("chess/casual.pgn"),
        "[Event \"?\"]\n[White \"Ann\"]\n[Black \"Bo\"]\n[Result \"*\"]\n\n1. e4 *\n",
    )
    .unwrap();
    std::fs::write(
        root.join("reading/reading-list.csv"),
        "title,finished\nWalden,2026-05-30\n",
    )
    .unwrap();
    std::fs::write(
        root.join("data/club.json"),
        "{\"title\": \"Club  roster\", \"members\": 3}\n",
    )
    .unwrap();
    std::fs::write(root.join("data/plain.json"), "[1, 2]\n").unwrap();
    std::fs::write(
        root.join("garden/plan.org"),
        "#+TITLE: Garden plan\n\n* Beds\nFour of them.\n",
    )
    .unwrap();
    let out = scratch("data-titles-out");
    let built = build(&root, &out);
    assert_eq!(said(&built), Vec::<String>::new());
    for (page, title) in [
        ("chess/opera.html", "A Night at the Opera"),
        ("chess/casual.html", "Ann \u{2013} Bo"),
        ("reading/reading-list.html", "Reading list"),
        ("data/club.html", "Club roster"),
        ("data/plain.html", "Plain"),
        ("garden/plan.html", "Garden plan"),
    ] {
        let html = read(&out, page);
        assert!(
            html.contains(&format!("<title>{title}</title>")),
            "{page}: {html}"
        );
        // The sidebar lists the page by its title alone.
        let name = page.rsplit('/').next().unwrap();
        assert!(
            html.contains(&format!(
                "<li><a href=\"{name}\" aria-current=\"page\">{title}</a></li>"
            )),
            "{page}: {html}"
        );
    }
    // A page of data is headed with its title; an Org page with its own
    // headings is not given another.
    assert!(read(&out, "chess/opera.html").contains("<h1>A Night at the Opera</h1>"));
    assert!(!read(&out, "garden/plan.html").contains("<h1>Garden plan</h1>"));
    let index = read(&out, "index.html");
    assert!(
        index.contains("<a href=\"reading/reading-list.html\">Reading list</a>"),
        "{index}"
    );
    assert!(!index.contains(">reading/reading-list.csv<"), "{index}");
}

/// A URL in raw HTML, an `href`, `src` or `poster`, is checked and points
/// at the site's page as a Markdown link's does, also in a quote; one in a
/// comment is left alone. Ids raw HTML gives are kept from headings, and
/// one given twice is reported.
#[test]
fn raw_html_links_and_ids_are_checked_as_markdown_ones_are() {
    let root = scratch("raw-html-src");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(
        root.join("index.md"),
        "# Home\n\n## Setup\n\n<a id=\"setup\"></a>\n\n<div id=\"d2\">a</div>\n<div id=\"d2\">b</div>\n\n\
         See <a href=\"sub/page.md#intro\">the page</a> and <img src=\"missing.png\" alt=\"x\">.\n\n\
         <p><a href='nope.md'>gone</a> <a href=\"https://e.com/a.md\">out</a> \
         <a href=\"#setup\">here</a> <a href=\"#nothing\">no</a></p>\n\n\
         <!-- <a href=\"commented.md\"> -->\n",
    )
    .unwrap();
    std::fs::write(
        root.join("sub/page.md"),
        "# Page\n\n## Intro\n\n> <a href=\"../index.md?x=1&amp;y=2#setup\">up</a>\n",
    )
    .unwrap();
    let out = scratch("raw-html-out");
    let built = build(&root, &out);
    let index = root.join("index.md");
    assert_eq!(
        said(&built),
        [
            format!(
                "{index}:7:10: error[L0401]: id #d2 is given to more than one element of index.html"
            ),
            format!(
                "{index}:8:10: error[L0401]: id #d2 is given to more than one element of index.html"
            ),
            format!("{index}:10:60: error[L0301]: broken local link to missing.png"),
            format!("{index}:12:13: error[L0301]: broken local link to nope.md"),
            format!(
                "{index}:12:103: error[L0302]: link fragment #nothing matches nothing in index.md"
            ),
        ]
    );
    let home = read(&out, "index.html");
    for written in [
        "<h2 id=\"setup-1\">Setup</h2>",
        "<a id=\"setup\"></a>",
        "<a href=\"sub/page.html#intro\">the page</a>",
        "<img src=\"missing.png\" alt=\"x\">",
        "<a href='nope.md'>gone</a>",
        "<a href=\"https://e.com/a.md\">out</a>",
        "<a href=\"#setup\">here</a>",
        "<!-- <a href=\"commented.md\"> -->",
    ] {
        assert!(home.contains(written), "{written} in {home}");
    }
    let page = read(&out, "sub/page.html");
    assert!(
        page.contains("<a href=\"../index.html?x=1&amp;y=2#setup\">up</a>"),
        "{page}"
    );
    assert!(page.contains("Linked from"), "{page}");
    // `lim compile` writes raw HTML as it is written.
    let compiled =
        liminal_cli::compile_file(&index, liminal_cli::CompileTarget::Html, None).unwrap();
    let html = String::from_utf8(compiled.output).unwrap();
    assert!(html.contains("<a href=\"sub/page.md#intro\">"), "{html}");
}

/// A link in raw HTML that is not written as it is spelled, as in a quote,
/// whose `>`s the HTML leaves out, is reported where it is spelled and
/// still points at the site's page.
#[test]
fn raw_html_links_in_a_quote_are_found_where_they_are_spelled() {
    let root = scratch("raw-html-quoted-src");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(
        root.join("index.md"),
        "# Home\n\n> <div>\n> <a href=\"sub/page.md\">p</a> <a href=\"gone.md\">g</a>\n> </div>\n",
    )
    .unwrap();
    std::fs::write(root.join("sub/page.md"), "# Page\n").unwrap();
    let out = scratch("raw-html-quoted-out");
    let built = build(&root, &out);
    let index = root.join("index.md");
    assert_eq!(
        said(&built),
        [format!(
            "{index}:4:40: error[L0301]: broken local link to gone.md"
        )]
    );
    let home = read(&out, "index.html");
    assert!(
        home.contains("<a href=\"sub/page.html\">p</a> <a href=\"gone.md\">g</a>"),
        "{home}"
    );
}
