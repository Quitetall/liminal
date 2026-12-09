//! `lim convert` end to end.
//!
//! The loss report, refusal and determinism are tested with a small target
//! dialect defined here, whose emitter writes the text of headings and
//! paragraphs. Tests that need a real dialect's emitter run only once that
//! emitter exists, so they pass before and after the emitters land.

use std::path::PathBuf;
use std::process::{Command, Output};

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cli::{Converted, convert_file, convert_in, dialects};
use liminal_dialect::emit::{Coverage, Covered, Emission, Emitter};
use liminal_dialect::view::NodeRef;
use liminal_dialect::{Dialect, Parsed, Registry};

/// Writes each heading and paragraph as one line of its text. It does not
/// carry a heading's level.
struct Words;

static WORDS_COVERAGE: Coverage = Coverage {
    dialect: "words@1",
    kinds: &[
        Covered {
            kind: "heading",
            attributes: &[],
        },
        Covered {
            kind: "paragraph",
            attributes: &[],
        },
        Covered {
            kind: "literal",
            attributes: &[],
        },
        Covered {
            kind: "soft-break",
            attributes: &[],
        },
    ],
};

impl Emitter for Words {
    fn coverage(&self) -> &'static Coverage {
        &WORDS_COVERAGE
    }

    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>) {
        for block in out.content_children(document) {
            if block.is("heading") || block.is("paragraph") {
                out.text.push_str(&block.text());
                out.text.push('\n');
            }
        }
    }
}

impl Dialect for Words {
    fn id(&self) -> &'static str {
        "words@1"
    }

    fn summary(&self) -> &'static str {
        "the text of headings and paragraphs, for tests"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &[]
    }

    fn parse(&self, source: &str) -> Box<dyn Parsed> {
        liminal_plaintext::Text.parse(source)
    }

    fn emitter(&self) -> Option<&'static dyn Emitter> {
        Some(&Words)
    }
}

/// `lim`'s dialects and `words@1`.
fn with_words() -> Registry {
    let mut registry = dialects();
    registry.register(&Words);
    registry
}

fn root() -> PathBuf {
    std::fs::canonicalize(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap()
}

fn example(name: &str) -> Utf8PathBuf {
    Utf8PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

fn words(path: &Utf8Path, accept_loss: bool) -> Converted {
    convert_in(
        &with_words(),
        Utf8Path::new("."),
        path,
        "words",
        None,
        accept_loss,
    )
    .expect("converts")
}

/// The real dialect `id`, if it has an emitter.
fn emitting(id: &str) -> Option<&'static dyn Dialect> {
    dialects().by_id(id).filter(|d| d.emitter().is_some())
}

/// `lim ARGS`, run from the repository root.
fn lim(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(root())
        .args(args)
        .output()
        .unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A loss line without its `path:` prefix.
fn after_path<'s>(path: &Utf8Path, line: &'s str) -> &'s str {
    line.strip_prefix(path.as_str())
        .unwrap_or_else(|| panic!("{line:?} does not start with {path}"))
}

