//! `lim fmt`: Markdown rewritten in place as `lim convert` writes it, and
//! refused, file by file, where that would lose something.
//!
//! The emitter's spelling may change (how much it escapes, for one), so
//! these tests hold to what `lim fmt` does, not to the exact text.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn lim_in(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A fresh scratch directory holding `files`, by path from it.
fn scratch(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (path, text) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    // Settings others may write are refused.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        if dir.join("Liminal.toml").is_file() {
            std::fs::set_permissions(
                dir.join("Liminal.toml"),
                std::fs::Permissions::from_mode(0o644),
            )
            .unwrap();
        }
    }
    dir
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// Markdown that `lim fmt` writes otherwise: `*` bullets become `-`, a
/// list after a paragraph gets a blank line, and the table's rule is
/// spelled out.
const MESSY: &str = "# Notes\n* one\n* two\n\n| a | b |\n|-|-|\n| 1 | 2 |\n";

/// Nested past the parser's limit, so not read exactly as written.
fn too_deep() -> String {
    format!("{}deep\n", "> ".repeat(200))
}

/// The files are rewritten, render as before, and a second run changes
/// nothing: the format is a fixed point.
#[test]
fn fmt_rewrites_and_settles() {
    let dir = scratch(
        "fmt-settles",
        &[
            ("a.md", MESSY),
            ("notes/b.markdown", MESSY),
            ("c.txt", MESSY),
        ],
    );
    let before = stdout(&lim_in(&dir, &["compile", "a.md"]));
    let first = lim_in(&dir, &["fmt"]);
    assert_eq!(first.status.code(), Some(0), "{}", stderr(&first));
    assert!(
        stderr(&first).starts_with("formatted 2 files: 2 changed, in "),
        "{}",
        stderr(&first)
    );
    let formatted = read(&dir.join("a.md"));
    assert_ne!(formatted, MESSY);
    assert_eq!(read(&dir.join("notes/b.markdown")), formatted);
    assert_eq!(
        read(&dir.join("c.txt")),
        MESSY,
        "only Markdown is formatted"
    );
    assert_eq!(stdout(&lim_in(&dir, &["compile", "a.md"])), before);

    let second = lim_in(&dir, &["fmt"]);
    assert_eq!(second.status.code(), Some(0), "{}", stderr(&second));
    assert!(
        stderr(&second).starts_with("formatted 2 files: none changed, in "),
        "{}",
        stderr(&second)
    );
    assert_eq!(read(&dir.join("a.md")), formatted);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `--check` changes nothing, lists the files that would change on
/// standard output, and exits 1 if there are any.
#[test]
fn fmt_check_lists_what_would_change() {
    let dir = scratch("fmt-check", &[("a.md", MESSY), ("b.md", "# B\n")]);
    std::fs::write(dir.join("b.md"), "").unwrap();
    let check = lim_in(&dir, &["fmt", "--check"]);
    assert_eq!(check.status.code(), Some(1), "{}", stderr(&check));
    assert_eq!(stdout(&check), "a.md\n");
    assert!(
        stderr(&check).starts_with("checked 2 files: 1 to format, in "),
        "{}",
        stderr(&check)
    );
    assert_eq!(read(&dir.join("a.md")), MESSY);
    let format = lim_in(&dir, &["fmt", "a.md"]);
    assert_eq!(format.status.code(), Some(0), "{}", stderr(&format));
    let check = lim_in(&dir, &["fmt", "--check"]);
    assert_eq!(check.status.code(), Some(0), "{}", stderr(&check));
    assert_eq!(stdout(&check), "");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A file that cannot be formatted without loss is named, with why, and
/// left as it is; the others are formatted, and the run exits 3.
#[test]
fn fmt_refuses_what_it_cannot_write_back() {
    let deep = too_deep();
    let dir = scratch("fmt-refuses", &[("deep.md", &deep), ("a.md", MESSY)]);
    let output = lim_in(&dir, &["fmt"]);
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    let said = stderr(&output);
    assert!(
        said.contains("deep.md: error[L0503]: not formatted: it was not read exactly as written"),
        "{said}"
    );
    assert!(said.contains("1 changed, 1 refused"), "{said}");
    assert_eq!(read(&dir.join("deep.md")), deep);
    assert_ne!(read(&dir.join("a.md")), MESSY);
    let check = lim_in(&dir, &["fmt", "--check", "deep.md"]);
    assert_eq!(check.status.code(), Some(3), "{}", stderr(&check));
    assert_eq!(stdout(&check), "");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A footnote definition no reference uses yet is text the page leaves
/// out; it is never formatted away.
#[test]
fn fmt_keeps_a_footnote_nothing_refers_to_yet() {
    let text = "Text.\n\n[^later]: A note to refer to later.\n";
    let dir = scratch("fmt-footnote", &[("a.md", text)]);
    let output = lim_in(&dir, &["fmt", "a.md"]);
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    let said = stderr(&output);
    assert!(
        said.contains("a.md:3:1: warning[L0150]: footnote [^later] is never referenced"),
        "{said}"
    );
    assert_eq!(read(&dir.join("a.md")), text);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The help of a file left as it is gives a `lim convert` command that
/// shows what `lim fmt` would write: the file's name in single quotes when
/// it is not plain, and `--dialect` when the settings choose a Markdown
/// the name would not.
#[test]
fn fmt_help_gives_a_command_that_runs() {
    let text = "A [span]{.y} here.\n\n[^later]: A note to refer to later.\n";
    let dir = scratch(
        "fmt-refusal-help",
        &[
            ("Liminal.toml", "[build]\nmarkdown = \"gfmx\"\n"),
            ("my notes.md", text),
        ],
    );
    let output = lim_in(&dir, &["fmt", "my notes.md"]);
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    let said = stderr(&output);
    assert!(
        said.contains(
            "`lim convert 'my notes.md' --dialect gfmx@1 --to gfmx@1 --accept-loss` shows what \
             it would write"
        ),
        "{said}"
    );
    let converted = lim_in(
        &dir,
        &[
            "convert",
            "my notes.md",
            "--dialect",
            "gfmx@1",
            "--to",
            "gfmx@1",
            "--accept-loss",
        ],
    );
    assert_eq!(converted.status.code(), Some(0), "{}", stderr(&converted));
    assert!(
        stdout(&converted).starts_with("A [span]{.y} here.\n"),
        "{}",
        stdout(&converted)
    );
    assert_eq!(read(&dir.join("my notes.md")), text);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The settings choose the Markdown and leave files out; the output
/// directory and what `[build] copy` copies are never formatted.
#[test]
fn fmt_honours_the_settings() {
    // The superset escapes a `{` that GFM leaves as it is.
    let superset = "# Title {#top}\n* a {b}\n";
    let dir = scratch(
        "fmt-settings",
        &[
            (
                "Liminal.toml",
                "[build]\nmarkdown = \"gfmx\"\nexclude = [\"drafts\"]\ncopy = [\"raw/*\"]\n\
                 out = \"site\"\n",
            ),
            ("a.md", superset),
            ("drafts/d.md", MESSY),
            ("raw/r.md", MESSY),
            ("site/s.md", MESSY),
        ],
    );
    let output = lim_in(&dir, &["fmt", "--check"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert_eq!(stdout(&output), "a.md\n");
    let output = lim_in(&dir, &["fmt"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let formatted = read(&dir.join("a.md"));
    assert!(
        formatted.contains("{#top}"),
        "read as the superset: {formatted}"
    );
    for left in ["drafts/d.md", "raw/r.md", "site/s.md"] {
        assert_eq!(read(&dir.join(left)), MESSY, "{left}");
    }
    // From a directory below, the same settings; a directory given is
    // formatted with the site's patterns.
    let below = lim_in(&dir.join("drafts"), &["fmt", "--check", "."]);
    assert_eq!(below.status.code(), Some(0), "{}", stderr(&below));
    assert!(
        stderr(&below).starts_with("checked 0 files"),
        "{}",
        stderr(&below)
    );
    // A file named is formatted, wherever it is.
    let named = lim_in(&dir, &["fmt", "--check", "drafts/d.md"]);
    assert_eq!(named.status.code(), Some(1), "{}", stderr(&named));
    assert_eq!(stdout(&named), "drafts/d.md\n");
    // The flag wins over the settings.
    let gfm = lim_in(&dir, &["fmt", "--check", "--dialect", "gfm", "a.md"]);
    assert_eq!(gfm.status.code(), Some(1), "{}", stderr(&gfm));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A path given is formatted with the settings of the site it is in,
/// wherever `lim fmt` runs: the nearest `Liminal.toml` in its directory or
/// above. Run from a parent directory, a gfmx site keeps its spans and
/// divs, and its patterns still leave files out.
#[test]
fn fmt_reads_the_settings_of_the_site_a_path_is_in() {
    let page =
        "# Tasks\n\nSee [the plan]{.important} and $x^2$ here.\n\n::: warning\nCareful.\n:::\n";
    let dir = scratch(
        "fmt-site-below",
        &[
            ("Liminal.toml", "[build]\nmarkdown = \"gfm\"\n"),
            (
                "notes/Liminal.toml",
                "[build]\nmarkdown = \"gfmx\"\nexclude = [\"drafts\"]\n",
            ),
            ("notes/tasks.md", page),
            ("notes/drafts/d.md", MESSY),
            ("loose.md", MESSY),
        ],
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        for (path, mode) in [("notes", 0o755), ("notes/Liminal.toml", 0o644)] {
            std::fs::set_permissions(dir.join(path), std::fs::Permissions::from_mode(mode))
                .unwrap();
        }
    }
    let tasks = dir.join("notes/tasks.md");
    for args in [
        &["fmt", "notes"][..],
        &["fmt", "notes/tasks.md"],
        &["fmt", "notes/drafts/../tasks.md", "loose.md"],
    ] {
        std::fs::write(&tasks, page).unwrap();
        let output = lim_in(&dir, args);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{args:?}: {}",
            stderr(&output)
        );
        let formatted = read(&tasks);
        assert!(
            formatted.contains("See [the plan]{.important} and $x^2$ here.")
                && formatted.contains("Careful.\n:::\n")
                && !formatted.contains('\\'),
            "{args:?}: read as the superset: {formatted}"
        );
        assert_eq!(read(&dir.join("notes/drafts/d.md")), MESSY, "{args:?}");
    }
    // The other path was formatted with the settings of its own site.
    assert_ne!(read(&dir.join("loose.md")), MESSY);
    // From inside the site, the same.
    let inside = lim_in(&dir.join("notes"), &["fmt", "--check", "tasks.md", "."]);
    assert_eq!(inside.status.code(), Some(0), "{}", stderr(&inside));
    // A directory below the site's root is formatted with its settings.
    std::fs::write(&tasks, page).unwrap();
    std::fs::create_dir_all(dir.join("notes/sub")).unwrap();
    std::fs::write(dir.join("notes/sub/s.md"), page).unwrap();
    let below = lim_in(&dir, &["fmt", "notes/sub"]);
    assert_eq!(below.status.code(), Some(0), "{}", stderr(&below));
    assert!(!read(&dir.join("notes/sub/s.md")).contains('\\'));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A path that is not Markdown, or not there, fails the run before any
/// file is changed.
#[test]
fn fmt_names_a_path_it_cannot_format() {
    let dir = scratch("fmt-paths", &[("a.md", MESSY), ("b.org", "* B\n")]);
    for (path, says) in [
        ("b.org", "b.org: not a Markdown file"),
        ("gone.md", "gone.md: "),
    ] {
        let output = lim_in(&dir, &["fmt", "a.md", path]);
        assert_eq!(output.status.code(), Some(1), "{path}");
        assert!(stderr(&output).starts_with(says), "{}", stderr(&output));
        assert_eq!(read(&dir.join("a.md")), MESSY, "{path}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
