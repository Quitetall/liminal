//! Reading a directory git tracks files in, with no `[site]` table, by a
//! repository's rules: only the files git tracks are read, tracked
//! dot-files among them, a symbolic link is a name for where it leads, and
//! a link to any path the repository shows is good, as on GitHub.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::process::Command;

use camino::Utf8Path;
use liminal_workspace::config::Config;
use liminal_workspace::{LoadOptions, Loaded, Rules, load};

fn write(root: &Utf8Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = root.join(name);
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        fs::write(path, text).expect("write");
    }
}

/// Run git in `root` as the walk does, with no repository but `root`'s.
fn git(root: &Utf8Path, args: &[&str]) {
    let status = Command::new("git")
        .args(["-c", "core.autocrlf=false", "-c", "init.defaultBranch=main"])
        .arg("-C")
        .arg(root.as_std_path())
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?}");
}

/// A repository at `root` tracking `files`, written first.
fn repository(root: &Utf8Path, files: &[(&str, &str)]) {
    write(root, files);
    git(root, &["init", "-q"]);
    let names: Vec<&str> = files.iter().map(|(name, _)| *name).collect();
    let mut add = vec!["add", "--"];
    add.extend(names);
    git(root, &add);
}

fn repository_rules() -> LoadOptions {
    LoadOptions {
        registry: Some(std::sync::Arc::new(common::registry())),
        rules: Rules::Repository,
        ..LoadOptions::default()
    }
}

fn pages(loaded: &Loaded) -> BTreeSet<String> {
    loaded
        .workspace
        .files()
        .map(|file| file.name.clone())
        .collect()
}

fn problems(loaded: &Loaded, name: &str) -> Vec<String> {
    loaded
        .workspace
        .problems(name)
        .iter()
        .map(ToString::to_string)
        .collect()
}

#[test]
fn only_what_git_tracks_is_read_and_any_tracked_path_may_be_linked_to() {
    let dir = liminal_scratch::ScratchDir::new("repo-read").expect("scratch");
    let root = dir.path();
    repository(
        root,
        &[
            (
                "README.md",
                "[docs](docs/) [ci](.github/workflows/ci.yml) [notes](.notes.md)\n\
                 [vendor](vendor) [deep](vendor/lib/src.c)\n",
            ),
            ("docs/guide.md", "# Guide\n"),
            (".github/workflows/ci.yml", "on: push\n"),
            (".notes.md", "[gone](gone.md)\n"),
        ],
    );
    // A submodule: a commit git tracks, with no files of its own here.
    git(
        root,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            "160000,0123456789abcdef0123456789abcdef01234567,vendor",
        ],
    );
    write(
        root,
        &[
            ("scratch/broken.json", "{"),
            ("scratch/page.md", "[nowhere](nowhere.md)\n"),
        ],
    );
    let loaded = load(root, &Config::default(), &repository_rules()).expect("load");
    assert_eq!(loaded.rules(), Rules::Repository);
    let read = pages(&loaded);
    for name in ["README.md", ".notes.md", "docs/guide.md"] {
        assert!(read.contains(name), "{name} read: {read:?}");
    }
    assert!(
        !read.iter().any(|name| name.starts_with("scratch/")),
        "{read:?}"
    );
    // A directory with no index, a tracked dot-file and a submodule are
    // all paths the repository shows; a link into a submodule is not
    // followed.
    assert_eq!(problems(&loaded, "README.md"), Vec::<String>::new());
    let gone = problems(&loaded, ".notes.md");
    assert_eq!(gone.len(), 1, "{gone:?}");
    assert!(gone[0].contains("broken local link to gone.md"), "{gone:?}");
    assert!(
        loaded
            .problems()
            .iter()
            .all(|p| !p.to_string().contains("scratch"))
    );

    // The same tree by a site's rules: dot-files are not read, and a
    // directory link needs an index.
    let site = LoadOptions {
        rules: Rules::Site,
        ..repository_rules()
    };
    let loaded = load(root, &Config::default(), &site).expect("load");
    assert_eq!(loaded.rules(), Rules::Site);
    assert!(pages(&loaded).contains("scratch/page.md"));
    let said = problems(&loaded, "README.md");
    assert!(said.iter().any(|p| p.contains("docs/")), "{said:?}");
}

