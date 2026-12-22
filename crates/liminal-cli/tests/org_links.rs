//! `lim build` over Org pages: Org's `file:` links to local files become
//! links between pages, a missing target is reported, and headings get ids
//! that a `#fragment` can name.

use camino::Utf8PathBuf;
use liminal_cir::view::GraphView;
use liminal_cli::{BuildOptions, Built, Markdown, build_site};
use liminal_hir::reserved;

/// The problems found, as `lim` prints them.
fn said(built: &Built) -> Vec<String> {
    built.diagnostics.iter().map(ToString::to_string).collect()
}

/// A fresh, empty scratch directory for one test.
fn scratch(name: &str) -> Utf8PathBuf {
    let dir = Utf8PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("org-links-tests")
        .join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn org_file_links_are_local_links() {
    let root = scratch("src");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(
        root.join("a.org"),
        "* Home\n- [[file:sub/page.org][page]]\n- [[file:nope.org][missing]]\n- [[sub/page.org][bare]]\n- [[file:sub/page.org::*Page][search]]\n- [[*Home][heading]]\n",
    )
    .unwrap();
    std::fs::write(root.join("sub/page.org"), "* Page\n").unwrap();
    let out = scratch("out");
    let built = build_site(&BuildOptions {
        styles: Vec::new(),
        default_style: true,
        root: root.clone(),
        out: out.clone(),
        graph: false,
        receipts: None,
        markdown: Markdown::CommonMark,
        exclude: Vec::new(),
        config: liminal_cli::Config::default(),
    })
    .unwrap();
    assert_eq!(
        said(&built),
        [
            "3:3: error[L0301]: broken local link to nope.org",
            "5:3: note[L0304]: Org heading and search links are not resolved; left as written: \
             file:sub/page.org::*Page",
            "6:3: note[L0304]: Org heading and search links are not resolved; left as written: *Home",
        ]
        .map(|line| format!("{}:{line}", root.join("a.org")))
    );
    let page = std::fs::read_to_string(out.join("a.html")).unwrap();
    assert!(
        page.contains("<a href=\"sub/page.html\">page</a>"),
        "{page}"
    );
    assert!(
        page.contains("<a href=\"sub/page.html\">bare</a>"),
        "{page}"
    );
    assert!(page.contains("<a href=\"nope.org\">missing</a>"), "{page}");
    // A search is kept as written: resolving it means finding the heading
    // by its text, which `lim build` does not do yet, though headings have
    // ids. It is not called broken, since the heading may well be there.
    assert!(page.contains("<a href=\"*Home\">heading</a>"), "{page}");
    assert!(
        page.contains("<a href=\"file:sub/page.org::*Page\">search</a>"),
        "{page}"
    );
    let graph = built.graph().unwrap();
    let view = GraphView::new(&graph).unwrap();
    let links = view
        .relations()
        .filter(|relation| relation.kind() == reserved::LINKS_TO)
        .map(|relation| {
            relation
                .target()
                .str_attr(reserved::PATH)
                .unwrap()
                .to_owned()
        })
        .collect::<Vec<_>>();
    assert_eq!(links, ["sub/page.org", "sub/page.org"]);
}

/// `*name` and `file:a::b` are searches in Org only: a Markdown link to
/// `*name` names a file.
#[test]
fn searches_are_org_links_only() {
    let root = scratch("md-src");
    std::fs::write(root.join("a.md"), "[x](*Home)\n").unwrap();
    let built = build_site(&BuildOptions {
        styles: Vec::new(),
        default_style: true,
        root: root.clone(),
        out: scratch("md-out"),
        graph: false,
        receipts: None,
        markdown: Markdown::CommonMark,
        exclude: Vec::new(),
        config: liminal_cli::Config::default(),
    })
    .unwrap();
    assert_eq!(
        said(&built),
        [format!(
            "{}:1:1: error[L0301]: broken local link to *Home",
            root.join("a.md")
        )]
    );
}

/// Org headings have ids in pages, and a link to one with a `#fragment`,
/// in the same file or another, is checked as any fragment is.
#[test]
fn fragments_name_org_heading_ids() {
    let root = scratch("ids-src");
    std::fs::write(
        root.join("a.org"),
        "* First\n- [[#second-heading][here]]\n- [[file:b.org#other][there]]\n- [[#nope]]\n\
         ** TODO Second heading :tag:\n",
    )
    .unwrap();
    std::fs::write(root.join("b.org"), "* Other\n").unwrap();
    let out = scratch("ids-out");
    let built = build_site(&BuildOptions {
        styles: Vec::new(),
        default_style: true,
        root: root.clone(),
        out: out.clone(),
        graph: false,
        receipts: None,
        markdown: Markdown::CommonMark,
        exclude: Vec::new(),
        config: liminal_cli::Config::default(),
    })
    .unwrap();
    assert_eq!(
        said(&built),
        [format!(
            "{}:4:3: error[L0302]: link fragment #nope matches nothing in a.org",
            root.join("a.org")
        )]
    );
    let page = std::fs::read_to_string(out.join("a.html")).unwrap();
    assert!(page.contains("<h1 id=\"first\">First</h1>"), "{page}");
    assert!(
        page.contains(
            "<h2 id=\"second-heading\"><span class=\"org-keyword org-todo\">TODO</span> \
             Second heading <span class=\"org-tags\"><span class=\"liminal-sr\">Tags:</span> \
             <span class=\"org-tag\">tag</span></span></h2>"
        ),
        "{page}"
    );
    assert!(
        page.contains("<a href=\"#second-heading\">here</a>"),
        "{page}"
    );
    assert!(
        page.contains("<a href=\"b.html#other\">there</a>"),
        "{page}"
    );
}
