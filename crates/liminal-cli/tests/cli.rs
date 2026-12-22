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
    assert_eq!(output.stdout, [] as [u8; 0]);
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
        // A long description may be wrapped, onto lines indented further.
        .filter_map(|line| line.strip_prefix("  "))
        .filter(|line| !line.starts_with(' '))
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert_eq!(
        commands,
        [
            "compile", "convert", "build", "serve", "make", "dialects", "effects", "help"
        ]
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

/// However `lim effects run` ends, the engine ends with it, and so does what
/// the engine started: neither reads its input, so neither would notice.
#[cfg(unix)]
#[test]
fn an_engine_does_not_outlive_a_killed_lim() {
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    use std::time::Duration;

    let dir = scratch("cli-killed-engine");
    std::fs::write(
        dir.join("a.fen"),
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1\n",
    )
    .unwrap();
    let requests = lim_in(&dir, &["effects", "requests", "a.fen"]);
    std::fs::write(dir.join("requests.json"), &requests.stdout).unwrap();
    // Both processes hold the FIFO open, so its end is the end of both.
    let engine = dir.join("engine.sh");
    write_script(
        &engine,
        "#!/bin/sh\nexec 3> alive\nsleep 50 &\necho up >&3\nexec sleep 50\n",
    );
    let made = Command::new("mkfifo")
        .arg(dir.join("alive"))
        .status()
        .unwrap();
    assert!(made.success());

    // TERM stands in for the INT of Ctrl-C, which a test started in the
    // background may have been told to ignore. `lim` handles neither.
    for signal in ["TERM", "KILL"] {
        let mut lim = Command::new(env!("CARGO_BIN_EXE_lim"))
            .current_dir(&dir)
            .args(["effects", "run", "requests.json", "--engine", "./engine.sh"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap();
        let (sender, lines) = std::sync::mpsc::channel();
        let alive = dir.join("alive");
        std::thread::spawn(move || {
            let alive = std::fs::File::open(alive).unwrap();
            for line in BufReader::new(alive).lines() {
                sender.send(line.unwrap()).unwrap();
            }
        });
        assert_eq!(
            lines.recv_timeout(Duration::from_secs(20)).as_deref(),
            Ok("up")
        );
        // To the whole group of `lim`, as a terminal does it.
        let sent = Command::new("/bin/sh")
            .args(["-c", "kill -s \"$1\" -- \"-$2\"", "sh", signal])
            .arg(lim.id().to_string())
            .status()
            .unwrap();
        assert!(sent.success());
        assert!(!lim.wait().unwrap().success(), "{signal}");
        assert_eq!(
            lines.recv_timeout(Duration::from_secs(20)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected),
            "{signal}: the engine is still running"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// One end of a pipe whose reader has gone, as after `| head` has quit.
fn no_reader() -> std::io::PipeWriter {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    writer
}

/// `lim dialects | head -1` and the like: when nobody reads the output any
/// more, the command stops with status 1 and says why. It used to panic.
#[test]
fn a_closed_standard_output_is_not_a_crash() {
    let dir = scratch("cli-closed-stdout");
    std::fs::write(dir.join("a.fen"), "4k3/8/8/8/8/8/8/4K2R w K - 0 1\n").unwrap();
    for args in [
        &["dialects"][..],
        &["effects", "requests", "a.fen"],
        &["effects", "plan", "a.fen"],
        &["compile", "a.fen"],
        &["convert", "a.fen", "--to", "chess.fen@1"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_lim"))
            .current_dir(&dir)
            .args(args)
            .stdout(no_reader())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert_eq!(
            stderr(&output),
            "cannot write the output: standard output was closed before all of it was written\n",
            "{args:?}"
        );
    }
}

/// `lim build … 2>&1 | head`: messages nobody reads are dropped, and the
/// exit status still says the site was written.
#[test]
fn a_closed_standard_error_does_not_fail_the_build() {
    let dir = scratch("cli-closed-stderr");
    std::fs::create_dir(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/a.md"), "[x](missing.md)\n").unwrap();
    let args = ["build", "src", "--out", "site"];
    assert!(stderr(&lim_in(&dir, &args)).contains("broken local link"));
    let status = Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(&dir)
        .args(args)
        .stderr(no_reader())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(0));
    assert!(dir.join("site/a.html").is_file());
}

/// Output that cannot be written for another reason is an error with a
/// message, so a full disk does not look like a quiet success.
#[cfg(target_os = "linux")]
#[test]
fn a_full_disk_is_reported() {
    let dir = scratch("cli-full-disk");
    std::fs::write(dir.join("a.fen"), "4k3/8/8/8/8/8/8/4K2R w K - 0 1\n").unwrap();
    for args in [
        &["dialects"][..],
        &["effects", "requests", "a.fen"],
        &["compile", "a.fen"],
        &["convert", "a.fen", "--to", "chess.fen@1"],
    ] {
        let full = std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_lim"))
            .current_dir(&dir)
            .args(args)
            .stdout(full)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(
            stderr(&output).starts_with("cannot write the output: "),
            "{args:?}: {}",
            stderr(&output)
        );
    }
}

/// Write an executable script at `path`. The text goes to a second file,
/// and `cp` writes the script, so this process never holds the script open
/// for writing: a child another test thread forked at that moment would
/// inherit it, and running the script would fail with "Text file busy"
/// (ETXTBSY) until that child execs.
#[cfg(unix)]
fn write_script(path: &Path, text: &str) {
    let draft = path.with_extension("draft");
    std::fs::write(&draft, text).unwrap();
    let copied = Command::new("cp").arg(&draft).arg(path).status().unwrap();
    assert!(copied.success());
    std::fs::remove_file(&draft).unwrap();
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}