#[test]
fn a_link_to_a_file_git_does_not_track_says_so_until_it_is_added() {
    let dir = liminal_scratch::ScratchDir::new("repo-untracked").expect("scratch");
    let root = dir.path();
    repository(
        root,
        &[("index.md", "[new](new.md) [ignored](out/report.md)\n")],
    );
    write(
        root,
        &[
            ("new.md", "# New\n"),
            (".gitignore", "out/\n"),
            ("out/report.md", "# Report\n"),
        ],
    );
    let mut loaded = load(root, &Config::default(), &repository_rules()).expect("load");
    let said = problems(&loaded, "index.md");
    assert_eq!(said.len(), 2, "{said:?}");
    for problem in &said {
        assert!(
            problem.contains("link to a path git does not track"),
            "{said:?}"
        );
    }
    git(root, &["add", "--", "new.md"]);
    loaded.refresh(&BTreeSet::new()).expect("refresh");
    assert!(pages(&loaded).contains("new.md"));
    let said = problems(&loaded, "index.md");
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("out/report.md"), "{said:?}");
}

#[cfg(unix)]
#[test]
fn a_tracked_symbolic_link_is_a_name_for_where_it_leads() {
    use std::os::unix::fs::symlink;
    let dir = liminal_scratch::ScratchDir::new("repo-links").expect("scratch");
    let root = dir.path().join("root");
    let outside = dir.path().join("outside");
    write(&outside, &[("secret.md", "# Secret\n")]);
    write(
        &root,
        &[
            (
                "index.md",
                "[a](alias.md#real) [b](alias.md#nothing) [c](shelf/) \
                 [d](away.md) [e](dangling.md)\n",
            ),
            ("atoms/real.md", "# Real\n"),
            ("atoms/more.md", "# More\n"),
        ],
    );
    symlink("atoms/real.md", root.join("alias.md")).expect("link");
    symlink("atoms", root.join("shelf")).expect("link");
    symlink(outside.join("secret.md"), root.join("away.md")).expect("link");
    symlink("nothing-here.md", root.join("dangling.md")).expect("link");
    git(&root, &["init", "-q"]);
    git(&root, &["add", "--", "."]);
    let loaded = load(&root, &Config::default(), &repository_rules()).expect("load");
    let read = pages(&loaded);
    // A link is read where it leads, never through itself, and never
    // outside the root.
    assert_eq!(
        read,
        ["atoms/more.md", "atoms/real.md", "index.md"]
            .map(str::to_owned)
            .into()
    );
    let said = problems(&loaded, "index.md");
    // The fragment is looked for in the page the link leads to.
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("#nothing"), "{said:?}");
}

#[test]
fn settings_with_a_site_table_or_no_tracked_files_keep_a_sites_rules() {
    let dir = liminal_scratch::ScratchDir::new("repo-site").expect("scratch");
    let repo = dir.path().join("repo");
    repository(
        &repo,
        &[("index.md", "[docs](docs/)\n"), ("docs/a.md", "# A\n")],
    );
    let settings = repo.join("Liminal.toml");
    let site = Config::parse(&settings, "[site]\n").expect("settings");
    assert!(site.is_site);
    let loaded = load(&repo, &site, &repository_rules()).expect("load");
    assert_eq!(loaded.rules(), Rules::Site);
    assert_eq!(problems(&loaded, "index.md").len(), 1);

    // Settings with no `[site]` table read a repository by its rules.
    let plain = Config::parse(&settings, "[build]\nmarkdown = \"gfm\"\n").expect("settings");
    assert!(!plain.is_site);
    let loaded = load(&repo, &plain, &repository_rules()).expect("load");
    assert_eq!(loaded.rules(), Rules::Repository);
    assert_eq!(problems(&loaded, "index.md"), Vec::<String>::new());

    // A folder git tracks nothing in, inside a repository or not.
    let untracked = repo.join("drafts");
    write(
        &untracked,
        &[("index.md", "[docs](docs/)\n"), ("docs/a.md", "# A\n")],
    );
    let elsewhere = dir.path().join("plain");
    write(
        &elsewhere,
        &[("index.md", "[docs](docs/)\n"), ("docs/a.md", "# A\n")],
    );
    for root in [&untracked, &elsewhere] {
        let loaded = load(root, &Config::default(), &repository_rules()).expect("load");
        assert_eq!(loaded.rules(), Rules::Site, "{root}");
        assert_eq!(problems(&loaded, "index.md").len(), 1, "{root}");
    }
}

