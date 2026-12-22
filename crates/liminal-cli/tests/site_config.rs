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

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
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
        std::fs::write(path, text).unwrap();
    }
    dir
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
         next: lim serve my-notes, then open the address it prints\n"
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
         help: the keys of [site] are title, base_url, lang, description, favicon\n\
         Liminal.toml:5:1: error[L0703]: `[build] exclude` must be a list of strings, not a \
         string\n  help: write it like exclude = [\"drafts\"]\n\
         2 problems in 1 of 1 file\n"
    );
    assert!(dir.join("out/index.html").is_file());
    let check = lim_in(&dir, &["check"]);
    assert_eq!(check.status.code(), Some(4), "{}", stderr(&check));

    std::fs::write(dir.join("Liminal.toml"), "[site\n").unwrap();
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
        stderr(&output).contains("give --out SITE"),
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

/// Two files that would write one page stop a build, but `lim check`
/// reports them as problems among the rest.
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
            "error[L0402]: r.json and r.json.md would both be written to r.json.html\n"
        ),
        "{report}"
    );
    assert!(report.contains("\na.md:1:1: error[L0301]"), "{report}");
    let build = lim_in(&dir, &["build", "--out", "site"]);
    assert_eq!(build.status.code(), Some(1), "{}", stderr(&build));
}
