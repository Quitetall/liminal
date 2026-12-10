//! `lim build` over Org pages: Org's `file:` links to local files become
//! links between pages, and a missing target is reported.

use camino::Utf8PathBuf;
use liminal_cir::view::GraphView;
use liminal_cli::{BuildOptions, build_site};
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
        "* Home\n- [[file:sub/page.org][page]]\n- [[file:nope.org][missing]]\n- [[sub/page.org][bare]]\n- [[file:sub/page.org::*Page][search]]\n",
    )
    .unwrap();
    std::fs::write(root.join("sub/page.org"), "* Page\n").unwrap();
    let out = scratch("out");
    let built = build_site(&BuildOptions {
        root: root.clone(),
        out: out.clone(),
        receipts: None,
    })
    .unwrap();
    assert_eq!(
        built.diagnostics,
        [format!(
            "{}:3:3: broken local link to nope.org",
            root.join("a.org")
        )]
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
    // A search is kept as written: resolving it needs heading ids.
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