#[test]
fn git_lists_only_the_root_and_leaves_out_what_the_walk_would() {
    let dir = liminal_scratch::ScratchDir::new("repo-subdir").expect("scratch");
    let repo = dir.path();
    repository(
        repo,
        &[
            ("top.md", "# Top\n"),
            (
                "book/index.md",
                "[top](../top.md) [old](old/) [built](site/) [ch](chapter.md)\n",
            ),
            ("book/extra.md", "# Extra\n"),
            ("book/old/page.md", "# Old\n"),
            ("book/site/.liminal-site", ""),
            ("book/site/index.html", "<p>built</p>\n"),
            ("book/chapter.md", "# Chapter\n"),
        ],
    );
    // A file a sparse checkout leaves out of the work tree is still the
    // repository's.
    git(
        repo,
        &["update-index", "--skip-worktree", "--", "book/chapter.md"],
    );
    fs::remove_file(repo.join("book/chapter.md")).expect("remove");
    let config = Config::parse(
        &repo.join("book/Liminal.toml"),
        "[build]\nexclude = [\"old\"]\n",
    )
    .expect("settings");
    let loaded = load(&repo.join("book"), &config, &repository_rules()).expect("load");
    assert_eq!(loaded.rules(), Rules::Repository);
    assert_eq!(
        pages(&loaded),
        ["extra.md", "index.md"].map(str::to_owned).into()
    );
    let said = problems(&loaded, "index.md");
    assert_eq!(said.len(), 3, "{said:?}");
    assert!(said[0].contains("leaves the directory"), "{said:?}");
    assert!(said[1].contains("left out"), "{said:?}");
    assert!(said[2].contains("left out"), "{said:?}");
    let book = load(
        &repo.join("book"),
        &config,
        &LoadOptions {
            max_files: Some(1),
            ..repository_rules()
        },
    )
    .expect("load");
    assert!(book.truncated());
}

/// What git lists is read only where the work tree is as git says: a
/// tracked file under a directory that is a symbolic link on disk is not
/// read, wherever the link leads.
#[cfg(unix)]
#[test]
fn nothing_is_read_through_a_directory_that_became_a_symbolic_link() {
    let dir = liminal_scratch::ScratchDir::new("repo-swapped").expect("scratch");
    let root = dir.path().join("root");
    let outside = dir.path().join("outside");
    write(&outside, &[("notes.md", "[secret](nowhere-secret.md)\n")]);
    repository(
        &root,
        &[
            ("index.md", "[n](notes/notes.md)\n"),
            ("notes/notes.md", "# Notes\n"),
        ],
    );
    fs::remove_dir_all(root.join("notes")).expect("remove");
    std::os::unix::fs::symlink(&outside, root.join("notes")).expect("link");
    let loaded = load(&root, &Config::default(), &repository_rules()).expect("load");
    assert_eq!(pages(&loaded), ["index.md"].map(str::to_owned).into());
    let all: Vec<String> = loaded.problems().iter().map(ToString::to_string).collect();
    assert!(all.iter().all(|p| !p.contains("secret")), "{all:?}");
}

