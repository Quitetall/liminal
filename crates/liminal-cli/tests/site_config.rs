//! `Liminal.toml`, `lim init` and `lim check`: where a site's root is
//! found, what its settings change, how the command line wins over them,
//! and what `lim check` reports and exits with.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// `lim ARGS`, run in `dir`.
fn lim_in(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

/// Standard error, without the line that ends a build or check that did
/// its work (`built 2 pages in 0.01 s → site/`, `checked 2 files: no
/// problems, in 0.01 s`), whose time differs from run to run, and with
/// Windows' path separators written as `/` so one expectation serves every
/// system. `cli.rs` tests that line.
fn stderr(output: &Output) -> String {
    let text = String::from_utf8_lossy(&output.stderr).into_owned();
    let text = if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text
    };
    let body = text.strip_suffix('\n').unwrap_or(&text);
    let (before, last) = body.rsplit_once('\n').unwrap_or(("", body));
    let done = (last.starts_with("built ") || last.starts_with("checked "))
        && (last.contains(" s → ") || last.ends_with(" s"));
    if done {
        if before.is_empty() {
            String::new()
        } else {
            format!("{before}\n")
        }
    } else {
        text
    }
}

/// A fresh scratch directory holding `files`.
fn scratch(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("site-config")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (file, text) in files {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        safe(&path);
    }
    dir
}

