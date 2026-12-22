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
    same_as_built_anew(&options(root, out), built, step);
}

/// Build with `options` from scratch into a new directory, and compare
/// what it writes and says with `options.out` and `built`.
fn same_as_built_anew(options: &BuildOptions, built: &Built, step: &str) {
    let out = &options.out;
    let fresh = Utf8PathBuf::from(format!("{out}-fresh"));
    if fresh.exists() {
        std::fs::remove_dir_all(&fresh).unwrap();
    }
    let scratch = build_site(&BuildOptions {
        out: fresh.clone(),
        ..options.clone()
    })
    .unwrap();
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

/// A step: what it is, and each file it writes, or removes with `None`.
type Step<'a> = (&'a str, &'a [(&'a str, Option<&'a str>)]);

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

    // Text that changes nothing else writes one page, and the search
    // index that holds its words.
    write("b.md", "# B\n\nOther text.\n\n## Part\n\nMore.\n");
    let built = builder.rebuild(&set(&["b.md"])).unwrap();
    same_as_from_scratch(&root, &out, &built, "an edit");
    assert_eq!(built.files_written, 2);

    // The same bytes write nothing.
    let built = builder.rebuild(&set(&["b.md"])).unwrap();
    assert_eq!(built.files_written, 0);

    let steps: [Step<'_>; 14] = [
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
        (
            "a page in a new directory",
            &[("deep/er/new.md", Some("# New\n\n[a](../../a.md)\n"))],
        ),
        ("a landing page removed", &[("notes/README.md", None)]),
        (
            "a landing page added",
            &[("deep/README.md", Some("# Deep\n"))],
        ),
        ("a directory emptied", &[("deep/er/new.md", None)]),
        (
            "the generated index replaced",
            &[("index.md", Some("# Home\n\n[b](b.md)\n"))],
        ),
        (
            "a page renamed",
            &[("b.md", None), ("bee.md", Some("# Bee\n\n## Part\n"))],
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

/// With settings that use what the front matter says (order, drafts,
/// dates, descriptions, contents), a feed, partials and a favicon, a
/// rebuild after each edit still writes what a build from scratch writes.
#[test]
#[allow(clippy::too_many_lines)]
fn a_rebuild_with_site_settings_writes_what_a_build_from_scratch_writes() {
    let root = scratch("settings");
    let write = |name: &str, text: &str| {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let settings = "[site]\ntitle = \"Notes\"\nbase_url = \"https://example.com/notes\"\n\
                    feed = true\nhead = \"_head.html\"\n\n[nav]\norder = [\"guide\", \"b.md\"]\n";
    write("Liminal.toml", settings);
    write("_head.html", "<meta name=\"x\" content=\"1\">\n");
    write(
        "a.md",
        "---\ndate: 2026-01-02\n---\n# A\n\nSee [b](b.md) and [c](c.md).\n",
    );
    write(
        "b.md",
        "---\ndescription: About B\n---\n# B\n\nText.\n\n- [ ] Read B\n",
    );
    write("c.md", "---\norder: 1\n---\n# C\n\n[guide](guide/one.md)\n");
    write("guide/one.md", "# One\n\n## x\n\n## y\n\n## z\n\n## w\n");
    write("guide/two.md", "# Two\n");
    // A page of query blocks shows what other pages hold.
    write(
        "tasks.md",
        "# Tasks\n\n```lim-query\nkind:task sort:text\n```\n\n\
         ```lim-query title=\"Headings\"\nkind:heading text:one,two path:guide\n```\n\n\
         ```lim-query\nlinks-to:b.md kind:heading\n```\n",
    );
    let config = liminal_cli::Config::parse(&root.join("Liminal.toml"), settings).unwrap();
    let out = Utf8PathBuf::from(format!("{root}-out"));
    if out.exists() {
        std::fs::remove_dir_all(&out).unwrap();
    }
    let options = BuildOptions {
        config,
        ..options(&root, &out)
    };
    let (mut builder, built) = SiteBuilder::new(&options).unwrap();
    same_as_built_anew(&options, &built, "the first build");
    for name in [
        "feed.xml",
        "sitemap.xml",
        "robots.txt",
        "guide/index.html",
        "404.html",
    ] {
        assert!(out.join(name).is_file(), "{name}");
    }
    assert!(!out.join("_head.html").exists());

    let steps: [Step<'_>; 19] = [
        (
            "a task added",
            &[(
                "c.md",
                Some("---\norder: 1\n---\n# C\n\n[guide](guide/one.md)\n\n- [ ] Ask C\n"),
            )],
        ),
        (
            "a task done",
            &[(
                "c.md",
                Some("---\norder: 1\n---\n# C\n\n[guide](guide/one.md)\n\n- [x] Ask C\n"),
            )],
        ),
        (
            "a page made a draft",
            &[(
                "b.md",
                Some("---\ndraft: true\n---\n# B\n\nText.\n\n- [ ] Read B\n"),
            )],
        ),
        (
            "a draft made a page again",
            &[(
                "b.md",
                Some("---\ndescription: Now B\n---\n# B\n\nText.\n\n- [ ] Read B\n"),
            )],
        ),
        (
            "an order changed",
            &[(
                "c.md",
                Some("---\norder: 9\n---\n# C\n\n[guide](guide/one.md)\n\n- [x] Ask C\n"),
            )],
        ),
        (
            "the title of a page with a task changed",
            &[(
                "c.md",
                Some("---\norder: 9\n---\n# Sea\n\n[guide](guide/one.md)\n\n- [x] Ask C\n"),
            )],
        ),
        (
            "a link added to a section",
            &[("guide/two.md", Some("# Two\n\nSee [b](../b.md).\n"))],
        ),
        (
            "a query changed",
            &[(
                "tasks.md",
                Some(
                    "# Tasks\n\n```lim-query\nkind:task,heading -text:tasks sort:-text limit:4\n```\n",
                ),
            )],
        ),
        (
            "a date added",
            &[(
                "guide/two.md",
                Some("---\ndate: 2026-02-03T04:05:06Z\n---\n# Two\n"),
            )],
        ),
        (
            "contents turned off",
            &[(
                "guide/one.md",
                Some("---\ntoc: false\n---\n# One\n\n## x\n\n## y\n\n## z\n\n## w\n"),
            )],
        ),
        (
            "contents asked for",
            &[(
                "a.md",
                Some("---\ndate: 2026-01-02\ntoc: true\n---\n# A\n\n## Part\n\nSee [b](b.md).\n"),
            )],
        ),
        (
            "the head partial changed",
            &[("_head.html", Some("<meta name=\"x\" content=\"2\">\n"))],
        ),
        (
            "a robots.txt of its own",
            &[("robots.txt", Some("User-agent: *\nDisallow: /\n"))],
        ),
        ("a favicon", &[("favicon.ico", Some("icon"))]),
        (
            "an index page for a folder",
            &[("guide/index.md", Some("# The guide\n"))],
        ),
        (
            "the folder's index page removed",
            &[("guide/index.md", None)],
        ),
        ("robots.txt removed", &[("robots.txt", None)]),
        (
            "a page moved into a new folder",
            &[("c.md", None), ("more/c.md", Some("# C\n\n- [x] Ask C\n"))],
        ),
        ("a page of query blocks removed", &[("tasks.md", None)]),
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
        same_as_built_anew(&options, &built, step);
    }
}

/// A page and a copied file that would write one file: the page wins
/// (L0402). When the page is withdrawn, as a draft or by removing it, the
/// copied file takes its place at the next rebuild, though it did not
/// change, and the page's text is not left in the site.
#[test]
fn a_rebuild_after_a_collision_writes_what_now_wins() {
    let root = scratch("collided");
    std::fs::write(root.join("a.md"), "# Withdrawn text\n").unwrap();
    std::fs::write(root.join("a.html"), "<p>copied</p>\n").unwrap();
    std::fs::write(root.join("b.md"), "# B\n").unwrap();
    let out = Utf8PathBuf::from(format!("{root}-out"));
    if out.exists() {
        std::fs::remove_dir_all(&out).unwrap();
    }
    let (mut builder, built) = SiteBuilder::new(&options(&root, &out)).unwrap();
    assert!(said(&built).iter().any(|line| line.contains("L0402")));
    assert!(
        std::fs::read_to_string(out.join("a.html"))
            .unwrap()
            .contains("Withdrawn text")
    );

    std::fs::write(
        root.join("a.md"),
        "---\ndraft: true\n---\n# Withdrawn text\n",
    )
    .unwrap();
    let built = builder.rebuild(&set(&["a.md"])).unwrap();
    assert_eq!(
        std::fs::read_to_string(out.join("a.html")).unwrap(),
        "<p>copied</p>\n"
    );
    same_as_from_scratch(&root, &out, &built, "after the page became a draft");

    std::fs::write(root.join("a.md"), "# Withdrawn text\n").unwrap();
    builder.rebuild(&set(&["a.md"])).unwrap();
    std::fs::remove_file(root.join("a.md")).unwrap();
    let built = builder.rebuild(&set(&["a.md"])).unwrap();
    assert_eq!(
        std::fs::read_to_string(out.join("a.html")).unwrap(),
        "<p>copied</p>\n"
    );
    same_as_from_scratch(&root, &out, &built, "after the page was removed");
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

/// A symbolic link planted in the site, at a page's place or a
/// directory's, is replaced, never written through: nothing outside the
/// output directory changes, and the site is what a build from scratch
/// writes.
#[cfg(unix)]
#[test]
fn a_rebuild_never_writes_through_a_symbolic_link() {
    use std::os::unix::fs::symlink;
    let root = scratch("links");
    std::fs::create_dir_all(root.join("notes")).unwrap();
    std::fs::write(root.join("a.md"), "# A\n\n[b](b.md)\n").unwrap();
    std::fs::write(root.join("b.md"), "# B\n").unwrap();
    std::fs::write(root.join("notes/c.md"), "# C\n").unwrap();
    std::fs::write(root.join("notes/d.md"), "# D\n").unwrap();
    let outside = scratch("links-outside");
    std::fs::write(outside.join("b.html"), "outside").unwrap();
    std::fs::create_dir_all(outside.join("notes")).unwrap();
    std::fs::write(outside.join("notes/c.html"), "outside too").unwrap();
    let before = tree(outside.as_std_path());
    let out = Utf8PathBuf::from(format!("{root}-out"));
    if out.exists() {
        std::fs::remove_dir_all(&out).unwrap();
    }
    let (mut builder, _) = SiteBuilder::new(&options(&root, &out)).unwrap();

    // A page's file, and a directory of pages, made links to elsewhere.
    std::fs::remove_file(out.join("b.html")).unwrap();
    symlink(outside.join("b.html"), out.join("b.html")).unwrap();
    std::fs::remove_dir_all(out.join("notes")).unwrap();
    symlink(outside.join("notes"), out.join("notes")).unwrap();
    std::fs::write(root.join("b.md"), "# B\n\nChanged.\n").unwrap();
    std::fs::write(root.join("notes/c.md"), "# C\n\nChanged.\n").unwrap();
    let built = builder.rebuild(&set(&["b.md", "notes/c.md"])).unwrap();
    assert_eq!(tree(outside.as_std_path()), before, "outside the site");
    for path in ["b.html", "notes"] {
        let kind = std::fs::symlink_metadata(out.join(path))
            .unwrap()
            .file_type();
        assert!(!kind.is_symlink(), "{path} is still a link");
    }
    same_as_from_scratch(&root, &out, &built, "after links were planted");

    // The output directory itself made a link is refused.
    let moved = Utf8PathBuf::from(format!("{out}-moved"));
    if moved.exists() {
        std::fs::remove_dir_all(&moved).unwrap();
    }
    std::fs::rename(&out, &moved).unwrap();
    symlink(&moved, &out).unwrap();
    let error = builder.rebuild(&set(&["b.md"])).unwrap_err();
    assert!(error.to_string().contains("symbolic link"), "{error}");
    std::fs::remove_file(&out).unwrap();
}

/// An output directory given as a symbolic link is refused however it is
/// written, `link/` and `link/.` too, by the program and the library, and
/// nothing is written through it.
#[cfg(unix)]
#[test]
fn an_output_directory_that_is_a_link_is_refused_however_written() {
    use std::os::unix::fs::symlink;
    let root = scratch("out-link");
    std::fs::write(root.join("a.md"), "# A\n").unwrap();
    // One link to a directory that holds a file, one to an empty one.
    let full = scratch("out-link-full");
    std::fs::write(full.join("keep.txt"), "keep").unwrap();
    let empty = scratch("out-link-empty");
    let work = scratch("out-link-work");
    symlink(&full, work.join("full")).unwrap();
    symlink(&empty, work.join("empty")).unwrap();
    for (link, outside) in [("full", &full), ("empty", &empty)] {
        let before = tree(outside.as_std_path());
        for out in ["/", "/.", "//", "/./"].map(|end| format!("{link}{end}")) {
            let run = std::process::Command::new(env!("CARGO_BIN_EXE_lim"))
                .current_dir(&work)
                .args(["build", root.as_str(), "--out", &out])
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&run.stderr);
            assert!(!run.status.success(), "--out {out}: {said}");
            assert!(said.contains("symbolic link"), "--out {out}: {said}");
            assert_eq!(tree(outside.as_std_path()), before, "--out {out}");

            let error = build_site(&options(&root, &work.join(&out))).unwrap_err();
            assert!(
                error.to_string().contains("symbolic link"),
                "{out}: {error}"
            );
            assert!(SiteBuilder::new(&options(&root, &work.join(&out))).is_err());
            assert_eq!(tree(outside.as_std_path()), before, "{out}");
        }
    }
}