/// A link is followed once: links whose targets' names, with `\` in them,
/// would read as each other's names do not lead round in a circle.
#[cfg(unix)]
#[test]
fn a_symbolic_link_is_followed_once() {
    use std::os::unix::fs::symlink;
    let dir = liminal_scratch::ScratchDir::new("repo-circle").expect("scratch");
    let root = dir.path();
    write(
        root,
        &[
            ("index.md", "[one](a/b) [two](x/y)\n"),
            ("x\\y", "x\n"),
            ("a\\b", "a\n"),
        ],
    );
    fs::create_dir_all(root.join("a")).expect("dir");
    fs::create_dir_all(root.join("x")).expect("dir");
    symlink("../x\\y", root.join("a/b")).expect("link");
    symlink("../a\\b", root.join("x/y")).expect("link");
    git(root, &["init", "-q"]);
    git(root, &["add", "--", "."]);
    let loaded = load(root, &Config::default(), &repository_rules()).expect("load");
    assert_eq!(problems(&loaded, "index.md"), Vec::<String>::new());
}

/// git runs nothing the repository's settings name: not the file system
/// monitor, which reading the index would otherwise run.
#[cfg(unix)]
#[test]
fn git_runs_no_command_the_repository_names() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = liminal_scratch::ScratchDir::new("repo-monitor").expect("scratch");
    let root = dir.path().join("root");
    repository(&root, &[("index.md", "# Index\n")]);
    let ran = dir.path().join("ran");
    let hook = dir.path().join("monitor.sh");
    fs::write(&hook, format!("#!/bin/sh\ntouch '{ran}'\n")).expect("hook");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o700)).expect("mode");
    git(&root, &["config", "core.fsmonitor", hook.as_str()]);
    // The monitor runs for git itself, so the test can fail.
    git(&root, &["status", "--short"]);
    assert!(ran.as_std_path().exists(), "git ran the monitor");
    fs::remove_file(&ran).expect("remove");
    let loaded = load(&root, &Config::default(), &repository_rules()).expect("load");
    assert_eq!(loaded.rules(), Rules::Repository);
    assert!(!ran.as_std_path().exists(), "lim had git run the monitor");
}

/// A hand-made index can list paths git never writes: one up out of the
/// root, or from the file system's root. They are not read.
#[test]
fn a_path_out_of_the_root_in_the_index_is_not_read() {
    let dir = liminal_scratch::ScratchDir::new("repo-crafted").expect("scratch");
    let root = dir.path().join("root");
    write(
        dir.path(),
        &[("escape.md", "[secret](nowhere-secret.md)\n")],
    );
    write(&root, &[("ok.md", "# Ok\n")]);
    git(&root, &["init", "-q"]);
    // An index written by hand, its checksum left out as `index.skipHash`
    // lets it be.
    git(&root, &["config", "index.skipHash", "true"]);
    let mut names: Vec<&[u8]> = vec![b"../escape.md", b"/abs.md", b"ok.md"];
    names.sort_unstable();
    let mut index = b"DIRC".to_vec();
    index.extend(2u32.to_be_bytes());
    index.extend(u32::try_from(names.len()).expect("count").to_be_bytes());
    for name in names {
        let start = index.len();
        for field in [0, 0, 0, 0, 0, 0, 0o100_644, 0, 0, 0u32] {
            index.extend(field.to_be_bytes());
        }
        index.extend([0; 20]);
        index.extend(u16::try_from(name.len()).expect("length").to_be_bytes());
        index.extend(name);
        let len = index.len() - start;
        index.extend(std::iter::repeat_n(0, 8 - len % 8));
    }
    index.extend([0; 20]);
    fs::write(root.join(".git/index"), index).expect("index");
    let listed = Command::new("git")
        .arg("-C")
        .arg(root.as_std_path())
        .args(["ls-files", "-z"])
        .output()
        .expect("git runs");
    if !String::from_utf8_lossy(&listed.stdout).contains("../escape.md") {
        // A git older than 2.40 reads no index without its checksum.
        eprintln!("skipped: this git does not list a hand-made index");
        return;
    }
    let loaded = load(&root, &Config::default(), &repository_rules()).expect("load");
    assert_eq!(loaded.rules(), Rules::Repository);
    assert_eq!(pages(&loaded), ["ok.md"].map(str::to_owned).into());
    let all: Vec<String> = loaded.problems().iter().map(ToString::to_string).collect();
    assert!(all.iter().all(|p| !p.contains("secret")), "{all:?}");
}
