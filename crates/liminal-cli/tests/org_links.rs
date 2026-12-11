//! `lim build` over Org pages: Org's `file:` links to local files become
//! links between pages, and a missing target is reported.

use camino::Utf8PathBuf;
use liminal_cir::view::GraphView;
use liminal_cli::{BuildOptions, Markdown, build_site};
use liminal_hir::reserved;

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
        root: root.clone(),
        out: out.clone(),
        receipts: None,
        markdown: Markdown::CommonMark,
    })
    .unwrap();
    assert_eq!(
        built.diagnostics,
        [
            "3:3: broken local link to nope.org",
            "5:3: Org heading and search links are not resolved; left as written: \
             file:sub/page.org::*Page",
            "6:3: Org heading and search links are not resolved; left as written: *Home",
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
    let view = GraphView::new(&built.graph).unwrap();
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
        root: root.clone(),
        out: scratch("md-out"),
        receipts: None,
        markdown: Markdown::CommonMark,
    })
    .unwrap();
    assert_eq!(
        built.diagnostics,
        [format!(
            "{}:1:1: broken local link to *Home",
            root.join("a.md")
        )]
    );
}
