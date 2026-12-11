//! The `lim` command line itself: help, and the older workspace commands,
//! which must not change a directory they were not meant for.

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

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A fresh, empty scratch directory.
fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Every path under `dir`, relative to it, sorted.
fn tree(dir: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            out.push(path.strip_prefix(root).unwrap().display().to_string());
            if path.is_dir() {
                walk(root, &path, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// `lim fmt` rewrites Markdown into another syntax, so without `--write` it
/// changes nothing and says what `--write` would do.
#[test]
fn fmt_rewrites_nothing_without_write() {
    let dir = scratch("cli-fmt");
    std::fs::create_dir(dir.join("docs")).unwrap();
    let markdown = b"# Notes\n\n- one\n- two\n";
    std::fs::write(dir.join("README.md"), markdown).unwrap();
    std::fs::write(dir.join("docs/a.md"), markdown).unwrap();
    let before = tree(&dir);

    let output = lim_in(&dir, &["fmt"]);
    assert_ne!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(output.stdout.is_empty());
    for words in ["#!liminal-explicit-v1", "--write"] {
        assert!(stderr(&output).contains(words), "{}", stderr(&output));
    }
    assert_eq!(std::fs::read(dir.join("README.md")).unwrap(), markdown);
    assert_eq!(std::fs::read(dir.join("docs/a.md")).unwrap(), markdown);
    assert_eq!(tree(&dir), before);

    let written = lim_in(&dir, &["fmt", "--write"]);
    assert_eq!(written.status.code(), Some(0), "{}", stderr(&written));
    let rewritten = std::fs::read_to_string(dir.join("README.md")).unwrap();
    assert!(
        rewritten.starts_with("#!liminal-explicit-v1"),
        "{rewritten}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The workspace commands do not make a workspace where there is none.
#[test]
fn workspace_commands_create_nothing_outside_a_workspace() {
    let dir = scratch("cli-no-workspace");
    for command in ["check", "overlays", "repairs"] {
        let output = lim_in(&dir, &[command]);
        assert_ne!(output.status.code(), Some(0), "{command}");
        assert!(
            stderr(&output).contains("no Liminal workspace"),
            "{command}: {}",
            stderr(&output)
        );
        assert_eq!(tree(&dir), Vec::<String>::new(), "{command}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Help leads with the document compiler; the older commands still run but
/// are not listed.
#[test]
fn help_describes_the_document_compiler() {
    let dir = scratch("cli-help");
    let help = lim_in(&dir, &["--help"]);
    assert_eq!(help.status.code(), Some(0));
    let text = stdout(&help);
    let first = text.lines().next().unwrap();
    assert!(first.contains("document"), "{first}");
    assert!(!text.contains("toy"), "{text}");
    let commands: Vec<&str> = text
        .lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert_eq!(
        commands,
        ["compile", "convert", "build", "dialects", "effects", "help"]
    );
    for hidden in [
        "check",
        "overlays",
        "repairs",
        "fmt",
        "expand",
        "repair",
        "jurisdiction",
    ] {
        let output = lim_in(&dir, &[hidden, "--help"]);
        assert_eq!(output.status.code(), Some(0), "{hidden}");
    }
    let compile = stdout(&lim_in(&dir, &["compile", "--help"]));
    assert!(!compile.contains("CommonMark specification"), "{compile}");
    assert!(compile.contains("board"), "{compile}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A command that reads one file says so when it is given a directory.
#[test]
fn a_directory_where_a_file_is_needed_is_named() {
    let dir = scratch("cli-directory");
    for args in [
        &["effects", "requests", "."][..],
        &["effects", "plan", "."],
        &["compile", "."],
        &["convert", ".", "--to", "json"],
    ] {
        let output = lim_in(&dir, args);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert_eq!(
            stderr(&output),
            ". is a directory; give one file (only `lim build` reads a directory)\n",
            "{args:?}"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
