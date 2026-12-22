//! `lim convert` end to end.
//!
//! The loss report, refusal and determinism are tested with a small target
//! dialect defined here, whose emitter writes the text of headings and
//! paragraphs. Tests that need a real dialect's emitter run only once that
//! emitter exists, so they pass before and after the emitters land.

use std::path::PathBuf;
use std::process::{Command, Output};

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cli::report::slashed;
use liminal_cli::{Converted, convert_file, convert_in, dialects};
use liminal_dialect::emit::{Coverage, Covered, Emission, Emitter};
use liminal_dialect::view::NodeRef;
use liminal_dialect::{Dialect, Parsed, Problem, Registry};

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

/// A loss line without its `path:` prefix: the path as given, or with `/`
/// for each `\`, as the counts of what is lost show it on Windows.
fn after_path<'s>(path: &Utf8Path, line: &'s str) -> &'s str {
    line.strip_prefix(path.as_str())
        .or_else(|| line.strip_prefix(slashed(path.as_str()).as_ref()))
        .unwrap_or_else(|| panic!("{line:?} does not start with {path}"))
}

/// Problems as `lim` prints them, without the `path:` prefix.
fn shown(path: &Utf8Path, problems: &[Problem]) -> Vec<String> {
    problems
        .iter()
        .map(|problem| after_path(path, &problem.to_string()).to_owned())
        .collect()
}

