//! Loading a directory: the options the language server reads with (a
//! shallow root, a cap on files, passing over what cannot be read, files
//! whose text the caller holds), and analyses made on another thread.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::sync::Mutex;

use camino::Utf8Path;
use liminal_workspace::config::Config;
use liminal_workspace::{
    LoadOptions, Loaded, Reading, Workspace, WorkspaceOptions, load, load_with,
};

fn write(root: &Utf8Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = root.join(name);
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        fs::write(path, text).expect("write");
    }
}

fn pages(loaded: &Loaded) -> Vec<String> {
    loaded
        .workspace
        .files()
        .map(|file| file.name.clone())
        .collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn a_root_is_read_shallow_or_capped_as_asked() {
    let dir = liminal_scratch::ScratchDir::new("load-options").expect("scratch");
    let root = dir.path();
    write(
        root,
        &[
            ("a.md", "[b](b.md) [c](sub/c.md)\n"),
            ("b.md", "# B\n"),
            ("sub/c.md", "# C\n"),
            ("target/x.md", "# X\n"),
            ("node_modules/y.md", "# Y\n"),
            (".hidden.md", "# H\n"),
        ],
    );
    let config = Config::default();
    let all = load(root, &config, &LoadOptions::default()).expect("load");
    // As `lim build` reads: `target` and dot-files are left out, and
    // `node_modules` is not.
    assert_eq!(
        pages(&all),
        ["a.md", "b.md", "node_modules/y.md", "sub/c.md"]
    );
    assert!(!all.truncated());

    let shallow = LoadOptions {
        shallow: true,
        ..LoadOptions::default()
    };
    let shallow = load(root, &config, &shallow).expect("load");
    assert_eq!(pages(&shallow), ["a.md", "b.md"]);
    // A link into a directory left out says so, as one into an excluded
    // directory does.
    let problems: Vec<String> = shallow
        .workspace
        .problems("a.md")
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(shallow.may_hold("b.md"));
    assert!(!shallow.may_hold("sub/c.md"));

    let capped = LoadOptions {
        max_files: Some(2),
        ..LoadOptions::default()
    };
    let capped = load(root, &config, &capped).expect("load");
    assert!(capped.truncated());
    assert_eq!(capped.workspace.files().count(), 2);
}

/// A walk that stops at its cap has read the files nearest the root first,
/// and a link to a file it did not read, but which is on disk, is not
/// called broken (a project's own pages beside a deep vendored tree).
#[test]
fn a_capped_walk_reads_near_files_first_and_trusts_the_disk() {
    let dir = liminal_scratch::ScratchDir::new("load-capped-near").expect("scratch");
    let root = dir.path();
    let mut files = vec![
        (
            "index.md".to_owned(),
            "[plan](plan.md) [deep](a/b/c/d/z.md) [gone](gone.md)\n".to_owned(),
        ),
        ("plan.md".to_owned(), "# Plan\n".to_owned()),
    ];
    for n in 0..30 {
        files.push((format!("a/b/c/d/page{n:02}.md"), format!("# Page {n}\n")));
    }
    files.push(("a/b/c/d/z.md".to_owned(), "# Z\n".to_owned()));
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(n, t)| (n.as_str(), t.as_str()))
        .collect();
    write(root, &borrowed);
    let capped = LoadOptions {
        max_files: Some(10),
        ..LoadOptions::default()
    };
    let loaded = load(root, &Config::default(), &capped).expect("load");
    assert!(loaded.truncated());
    let names = pages(&loaded);
    assert!(names.contains(&"index.md".to_owned()), "{names:?}");
    assert!(names.contains(&"plan.md".to_owned()), "{names:?}");
    assert!(!names.contains(&"a/b/c/d/z.md".to_owned()), "{names:?}");
    // z.md was not read but is there; gone.md is not there at all.
    let problems: Vec<String> = loaded
        .workspace
        .problems("index.md")
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("gone.md"), "{problems:?}");
}

/// Only plain names under the root are looked for on disk: not a path
/// out of it, not one through a symbolic link.
#[cfg(unix)]
#[test]
fn unread_targets_are_looked_for_only_inside_the_root() {
    let dir = liminal_scratch::ScratchDir::new("load-capped-inside").expect("scratch");
    let root = dir.path().join("root");
    let outside = dir.path().join("outside");
    write(&outside, &[("secret.md", "# S\n"), ("sub/s.md", "# S\n")]);
    let mut files = vec![(
        "index.md".to_owned(),
        "[a](link.md) [b](linked/s.md) [c](/../outside/secret.md)\n".to_owned(),
    )];
    for n in 0..30 {
        files.push((format!("deep/page{n:02}.md"), format!("# Page {n}\n")));
    }
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(n, t)| (n.as_str(), t.as_str()))
        .collect();
    write(&root, &borrowed);
    std::os::unix::fs::symlink(outside.join("secret.md"), root.join("link.md")).expect("link");
    std::os::unix::fs::symlink(outside.join("sub"), root.join("linked")).expect("link");
    let capped = LoadOptions {
        max_files: Some(5),
        ..LoadOptions::default()
    };
    let loaded = load(&root, &Config::default(), &capped).expect("load");
    assert!(loaded.truncated());
    let problems: Vec<String> = loaded
        .workspace
        .problems("index.md")
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(problems.len(), 3, "{problems:?}");
}

