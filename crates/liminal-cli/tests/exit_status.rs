//! `lim`'s exit statuses: 0 done, 1 failed, 2 a bad command line, 3 refused
//! because something would be lost, 4 done with problems under `--strict`.
//! And the one line `lim build` prints when it found problems.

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
        .join("exit-status")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    for (file, text) in files {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A game with an illegal move: read, with a diagnostic.
const ILLEGAL: &str = "1. e4 e5 2. Ke3 *\n";
const ILLEGAL_SAYS: &str = "`Ke3` is not legal in this position";

fn status(output: &Output) -> Option<i32> {
    output.status.code()
}

/// A command line clap cannot parse exits 2, as before.
#[test]
fn a_bad_command_line_exits_2() {
    let dir = scratch("usage", &[("a.md", "# A\n")]);
    for args in [
        &["compile"][..],
        &["compile", "a.md", "--to", "nothing"],
        &["compile", "a.md", "--no-such-flag"],
        &["convert", "a.md"],
        &["convert", "a.md", "--to", "org", "--no-such-flag"],
        &["build", "."],
        &["build", ".", "--out", "site", "--markdown", "org"],
        &["no-such-command"],
    ] {
        let output = lim_in(&dir, args);
        assert_eq!(status(&output), Some(2), "{args:?}: {}", stderr(&output));
        assert!(output.stdout.is_empty(), "{args:?}");
    }
}

/// A conversion refused because something would be lost exits 3, and
/// writes nothing, with or without `--strict`.
#[test]
fn a_conversion_refused_for_loss_exits_3() {
    let dir = scratch(
        "refused",
        &[("struck.org", "+gone+\n"), ("bad.pgn", ILLEGAL)],
    );
    for args in [
        // The target cannot carry something.
        &["convert", "struck.org", "--to", "commonmark"][..],
        &["convert", "struck.org", "--to", "commonmark", "--strict"],
        &["convert", "struck.org", "--to", "commonmark", "-o", "out"],
        // The file was not read exactly as written.
        &["convert", "bad.pgn", "--to", "pgn"],
        &["convert", "bad.pgn", "--to", "pgn", "--strict", "-o", "out"],
    ] {
        let output = lim_in(&dir, args);
        let report = stderr(&output);
        assert_eq!(status(&output), Some(3), "{args:?}: {report}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert!(report.contains("not converted"), "{args:?}: {report}");
        assert!(!dir.join("out").exists(), "{args:?}");
    }
}

/// `lim compile --to canonical` refused for loss exits 3, as a refused
/// conversion does.
#[test]
fn a_canonical_form_refused_for_loss_exits_3() {
    let dir = scratch(
        "canonical-refused",
        &[("bad.pgn", ILLEGAL), ("span.org", "a ~e\n+f~ g\n")],
    );
    for file in ["bad.pgn", "span.org"] {
        for strict in [false, true] {
            let mut args = vec!["compile", file, "--to", "canonical"];
            if strict {
                args.push("--strict");
            }
            let output = lim_in(&dir, &args);
            let report = stderr(&output);
            assert_eq!(status(&output), Some(3), "{args:?}: {report}");
            assert!(output.stdout.is_empty(), "{args:?}");
            assert!(report.contains("no canonical form"), "{args:?}: {report}");
        }
    }
}

/// Without `--strict`, problems do not change the exit status. With it,
/// any problem makes `lim compile` exit 4, after writing the output.
#[test]
fn compile_strict_exits_4_after_writing_when_there_are_problems() {
    let dir = scratch(
        "compile-strict",
        &[
            ("bad.pgn", ILLEGAL),
            ("good.pgn", "1. e4 e5 *\n"),
            ("game.md", &format!("# Game\n\n```pgn\n{ILLEGAL}```\n")),
            ("notes.xyz", "Some notes.\n"),
        ],
    );
    for (file, to, says) in [
        ("bad.pgn", "html", ILLEGAL_SAYS),
        ("bad.pgn", "tree", ILLEGAL_SAYS),
        ("bad.pgn", "hir", ILLEGAL_SAYS),
        ("bad.pgn", "graph", ILLEGAL_SAYS),
        // The guest's problem does not refuse the host's canonical form.
        ("game.md", "canonical", ILLEGAL_SAYS),
        ("notes.xyz", "html", "no dialect claims this file"),
    ] {
        let lax = lim_in(&dir, &["compile", file, "--to", to]);
        let strict = lim_in(&dir, &["compile", file, "--to", to, "--strict"]);
        assert_eq!(status(&lax), Some(0), "{file} {to}: {}", stderr(&lax));
        assert_eq!(status(&strict), Some(4), "{file} {to}: {}", stderr(&strict));
        assert!(!strict.stdout.is_empty(), "{file} {to}");
        assert_eq!(strict.stdout, lax.stdout, "{file} {to}");
        assert_eq!(stderr(&strict), stderr(&lax), "{file} {to}");
        assert!(stderr(&strict).contains(says), "{file} {to}");
    }
    for to in ["html", "tree", "hir", "graph", "canonical"] {
        let output = lim_in(&dir, &["compile", "good.pgn", "--to", to, "--strict"]);
        assert_eq!(status(&output), Some(0), "{to}: {}", stderr(&output));
        assert!(output.stderr.is_empty(), "{to}: {}", stderr(&output));
    }
    let missing = lim_in(&dir, &["compile", "missing.pgn", "--strict"]);
    assert_eq!(status(&missing), Some(1), "{}", stderr(&missing));
}

/// With `--strict`, `lim convert` exits 4 when reading the file reported a
/// problem, after writing the output. Loss that `--accept-loss` accepted is
/// not a problem.
#[test]
fn convert_strict_exits_4_after_writing_when_there_are_problems() {
    let dir = scratch(
        "convert-strict",
        &[
            ("bad.pgn", ILLEGAL),
            ("good.pgn", "1. e4 e5 *\n"),
            ("struck.org", "+gone+\n"),
        ],
    );
    let accepted = ["--accept-loss", "--strict"];
    let to_stdout = lim_in(
        &dir,
        &[&["convert", "bad.pgn", "--to", "pgn"][..], &accepted].concat(),
    );
    assert_eq!(status(&to_stdout), Some(4), "{}", stderr(&to_stdout));
    assert_ne!(to_stdout.stdout, [] as [u8; 0]);
    assert!(stderr(&to_stdout).contains(ILLEGAL_SAYS));
    let lax = lim_in(
        &dir,
        &["convert", "bad.pgn", "--to", "pgn", "--accept-loss"],
    );
    assert_eq!(status(&lax), Some(0), "{}", stderr(&lax));
    assert_eq!(lax.stdout, to_stdout.stdout);

    let to_file = lim_in(
        &dir,
        &[
            &["convert", "bad.pgn", "--to", "pgn", "-o", "out.pgn"][..],
            &accepted,
        ]
        .concat(),
    );
    assert_eq!(status(&to_file), Some(4), "{}", stderr(&to_file));
    assert_eq!(to_file.stdout, [] as [u8; 0]);
    assert_eq!(std::fs::read(dir.join("out.pgn")).unwrap(), lax.stdout);

    let lost = lim_in(
        &dir,
        &[
            &["convert", "struck.org", "--to", "commonmark"][..],
            &accepted,
        ]
        .concat(),
    );
    assert_eq!(status(&lost), Some(0), "{}", stderr(&lost));
    assert!(
        stderr(&lost).contains("struck.org: 1 lost: strike"),
        "{}",
        stderr(&lost)
    );

    let clean = lim_in(&dir, &["convert", "good.pgn", "--to", "pgn", "--strict"]);
    assert_eq!(status(&clean), Some(0), "{}", stderr(&clean));
    assert!(clean.stderr.is_empty(), "{}", stderr(&clean));
}

/// `lim build` prints one line that counts the problems after them, then
/// one that says what it built, and only that for a clean build. With
/// `--strict`, problems make it exit 4, after the site is written.
#[test]
fn build_counts_its_problems_and_strict_exits_4() {
    let dir = scratch(
        "build",
        &[
            (
                "docs/a.md",
                "# A\n\n[one](gone.md) and [two](also-gone.md)\n",
            ),
            ("docs/b.md", "# B\n\n[a](a.md)\n"),
            ("docs/game.pgn", ILLEGAL),
            ("docs/clean/c.md", "# C\n"),
        ],
    );
    for strict in [false, true] {
        let mut args = vec!["build", "docs", "--out", "site"];
        if strict {
            args.push("--strict");
        }
        let output = lim_in(&dir, &args);
        let report = stderr(&output);
        assert_eq!(
            status(&output),
            Some(if strict { 4 } else { 0 }),
            "{args:?}: {report}"
        );
        assert!(output.stdout.is_empty(), "{args:?}");
        // Each problem is one line, and its help an indented line after it.
        let lines: Vec<&str> = report
            .lines()
            .filter(|line| !line.starts_with("  help: "))
            .collect();
        assert_eq!(lines.len(), 5, "{args:?}: {report}");
        for says in [
            "a.md:3:1: error[L0301]: broken local link to gone.md",
            "a.md:3:20: error[L0301]: broken local link to also-gone.md",
            ILLEGAL_SAYS,
        ] {
            assert!(
                lines[..3].iter().any(|line| line.contains(says)),
                "{report}"
            );
        }
        assert_eq!(lines[3], "3 problems in 2 of 4 files", "{report}");
        assert!(lines[4].starts_with("built 4 pages in "), "{report}");
        assert!(lines[4].ends_with(" s → site/"), "{report}");
        assert!(dir.join("site/index.html").is_file(), "{args:?}");
        assert!(dir.join("site/a.html").is_file(), "{args:?}");
    }
    for strict in [false, true] {
        let mut args = vec!["build", "docs/clean", "--out", "clean-site"];
        if strict {
            args.push("--strict");
        }
        let output = lim_in(&dir, &args);
        assert_eq!(status(&output), Some(0), "{args:?}: {}", stderr(&output));
        let said = stderr(&output);
        assert_eq!(said.lines().count(), 1, "{args:?}: {said}");
        assert!(said.starts_with("built 1 page in "), "{args:?}: {said}");
    }
    let one = scratch("build-one", &[("docs/a.md", "[x](gone.md)\n")]);
    let output = lim_in(&one, &["build", "docs", "--out", "site", "--strict"]);
    assert_eq!(status(&output), Some(4), "{}", stderr(&output));
    assert_eq!(
        stderr(&output).lines().nth_back(1),
        Some("1 problem in 1 of 1 file")
    );
    let failed = lim_in(&dir, &["build", "nowhere", "--out", "site", "--strict"]);
    assert_eq!(status(&failed), Some(1), "{}", stderr(&failed));
}

/// `-o -` writes to standard output, as `-` for FILE reads standard input;
/// no file named `-` is made. `-o ./-` names such a file.
#[test]
fn dash_output_is_standard_output() {
    let dir = scratch(
        "dash-output",
        &[
            ("g.pgn", "[Event \"x\"]\n\n1. e4 e5 *\n"),
            ("a.md", "# A\n"),
        ],
    );
    for (file, to) in [("g.pgn", "pgn"), ("a.md", "org")] {
        let to_stdout = lim_in(&dir, &["convert", file, "--to", to]);
        let dash = lim_in(&dir, &["convert", file, "--to", to, "-o", "-"]);
        assert_eq!(status(&dash), Some(0), "{file}: {}", stderr(&dash));
        assert!(!dash.stdout.is_empty(), "{file}");
        assert_eq!(dash.stdout, to_stdout.stdout, "{file}");
        assert!(!dir.join("-").exists(), "{file}");
    }
    let named = lim_in(&dir, &["convert", "a.md", "--to", "org", "-o", "./-"]);
    assert_eq!(status(&named), Some(0), "{}", stderr(&named));
    assert_eq!(named.stdout, [] as [u8; 0]);
    assert_eq!(std::fs::read_to_string(dir.join("-")).unwrap(), "* A\n");
}

/// Reading standard input without `--dialect` is a bad command line: exit
/// 2, as for any missing argument, with the reason.
#[test]
fn standard_input_without_a_dialect_exits_2() {
    let dir = scratch("stdin-no-dialect", &[]);
    for args in [
        &["compile", "-"][..],
        &["compile", "-", "--to", "canonical"],
        &["convert", "-", "--to", "pgn"],
    ] {
        let output = lim_in(&dir, args);
        let report = stderr(&output);
        assert_eq!(status(&output), Some(2), "{args:?}: {report}");
        assert!(report.contains("needs --dialect"), "{args:?}: {report}");
        assert!(output.stdout.is_empty(), "{args:?}");
    }
}

/// When the reader closes standard output early, as `head` does, `lim`
/// exits 1 and says why: it could not write all of its output, and a
/// script that sees exit 1 needs to know that is the reason (README, Exit
/// status).
#[test]
fn a_closed_standard_output_exits_1_and_says_so() {
    use std::fmt::Write as _;
    let mut text = String::new();
    // About 700 KB of HTML: several times any pipe buffer.
    for i in 0..40_000 {
        writeln!(text, "para {i}\n").unwrap();
    }
    let dir = scratch("closed-pipe", &[("big.md", &text)]);
    closed_early(&dir, &["compile", "big.md"], None);

    // A streamed command, reading standard input, says the same.
    let mut games = String::new();
    // About 1.2 MB of output from few games: long tags are cheap to read.
    let tag = "g".repeat(4000);
    for i in 0..300 {
        writeln!(games, "[Event \"{tag}{i}\"]\n\n1. e4 e5 2. Nf3 Nc6 *\n").unwrap();
    }
    closed_early(
        &dir,
        &["compile", "-", "--dialect", "pgn", "--to", "canonical"],
        Some(games.into_bytes()),
    );
}

/// Runs `lim ARGS` in `dir`, reads 10 bytes of its output and closes it,
/// then checks that it exits 1 and says why.
fn closed_early(dir: &Path, args: &[&str], input: Option<Vec<u8>>) {
    use std::io::{Read as _, Write as _};
    use std::process::Stdio;
    let mut child = Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(dir)
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let feeder = input.map(|bytes| {
        let mut stdin = child.stdin.take().unwrap();
        // `lim` may stop reading once its output is closed.
        std::thread::spawn(move || {
            let _ = stdin.write_all(&bytes);
        })
    });
    let mut first = [0_u8; 10];
    child.stdout.take().unwrap().read_exact(&mut first).unwrap();
    let mut report = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut report)
        .unwrap();
    let status = child.wait().unwrap();
    if let Some(feeder) = feeder {
        feeder.join().unwrap();
    }
    assert_eq!(status.code(), Some(1), "{args:?}: {report}");
    assert_eq!(report, CLOSED, "{args:?}");
}

/// What `lim` says when standard output was closed before all of the
/// output was written.
const CLOSED: &str = "cannot write the output: standard output was closed \
                      before all of it was written\n";