#[test]
fn an_unknown_target_is_a_clear_error() {
    let error = convert_file(&example("commonmark/hello.md"), "nope", None, false)
        .expect_err("no dialect is called nope");
    let ids: Vec<&str> = dialects()
        .all()
        .iter()
        .map(|dialect| dialect.id())
        .collect();
    let message = format!(
        "no dialect is called \"nope\"; the dialects are {} \
         (or a file extension one of them claims; see `lim dialects`)",
        ids.join(", ")
    );
    assert_eq!(format!("{error:#}"), message);
    let output = lim(&["convert", "examples/commonmark/hello.md", "--to", "nope"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, [] as [u8; 0]);
    assert_eq!(stderr(&output), message + "\n");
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
    assert_eq!(output.stdout, [] as [u8; 0]);
}

#[test]
fn losses_are_listed_with_line_and_column_and_refuse_the_conversion() {
    let path = example("commonmark/hello.md");
    let refused = words(&path, false);
    assert_eq!(refused.from, "gfm@0.29");
    assert_eq!(refused.to, "words@1");
    assert!(refused.refused);
    assert!(refused.diagnostics.is_empty(), "{:?}", refused.diagnostics);
    let lines = shown(&path, &refused.losses);
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    for expected in [
        ":1:1: warning[L0501]: heading.level is not carried by words@1",
        ":21:1: warning[L0501]: heading.level is not carried by words@1",
        ":3:9: warning[L0501]: emph is not carried by words@1",
        ":3:35: warning[L0501]: strong is not carried by words@1",
        ":3:56: warning[L0501]: link is not carried by words@1",
        ":5:1: warning[L0501]: block-quote is not carried by words@1",
        ":8:1: warning[L0501]: list is not carried by words@1",
        ":13:1: warning[L0501]: code-block is not carried by words@1",
        ":24:25: warning[L0501]: hard-break is not carried by words@1",
        ":25:15: warning[L0501]: image is not carried by words@1",
        ":25:21: warning[L0501]: emph is not carried by words@1",
        ":5:16: warning[L0501]: code is not carried by words@1",
        ":10:4: warning[L0501]: list is not carried by words@1",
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
    let lines = shown(&path, &converted.losses);
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    assert!(
        lines.contains(&":1:1: warning[L0501]: chess.tag is not carried by words@1"),
        "{lines:#?}"
    );
    assert!(lines.contains(&":9:4: warning[L0501]: chess.move is not carried by words@1"));
    assert!(
        lines.contains(&":9:30: warning[L0501]: chess.comment is not carried by words@1"),
        "{lines:#?}"
    );
    let moves = converted
        .summary
        .iter()
        .find(|line| line.ends_with(" lost: chess.move"))
        .expect("moves are counted");
    assert!(
        moves.starts_with(&format!("{}: ", slashed(path.as_str()))),
        "{moves}"
    );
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
        shown(&path, &converted.diagnostics),
        [": warning[L0001]: no dialect claims this file; read as text@1"]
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
    assert!(named.diagnostics.is_empty(), "{:?}", named.diagnostics);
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
            let summary: Vec<String> = converted
                .summary
                .iter()
                .map(|line| after_path(path, line).to_owned())
                .collect();
            (
                converted.output.clone(),
                shown(path, &converted.losses),
                summary,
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
        assert!(
            converted.losses.is_empty(),
            "{name}: {:?}",
            converted.losses
        );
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
    assert_eq!(refused.status.code(), Some(3), "{}", stderr(&refused));
    assert_eq!(refused.stdout, [] as [u8; 0]);
    let report = stderr(&refused);
    assert!(
        report.contains(&format!(
            "{file}:1:1: warning[L0501]: chess.tag is not carried by commonmark@0.31.2\n"
        )),
        "{report}"
    );
    assert!(report.contains(&format!(
        "{file}:9:4: warning[L0501]: chess.move is not carried by commonmark@0.31.2\n"
    )));
    assert!(report.contains("pass --accept-loss"));

    let accepted = lim(&["convert", file, "--to", "commonmark", "--accept-loss"]);
    assert_eq!(accepted.status.code(), Some(0), "{}", stderr(&accepted));
    assert_ne!(accepted.stdout, [] as [u8; 0]);
    assert!(stderr(&accepted).contains(&format!("{file}:1:1: warning[L0501]: chess.tag")));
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
    assert_eq!(to_file.stdout, [] as [u8; 0]);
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
    assert_eq!(refused.status.code(), Some(3));
    assert_eq!(refused.stdout, [] as [u8; 0]);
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
    assert_eq!(again.status.code(), Some(3));
    assert_eq!(std::fs::read(&refused_out).unwrap(), b"kept");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `lim ARGS`, run in `dir`.
fn lim_in(dir: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

/// A fresh scratch directory for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The names in `dir`, sorted.
fn names(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// `-o` naming the input file, however it is spelled, is refused before
/// anything is written, and the input is left as it was.
#[test]
fn o_naming_the_input_file_is_refused() {
    let dir = scratch("convert-onto-input");
    let files: [(&str, &[u8]); 3] = [
        ("cfg.json", b"{\"port\": 0x1F90, \"debug\": true}\n"),
        ("a.md", b"# Hi\n\nSee [x][r].\n\n[r]: http://e.com\n"),
        (
            "a.pgn",
            b"[Event \"x\"]\n[Result \"*\"]\n\n1. e4 { hi } e5 *\n",
        ),
    ];
    for (name, bytes) in files {
        std::fs::write(dir.join(name), bytes).unwrap();
    }
    let mut cases: Vec<(&str, Vec<&str>)> = vec![
        (
            "cfg.json",
            vec!["cfg.json", "--to", "json", "-o", "cfg.json"],
        ),
        (
            "cfg.json",
            vec![
                "cfg.json",
                "--to",
                "json",
                "--accept-loss",
                "-o",
                "./cfg.json",
            ],
        ),
        ("a.md", vec!["a.md", "--to", "org", "-o", "./a.md"]),
        ("a.md", vec!["./a.md", "--to", "commonmark", "-o", "a.md"]),
        (
            "a.pgn",
            vec![
                "a.pgn",
                "--to",
                "commonmark",
                "--accept-loss",
                "-o",
                "a.pgn",
            ],
        ),
        ("a.pgn", vec!["a.pgn", "--to", "chess.pgn", "-o", "a.pgn"]),
    ];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("a.md", dir.join("link.md")).unwrap();
        std::fs::hard_link(dir.join("a.md"), dir.join("hard.md")).unwrap();
        cases.push(("a.md", vec!["a.md", "--to", "commonmark", "-o", "link.md"]));
        cases.push(("a.md", vec!["link.md", "--to", "commonmark", "-o", "a.md"]));
        cases.push(("a.md", vec!["a.md", "--to", "commonmark", "-o", "hard.md"]));
    }
    let before = names(&dir);
    for (input, args) in cases {
        let mut all = vec!["convert"];
        all.extend(&args);
        let output = lim_in(&dir, &all);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{args:?}: {}",
            stderr(&output)
        );
        assert!(output.stdout.is_empty(), "{args:?}");
        assert!(
            stderr(&output).contains("-o names the input file; write the output elsewhere"),
            "{args:?}: {}",
            stderr(&output)
        );
        let original = files.iter().find(|(name, _)| *name == input).unwrap().1;
        assert_eq!(
            std::fs::read(dir.join(input)).unwrap(),
            original,
            "{args:?}"
        );
        assert_eq!(names(&dir), before, "{args:?}: nothing is left behind");
    }
    #[cfg(unix)]
    assert!(
        std::fs::symlink_metadata(dir.join("link.md"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `-o` onto a symbolic link writes the file the link names and keeps the
/// link; the file keeps its permissions; a file that may not be written is
/// refused instead of replaced.
#[cfg(unix)]
#[test]
fn o_writes_through_links_and_keeps_permissions() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = scratch("convert-output-metadata");
    std::fs::write(dir.join("in.json"), b"{\"a\":1}").unwrap();
    let expected = lim_in(&dir, &["convert", "in.json", "--to", "json"]);
    assert_eq!(expected.status.code(), Some(0), "{}", stderr(&expected));

    std::fs::write(dir.join("real.json"), b"old\n").unwrap();
    std::os::unix::fs::symlink("real.json", dir.join("link.json")).unwrap();
    let through = lim_in(
        &dir,
        &["convert", "in.json", "--to", "json", "-o", "link.json"],
    );
    assert_eq!(through.status.code(), Some(0), "{}", stderr(&through));
    assert!(
        std::fs::symlink_metadata(dir.join("link.json"))
            .unwrap()
            .file_type()
            .is_symlink(),
        "the link is kept"
    );
    assert_eq!(
        std::fs::read(dir.join("real.json")).unwrap(),
        expected.stdout
    );

    let mode = |name: &str| {
        std::fs::metadata(dir.join(name))
            .unwrap()
            .permissions()
            .mode()
            & 0o777
    };
    std::fs::write(dir.join("private.json"), b"secret\n").unwrap();
    std::fs::set_permissions(
        dir.join("private.json"),
        std::fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    let private = lim_in(
        &dir,
        &["convert", "in.json", "--to", "json", "-o", "private.json"],
    );
    assert_eq!(private.status.code(), Some(0), "{}", stderr(&private));
    assert_eq!(mode("private.json"), 0o600);
    assert_eq!(
        std::fs::read(dir.join("private.json")).unwrap(),
        expected.stdout
    );

    std::fs::write(dir.join("ro.json"), b"ro\n").unwrap();
    std::fs::set_permissions(dir.join("ro.json"), std::fs::Permissions::from_mode(0o444)).unwrap();
    // Root may write any file; the refusal is only observable for others.
    let writable = std::fs::OpenOptions::new()
        .write(true)
        .open(dir.join("ro.json"))
        .is_ok();
    if !writable {
        let refused = lim_in(
            &dir,
            &["convert", "in.json", "--to", "json", "-o", "ro.json"],
        );
        assert_eq!(refused.status.code(), Some(1), "{}", stderr(&refused));
        assert!(stderr(&refused).contains("ro.json"), "{}", stderr(&refused));
        assert!(
            stderr(&refused).contains("not writable"),
            "{}",
            stderr(&refused)
        );
        assert_eq!(std::fs::read(dir.join("ro.json")).unwrap(), b"ro\n");
        assert_eq!(mode("ro.json"), 0o444);
    }
    assert_eq!(
        names(&dir),
        [
            "in.json",
            "link.json",
            "private.json",
            "real.json",
            "ro.json"
        ],
        "no temporary file is left"
    );
    std::fs::set_permissions(dir.join("ro.json"), std::fs::Permissions::from_mode(0o644)).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A leading byte order mark is not part of the first CSV column's name.
#[test]
fn a_byte_order_mark_is_not_part_of_the_first_key() {
    let dir = scratch("convert-bom");
    std::fs::write(dir.join("b.csv"), b"\xef\xbb\xbfname,age\r\nx,1\r\n").unwrap();
    let output = lim_in(&dir, &["convert", "b.csv", "--to", "json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let json = String::from_utf8(output.stdout).unwrap();
    assert!(!json.contains('\u{FEFF}'), "{json:?}");
    assert!(json.contains("\"name\": \"x\""), "{json:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A file extension a dialect claims names that dialect; an unknown name
/// lists the dialects.
#[test]
fn extensions_name_dialects() {
    let dir = scratch("convert-aliases");
    std::fs::write(dir.join("a.md"), b"# x\n").unwrap();
    std::fs::write(dir.join("a.pgn"), b"1. e4 *\n").unwrap();
    for to in ["md", "markdown", ".md", "MD"] {
        let output = lim_in(&dir, &["convert", "a.md", "--to", to]);
        assert_eq!(output.status.code(), Some(0), "{to}: {}", stderr(&output));
        assert_eq!(output.stdout, b"# x\n", "{to}");
    }
    let pgn = lim_in(&dir, &["convert", "a.pgn", "--to", "pgn"]);
    assert_eq!(pgn.status.code(), Some(0), "{}", stderr(&pgn));
    let read_as = lim_in(
        &dir,
        &["convert", "a.pgn", "--dialect", "pgn", "--to", "chess.pgn"],
    );
    assert_eq!(read_as.status.code(), Some(0), "{}", stderr(&read_as));
    let unknown = lim_in(&dir, &["convert", "a.md", "--to", "nope"]);
    assert_eq!(unknown.status.code(), Some(1));
    for id in dialects().all().iter().map(|dialect| dialect.id()) {
        assert!(stderr(&unknown).contains(id), "{id}: {}", stderr(&unknown));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Reading a file can already lose some of it: JSON Lines, where only the
/// first value is JSON text, or nesting past the limit. Such a conversion
/// is refused as one that loses something in writing is, and writes nothing.
#[test]
fn a_file_not_read_as_written_is_refused_unless_loss_is_accepted() {
    let dir = scratch("convert-misread");
    let deep = format!("{}1{}\n", "[".repeat(130), "]".repeat(130));
    for (name, text, problem) in [
        (
            "lines.json",
            "{\"a\":1}\n{\"a\":2}\n{\"a\":3}\n",
            "lines.json:2:1: error[L0120]: text after the top-level value is ignored",
        ),
        ("deep.json", deep.as_str(), "nesting deeper than 128 levels"),
        ("ragged.csv", "a,b\n1,2,3\n", "this row has 3 cells"),
        ("bad.pgn", "1. e4 e5 2. Ke3 *\n", "`Ke3` is not legal"),
    ] {
        std::fs::write(dir.join(name), text).unwrap();
        let to = name.rsplit_once('.').unwrap().1;
        let refused = lim_in(&dir, &["convert", name, "--to", to, "-o", "out"]);
        let report = stderr(&refused);
        assert_eq!(refused.status.code(), Some(3), "{name}: {report}");
        assert!(report.contains(problem), "{name}: {report}");
        assert!(
            report.contains("not converted: it was not read exactly as written"),
            "{name}: {report}"
        );
        assert!(report.contains("pass --accept-loss"), "{name}: {report}");
        assert!(!dir.join("out").exists(), "{name}");

        let accepted = lim_in(
            &dir,
            &["convert", name, "--to", to, "-o", "out", "--accept-loss"],
        );
        assert_eq!(accepted.status.code(), Some(0), "{}", stderr(&accepted));
        assert!(stderr(&accepted).contains(problem), "{name}");
        assert!(dir.join("out").exists(), "{name}");
        std::fs::remove_file(dir.join("out")).unwrap();
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