#[test]
fn a_change_matters_only_where_the_walk_reads() {
    let dir = liminal_scratch::ScratchDir::new("load-may-hold").expect("scratch");
    let root = dir.path();
    write(root, &[("a.md", "# A\n")]);
    let config = Config {
        build: liminal_workspace::config::BuildConfig {
            exclude: vec!["drafts".to_owned()],
            ..Default::default()
        },
        ..Config::default()
    };
    let options = LoadOptions {
        out: root.join("site"),
        ..LoadOptions::default()
    };
    let loaded = load(root, &config, &options).expect("load");
    for name in ["a.md", "docs/b.md", "docs", "target", "notes/target.md"] {
        assert!(loaded.may_hold(name), "{name}");
    }
    for name in [
        ".git/index",
        "docs/.draft.md",
        "target/x.md",
        "site/index.html",
        "drafts/a.md",
        "docs/drafts",
        "Liminal.toml",
        "../a.md",
        "a//b.md",
    ] {
        assert!(!loaded.may_hold(name), "{name}");
    }
}

#[test]
fn files_the_caller_holds_are_neither_read_nor_removed() {
    let dir = liminal_scratch::ScratchDir::new("load-held").expect("scratch");
    let root = dir.path();
    write(root, &[("a.md", "# A\n"), ("b.md", "# B\n")]);
    let heard = Mutex::new(Vec::new());
    let progress = |done, total| heard.lock().expect("lock").push((done, total));
    let reading = Reading {
        progress: &progress,
        ..Reading::default()
    };
    let mut loaded =
        load_with(root, &Config::default(), &LoadOptions::default(), reading).expect("load");
    assert_eq!(*heard.lock().expect("lock"), [(0, 2), (2, 2)]);
    let _ = loaded.workspace.update("a.md", "# Held\n");
    fs::write(root.join("a.md"), "# Disk\n").expect("write");
    fs::remove_file(root.join("b.md")).expect("remove");
    let held = |name: &str| name == "a.md" || name == "b.md";
    let reading = Reading {
        held: &held,
        ..Reading::default()
    };
    let changed = loaded
        .refresh_with(&set(&["a.md", "b.md"]), reading)
        .expect("refresh");
    assert!(changed.files.is_empty() && changed.removed.is_empty());
    assert_eq!(&*loaded.workspace.file("a.md").expect("a").text, "# Held\n");
    assert!(loaded.workspace.file("b.md").is_some());
    // Let go, the disk is read again.
    let changed = loaded.refresh(&set(&["a.md", "b.md"])).expect("refresh");
    assert_eq!(changed.removed, set(&["b.md"]));
    assert_eq!(&*loaded.workspace.file("a.md").expect("a").text, "# Disk\n");
}

#[cfg(unix)]
#[test]
fn nothing_is_read_through_a_symbolic_link_and_unreadable_directories_may_be_passed_over() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    let dir = liminal_scratch::ScratchDir::new("load-links").expect("scratch");
    let outside = liminal_scratch::ScratchDir::new("load-outside").expect("scratch");
    let root = dir.path();
    write(root, &[("a.md", "# A\n"), ("locked/b.md", "# B\n")]);
    write(outside.path(), &[("secret.md", "# Secret\n")]);
    symlink(outside.path().join("secret.md"), root.join("link.md")).expect("link");
    symlink(outside.path(), root.join("dir")).expect("link");
    let keep_going = LoadOptions {
        keep_going: true,
        ..LoadOptions::default()
    };
    let mut loaded = load(root, &Config::default(), &keep_going).expect("load");
    assert_eq!(pages(&loaded), ["a.md", "locked/b.md"]);
    // A page that turns into a link is gone.
    fs::remove_file(root.join("a.md")).expect("remove");
    symlink(outside.path().join("secret.md"), root.join("a.md")).expect("link");
    let changed = loaded.refresh(&set(&["a.md"])).expect("refresh");
    assert_eq!(changed.removed, set(&["a.md"]));
    // A directory that cannot be read fails a build, and is passed over
    // when asked (unless permissions do not hold, as for root).
    let locked = root.join("locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("mode");
    if fs::read_dir(&locked).is_err() {
        assert!(load(root, &Config::default(), &LoadOptions::default()).is_err());
        let loaded = load(root, &Config::default(), &keep_going).expect("load");
        assert_eq!(pages(&loaded), Vec::<String>::new());
    }
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).expect("mode");
}

#[test]
fn an_analysis_made_on_another_thread_is_put_in_as_an_update_would() {
    let make = || {
        let mut workspace = Workspace::new(common::registry(), WorkspaceOptions::default());
        workspace.load(vec![
            ("a.md".to_owned(), "[x](b.md#x)\n".into()),
            ("b.md".to_owned(), "# Y\n".into()),
        ]);
        workspace
    };
    let mut workspace = make();
    assert_eq!(workspace.problems("a.md").len(), 1);
    let analyzer = workspace.analyzer();
    let analysis = std::thread::spawn(move || analyzer.analyze("b.md", "# X\n"))
        .join()
        .expect("thread")
        .expect("a dialect reads it");
    let by_update = make().update("b.md", "# X\n");
    let by_insert = workspace.insert(analysis.clone());
    assert_eq!(by_insert, by_update);
    assert_eq!(workspace.problems("a.md").len(), 0);
    // The same analysis again changes nothing.
    assert_eq!(
        workspace.insert(analysis),
        liminal_workspace::Changed::default()
    );
}
