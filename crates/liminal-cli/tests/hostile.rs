//! Hostile input through `lim` itself, on a 1 MiB stack, the size of a
//! Windows main thread.
//!
//! Deep and garbage texts are written as files with the extension of every
//! registered dialect, and one no dialect claims. Each file goes through
//! `compile_file` to every output and through `convert_file` to every
//! dialect with an emitter, loss accepted. Each run must finish without a
//! panic or a stack overflow and give the same result the second time.
//! Errors are allowed: a file may fail to have a canonical form, for one.

use std::fmt::Write as _;

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cli::{CompileTarget, compile_file, convert_file, dialects};

/// How deep the deep inputs nest. Each parser caps nesting at 128 levels,
/// so this is far past the cap. The dialects' own hostile tests go to
/// 100,000; this is less because every input here runs through twelve
/// outputs twice, in a debug build.
const DEEP: usize = 4_000;

const TARGETS: [CompileTarget; 5] = [
    CompileTarget::Html,
    CompileTarget::Tree,
    CompileTarget::Hir,
    CompileTarget::Graph,
    CompileTarget::Canonical,
];

/// Deep and garbage texts, each with a name.
fn inputs() -> Vec<(&'static str, String)> {
    vec![
        ("quotes", ">".repeat(DEEP) + " a\n"),
        ("items", "- ".repeat(DEEP) + "a\n"),
        ("emphasis", "*".repeat(DEEP) + "a" + &"*".repeat(DEEP)),
        ("brackets", "[".repeat(DEEP) + "a" + &"](b)".repeat(DEEP)),
        ("variations", "1. e4 ".to_owned() + &"(".repeat(DEEP)),
        ("comments", "1. e4 ".to_owned() + &"{".repeat(DEEP)),
        ("arrays", "[".repeat(DEEP)),
        ("objects", "{\"a\":".repeat(DEEP)),
        ("org-quotes", "#+BEGIN_QUOTE\n".repeat(DEEP)),
        (
            "org-items",
            (0..DEEP / 10).fold(String::new(), |mut text, depth| {
                text.push_str(&" ".repeat(depth));
                text.push_str("- a\n");
                text
            }),
        ),
        ("pgn-fence", "```pgn\n".repeat(DEEP / 10)),
        ("csv-quote", "a,\"".to_owned() + &"x".repeat(DEEP)),
        (
            "line-endings",
            "a\r\n\r\0b\r\r\n\n\0\u{FEFF}c\u{2028}d\n".repeat(DEEP / 10),
        ),
        (
            "garbage",
            (0..DEEP)
                .map(|i| {
                    let code =
                        u32::try_from(i.wrapping_mul(2_654_435_761) % 0x2_0000).unwrap_or(0x41);
                    char::from_u32(code).unwrap_or('\u{FFFD}')
                })
                .collect(),
        ),
        ("empty", String::new()),
    ]
}

/// The extensions of every registered dialect, and one no dialect claims.
fn extensions() -> Vec<&'static str> {
    let registry = dialects();
    let mut extensions: Vec<&'static str> = registry
        .all()
        .iter()
        .filter_map(|dialect| dialect.extensions().first().copied())
        .collect();
    extensions.push("unknown-extension");
    extensions
}

/// Everything `lim` makes of the file at `path`, as one string: each
/// output or error, in a fixed order.
fn outcomes(path: &Utf8Path) -> String {
    let registry = dialects();
    let mut out = String::new();
    for target in TARGETS {
        let _ = writeln!(out, "--to {target:?}");
        match compile_file(path, target, None) {
            Ok(compiled) => {
                out.push_str(&String::from_utf8_lossy(&compiled.output));
                for diagnostic in &compiled.diagnostics {
                    out.push_str(diagnostic);
                    out.push('\n');
                }
            }
            Err(error) => {
                let _ = writeln!(out, "error: {error:#}");
            }
        }
    }
    for dialect in registry.all() {
        if dialect.emitter().is_none() {
            continue;
        }
        let _ = writeln!(out, "convert --to {}", dialect.id());
        match convert_file(path, dialect.id(), None, true) {
            Ok(converted) => {
                out.push_str(&String::from_utf8_lossy(&converted.output));
                for line in converted
                    .diagnostics
                    .iter()
                    .chain(&converted.losses)
                    .chain(&converted.summary)
                {
                    out.push_str(line);
                    out.push('\n');
                }
                assert!(!converted.refused, "loss was accepted");
            }
            Err(error) => {
                let _ = writeln!(out, "error: {error:#}");
            }
        }
    }
    out
}

/// Start running `outcomes` twice on a 1 MiB thread, checking that the
/// runs agree.
fn start(path: Utf8PathBuf) -> (String, std::thread::JoinHandle<()>) {
    let name = path.to_string();
    let handle = std::thread::Builder::new()
        .name(name.clone())
        .stack_size(1 << 20)
        .spawn(move || {
            let first = outcomes(&path);
            let second = outcomes(&path);
            assert!(first == second, "{path}: two runs differ");
        })
        .expect("start a thread");
    (name, handle)
}

/// Wait for the runs, and check that none panicked.
fn finish(runs: Vec<(String, std::thread::JoinHandle<()>)>) {
    for (name, handle) in runs {
        assert!(handle.join().is_ok(), "{name} panicked");
    }
}

/// Each input as a file of every extension, the extensions in parallel.
#[test]
fn deep_and_garbage_files_pass_through_every_output() {
    let directory = Utf8PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("hostile");
    std::fs::create_dir_all(&directory).expect("create the scratch directory");
    for (name, text) in inputs() {
        let mut runs = Vec::new();
        for extension in extensions() {
            let path = directory.join(format!("{name}.{extension}"));
            std::fs::write(&path, &text).expect("write the input");
            runs.push(start(path));
        }
        finish(runs);
    }
}

#[test]
fn a_file_that_is_not_utf8_is_an_error_not_a_panic() {
    let directory = Utf8PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("hostile-bytes");
    std::fs::create_dir_all(&directory).expect("create the scratch directory");
    for extension in extensions() {
        let path = directory.join(format!("bytes.{extension}"));
        std::fs::write(&path, b"a\xff\xfe\x00b").expect("write the input");
        assert!(compile_file(&path, CompileTarget::Html, None).is_err());
        finish(vec![start(path)]);
    }
}