/// Make `path` and its directory writable by their owner alone, as a found
/// `Liminal.toml` must be, whatever the umask.
fn safe(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let dir = path.parent().unwrap();
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Every file under `dir`, by relative path.
fn tree(dir: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let name = path.strip_prefix(root).unwrap().to_string_lossy();
                out.push(name.replace('\\', "/"));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

#[test]
fn init_writes_a_site_that_checks_and_builds() {
    let dir = scratch("init", &[]);
    let output = lim_in(&dir, &["init", "my-notes"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        stderr(&output),
        "wrote my-notes/Liminal.toml\nwrote my-notes/index.md\n\
         wrote my-notes/notes/first-note.md\nwrote my-notes/.gitignore\n\
         next: `cd my-notes`, run `lim serve`, then open the address it prints\n"
    );
    let site = dir.join("my-notes");
    assert_eq!(
        tree(&site),
        [
            ".gitignore",
            "Liminal.toml",
            "index.md",
            "notes/first-note.md"
        ]
    );
    assert!(read(&site.join("Liminal.toml")).contains("title = \"my-notes\""));
    assert_eq!(
        read(&site.join(".gitignore")),
        "# What lim build writes.\n/site/\n"
    );

    let check = lim_in(&site, &["check"]);
    assert_eq!(check.status.code(), Some(0), "{}", stderr(&check));
    assert_eq!(stderr(&check), "");
    let check = lim_in(&site, &["check", "--strict"]);
    assert_eq!(check.status.code(), Some(0), "{}", stderr(&check));

    // Built from below its root, into the `out` of its settings.
    let build = lim_in(&site.join("notes"), &["build", "--strict"]);
    assert_eq!(build.status.code(), Some(0), "{}", stderr(&build));
    assert_eq!(
        stderr(&build),
        "reading .., the directory of ../Liminal.toml\n"
    );
    let index = read(&site.join("site/index.html"));
    assert!(
        index.contains("<title>Welcome · my-notes</title>"),
        "{index}"
    );
    assert!(
        index.contains("aria-current=\"page\">my-notes</a>"),
        "{index}"
    );
    assert!(
        index.contains("<a href=\"notes/first-note.html\">first note</a>"),
        "{index}"
    );
    assert!(!site.join("site/Liminal.toml").exists());
    assert!(site.join("notes/site").read_dir().is_err());
}

#[test]
fn init_overwrites_nothing() {
    let dir = scratch(
        "init-refused",
        &[("index.md", "# Mine\n"), (".gitignore", "x\n")],
    );
    let output = lim_in(&dir, &["init"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert_eq!(
        stderr(&output),
        "index.md: error[L0705]: lim init would overwrite this file, so it wrote nothing\n  \
         help: run lim init in a new or empty directory, or move the file away first\n\
         .gitignore: error[L0705]: lim init would overwrite this file, so it wrote nothing\n  \
         help: run lim init in a new or empty directory, or move the file away first\n"
    );
    assert_eq!(tree(&dir), [".gitignore", "index.md"]);
    assert_eq!(read(&dir.join("index.md")), "# Mine\n");
}

#[test]
fn the_command_line_wins_over_the_settings() {
    let dir = scratch(
        "flags",
        &[
            (
                "Liminal.toml",
                "[build]\nmarkdown = \"gfmx\"\nout = \"public\"\nexclude = [\"drafts\", \"nothing\"]\n\
                 [style]\ncss = [\"a.css\"]\ndefault = false\n",
            ),
            ("index.md", "# Home {#top}\n"),
            ("drafts/d.md", "# Draft\n"),
            ("a.css", "p {}\n"),
            ("b.css", "p {}\n"),
        ],
    );
    // The settings: gfmx, `public`, drafts left out, a.css and no default
    // style; an exclude of the settings that matches nothing is no problem.
    let output = lim_in(&dir, &["build", "--strict"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    let page = read(&dir.join("public/index.html"));
    assert!(page.contains("<h1 id=\"top\">Home</h1>"), "{page}");
    assert!(
        page.contains("<link rel=\"stylesheet\" href=\"a.css\">"),
        "{page}"
    );
    assert!(!page.contains("<style>"), "{page}");
    assert!(!dir.join("public/drafts").exists());

    // The flags: gfm, `elsewhere`, b.css after a.css; an exclude given
    // that matches nothing is a warning, which --strict counts.
    let output = lim_in(
        &dir,
        &[
            "build",
            ".",
            "--out",
            "elsewhere",
            "--markdown",
            "gfm",
            "--style",
            "b.css",
            "--exclude",
            "nope",
            "--strict",
        ],
    );
    assert_eq!(output.status.code(), Some(4), "{}", stderr(&output));
    assert!(
        stderr(&output)
            .starts_with(".: warning[L0404]: --exclude nope matched no file or directory\n"),
        "{}",
        stderr(&output)
    );
    let page = read(&dir.join("elsewhere/index.html"));
    assert!(
        page.contains("<h1 id=\"home-top\">Home {#top}</h1>"),
        "{page}"
    );
    let a = page.find("href=\"a.css\"").unwrap();
    let b = page.find("href=\"b.css\"").unwrap();
    assert!(a < b, "{page}");
    assert!(!dir.join("elsewhere/drafts").exists());
}

#[test]
fn a_site_title_frames_every_page() {
    let dir = scratch(
        "title",
        &[
            (
                "Liminal.toml",
                "[site]\ntitle = \"Chess <notes>\"\nlang = \"en\"\n",
            ),
            ("index.md", "# Chess \\<notes\\>\n"),
            ("a/b.md", "# Bee\n"),
        ],
    );
    let output = lim_in(&dir, &["build", "--out", "out"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let index = read(&dir.join("out/index.html"));
    // A page with the site's own title is not titled twice.
    assert!(
        index.contains("<title>Chess &lt;notes&gt;</title>"),
        "{index}"
    );
    let page = read(&dir.join("out/a/b.html"));
    assert!(
        page.contains("<title>Bee · Chess &lt;notes&gt;</title>"),
        "{page}"
    );
    assert!(
        page.contains("<a href=\"../index.html\">Chess &lt;notes&gt;</a>"),
        "{page}"
    );
}

#[test]
fn a_wrong_setting_is_a_problem_at_its_key() {
    let dir = scratch(
        "wrong",
        &[
            (
                "Liminal.toml",
                "[site]\ntitel = \"x\"\n[build]\nout = \"out\"\nexclude = \"drafts\"\n",
            ),
            ("index.md", "# Home\n"),
        ],
    );
    let output = lim_in(&dir, &["build"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        stderr(&output),
        "Liminal.toml:2:1: error[L0702]: `titel` is not a key of [site]\n  \
         help: did you mean `title`? The keys of [site] are title, base_url, lang, \
         description, favicon, head, footer, index, feed\n\
         Liminal.toml:5:1: error[L0703]: `[build] exclude` must be a list of strings, not a \
         string\n  help: write it like exclude = [\"drafts\"]\n\
         2 problems in 1 of 2 files\n"
    );
    assert!(dir.join("out/index.html").is_file());
    let check = lim_in(&dir, &["check"]);
    assert_eq!(check.status.code(), Some(4), "{}", stderr(&check));

    std::fs::write(dir.join("Liminal.toml"), "[site\n").unwrap();
    safe(&dir.join("Liminal.toml"));
    for command in ["build", "check"] {
        let output = lim_in(&dir, &[command, "--message-format", "json"]);
        assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
        let line: serde_json::Value =
            serde_json::from_str(stderr(&output).lines().next().unwrap()).unwrap();
        assert_eq!(line["code"], "L0701", "{line}");
        assert_eq!(line["file"], "Liminal.toml", "{line}");
        assert_eq!(line["line"], 1, "{line}");
    }
}

#[test]
fn build_needs_somewhere_to_write() {
    let dir = scratch("no-out", &[("index.md", "# Home\n")]);
    let output = lim_in(&dir, &["build"]);
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("give -o SITE"),
        "{}",
        stderr(&output)
    );
    assert_eq!(tree(&dir), ["index.md"]);
}

#[test]
fn check_exits_4_on_errors_and_writes_nothing() {
    let dir = scratch(
        "check",
        &[
            ("docs/a.md", "# A\n\n[x](gone.md) [y](b.md#nope)\n"),
            ("docs/b.md", "# B\n"),
            ("docs/c.org", "* C\n[[*Home]]\n"),
            ("clean/a.md", "# A\n\n[b](b.md)\n"),
            ("clean/b.md", "# B\n"),
            ("warned/a.md", "# A\n"),
            ("warned/latin.md", "Caf\u{e9}"),
        ],
    );
    std::fs::write(dir.join("warned/latin.md"), b"Caf\xe9\n").unwrap();
    let before = tree(&dir);

    let output = lim_in(&dir, &["check", "docs"]);
    assert_eq!(output.status.code(), Some(4), "{}", stderr(&output));
    // A file's problems read from top to bottom, files in order.
    let firsts: Vec<String> = stderr(&output)
        .lines()
        .filter(|line| !line.starts_with("  "))
        .map(|line| line.splitn(3, ": ").take(2).collect::<Vec<_>>().join(": "))
        .collect();
    assert_eq!(
        firsts,
        [
            "docs/a.md:3:1: error[L0301]",
            "docs/a.md:3:14: error[L0302]",
            "docs/c.org:2:1: note[L0304]",
            "3 problems in 2 of 3 files",
        ]
    );

    // Notes never fail it; warnings do with --strict.
    for (dir_name, strict, status) in [
        ("clean", false, 0),
        ("clean", true, 0),
        ("warned", false, 0),
        ("warned", true, 4),
    ] {
        let mut args = vec!["check", dir_name];
        if strict {
            args.push("--strict");
        }
        let output = lim_in(&dir, &args);
        assert_eq!(
            output.status.code(),
            Some(status),
            "{args:?}: {}",
            stderr(&output)
        );
    }
    let org = scratch("check-org", &[("a.org", "* A\n[[*Home]]\n")]);
    let output = lim_in(&org, &["check", "--strict"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let output = lim_in(&org, &["build", "--out", "site", "--strict"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "a note does not fail --strict"
    );

    let json = lim_in(&dir, &["check", "docs", "--message-format", "json"]);
    assert_eq!(json.status.code(), Some(4));
    for line in stderr(&json).lines() {
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        assert!(
            value["type"] == "problem" || value["type"] == "note",
            "{value}"
        );
    }
    assert_eq!(tree(&dir), before, "lim check writes nothing");
}

/// Two files that would write one page are a problem among the rest, in
/// `lim check` and in `lim build`, which still writes the site and fails
/// with `--strict`.
#[test]
fn check_reports_a_collision_as_a_problem() {
    let dir = scratch(
        "check-collide",
        &[
            ("r.md", "# R\n"),
            ("r.json", "{}\n"),
            ("r.json.md", "# J\n"),
            ("a.md", "[x](gone.md)\n"),
        ],
    );
    let output = lim_in(&dir, &["check"]);
    assert_eq!(output.status.code(), Some(4), "{}", stderr(&output));
    let report = stderr(&output);
    assert!(
        report.starts_with(
            "error[L0402]: r.json and r.json.md would both be written to r.json.html; the build \
             writes the one from r.json\n"
        ),
        "{report}"
    );
    assert!(report.contains("\na.md:1:1: error[L0301]"), "{report}");
    let build = lim_in(&dir, &["build", "--out", "site"]);
    assert_eq!(build.status.code(), Some(0), "{}", stderr(&build));
    assert!(
        stderr(&build).contains("error[L0402]"),
        "{}",
        stderr(&build)
    );
    assert!(dir.join("site/r.json.html").is_file());
    let strict = lim_in(&dir, &["build", "--strict", "--out", "site"]);
    assert_eq!(strict.status.code(), Some(4), "{}", stderr(&strict));
}

/// A directory git tracks files in, with no `[site]` table, is checked as
/// a repository: as GitHub shows it, not as a site `lim build` would
/// write. Only what git tracks is read, a link to a directory with no
/// index is good, and what only a site can get wrong is not a problem:
/// two sources writing one page, or a link to a draft. `lim build` still
/// builds it as a site, and a `[site]` table makes `lim check` check one.
#[test]
fn check_reads_a_repository_by_its_rules() {
    let dir = scratch(
        "check-repository",
        &[
            (
                "README.md",
                "[docs](docs/) [draft](plan.md) [ci](.github/ci.yml)\n",
            ),
            ("docs/a.md", "# A\n"),
            ("plan.md", "---\ndraft: true\n---\n# Plan\n"),
            (".github/ci.yml", "on: push\n"),
            ("r.md", "# R\n"),
            ("r.json", "{}\n"),
            ("r.json.md", "# J\n"),
        ],
    );
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .current_dir(&dir)
            .args(["-c", "init.defaultBranch=main"])
            .args(args)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "--", "."]);
    std::fs::write(dir.join("scratch.json"), "{").unwrap();
    let check = lim_in(&dir, &["check"]);
    assert_eq!(check.status.code(), Some(0), "{}", stderr(&check));
    assert_eq!(stderr(&check), "");
    let report = stderr(&lim_in(&dir, &["build", "--out", "site"]));
    assert!(report.contains("error[L0402]"), "{report}");
    assert!(report.contains("is a directory with no index"), "{report}");
    assert!(report.contains("link to a draft"), "{report}");
    std::fs::remove_dir_all(dir.join("site")).unwrap();
    std::fs::write(dir.join("Liminal.toml"), "[site]\n").unwrap();
    let site = lim_in(&dir, &["check"]);
    assert_eq!(site.status.code(), Some(4), "{}", stderr(&site));
    assert!(stderr(&site).contains("error[L0402]"), "{}", stderr(&site));
}

/// With a directory given, its own `Liminal.toml` is read and none above
/// it: settings in a parent never widen the site or change it.
#[test]
fn settings_above_the_directory_given_are_not_read() {
    let dir = scratch(
        "above",
        &[
            (
                "Liminal.toml",
                "[site]\ntitel = \"wrong\"\ntitle = \"Parent\"\n[build]\nexclude = [\"b.md\"]\n",
            ),
            ("child/a.md", "# A\n\n[b](b.md)\n"),
            ("child/b.md", "# B\n"),
        ],
    );
    let check = lim_in(&dir, &["check", "child", "--strict"]);
    assert_eq!(check.status.code(), Some(0), "{}", stderr(&check));
    assert_eq!(stderr(&check), "");
    let check = lim_in(&dir.join("child"), &["check", "--strict"]);
    assert_eq!(
        check.status.code(),
        Some(4),
        "without DIR, the search finds it"
    );
    assert!(
        stderr(&check).ends_with("2 problems in 2 of 2 files\n"),
        "{}",
        stderr(&check)
    );
    let build = lim_in(&dir.join("child"), &["build", ".", "--out", "../out"]);
    assert_eq!(build.status.code(), Some(0), "{}", stderr(&build));
    assert_eq!(stderr(&build), "");
    assert!(
        dir.join("out/b.html").is_file(),
        "the parent's exclude is not used"
    );
    assert!(!read(&dir.join("out/a.html")).contains("Parent"));
    assert!(!dir.join("out/child").exists(), "the site is not widened");
    // DIR's own settings are read.
    std::fs::write(
        dir.join("child/Liminal.toml"),
        "[site]\ntitle = \"Child\"\n",
    )
    .unwrap();
    safe(&dir.join("child/Liminal.toml"));
    let build = lim_in(&dir, &["build", "child", "--out", "out"]);
    assert_eq!(build.status.code(), Some(0), "{}", stderr(&build));
    assert_eq!(stderr(&build), "");
    assert!(read(&dir.join("out/a.html")).contains("<title>A · Child</title>"));
}

/// Without a directory, the search for `Liminal.toml` goes up from the
/// current directory, but not to the home directory.
#[test]
fn the_search_stops_below_home() {
    let dir = scratch(
        "home",
        &[
            ("home/Liminal.toml", "[site]\ntitel = \"x\"\n"),
            ("home/notes/a.md", "# A\n"),
        ],
    );
    let notes = dir.join("home/notes");
    let check = |home: &Path| {
        Command::new(env!("CARGO_BIN_EXE_lim"))
            .current_dir(&notes)
            .env("HOME", home)
            .env("USERPROFILE", home)
            .arg("check")
            .output()
            .unwrap()
    };
    let at_home = check(&dir.join("home"));
    assert_eq!(at_home.status.code(), Some(0), "{}", stderr(&at_home));
    assert_eq!(stderr(&at_home), "");
    let below_home = check(&dir);
    assert_eq!(below_home.status.code(), Some(4), "{}", stderr(&below_home));
    assert!(
        stderr(&below_home).starts_with(
            "reading .., the directory of ../Liminal.toml\n\
             ../Liminal.toml:2:1: error[L0702]"
        ),
        "{}",
        stderr(&below_home)
    );
}

/// A `Liminal.toml` that others may write is not read unless named with
/// `--config`; `--no-config` reads none.
#[cfg(unix)]
#[test]
fn settings_others_may_write_are_refused() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = scratch(
        "unsafe",
        &[
            ("Liminal.toml", "[build]\nout = \"out\"\n"),
            ("a.md", "# A\n"),
        ],
    );
    let file = dir.join("Liminal.toml");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o666)).unwrap();
    for args in [&["check"][..], &["check", "."], &["build"]] {
        let output = lim_in(&dir, args);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{args:?}: {}",
            stderr(&output)
        );
        assert_eq!(
            stderr(&output),
            "Liminal.toml: error[L0707]: not read, because every user may write to it \
             (mode 666)\n  help: check what it says, then pass --config Liminal.toml to read \
             it anyway, or --no-config to read none; chmod o-w Liminal.toml makes it safe \
             to find\n",
            "{args:?}"
        );
    }
    assert_eq!(tree(&dir), ["Liminal.toml", "a.md"]);
    let named = lim_in(&dir, &["build", "--config", "Liminal.toml"]);
    assert_eq!(named.status.code(), Some(0), "{}", stderr(&named));
    assert!(dir.join("out/a.html").is_file());
    let none = lim_in(&dir, &["check", "--no-config"]);
    assert_eq!(none.status.code(), Some(0), "{}", stderr(&none));
    let both = lim_in(&dir, &["check", "--no-config", "--config", "Liminal.toml"]);
    assert_eq!(both.status.code(), Some(2), "{}", stderr(&both));
}

/// A settings file named with `--config` is not one of the files checked
/// or built, even when it is in the directory, as `Liminal.toml` is not.
#[test]
fn a_settings_file_given_is_not_a_file_of_the_site() {
    let dir = scratch(
        "config-given",
        &[
            ("a.md", "# A\n"),
            (
                "other.toml",
                "[site]\ntitle = \"x\"\n[build]\nout = \"site\"\n",
            ),
        ],
    );
    let checked = lim_in(&dir, &["check", "--config", "other.toml"]);
    assert_eq!(checked.status.code(), Some(0), "{}", stderr(&checked));
    // The summary, which `stderr` leaves out.
    let said = String::from_utf8_lossy(&checked.stderr);
    assert!(said.starts_with("checked 1 file: no problems"), "{said}");
    let built = lim_in(&dir, &["build", "--config", "other.toml"]);
    assert_eq!(built.status.code(), Some(0), "{}", stderr(&built));
    assert!(!dir.join("site/other.toml").exists());
}

/// `[build] out` names a directory inside the root; only `--out` may name
/// one elsewhere.
#[test]
fn out_from_the_settings_stays_inside_the_root() {
    for (out, why) in [
        ("../elsewhere", "climbs out of the root with `..`"),
        ("site/../../elsewhere", "climbs out of the root with `..`"),
        ("/tmp/elsewhere", "is an absolute path"),
        ("./", "names the root itself"),
        (
            ".git",
            "leads into a directory whose name starts with `.`, such as .git",
        ),
        (
            "public/.GIT/x",
            "leads into a directory whose name starts with `.`, such as .git",
        ),
    ] {
        let dir = scratch(
            "out-leaves",
            &[
                ("Liminal.toml", &format!("[build]\nout = {out:?}\n")),
                ("a.md", "# A\n"),
            ],
        );
        let output = lim_in(&dir, &["build"]);
        assert_eq!(output.status.code(), Some(2), "{out}: {}", stderr(&output));
        assert!(
            stderr(&output).starts_with(&format!(
                "Liminal.toml:2:1: error[L0706]: `[build] out` {why}: {out}\n"
            )),
            "{out}: {}",
            stderr(&output)
        );
        assert_eq!(tree(&dir), ["Liminal.toml", "a.md"], "{out}");
        let check = lim_in(&dir, &["check"]);
        assert_eq!(check.status.code(), Some(4), "{out}: {}", stderr(&check));
        // `--out` may name a directory anywhere; a fresh one, whatever an
        // earlier run left there.
        let _ = std::fs::remove_dir_all(dir.join("../given"));
        let given = lim_in(&dir, &["build", "--out", "../given"]);
        assert_eq!(given.status.code(), Some(0), "{}", stderr(&given));
        assert!(dir.join("../given/a.html").is_file());
    }
}

/// A `[build] out` that a symbolic link leads out of the root is refused
/// before anything is cleared or written; `lim serve` serves from a
/// temporary directory instead.
#[cfg(unix)]
#[test]
fn out_through_a_link_out_of_the_root_is_refused() {
    let dir = scratch(
        "out-link",
        &[
            ("site/Liminal.toml", "[build]\nout = \"public/html\"\n"),
            ("site/a.md", "# A\n"),
            ("outside/keep.txt", "mine\n"),
        ],
    );
    let site = dir.join("site");
    std::os::unix::fs::symlink(dir.join("outside"), site.join("public")).unwrap();
    let output = lim_in(&site, &["build"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let report = stderr(&output);
    assert!(
        report.starts_with(
            "Liminal.toml: error[L0706]: `[build] out` is public/html, which leads to "
        ),
        "{report}"
    );
    assert!(report.contains("not inside the root"), "{report}");
    assert_eq!(tree(&dir.join("outside")), ["keep.txt"]);

    let mut serve = Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(&site)
        .args(["serve", "--port", "0"])
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = Vec::new();
    {
        use std::io::BufRead as _;
        let lines = std::io::BufReader::new(serve.stderr.take().unwrap()).lines();
        for line in lines {
            let line = line.unwrap();
            let serving = line.starts_with("serving ");
            if !line.starts_with("  ") {
                said.push(line);
            }
            if serving {
                break;
            }
        }
    }
    serve.kill().unwrap();
    serve.wait().unwrap();
    assert!(
        said[0].starts_with("Liminal.toml: error[L0706]"),
        "{said:?}"
    );
    assert_eq!(
        said[1], "serving from a temporary directory instead",
        "{said:?}"
    );
    assert!(said.last().unwrap().starts_with("serving "), "{said:?}");
    assert!(!said.last().unwrap().contains("public"), "{said:?}");
    assert_eq!(tree(&dir.join("outside")), ["keep.txt"]);
}

/// A link inside the root may not lead `[build] out` into a dot directory
/// such as `.git` either.
#[cfg(unix)]
#[test]
fn out_through_a_link_into_git_is_refused() {
    let dir = scratch(
        "out-git",
        &[
            ("Liminal.toml", "[build]\nout = \"public/html\"\n"),
            ("a.md", "# A\n"),
            (".git/HEAD", "ref: refs/heads/main\n"),
        ],
    );
    std::os::unix::fs::symlink(dir.join(".git"), dir.join("public")).unwrap();
    let output = lim_in(&dir, &["build"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let report = stderr(&output);
    assert!(
        report.starts_with(
            "Liminal.toml: error[L0706]: `[build] out` is public/html, which leads into a \
             directory whose name starts with `.`, such as .git: "
        ),
        "{report}"
    );
    assert_eq!(tree(&dir.join(".git")), ["HEAD"]);
}

/// A found `Liminal.toml` is read only if the file it opens and the
/// directory that holds it are the user's and others may not write to
/// them; a symbolic link to such a file is read.
#[cfg(unix)]
#[test]
fn a_found_file_and_its_directory_must_be_safe() {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = |path: &Path, mode: u32| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    let dir = scratch(
        "unsafe-dir",
        &[
            ("site/Liminal.toml", "[site]\ntitle = \"T\"\n"),
            ("site/a.md", "# A\n"),
            ("shared/real.toml", "[site]\ntitle = \"Linked\"\n"),
        ],
    );
    let site = dir.join("site");
    mode(&site, 0o777);
    let output = lim_in(&site, &["check"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert_eq!(
        stderr(&output),
        "Liminal.toml: error[L0707]: not read, because every user may write to its directory \
         (mode 777)\n  help: check what it says, then pass --config Liminal.toml to read it \
         anyway, or --no-config to read none; chmod o-w . makes it safe to find\n"
    );
    mode(&site, 0o755);

    // A link is followed, and what it opens is checked.
    std::fs::remove_file(site.join("Liminal.toml")).unwrap();
    std::os::unix::fs::symlink(dir.join("shared/real.toml"), site.join("Liminal.toml")).unwrap();
    mode(&dir.join("shared/real.toml"), 0o644);
    let output = lim_in(&dir, &["build", "site", "--out", "out"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(read(&dir.join("out/a.html")).contains("<title>A · Linked</title>"));
    mode(&dir.join("shared/real.toml"), 0o666);
    let output = lim_in(&dir, &["check", "site"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(
        stderr(&output).starts_with(
            "site/Liminal.toml: error[L0707]: not read, because every user may write to it \
             (mode 666)"
        ),
        "{}",
        stderr(&output)
    );
}

/// `--drafts` builds the pages that say `draft: true`, which are left out
/// without it; `--no-scripts` writes pages without the script and the
/// search index.
#[test]
fn drafts_and_scripts_follow_the_flags() {
    let dir = scratch(
        "drafts-scripts",
        &[
            ("index.md", "# Home\n"),
            ("wip.md", "---\ndraft: true\n---\n# Work in progress\n"),
        ],
    );
    let built = |args: &[&str], out: &str| {
        let mut all = vec!["build", "--no-config", "--out", out];
        all.extend_from_slice(args);
        let output = lim_in(&dir, &all);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        tree(&dir.join(out))
    };
    let plain = built(&[], "plain");
    assert!(!plain.iter().any(|file| file == "wip.html"), "{plain:?}");
    assert!(
        plain.iter().any(|file| file
            .rsplit_once('.')
            .is_some_and(|(_, extension)| extension == "js")),
        "{plain:?}"
    );
    assert!(
        plain.iter().any(|file| file == "search-index.json"),
        "{plain:?}"
    );
    let drafts = built(&["--drafts"], "drafts");
    assert!(drafts.iter().any(|file| file == "wip.html"), "{drafts:?}");
    let bare = built(&["--no-scripts"], "bare");
    assert!(
        !bare.iter().any(|file| file
            .rsplit_once('.')
            .is_some_and(|(_, extension)| extension == "js")),
        "{bare:?}"
    );
    assert!(
        !bare.iter().any(|file| file == "search-index.json"),
        "{bare:?}"
    );
    let page = read(&dir.join("bare/index.html"));
    assert!(!page.contains("<script"), "{page}");
}

/// `--exclude .git` names a directory that is left out anyway, as every
/// name starting with a dot is: it matched something, so no L0404.
#[test]
fn excluding_a_dot_directory_is_not_a_pattern_that_matched_nothing() {
    let dir = scratch(
        "exclude-dot",
        &[("a.md", "# A\n"), (".git/HEAD", "ref: refs/heads/main\n")],
    );
    let output = lim_in(&dir, &["check", "--exclude", ".git", "--strict"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(!stderr(&output).contains("L0404"), "{}", stderr(&output));
}
