//! PGN and FEN are compiled and converted a piece at a time, from a file
//! or from standard input, and give what reading the whole file gives: the
//! same output, the same diagnostics at the same lines and columns, the
//! same losses and the same refusals. The memory this takes does not grow
//! with the input.

use std::fmt::Write as _;
use std::io::Write as _;
use std::process::{Command, Stdio};

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cli::report::{Message, MessageFormat, human, slashed};
use liminal_cli::{
    CompileTarget, HOLD, NoCanonicalForm, StreamFailed, StreamOptions, compile_in, compile_stream,
    convert_in, convert_stream, dialects, take_largest_held,
};
use liminal_dialect::Problem;

/// The lines of standard error `problems` are printed as, help included.
fn lines_of<'p>(problems: impl IntoIterator<Item = &'p Problem>) -> Vec<String> {
    problems
        .into_iter()
        .flat_map(|problem| {
            human(problem)
                .lines()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// What `lim` writes for one command: standard output, the lines of
/// standard error and the exit status.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Run {
    out: Vec<u8>,
    lines: Vec<String>,
    status: u8,
}

impl Run {
    fn shown(&self) -> String {
        format!(
            "status {}\n{}\n--- stdout ---\n{}",
            self.status,
            self.lines.join("\n"),
            String::from_utf8_lossy(&self.out)
        )
    }
}

/// What `lim compile` writes when it reads the whole file.
fn whole_compile(path: &Utf8Path, target: CompileTarget, dialect: Option<&str>) -> Run {
    match compile_in(Utf8Path::new("."), path, target, dialect, None) {
        Ok(compiled) => Run {
            out: compiled.output,
            lines: lines_of(&compiled.diagnostics),
            status: 0,
        },
        // `lim` shows a refusal's problems as it shows any other.
        Err(error) => match error.downcast_ref::<NoCanonicalForm>() {
            Some(refused) => Run {
                out: Vec::new(),
                lines: lines_of(&refused.problems),
                status: 3,
            },
            None => Run {
                out: Vec::new(),
                lines: format!("{error:#}").lines().map(str::to_owned).collect(),
                status: 1,
            },
        },
    }
}

/// What `lim convert` writes when it reads the whole file.
fn whole_convert(path: &Utf8Path, to: &str, from: Option<&str>, accept_loss: bool) -> Run {
    let converted = match convert_in(&dialects(), Utf8Path::new("."), path, to, from, accept_loss) {
        Ok(converted) => converted,
        Err(error) => {
            return Run {
                out: Vec::new(),
                lines: vec![format!("{error:#}")],
                status: 1,
            };
        }
    };
    let mut lines = lines_of(converted.diagnostics.iter().chain(&converted.losses));
    lines.extend(converted.summary.iter().cloned());
    if let Some(refusal) = converted.refusal(path) {
        lines.extend(lines_of([&refusal]));
        return Run {
            out: Vec::new(),
            lines,
            status: 3,
        };
    }
    Run {
        out: converted.output,
        lines,
        status: 0,
    }
}

fn streamed(
    stream: impl FnOnce(
        &mut Vec<u8>,
        &mut dyn FnMut(&Message),
    ) -> Option<Result<liminal_cli::StreamDone, StreamFailed>>,
) -> Run {
    let mut out = Vec::new();
    let mut lines = Vec::new();
    let done = stream(&mut out, &mut |message| {
        let shown = message.render(MessageFormat::Human);
        lines.extend(shown.lines().map(str::to_owned));
    })
    .expect("it streams");
    match done {
        Ok(done) => Run {
            out,
            lines,
            status: if done.refused { 3 } else { 0 },
        },
        Err(StreamFailed::Input(error)) => {
            lines.push(format!("{error:#}"));
            Run {
                out,
                lines,
                status: 1,
            }
        }
        Err(StreamFailed::Output(error)) => panic!("{error}"),
    }
}

fn stream_compile(
    path: &Utf8Path,
    target: CompileTarget,
    dialect: Option<&str>,
    options: StreamOptions,
) -> Run {
    streamed(|out, notes| {
        compile_stream(
            Utf8Path::new("."),
            path,
            target,
            dialect,
            options,
            out,
            notes,
        )
    })
}

fn stream_convert(
    path: &Utf8Path,
    to: &str,
    from: Option<&str>,
    accept_loss: bool,
    options: StreamOptions,
) -> Run {
    streamed(|out, notes| {
        convert_stream(
            &dialects(),
            Utf8Path::new("."),
            path,
            to,
            from,
            accept_loss,
            options,
            out,
            notes,
        )
    })
}

/// Every command that streams, by name.
fn commands() -> Vec<(&'static str, Command_)> {
    vec![
        ("compile", Command_::Compile(CompileTarget::Html)),
        ("canonical", Command_::Compile(CompileTarget::Canonical)),
        ("to pgn", Command_::Convert("pgn", false)),
        ("to pgn, loss accepted", Command_::Convert("pgn", true)),
        ("to fen", Command_::Convert("fen", false)),
        ("to fen, loss accepted", Command_::Convert("fen", true)),
    ]
}

#[derive(Debug, Clone, Copy)]
enum Command_ {
    Compile(CompileTarget),
    Convert(&'static str, bool),
}

/// The file at `path` read as `dialect` gives the same through every
/// command that streams, in pieces of every size in `pieces`.
fn same_streamed(path: &Utf8Path, dialect: Option<&str>, pieces: &[usize]) {
    for (name, command) in commands() {
        let whole = match command {
            Command_::Compile(target) => whole_compile(path, target, dialect),
            Command_::Convert(to, accept) => whole_convert(path, to, dialect, accept),
        };
        for &piece in pieces {
            let options = StreamOptions {
                piece,
                ..StreamOptions::default()
            };
            let streamed = match command {
                Command_::Compile(target) => stream_compile(path, target, dialect, options),
                Command_::Convert(to, accept) => stream_convert(path, to, dialect, accept, options),
            };
            assert!(
                streamed == whole,
                "{path} {name}, pieces of {piece}:\n{}\n=== whole ===\n{}",
                streamed.shown(),
                whole.shown()
            );
        }
    }
}

fn root() -> Utf8PathBuf {
    Utf8PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn scratch(name: &str) -> Utf8PathBuf {
    let dir = Utf8PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Games and records that are wrong in each way the readers report, that
/// the emitters cannot write, or that sit where pieces are cut.
fn generated() -> Vec<(&'static str, String)> {
    let mut many = String::new();
    for n in 0..70 {
        let _ = write!(
            many,
            "[Event \"{n}\"]\n[Result \"0-1\"]\n1. f3 e5 2. g4 Qh4# 2-0 0-1\n\n"
        );
    }
    let mut bad_records = String::new();
    for n in 0..130 {
        let _ = writeln!(bad_records, "8/8/8/8/8/8/8/{n} w - - 0 1");
    }
    let deep = format!(
        "1. e4 {}e5{} *\n\n",
        "(1... d5 ".repeat(140),
        ")".repeat(140)
    );
    vec![
        ("empty.pgn", String::new()),
        ("blank.pgn", " \n\t\n".to_owned()),
        ("bom.pgn", "\u{feff}[Event \"a\"]\n\n1. e4 e5 *\n".to_owned()),
        ("bom-escape.pgn", "\u{feff}%escape\n1. e4 *".to_owned()),
        (
            "lossy.pgn",
            "% note\n[Event \"a\"]\n[Event \"b\"]\n\n1. e4 {x} e5 (1... c5) () 2. Nf3 ; a } b\n*\n\n"
                .repeat(3),
        ),
        (
            "problems.pgn",
            "1. e4 e5 2. Ke3 *\n\n[Bad tag\n1. e4 ) } $ e5!? *[Event \"glued\"] 1. d4 {unclosed"
                .to_owned(),
        ),
        ("start.pgn", "[FEN \"8/8/8/8/8/8/8/K6k w - - 0 1\"]\n\n1. Kb2 *\n".to_owned()),
        ("half.pgn", "1. e4 \u{bd}-\u{bd}[Event \"x\"]\n1. c4 *".to_owned()),
        ("wide.pgn", "\u{e9}\u{1F600} \u{e9}[Event \"\u{e9}\"]\n1. e4 *".to_owned()),
        ("many.pgn", many),
        ("deep.pgn", deep.repeat(3)),
        ("empty.fen", String::new()),
        ("bom.fen", "\u{feff}\u{feff}not a record\r\n  \n8/8/8/8/8/8/8/K6k w - - 0 1 x\n".to_owned()),
        (
            "epd.fen",
            "4k3/8/8/8/8/8/8/4K3 w - - bm Ke2; id \"x\";\n\n4k3/8/8/8/8/8/8/4K3 b".to_owned(),
        ),
        ("bad.fen", bad_records),
        ("text.pgn", "\u{e9}\u{1F600}\n".to_owned()),
    ]
}

/// Run `test` on a thread with a 1 MiB stack, as the hostile-input tests
/// do.
fn on_small_stack(test: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(test)
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn the_examples_stream_as_they_read_whole() {
    on_small_stack(|| {
        let root = root();
        for path in [
            "examples/chess/opera.pgn",
            "examples/chess/positions.fen",
            "examples/site/positions/mate.fen",
        ] {
            same_streamed(&root.join(path), None, &[0, 1, 200, 32 << 10]);
        }
        // Files that are not chess, read as chess: many problems, and more
        // than the cap on diagnostics.
        for path in [
            "docs/design/compiler-plan.md",
            "examples/mixed/chess-note.md",
        ] {
            for dialect in ["pgn", "fen"] {
                same_streamed(&root.join(path), Some(dialect), &[0, 500, 32 << 10]);
            }
        }
    });
}

#[test]
fn generated_files_stream_as_they_read_whole() {
    on_small_stack(|| {
        let dir = scratch("stream-generated");
        for (name, text) in generated() {
            let path = dir.join(name);
            std::fs::write(&path, &text).unwrap();
            same_streamed(&path, None, &[0, 1, 100, 32 << 10]);
            let twice = dir.join(format!("twice-{name}"));
            std::fs::write(&twice, format!("{text}\n\n{text}")).unwrap();
            same_streamed(&twice, None, &[0, 300]);
        }
        let deep = [
            ("variations.pgn", "1. e4 ".to_owned() + &"(".repeat(4000)),
            ("comments.pgn", "1. e4 ".to_owned() + &"{".repeat(4000)),
            (
                "line-endings.pgn",
                "a\r\n\r\0b\r\r\n\n\0\u{FEFF}c\u{2028}d\n".repeat(400),
            ),
            (
                "line-endings.fen",
                "a\r\n\r\0b\r\r\n\n\0\u{FEFF}c\u{2028}d\n".repeat(400),
            ),
        ];
        for (name, text) in deep {
            let path = dir.join(name);
            std::fs::write(&path, &text).unwrap();
            same_streamed(&path, None, &[0, 32 << 10]);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    });
}

#[test]
fn input_that_is_not_utf8_is_refused_as_it_is_whole() {
    let dir = scratch("stream-not-utf8");
    let mut late = "[Event \"x\"]\n\n1. e4 e5 *\n\n".repeat(200).into_bytes();
    late.extend_from_slice(b"[Event \"caf\xe9\"]\n1. e4 *\n");
    for (name, bytes) in [
        ("u.pgn", b"\xff\xfe[\x00".to_vec()),
        ("l.pgn", b"[Event \"caf\xe9\"]\n".to_vec()),
        ("cut.fen", b"8/8/8/8/8/8/8/K6k w - - 0 1\n\xc3".to_vec()),
        ("late.pgn", late),
    ] {
        let path = dir.join(name);
        std::fs::write(&path, &bytes).unwrap();
        same_streamed(&path, None, &[0, 32 << 10]);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Past the bytes held back, output is written as it is made. Text that is
/// not refused is the same; the lines are the same, though in another
/// order; text that is refused stops at the first problem.
#[test]
fn past_the_hold_output_is_written_as_it_is_made() {
    let dir = scratch("stream-live");
    let game = "[Event \"x\"]\n\n1. e4 e5 2. Nf3 Nc6 *\n\n";
    let lossy = format!("{}% escape\n{}", game.repeat(50), game.repeat(50));
    let path = dir.join("lossy.pgn");
    std::fs::write(&path, &lossy).unwrap();
    let live = StreamOptions {
        hold: 0,
        piece: 100,
    };
    let sorted = |run: &Run| {
        let mut lines = run.lines.clone();
        lines.sort();
        lines
    };
    for (target, to) in [
        (CompileTarget::Html, None),
        (CompileTarget::Canonical, None),
    ]
    .into_iter()
    .chain([(CompileTarget::Html, Some("fen"))])
    {
        let (whole, streamed) = match to {
            None => (
                whole_compile(&path, target, None),
                stream_compile(&path, target, None, live),
            ),
            Some(to) => (
                whole_convert(&path, to, None, true),
                stream_convert(&path, to, None, true, live),
            ),
        };
        assert_eq!(streamed.status, whole.status, "{target:?} {to:?}");
        if whole.status == 0 {
            assert_eq!(streamed.out, whole.out, "{target:?} {to:?}");
            assert_eq!(sorted(&streamed), sorted(&whole), "{target:?} {to:?}");
        }
    }
    // The canonical form is refused at the escape line, after the games
    // before it were written.
    let streamed = stream_compile(&path, CompileTarget::Canonical, None, live);
    let canonical = whole_convert(&path, "pgn", None, true).out;
    assert_eq!(streamed.status, 3);
    assert!(!streamed.out.is_empty() && canonical.starts_with(&streamed.out));
    assert!(streamed.out.len() < canonical.len() / 2 + game.len());
    let path = slashed(path.as_str());
    assert_eq!(
        streamed.lines,
        [
            format!(
                "{path}: error[L0504]: no canonical form: chess.pgn@1 cannot carry everything in it"
            ),
            format!(
                "  help: `lim convert {path} --to chess.pgn@1 --accept-loss` writes it without \
                 what is listed below"
            ),
            format!("{path}:201:1: warning[L0501]: chess.escape is not carried by chess.pgn@1"),
        ]
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What a streamed command held at most: the nodes of its largest graph,
/// the bytes of input and the bytes of output and messages held back. And
/// the bytes of its input and of its output.
#[derive(Debug, Clone, Copy)]
struct Held {
    graph: usize,
    input: usize,
    output: usize,
    read: usize,
    written: usize,
}

/// What `run` holds for `text`, written to `path`.
fn largest(path: &Utf8Path, text: &str, run: &dyn Fn(&Utf8Path) -> Run) -> Held {
    std::fs::write(path, text).unwrap();
    let _ = liminal_cir::take_largest_graph();
    let _ = liminal_dialect::stream::take_largest_input();
    let _ = take_largest_held();
    let done = run(path);
    assert_eq!(done.status, 0, "{}", done.shown());
    Held {
        graph: liminal_cir::take_largest_graph(),
        input: liminal_dialect::stream::take_largest_input(),
        output: take_largest_held(),
        read: text.len(),
        written: done.out.len(),
    }
}

/// A streamed command run on the file at a path.
type Streamed = dyn Fn(&Utf8Path) -> Run;

/// The largest graph, the most input and the most output held do not grow
/// with the input, and neither the input nor the output is held whole.
#[test]
fn what_a_stream_holds_does_not_grow_with_it() {
    let dir = scratch("stream-memory");
    let options = StreamOptions {
        hold: 64 << 10,
        ..StreamOptions::default()
    };
    let game = "[Event \"x\"]\n\n1. e4 {[%clk 0:01:00]} e5 2. Nf3 Nc6 3. Bb5 a6 *\n\n";
    let record = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1\n";
    let html = move |path: &Utf8Path| stream_compile(path, CompileTarget::Html, None, options);
    let canonical =
        move |path: &Utf8Path| stream_compile(path, CompileTarget::Canonical, None, options);
    let fen = move |path: &Utf8Path| stream_convert(path, "fen", None, false, options);
    let runs: [(&str, &str, &Streamed); 3] = [
        ("games.pgn", game, &html),
        ("games.pgn", game, &canonical),
        ("records.fen", record, &fen),
    ];
    let grows = |few: usize, many: usize| many > few + few / 10;
    for (name, one, run) in runs {
        let path = dir.join(name);
        // Both inputs are several times the bytes read at once.
        let few = largest(&path, &one.repeat(4000), run);
        let many = largest(&path, &one.repeat(12_000), run);
        assert!(
            few.graph > 100 && few.input > 0 && few.output > 0,
            "{name}: {few:?}"
        );
        assert!(!grows(few.graph, many.graph), "{name}: {few:?} to {many:?}");
        assert!(!grows(few.input, many.input), "{name}: {few:?} to {many:?}");
        assert!(
            !grows(few.output, many.output),
            "{name}: {few:?} to {many:?}"
        );
        assert!(many.input < many.read / 2, "{name}: {many:?}");
        assert!(many.output < many.written / 2, "{name}: {many:?}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `lim ARGS` in the repository root, with `input` on standard input.
fn lim(args: &[&str], input: &[u8]) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(root())
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let input = input.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap();
    output
}

/// `-` reads standard input, as the file would be read, named `-`.
#[test]
fn a_dash_reads_standard_input() {
    let root = root();
    let mut problems = std::fs::read(root.join("examples/chess/opera.pgn")).unwrap();
    problems.extend_from_slice(b"\n[Event \"bad\"]\n1. e4 e5 2. Ke3 *\n% escape\n");
    for (file, bytes) in [
        ("examples/chess/opera.pgn", None),
        ("examples/chess/positions.fen", None),
        ("examples/commonmark/hello.md", None),
        ("examples/chess/opera.pgn", Some(problems)),
    ] {
        let bytes = bytes.unwrap_or_else(|| std::fs::read(root.join(file)).unwrap());
        let dir = scratch("stream-stdin");
        let copy = dir.join(Utf8Path::new(file).file_name().unwrap());
        std::fs::write(&copy, &bytes).unwrap();
        let extension = copy.extension().unwrap();
        for args in [
            &["compile"][..],
            &["compile", "--to", "canonical"],
            &["compile", "--to", "tree"],
            &["convert", "--to", "fen", "--accept-loss"],
            &["convert", "--to", "pgn"],
            &["convert", "--to", "text", "--accept-loss"],
        ] {
            let with = |file: &str| {
                let mut all = vec![args[0], file, "--dialect", extension];
                all.extend_from_slice(&args[1..]);
                all.into_iter().map(str::to_owned).collect::<Vec<_>>()
            };
            let from_file = lim(
                &with(copy.as_str())
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
                b"",
            );
            let from_stdin = lim(
                &with("-").iter().map(String::as_str).collect::<Vec<_>>(),
                &bytes,
            );
            let named = String::from_utf8_lossy(&from_file.stderr)
                .replace(slashed(copy.as_str()).as_ref(), "-");
            assert_eq!(
                from_stdin.status.code(),
                from_file.status.code(),
                "{file} {args:?}: {named}"
            );
            assert_eq!(
                String::from_utf8_lossy(&from_stdin.stderr),
                named,
                "{file} {args:?}"
            );
            if args.contains(&"tree") {
                continue;
            }
            assert_eq!(from_stdin.stdout, from_file.stdout, "{file} {args:?}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
    let output = lim(&["compile", "-"], b"1. e4 *\n");
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "reading standard input (`-`) needs --dialect: name the dialect (see `lim dialects`)\n"
    );
}

/// A streamed command exits as one that reads the file whole: 3 when it is
/// refused for loss, and 4 under `--strict` when it did its work but
/// reported a problem in the input.
#[test]
fn streamed_commands_exit_as_whole_ones_do() {
    let bad = b"[Event \"bad\"]\n1. e4 e5 2. Ke3 *\n";
    let good = b"[Event \"good\"]\n1. e4 e5 *\n";
    for (args, input, code) in [
        (&["compile", "-", "--dialect", "pgn"][..], &good[..], 0),
        (&["compile", "-", "--dialect", "pgn", "--strict"], good, 0),
        (&["compile", "-", "--dialect", "pgn"], bad, 0),
        (&["compile", "-", "--dialect", "pgn", "--strict"], bad, 4),
        (
            &["compile", "-", "--dialect", "pgn", "--to", "canonical"],
            b"1. e4 *\n% escape\n",
            3,
        ),
        (
            &["convert", "-", "--dialect", "pgn", "--to", "fen"],
            good,
            3,
        ),
        (
            &[
                "convert",
                "-",
                "--dialect",
                "pgn",
                "--to",
                "fen",
                "--accept-loss",
                "--strict",
            ],
            good,
            0,
        ),
        (
            &[
                "convert",
                "-",
                "--dialect",
                "pgn",
                "--to",
                "pgn",
                "--strict",
            ],
            bad,
            3,
        ),
        (
            &[
                "convert",
                "-",
                "--dialect",
                "pgn",
                "--to",
                "pgn",
                "--accept-loss",
                "--strict",
            ],
            bad,
            4,
        ),
        (
            &[
                "convert",
                "-",
                "--dialect",
                "pgn",
                "--to",
                "pgn",
                "--readable",
            ],
            good,
            1,
        ),
    ] {
        let output = lim(args, input);
        assert_eq!(
            output.status.code(),
            Some(code),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        if code == 4 {
            assert!(!output.stdout.is_empty(), "{args:?}");
        }
    }
}

/// A canonical form refused after more than the held-back output was
/// written to standard output says that what was written is incomplete.
/// With `-o` nothing is written, so nothing is said.
#[test]
fn a_refusal_after_partial_output_says_so() {
    // A long tag makes each game's canonical form over 8,000 bytes, so a
    // few thousand games pass the hold: small games would take 30 times as
    // long to read in a debug build.
    let game = format!("[Event \"{}\"]\n\n1. e4 e5 *\n\n", "d".repeat(8000));
    let games = HOLD / 8000 + 1;
    let mut input = game.repeat(games);
    input.push_str("1. e4 Ke9 *\n");
    let output = lim(
        &["compile", "-", "--dialect", "pgn", "--to", "canonical"],
        input.as_bytes(),
    );
    let report = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(3), "{report}");
    assert!(output.stdout.len() > HOLD);
    assert!(
        report.ends_with(
            "-: the output written to standard output is incomplete: \
             it stops where the command stopped\n"
        ),
        "{report}"
    );

    let small = lim(
        &["compile", "-", "--dialect", "pgn", "--to", "canonical"],
        b"1. e4 *\n1. e4 Ke9 *\n",
    );
    assert_eq!(small.status.code(), Some(3));
    assert_eq!(small.stdout, [] as [u8; 0]);
    assert!(!String::from_utf8_lossy(&small.stderr).contains("incomplete"));
}
