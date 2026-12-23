//! `--readable`: Org text that reads naturally in Emacs, from `lim convert`
//! and `lim compile --to canonical`. What is written to read naturally is
//! listed as changes, like losses, and does not refuse the conversion; a
//! loss still does.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const ZW: &str = "\u{200B}";

/// A fresh scratch directory for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("readable-tests")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `lim ARGS`, run in `dir`.
fn lim_in(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// `text` with every `^` read as U+200B.
fn zw(text: &str) -> String {
    text.replace('^', ZW)
}

const SPACED: &str = "paragraph: written with zero-width spaces (U+200B) that keep Org from reading syntax here; they read back as part of the text";

#[test]
fn readable_org_is_written_and_its_changes_are_listed() {
    let dir = scratch("convert");
    std::fs::write(dir.join("a.md"), "`a`/`b`\n\n\\* b\n\nplain\n").unwrap();

    let exact = lim_in(&dir, &["convert", "a.md", "--to", "org"]);
    assert!(!exact.status.success(), "{}", stderr(&exact));
    assert_eq!(exact.stdout, [] as [u8; 0]);

    let readable = lim_in(&dir, &["convert", "a.md", "--to", "org", "--readable"]);
    assert!(readable.status.success(), "{}", stderr(&readable));
    assert_eq!(stdout(&readable), zw("~a~^/^~b~\n\n^* b\n\nplain\n"));
    assert_eq!(
        stderr(&readable),
        format!(
            "a.md:1:1: note[L0502]: {SPACED}\na.md:3:1: note[L0502]: {SPACED}\n\
             a.md: 2 changed: {SPACED}\n"
        )
    );

    let again = lim_in(&dir, &["convert", "a.md", "--to", "org", "--readable"]);
    assert_eq!(again.stdout, readable.stdout, "the same bytes every run");
}

#[test]
fn a_loss_still_refuses_a_readable_conversion() {
    let dir = scratch("loss");
    std::fs::write(dir.join("t.md"), "| a |\n|---|\n| b |\n\n`a`/`b`\n").unwrap();
    let refused = lim_in(&dir, &["convert", "t.md", "--to", "org", "--readable"]);
    assert!(!refused.status.success());
    assert_eq!(refused.stdout, [] as [u8; 0]);
    let err = stderr(&refused);
    assert!(
        err.contains("t.md:1:1: warning[L0501]: table is not carried by org@0.1"),
        "{err}"
    );
    assert!(
        err.contains(&format!("t.md:5:1: note[L0502]: {SPACED}")),
        "{err}"
    );
    assert!(err.contains("pass --accept-loss"), "{err}");

    let accepted = lim_in(
        &dir,
        &[
            "convert",
            "t.md",
            "--to",
            "org",
            "--readable",
            "--accept-loss",
        ],
    );
    assert!(accepted.status.success(), "{}", stderr(&accepted));
    assert!(stdout(&accepted).ends_with(&zw("~a~^/^~b~\n")));
}

#[test]
fn a_target_without_a_readable_form_is_named() {
    let dir = scratch("unreadable");
    std::fs::write(dir.join("a.md"), "a\n").unwrap();
    let convert = lim_in(
        &dir,
        &["convert", "a.md", "--to", "commonmark", "--readable"],
    );
    assert_eq!(convert.status.code(), Some(1));
    assert_eq!(convert.stdout, [] as [u8; 0]);
    assert_eq!(
        stderr(&convert),
        "commonmark@0.31.2 has no readable form; --readable is for org@0.1\n"
    );
    let compile = lim_in(
        &dir,
        &["compile", "a.md", "--to", "canonical", "--readable"],
    );
    assert_eq!(compile.status.code(), Some(1));
    assert_eq!(
        stderr(&compile),
        "gfm@0.29 has no readable form; --readable is for org@0.1\n"
    );
}

#[test]
fn compile_needs_canonical_for_readable() {
    let dir = scratch("usage");
    std::fs::write(dir.join("a.org"), "a\n").unwrap();
    let output = lim_in(&dir, &["compile", "a.org", "--readable"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout, [] as [u8; 0]);
    assert_eq!(
        stderr(&output),
        "lim compile: --readable needs --to canonical\n"
    );
}

#[test]
fn compile_writes_readable_canonical_org() {
    let dir = scratch("canonical");
    std::fs::write(
        dir.join("a.org"),
        "* \\x{54}ODO x\n\n\\star{} y and \\x{5B}\\x{5B}z]]\n",
    )
    .unwrap();
    let exact = lim_in(&dir, &["compile", "a.org", "--to", "canonical"]);
    assert!(exact.status.success(), "{}", stderr(&exact));
    assert_eq!(
        stdout(&exact),
        "* \\x{54}ODO x\n\n\\star{} y and \\x{5B}[z]]\n"
    );
    assert_eq!(exact.stderr, [] as [u8; 0]);

    let readable = lim_in(
        &dir,
        &["compile", "a.org", "--to", "canonical", "--readable"],
    );
    assert!(readable.status.success(), "{}", stderr(&readable));
    assert_eq!(stdout(&readable), zw("* ^TODO x\n\n^* y and [^[z]]\n"));
    let heading = SPACED.replacen("paragraph", "heading", 1);
    assert_eq!(
        stderr(&readable),
        format!(
            "a.org:1:1: note[L0502]: {heading}\na.org:3:1: note[L0502]: {SPACED}\n\
             a.org: 1 changed: {heading}\na.org: 1 changed: {SPACED}\n"
        )
    );
}
