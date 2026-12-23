//! The `lim` command line itself: help, and the commands that are gone.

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

/// The commands of the archived workspace design are gone, and asking for
/// one changes nothing. `lim check` is a new command of the same name, and
/// writes nothing either.
#[test]
fn the_archived_commands_are_gone() {
    let dir = scratch("cli-archived");
    let output = lim_in(&dir, &["check"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(tree(&dir), Vec::<String>::new());
    for command in ["overlays", "repairs", "expand", "repair", "jurisdiction"] {
        let output = lim_in(&dir, &[command]);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{command}: {}",
            stderr(&output)
        );
        assert_eq!(tree(&dir), Vec::<String>::new(), "{command}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Help leads with the document compiler, names every dialect family,
/// and ends with every exit status.
#[test]
fn help_describes_the_document_compiler() {
    let dir = scratch("cli-help");
    let help = lim_in(&dir, &["--help"]);
    assert_eq!(help.status.code(), Some(0));
    let text = stdout(&help);
    let first = text.lines().next().unwrap();
    assert!(first.contains("document"), "{first}");
    assert!(!text.contains("toy"), "{text}");
    for named in ["Markdown", "Org", "Tessel", "PGN", "FEN", "JSON", "CSV"] {
        assert!(text.contains(named), "{named}: {text}");
    }
    let statuses: Vec<&str> = text
        .lines()
        .skip_while(|line| *line != "Exit status:")
        .filter_map(|line| line.split_whitespace().next())
        .filter(|word| word.bytes().all(|b| b.is_ascii_digit()))
        .collect();
    assert_eq!(statuses, ["0", "1", "2", "3", "4", "101"], "{text}");
    assert!(text.contains("until stopped by a signal"), "{text}");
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
            "init",
            "check",
            "query",
            "build",
            "serve",
            "fmt",
            "compile",
            "convert",
            "make",
            "bindings",
            "run",
            "dialects",
            "effects",
            "lsp",
            "completions",
            "man",
            "help"
        ]
    );
    // Every command has examples or says what it does at length.
    for command in [
        "init", "check", "query", "build", "serve", "fmt", "compile", "convert", "make",
        "bindings", "run",
    ] {
        let help = stdout(&lim_in(&dir, &[command, "--help"]));
        assert!(help.contains("Examples:\n  lim "), "{command}: {help}");
    }
    // Each command's help, and so its manual page, starts with a sentence.
    for &command in &commands[..commands.len() - 1] {
        let help = stdout(&lim_in(&dir, &[command, "--help"]));
        assert!(
            help.starts_with(|c: char| c.is_ascii_uppercase()),
            "{command}: {help}"
        );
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

/// `lim ARGS` in `dir`, with `vars` set in its environment and
/// `NO_COLOR` and `CLICOLOR_FORCE` cleared first.
fn lim_env(dir: &Path, args: &[&str], vars: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_lim"));
    command
        .current_dir(dir)
        .args(args)
        .env_remove("NO_COLOR")
        .env_remove("CLICOLOR_FORCE");
    for (name, value) in vars {
        command.env(name, value);
    }
    command.output().unwrap()
}

/// A site of two pages, one with a broken link, and its settings.
fn small_site(name: &str) -> PathBuf {
    let dir = scratch(name);
    std::fs::write(
        dir.join("Liminal.toml"),
        "[site]\ntitle = \"Small\"\n[build]\nout = \"site\"\n",
    )
    .unwrap();
    // Settings others may write are refused.
    #[cfg(unix)]
    for (path, mode) in [(dir.join("Liminal.toml"), 0o644), (dir.clone(), 0o755)] {
        std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
    }
    std::fs::write(dir.join("index.md"), "# Home\n\n[a](a.md)\n").unwrap();
    std::fs::write(dir.join("a.md"), "# A\n\n[gone](gone.md)\n").unwrap();
    dir
}

/// `lim check` and `lim build` end with one line that says what they did
/// and how long it took; the count of files leaves out Liminal.toml, which
/// is read but is not a page. `--quiet` leaves out both lines, but not
/// the problems, and `-v` says how long each file took.
#[test]
fn check_and_build_say_what_they_did() {
    let dir = small_site("cli-success");
    let check = lim_in(&dir, &["check"]);
    assert_eq!(check.status.code(), Some(4));
    let said = stderr(&check);
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(lines[2], "1 problem in 1 of 2 files", "{said}");
    assert!(lines[3].starts_with("checked 2 files in "), "{said}");
    assert!(lines[3].ends_with(" s"), "{said}");

    std::fs::write(dir.join("a.md"), "# A\n\n[home](index.md)\n").unwrap();
    let check = lim_in(&dir, &["check"]);
    assert_eq!(check.status.code(), Some(0));
    let said = stderr(&check);
    assert!(
        said.starts_with("checked 2 files: no problems, in "),
        "{said}"
    );
    assert_eq!(said.lines().count(), 1, "{said}");

    std::fs::write(dir.join("logo.bin"), [0_u8, 1, 2]).unwrap();
    let build = lim_in(&dir, &["build"]);
    assert_eq!(build.status.code(), Some(0));
    let said = stderr(&build);
    assert!(
        said.starts_with("built 2 pages, 1 file copied, in "),
        "{said}"
    );
    assert!(said.ends_with(" s → site/\n"), "{said}");

    for args in [&["check", "-q"][..], &["build", "--quiet"]] {
        let quiet = lim_in(&dir, args);
        assert_eq!(quiet.status.code(), Some(0), "{args:?}");
        assert_eq!(stderr(&quiet), "", "{args:?}");
    }
    std::fs::write(dir.join("a.md"), "# A\n\n[gone](gone.md)\n").unwrap();
    let quiet = lim_in(&dir, &["check", "--quiet"]);
    assert_eq!(quiet.status.code(), Some(4));
    assert!(stderr(&quiet).starts_with("a.md:3:1: error[L0301]"));
    assert_eq!(stderr(&quiet).lines().count(), 2, "{}", stderr(&quiet));

    let verbose = lim_in(&dir, &["build", "-v"]);
    let said = stderr(&verbose);
    for page in ["a.md", "index.md"] {
        assert!(
            said.lines()
                .any(|line| line.ends_with(&format!(" ms  {page}"))),
            "{said}"
        );
    }
    let both = lim_in(&dir, &["check", "-q", "-v"]);
    assert_eq!(both.status.code(), Some(2), "{}", stderr(&both));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Problems are coloured when asked, or when the environment forces it,
/// and never as JSON or when `NO_COLOR` or `--color never` says not to.
#[test]
fn colour_follows_the_flag_and_the_environment() {
    let dir = small_site("cli-colour");
    let red = "\x1b[1;31merror[L0301]\x1b[0m";
    let dim = "\x1b[2mhelp:\x1b[0m";
    let coloured = |args: &[&str], vars: &[(&str, &str)]| {
        let said = stderr(&lim_env(&dir, args, vars));
        assert_eq!(said.contains(red), said.contains(dim), "{said}");
        said.contains(red)
    };
    assert!(coloured(&["check", "--color", "always"], &[]));
    assert!(coloured(
        &["check", "--color", "always"],
        &[("NO_COLOR", "1")]
    ));
    assert!(
        !coloured(&["check"], &[]),
        "standard error is not a terminal"
    );
    assert!(coloured(&["check"], &[("CLICOLOR_FORCE", "1")]));
    assert!(!coloured(
        &["check"],
        &[("CLICOLOR_FORCE", "1"), ("NO_COLOR", "1")]
    ));
    assert!(!coloured(
        &["check", "--color", "never"],
        &[("CLICOLOR_FORCE", "1")]
    ));
    let json = lim_env(
        &dir,
        &["check", "--color", "always", "--message-format", "json"],
        &[],
    );
    assert!(!stderr(&json).contains('\x1b'), "{}", stderr(&json));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `--dialect` names the Markdown of `lim check`, `lim build` and
/// `lim serve`, as `--markdown` does, by name or by id.
#[test]
fn dialect_is_another_name_for_markdown() {
    let dir = scratch("cli-dialect");
    std::fs::write(dir.join("a.md"), "# A {#intro}\n").unwrap();
    std::fs::write(dir.join("b.md"), "# B\n\n[a](a.md#intro)\n").unwrap();
    let gfm = lim_in(&dir, &["check", "--quiet"]);
    assert_eq!(gfm.status.code(), Some(4), "{}", stderr(&gfm));
    assert!(stderr(&gfm).contains("error[L0302]"), "{}", stderr(&gfm));
    for args in [
        &["check", "--quiet", "--dialect", "gfmx"][..],
        &["check", "--quiet", "--dialect", "gfmx@1"],
        &["check", "--quiet", "--markdown", "gfmx"],
        &["build", "--quiet", "--dialect", "gfmx", "-o", "site"],
    ] {
        let output = lim_in(&dir, args);
        assert_eq!(output.status.code(), Some(0), "{args:?}");
        assert_eq!(stderr(&output), "", "{args:?}");
    }
    assert!(
        std::fs::read_to_string(dir.join("site/a.html"))
            .unwrap()
            .contains("id=\"intro\"")
    );
    let help = stdout(&lim_in(&dir, &["serve", "--help"]));
    assert!(help.contains("[alias: --dialect]"), "{help}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A dialect given to `lim compile --to` points to `lim convert`, and a
/// compile target given to `lim convert --to` points to `lim compile`.
#[test]
fn compile_and_convert_point_to_each_other() {
    let dir = scratch("cli-mixup");
    std::fs::write(dir.join("a.md"), "# A\n").unwrap();
    for to in ["gfm", "md", "org@0.1"] {
        let output = lim_in(&dir, &["compile", "a.md", "--to", to]);
        assert_eq!(output.status.code(), Some(2), "{to}");
        assert!(
            stderr(&output).contains(&format!("run `lim convert FILE --to {to}`")),
            "{to}: {}",
            stderr(&output)
        );
    }
    let output = lim_in(&dir, &["compile", "a.md", "--to", "nonsense"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("possible values"),
        "{}",
        stderr(&output)
    );
    for to in ["html", "graph"] {
        let output = lim_in(&dir, &["convert", "a.md", "--to", to]);
        assert_eq!(output.status.code(), Some(1), "{to}");
        assert!(
            stderr(&output).contains(&format!("run `lim compile a.md --to {to}`")),
            "{to}: {}",
            stderr(&output)
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `-o` writes a file for `lim compile` as for `lim convert`, whose
/// `--output` still works, and each says what it wrote.
#[test]
fn out_writes_a_file_for_compile_and_convert() {
    let dir = scratch("cli-out");
    std::fs::write(dir.join("a.md"), "# A\n\nText.\n").unwrap();
    let compiled = lim_in(&dir, &["compile", "a.md", "-o", "a.html"]);
    assert_eq!(compiled.status.code(), Some(0), "{}", stderr(&compiled));
    assert_eq!(stdout(&compiled), "");
    assert_eq!(
        std::fs::read_to_string(dir.join("a.html")).unwrap(),
        "<h1>A</h1>\n<p>Text.</p>\n"
    );
    assert!(
        stderr(&compiled).starts_with("compiled a.md to html in "),
        "{}",
        stderr(&compiled)
    );
    let refused = lim_in(&dir, &["compile", "a.md", "--out", "a.md"]);
    assert_eq!(refused.status.code(), Some(1));
    for flag in ["-o", "--out", "--output"] {
        let converted = lim_in(&dir, &["convert", "a.md", "--to", "org", flag, "a.org"]);
        assert_eq!(converted.status.code(), Some(0), "{}", stderr(&converted));
        assert!(
            stderr(&converted).starts_with("converted a.md to org@0.1 in "),
            "{}",
            stderr(&converted)
        );
        assert!(dir.join("a.org").is_file());
        std::fs::remove_file(dir.join("a.org")).unwrap();
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `lim completions` writes a script for each shell it names, and the
/// hidden `lim man` writes the manual pages.
#[test]
fn completions_and_manual_pages() {
    let dir = scratch("cli-packaging");
    for (shell, says) in [
        ("bash", "complete -F _lim"),
        ("zsh", "#compdef lim"),
        ("fish", "complete -c lim"),
        ("elvish", "edit:completion:arg-completer[lim]"),
        ("powershell", "Register-ArgumentCompleter"),
    ] {
        let output = lim_in(&dir, &["completions", shell]);
        assert_eq!(output.status.code(), Some(0), "{shell}");
        let script = stdout(&output);
        assert!(script.contains(says), "{shell}: {script}");
        assert!(script.contains("fmt"), "{shell}");
    }
    let output = lim_in(&dir, &["man", "--out", "man"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let page = std::fs::read_to_string(dir.join("man/lim.1")).unwrap();
    assert!(page.contains(".TH lim 1"), "{page}");
    assert!(page.contains("Exit status"), "{page}");
    for command in ["build", "check", "fmt", "serve"] {
        assert!(
            dir.join(format!("man/lim-{command}.1")).is_file(),
            "{command}"
        );
    }
    assert!(dir.join("man/lim-man.1").is_file());
    let help = stdout(&lim_in(&dir, &["--help"]));
    assert!(help.contains("\n  man "), "{help}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `lim init` cites the guide's page on settings, and says how to start.
#[test]
fn init_points_to_the_guide() {
    let dir = scratch("cli-init");
    let output = lim_in(&dir, &["init", "notes"]);
    assert_eq!(output.status.code(), Some(0));
    let settings = std::fs::read_to_string(dir.join("notes/Liminal.toml")).unwrap();
    assert!(
        settings.contains("https://quitetall.github.io/liminal/config.html"),
        "{settings}"
    );
    assert!(!settings.contains("docs/guide"), "{settings}");
    assert!(
        stderr(&output)
            .ends_with("next: `cd notes`, run `lim serve`, then open the address it prints\n"),
        "{}",
        stderr(&output)
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `lim dialects` says what `lim build` does with a file no dialect
/// claims: it copies it.
#[test]
fn dialects_say_what_is_done_with_other_files() {
    let dir = scratch("cli-dialects");
    let output = lim_in(&dir, &["dialects"]);
    assert_eq!(output.status.code(), Some(0));
    let text = stdout(&output);
    let line = text
        .lines()
        .find(|line| line.starts_with("text@1"))
        .unwrap();
    assert!(!line.contains("no other dialect"), "{line}");
    assert!(
        stderr(&output).contains("lim build copies it"),
        "{}",
        stderr(&output)
    );
    let quiet = lim_in(&dir, &["dialects", "-q"]);
    assert_eq!(stderr(&quiet), "");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `lim build --watch` says the time of each build, then that it watches.
#[test]
fn watch_mode_stamps_each_build() {
    use std::io::BufRead as _;
    let dir = small_site("cli-watch");
    let mut watch = Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(&dir)
        .args(["build", "--watch", "--strict"])
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = Vec::new();
    for line in std::io::BufReader::new(watch.stderr.take().unwrap()).lines() {
        let line = line.unwrap();
        let done = line.starts_with("watching ");
        said.push(line);
        if done {
            break;
        }
    }
    watch.kill().unwrap();
    watch.wait().unwrap();
    let built = said
        .iter()
        .find(|line| line.starts_with('['))
        .unwrap_or_else(|| panic!("{said:?}"));
    let (stamp, rest) = built[1..].split_once("] ").unwrap();
    assert!(
        stamp.len() >= 8
            && stamp[..8]
                .bytes()
                .enumerate()
                .all(|(at, b)| if at % 3 == 2 {
                    b == b':'
                } else {
                    b.is_ascii_digit()
                }),
        "{built}"
    );
    assert!(rest.starts_with("built 2 pages in "), "{built}");
    assert!(rest.ends_with(" → site/ (failing --strict)"), "{built}");
    assert_eq!(
        said.last().map(String::as_str),
        Some("watching . for changes (Ctrl-C to stop)")
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A directory that is not there is an error at once, not one to watch or
/// serve until it appears.
#[test]
fn a_missing_directory_is_not_waited_for() {
    let dir = small_site("cli-missing");
    std::fs::write(dir.join("file.md"), "# F\n").unwrap();
    for args in [
        &["serve", "nowhere", "--port", "0"][..],
        &["build", "nowhere", "-o", "out", "--watch"],
        &["build", "nowhere"],
        &["check", "nowhere"],
        &["check", "file.md"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_lim"))
            .current_dir(&dir)
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        let said = stderr(&output);
        assert!(
            said == "nowhere does not exist\n" || said == "file.md is not a directory\n",
            "{args:?}: {said}"
        );
    }
    assert!(!dir.join("out").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A document cannot write control characters to the terminal through a
/// problem: not through a link's destination or fragment, nor through its
/// file's name.
#[cfg(unix)]
#[test]
fn documents_cannot_write_to_the_terminal() {
    let dir = small_site("cli-control");
    std::fs::write(
        dir.join("c.md"),
        "# C\n\n[x](%1b[2J.md) [y](<%1b]0;hi%07.md>) [z](index.md#%1b[31m%e2%80%ae)\n",
    )
    .unwrap();
    std::fs::write(dir.join("e\u{1b}[2J\u{7}.md"), "# E\n\n[gone](gone.md)\n").unwrap();
    for args in [
        &["check"][..],
        &["build"],
        &["check", "--color", "always"],
        &["compile", "gone\u{1b}[2J.md"],
    ] {
        let output = lim_in(&dir, args);
        let said = stderr(&output);
        let raw = if args.contains(&"always") {
            // Only the colours' own escapes.
            said.matches('\u{1b}').count() - 2 * said.matches("\u{1b}[0m").count()
        } else {
            said.matches('\u{1b}').count()
        };
        assert_eq!(raw, 0, "{args:?}: {said:?}");
        assert!(!said.contains(['\u{7}', '\u{202e}']), "{args:?}: {said:?}");
        assert!(said.contains("\\u{1b}"), "{args:?}: {said:?}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