#[test]
fn an_unknown_target_is_a_clear_error() {
    let error = convert_file(&example("commonmark/hello.md"), "nope", None, false)
        .expect_err("no dialect is called nope");
    assert_eq!(
        format!("{error:#}"),
        "no dialect is called \"nope\"; see `lim dialects`"
    );
    let output = lim(&["convert", "examples/commonmark/hello.md", "--to", "nope"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr(&output),
        "no dialect is called \"nope\"; see `lim dialects`\n"
    );
}

#[test]
fn an_unknown_source_dialect_is_a_clear_error() {
    let error = convert_in(
        &with_words(),
        Utf8Path::new("."),
        &example("commonmark/hello.md"),
        "words",
        Some("nope"),
        false,
    )
    .expect_err("no dialect is called nope");
    assert!(format!("{error:#}").contains("no dialect is called \"nope\""));
}

#[test]
fn a_target_without_an_emitter_is_a_clear_error() {
    let registry = dialects();
    let Some(target) = registry.all().iter().find(|d| d.emitter().is_none()) else {
        eprintln!("every dialect has an emitter; nothing to check");
        return;
    };
    let error = convert_file(&example("commonmark/hello.md"), target.id(), None, true)
        .expect_err("no emitter");
    assert_eq!(
        format!("{error:#}"),
        format!(
            "{} has no emitter; it cannot be converted to yet",
            target.id()
        )
    );
    let output = lim(&[
        "convert",
        "examples/commonmark/hello.md",
        "--to",
        target.id(),
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
}

#[test]
fn losses_are_listed_with_line_and_column_and_refuse_the_conversion() {
    let path = example("commonmark/hello.md");
    let refused = words(&path, false);
    assert_eq!(refused.from, "commonmark@0.31.2");
    assert_eq!(refused.to, "words@1");
    assert!(refused.refused);
    assert!(refused.diagnostics.is_empty(), "{:?}", refused.diagnostics);
    let lines: Vec<&str> = refused
        .losses
        .iter()
        .map(|line| after_path(&path, line))
        .collect();
    for expected in [
        ":1:1: heading.level is not carried by words@1",
        ":21:1: heading.level is not carried by words@1",
        ":3:9: emph is not carried by words@1",
        ":3:35: strong is not carried by words@1",
        ":3:56: link is not carried by words@1",
        ":5:1: block-quote is not carried by words@1",
        ":8:1: list is not carried by words@1",
        ":13:1: code-block is not carried by words@1",
        ":24:25: hard-break is not carried by words@1",
        ":25:15: image is not carried by words@1",
        ":25:21: emph is not carried by words@1",
        ":5:16: code is not carried by words@1",
        ":10:4: list is not carried by words@1",
    ] {
        assert!(lines.contains(&expected), "{expected} not in {lines:#?}");
    }
    // In source order.
    let positions: Vec<(usize, usize)> = lines
        .iter()
        .map(|line| {
            let mut parts = line.trim_start_matches(':').splitn(3, ':');
            let line = parts.next().unwrap().parse().unwrap();
            let column = parts.next().unwrap().parse().unwrap();
            (line, column)
        })
        .collect();
    assert!(positions.is_sorted(), "{positions:?}");
    // Counted by what is lost.
    let summary: Vec<&str> = refused
        .summary
        .iter()
        .map(|line| after_path(&path, line))
        .collect();
    for expected in [
        ": 2 lost: emph",
        ": 4 lost: item",
        ": 2 lost: heading.level",
    ] {
        assert!(
            summary.contains(&expected),
            "{expected} not in {summary:#?}"
        );
    }
    assert!(summary.is_sorted_by_key(|line| line.split_once("lost: ").unwrap().1));
    let total: usize = summary
        .iter()
        .map(|line| {
            line.trim_start_matches(": ")
                .split_once(' ')
                .unwrap()
                .0
                .parse::<usize>()
                .unwrap()
        })
        .sum();
    assert_eq!(total, refused.losses.len());

    let accepted = words(&path, true);
    assert!(!accepted.refused);
    assert_eq!(accepted.losses, refused.losses);
    assert_eq!(accepted.output, refused.output);
    let text = String::from_utf8(accepted.output).unwrap();
    assert!(text.starts_with("Hello, Liminal\nThis is CommonMark, compiled by Liminal."));
}

#[test]
fn chess_kinds_are_listed_with_line_and_column() {
    let path = example("chess/opera.pgn");
    let converted = words(&path, false);
    assert_eq!(converted.from, "chess.pgn@1");
    assert!(converted.refused);
    let lines: Vec<&str> = converted
        .losses
        .iter()
        .map(|line| after_path(&path, line))
        .collect();
    assert!(
        lines.contains(&":1:1: chess.tag is not carried by words@1"),
        "{lines:#?}"
    );
    assert!(lines.contains(&":9:4: chess.move is not carried by words@1"));
    assert!(
        lines.contains(&":9:30: chess.comment is not carried by words@1"),
        "{lines:#?}"
    );
    let moves = converted
        .summary
        .iter()
        .find(|line| line.ends_with(" lost: chess.move"))
        .expect("moves are counted");
    assert!(moves.starts_with(&format!("{path}: ")), "{moves}");
}

#[test]
fn a_file_no_dialect_claims_is_read_by_the_fallback_dialect() {
    let dir = Utf8PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("convert-fallback");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("notes.unclaimed");
    std::fs::write(&path, "Some words.\n").unwrap();
    let converted = words(&path, false);
    assert_eq!(converted.from, "text@1");
    assert_eq!(
        converted.diagnostics,
        [format!(
            "{path}: no dialect claims this file; read as text@1"
        )]
    );
    let named = convert_in(
        &with_words(),
        Utf8Path::new("."),
        &path,
        "words",
        Some("commonmark"),
        true,
    )
    .expect("converts");
    assert_eq!(named.from, "commonmark@0.31.2");
    assert!(named.diagnostics.is_empty());
    assert_eq!(named.output, b"Some words.\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_output_is_the_same_across_runs_and_spellings() {
    for name in [
        "commonmark/hello.md",
        "mixed/chess-note.md",
        "chess/opera.pgn",
    ] {
        let spellings = [
            example(name),
            Utf8PathBuf::from_path_buf(root().join("examples").join(name)).unwrap(),
            Utf8PathBuf::from(format!("../../examples/./{name}")),
        ];
        let strip = |path: &Utf8Path, converted: &Converted| {
            let lines = |lines: &[String]| -> Vec<String> {
                lines
                    .iter()
                    .map(|line| after_path(path, line).to_owned())
                    .collect()
            };
            (
                converted.output.clone(),
                lines(&converted.losses),
                lines(&converted.summary),
            )
        };
        let first = strip(&spellings[0], &words(&spellings[0], true));
        for path in &spellings {
            assert_eq!(strip(path, &words(path, true)), first, "{path}");
        }
    }
}

#[test]
fn commonmark_converts_to_commonmark_without_loss() {
    if emitting("commonmark").is_none() {
        eprintln!("commonmark has no emitter yet; nothing to check");
        return;
    }
    for name in ["commonmark/hello.md", "mixed/chess-note.md"] {
        let converted = convert_file(&example(name), "commonmark", None, false).expect("converts");
        assert_eq!(converted.losses, Vec::<String>::new(), "{name}");
        assert!(!converted.refused, "{name}");
        assert!(!converted.output.is_empty(), "{name}");
    }
}

#[test]
fn pgn_to_commonmark_is_refused_unless_loss_is_accepted() {
    if emitting("commonmark").is_none() {
        eprintln!("commonmark has no emitter yet; nothing to check");
        return;
    }
    let file = "examples/chess/opera.pgn";
    let refused = lim(&["convert", file, "--to", "commonmark"]);
    assert_eq!(refused.status.code(), Some(2), "{}", stderr(&refused));
    assert!(refused.stdout.is_empty());
    let report = stderr(&refused);
    assert!(
        report.contains(&format!(
            "{file}:1:1: chess.tag is not carried by commonmark@0.31.2\n"
        )),
        "{report}"
    );
    assert!(report.contains(&format!(
        "{file}:9:4: chess.move is not carried by commonmark@0.31.2\n"
    )));
    assert!(report.contains("pass --accept-loss"));

    let accepted = lim(&["convert", file, "--to", "commonmark", "--accept-loss"]);
    assert_eq!(accepted.status.code(), Some(0), "{}", stderr(&accepted));
    assert!(!accepted.stdout.is_empty());
    assert!(stderr(&accepted).contains(&format!("{file}:1:1: chess.tag")));
    assert!(!stderr(&accepted).contains("pass --accept-loss"));
}

#[test]
fn the_binary_output_is_the_same_across_runs_and_spellings() {
    if emitting("commonmark").is_none() {
        eprintln!("commonmark has no emitter yet; nothing to check");
        return;
    }
    let file = "examples/mixed/chess-note.md";
    let absolute = root().join(file);
    let first = lim(&["convert", file, "--to", "commonmark"]);
    assert_eq!(first.status.code(), Some(0), "{}", stderr(&first));
    for spelling in [
        file,
        "./examples/mixed/chess-note.md",
        "examples/../examples/mixed/chess-note.md",
        absolute.to_str().unwrap(),
    ] {
        let again = lim(&["convert", spelling, "--to", "commonmark"]);
        assert_eq!(again.status.code(), Some(0), "{spelling}");
        assert_eq!(again.stdout, first.stdout, "{spelling}");
    }
}

#[test]
fn output_goes_to_standard_output_or_to_the_named_file() {
    if emitting("commonmark").is_none() {
        eprintln!("commonmark has no emitter yet; nothing to check");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("convert-output");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("hello.md");
    let out_arg = out.to_str().unwrap();

    let to_stdout = lim(&[
        "convert",
        "examples/commonmark/hello.md",
        "--to",
        "commonmark",
    ]);
    assert_eq!(to_stdout.status.code(), Some(0), "{}", stderr(&to_stdout));
    let to_file = lim(&[
        "convert",
        "examples/commonmark/hello.md",
        "--to",
        "commonmark",
        "-o",
        out_arg,
    ]);
    assert_eq!(to_file.status.code(), Some(0), "{}", stderr(&to_file));
    assert!(to_file.stdout.is_empty());
    assert_eq!(std::fs::read(&out).unwrap(), to_stdout.stdout);
    let entries: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    assert_eq!(entries.len(), 1, "only the output file is left");

    // A refused conversion writes nothing, and leaves an existing file as it was.
    let refused_out = dir.join("opera.md");
    let refused = lim(&[
        "convert",
        "examples/chess/opera.pgn",
        "--to",
        "commonmark",
        "-o",
        refused_out.to_str().unwrap(),
    ]);
    assert_eq!(refused.status.code(), Some(2));
    assert!(refused.stdout.is_empty());
    assert!(!refused_out.exists());
    std::fs::write(&refused_out, b"kept").unwrap();
    let again = lim(&[
        "convert",
        "examples/chess/opera.pgn",
        "--to",
        "commonmark",
        "-o",
        refused_out.to_str().unwrap(),
    ]);
    assert_eq!(again.status.code(), Some(2));
    assert_eq!(std::fs::read(&refused_out).unwrap(), b"kept");
    std::fs::remove_dir_all(&dir).unwrap();
}
