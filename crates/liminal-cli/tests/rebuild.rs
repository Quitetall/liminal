//! A site built again after its files change is the site a build from
//! scratch writes, and only the files whose bytes changed are written.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cli::{BuildOptions, Built, Markdown, SiteBuilder, build_site};

fn repo() -> PathBuf {
    std::fs::canonicalize(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap()
}

fn scratch(name: &str) -> Utf8PathBuf {
    let dir = Utf8PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("rebuild-tests")
        .join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn options(root: &Utf8Path, out: &Utf8Path) -> BuildOptions {
    BuildOptions {
        styles: Vec::new(),
        default_style: true,
        root: root.to_owned(),
        out: out.to_owned(),
        graph: false,
        receipts: None,
        markdown: Markdown::Gfm,
        exclude: Vec::new(),
        config: liminal_cli::Config::default(),
    }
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
                let name = path
                    .strip_prefix(dir)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                files.insert(name, std::fs::read(&path).unwrap());
            }
        }
    }
    files
}

/// Copy every file under `from` to `to`.
fn copy_tree(from: &Path, to: &Path) {
    for (name, bytes) in tree(from) {
        let path = to.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
}

fn said(built: &Built) -> Vec<String> {
    built.diagnostics.iter().map(ToString::to_string).collect()
}

/// Build `root` from scratch into a new directory, and compare what it
/// writes and says with `out` and `built`.
fn same_as_from_scratch(root: &Utf8Path, out: &Utf8Path, built: &Built, step: &str) {
    let fresh = Utf8PathBuf::from(format!("{out}-fresh"));
    if fresh.exists() {
        std::fs::remove_dir_all(&fresh).unwrap();
    }
    let scratch = build_site(&options(root, &fresh)).unwrap();
    assert_eq!(said(built), said(&scratch), "{step}: problems");
    assert_eq!(built.summary(), scratch.summary(), "{step}: summary");
    assert_eq!(built.pages, scratch.pages, "{step}: pages");
    assert_eq!(built.assets, scratch.assets, "{step}: assets");
    let rebuilt = tree(out.as_std_path());
    let expected = tree(fresh.as_std_path());
    let names = |tree: &BTreeMap<String, Vec<u8>>| tree.keys().cloned().collect::<Vec<_>>();
    assert_eq!(names(&rebuilt), names(&expected), "{step}: files");
    for (name, bytes) in &expected {
        assert!(
            rebuilt[name] == *bytes,
            "{step}: {name} differs:\n{}\n---\n{}",
            String::from_utf8_lossy(&rebuilt[name]),
            String::from_utf8_lossy(bytes)
        );
    }
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn a_rebuild_writes_what_a_build_from_scratch_writes() {
    let root = scratch("site");
    copy_tree(&repo().join("examples/site"), root.as_std_path());
    let write = |name: &str, text: &str| {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(
        "a.md",
        "# A\n\nSee [b](b.md#part), [notes](notes/) and [c](c.md).\n",
    );
    write("b.md", "# B\n\nText.\n\n## Part\n\nMore.\n");
    write("c.md", "# C\n\n![image](img.png)\n");
    write("notes/README.md", "# Notes\n\n[up](../a.md)\n");
    std::fs::write(root.join("img.png"), [1, 2, 3]).unwrap();
    let out = Utf8PathBuf::from(format!("{root}-out"));
    if out.exists() {
        std::fs::remove_dir_all(&out).unwrap();
    }
    let (mut builder, built) = SiteBuilder::new(&options(&root, &out)).unwrap();
    same_as_from_scratch(&root, &out, &built, "the first build");

    // Text that changes nothing else writes one page.
    write("b.md", "# B\n\nOther text.\n\n## Part\n\nMore.\n");
    let built = builder.rebuild(&set(&["b.md"])).unwrap();
    same_as_from_scratch(&root, &out, &built, "an edit");
    assert_eq!(built.files_written, 1);

    // The same bytes write nothing.
    let built = builder.rebuild(&set(&["b.md"])).unwrap();
    assert_eq!(built.files_written, 0);

    let steps: [(&str, &[(&str, Option<&str>)]); 8] = [
        (
            "a heading renamed",
            &[("b.md", Some("# B\n\nOther text.\n\n## Section\n"))],
        ),
        ("a title changed", &[("b.md", Some("# Bee\n\n## Part\n"))]),
        (
            "a page added",
            &[("d.md", Some("# D\n\n[a](a.md) [b](b.html)\n"))],
        ),
        ("a page removed", &[("c.md", None)]),
        (
            "a link to a page now there",
            &[("c.md", Some("# C again\n"))],
        ),
        (
            "a shared position changed",
            &[("positions/mate.fen", Some("8/8/8/8/8/8/8/K6k w - - 0 1\n"))],
        ),
        (
            "an index page added",
            &[("index.md", None), ("notes/index.md", Some("# In\n"))],
        ),
        (
            "a page that takes another's",
            &[("img.md", Some("# Img\n")), ("img.png", None)],
        ),
    ];
    for (step, changes) in steps {
        let mut changed = BTreeSet::new();
        for (name, text) in changes {
            match text {
                Some(text) => write(name, text),
                None => std::fs::remove_file(root.join(name)).unwrap(),
            }
            changed.insert((*name).to_owned());
        }
        let built = builder.rebuild(&changed).unwrap();
        same_as_from_scratch(&root, &out, &built, step);
    }

    // An asset's new bytes are copied.
    std::fs::write(root.join("notes/data.bin"), [9, 9]).unwrap();
    builder.rebuild(&set(&["notes/data.bin"])).unwrap();
    std::fs::write(root.join("notes/data.bin"), [8]).unwrap();
    let built = builder.rebuild(&set(&["notes/data.bin"])).unwrap();
    same_as_from_scratch(&root, &out, &built, "an asset changed");
    assert_eq!(std::fs::read(out.join("notes/data.bin")).unwrap(), [8]);
}

#[test]
fn a_rebuild_starts_anew_when_the_output_is_gone() {
    let root = scratch("gone");
    std::fs::write(root.join("a.md"), "# A\n").unwrap();
    let out = Utf8PathBuf::from(format!("{root}-out"));
    if out.exists() {
        std::fs::remove_dir_all(&out).unwrap();
    }
    let (mut builder, _) = SiteBuilder::new(&options(&root, &out)).unwrap();
    std::fs::remove_dir_all(&out).unwrap();
    let built = builder.rebuild(&BTreeSet::new()).unwrap();
    same_as_from_scratch(&root, &out, &built, "after the output was removed");
}
