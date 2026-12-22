//! `lim run FILE`: run the code blocks FILE marks `run`, and keep each
//! one's output as a receipt under `.liminal/receipts` at the workspace
//! root, where `lim build`, `lim serve`, `lim compile` and the language
//! server show it. Nothing else in `lim` runs a block.
//!
//! A block runs in the directory of its page, with a clean environment
//! that passes on only [`PASSED`] and the names given with `--env`, its
//! standard input empty, by one deadline for compiling and running
//! together, keeping at most `[run] max_output` bytes of each of its
//! standard output and standard error (see `liminal_cli::process`). Its
//! code goes to a file in a private scratch directory, through the same
//! writer as `-o`: no text of the page is ever read by a shell, or put in a
//! command line but as that file's name.

use std::collections::HashSet;
use std::io::Write as _;
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::time::{Duration, Instant};

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cli::config::{self, Config};
use liminal_cli::process::{self, Ran, Scratch};
use liminal_dialect::Dialect as _;
use liminal_effect::{CONTRACT_VERSION, Receipt, Receipts, Status};
use liminal_workspace::run::{self as runs, Language, LastRun, RunBlock, RunReceipts};
use liminal_workspace::{Encoding, Workspace, WorkspaceOptions};
use serde_json::{Map, Value};

use crate::output::Output;
use crate::print::{self, counted, fail, note, seconds};

/// How many seconds a block may take when `[run] timeout` does not say.
pub(crate) const DEFAULT_TIMEOUT: u64 = 30;

/// How many bytes of each of a block's standard output and standard error
/// are kept when `[run] max_output` does not say.
pub(crate) const DEFAULT_MAX_OUTPUT: u64 = 64 << 10;

/// The environment variables a block and its compiler see, if `lim` has
/// them, besides those whose names start `LC_` and those given with
/// `--env`: what a program needs to find its tools, its home and its
/// language, and where rustup and elan keep the toolchains. Every other
/// variable, such as a token for a cloud service, is left out.
pub(crate) const PASSED: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "LANGUAGE",
    "TZ",
    "TMPDIR",
    "RUSTUP_HOME",
    "RUSTUP_TOOLCHAIN",
    "CARGO_HOME",
    "ELAN_HOME",
    "SDKROOT",
];

/// What Windows programs and compilers need, passed on there besides
/// [`PASSED`].
#[cfg(windows)]
const PASSED_ON_WINDOWS: &[&str] = &[
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "PATHEXT",
    "COMSPEC",
    "APPDATA",
    "LOCALAPPDATA",
    "INCLUDE",
    "LIB",
    "LIBPATH",
];

/// How many files of what blocks were last run for are looked through
/// before a receipt no block uses is removed; past this, it is kept.
const PRUNE_LOOKS: usize = 10_000;

/// What `lim run` was asked.
pub(crate) struct Args {
    /// The page.
    pub(crate) file: Utf8PathBuf,
    /// The blocks to run, by name; none runs them all.
    pub(crate) blocks: Vec<String>,
    /// The workspace root, where receipts are kept.
    pub(crate) root: Option<Utf8PathBuf>,
    /// The names of more environment variables to pass on.
    pub(crate) env: Vec<String>,
}

/// Whether `name` may name an environment variable for `--env`: letters,
/// digits and `_`, not starting with a digit.
pub(crate) fn env_name(name: &str) -> Result<String, String> {
    let fits = !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if fits {
        Ok(name.to_owned())
    } else {
        Err(format!(
            "{name:?} is not the name of a variable: use letters, digits and _"
        ))
    }
}

/// The limits a block runs under.
struct Limits {
    timeout: Duration,
    max_output: usize,
    /// The names of the variables passed on.
    env: Vec<String>,
}

impl Limits {
    fn of(config: &Config, env: &[String]) -> Self {
        let run = &config.run;
        Self {
            timeout: Duration::from_secs(run.timeout.unwrap_or(DEFAULT_TIMEOUT)),
            max_output: usize::try_from(run.max_output.unwrap_or(DEFAULT_MAX_OUTPUT))
                .unwrap_or(usize::MAX),
            env: env.to_vec(),
        }
    }

    /// Give `command` the environment a block sees, and nothing else.
    fn environment(&self, command: &mut Command) {
        command.env_clear();
        #[cfg(windows)]
        let windows = PASSED_ON_WINDOWS.iter().copied();
        #[cfg(not(windows))]
        let windows = std::iter::empty::<&str>();
        let named = PASSED
            .iter()
            .copied()
            .chain(windows)
            .chain(self.env.iter().map(String::as_str));
        for name in named {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        for (name, value) in std::env::vars_os() {
            if name.to_str().is_some_and(|name| name.starts_with("LC_")) {
                command.env(name, value);
            }
        }
    }
}

/// The page `lim run` was asked about, read.
struct Page {
    /// The workspace root, where output is kept.
    root: Utf8PathBuf,
    config: Config,
    /// The page's name from the root.
    name: String,
    /// A workspace of the page alone.
    workspace: Workspace,
}

/// Read the page `args` names, with the settings and receipts of its root;
/// or say why not, with the exit status.
fn load(args: &Args) -> Result<Page, ExitCode> {
    let file = &args.file;
    if !file.is_file() {
        fail(format_args!("{file} is not a file"));
        return Err(ExitCode::from(1));
    }
    let (root, config) =
        liminal_cli::runs::root_of(file, args.root.as_deref()).map_err(|error| {
            print::error(&error);
            ExitCode::from(1)
        })?;
    config.problems.iter().for_each(print::problem);
    let Some(name) = liminal_cli::runs::name_in(&root, file) else {
        fail(format_args!(
            "{file} is not inside {root}, where its receipts would be kept; give --root"
        ));
        return Err(ExitCode::from(1));
    };
    let text = read_page(file).map_err(|error| {
        fail(format_args!("{file}: {error}"));
        ExitCode::from(1)
    })?;
    let mut workspace = Workspace::new(
        liminal_cli::dialects(),
        WorkspaceOptions {
            root: Some(root.clone()),
            runs: Some(Arc::new(RunReceipts::open(&root))),
            ..WorkspaceOptions::default()
        },
    );
    if let Some(markdown) = config.build.markdown {
        workspace.read_as(liminal_commonmark::Gfm.id(), markdown.dialect());
    }
    workspace.update(&name, text);
    if workspace.file(&name).is_none() {
        fail(format_args!("lim reads no dialect from {file}"));
        return Err(ExitCode::from(1));
    }
    Ok(Page {
        root,
        config,
        name,
        workspace,
    })
}

/// Run `lim run`.
pub(crate) fn run(args: &Args) -> ExitCode {
    let file = &args.file;
    let Page {
        root,
        config,
        name,
        workspace,
    } = match load(args) {
        Ok(page) => page,
        Err(status) => return status,
    };
    let Some(page) = workspace.file(&name) else {
        return ExitCode::from(1);
    };
    let chosen = match chosen(&page.run_blocks, &args.blocks, &page.lines) {
        Ok(chosen) => chosen,
        Err((message, status)) => {
            fail(format_args!("{file}: {message}"));
            return ExitCode::from(status);
        }
    };
    let limits = Limits::of(&config, &args.env);
    if !limits.env.is_empty() {
        note(format_args!(
            "passing on {} from the environment",
            limits.env.join(", ")
        ));
    }
    let dir = match file.parent() {
        Some(parent) if !parent.as_str().is_empty() => parent.to_owned(),
        _ => Utf8PathBuf::from("."),
    };
    let current: HashSet<&str> = page
        .run_blocks
        .iter()
        .filter_map(|block| Some(block.request.as_ref()?.id.as_str()))
        .collect();
    let mut failed = false;
    let mut ran = 0;
    for block in chosen {
        let line = page.lines.line_col(block.range.start, Encoding::Utf8).line + 1;
        let (Some(language), Some(code)) = (block.runs_as(), block.code()) else {
            let problems = runs::problems(&name, std::slice::from_ref(block), &page.lines, false);
            problems
                .iter()
                .map(|problem| problem.clone().in_file(file.as_str()))
                .for_each(|problem| print::problem(&problem));
            continue;
        };
        note(format_args!(
            "running {} ({}) at {file}:{line}",
            block.name, block.language
        ));
        let started = Instant::now();
        let receipt = execute(block, language, code, &name, &dir, &limits);
        show(&receipt);
        let said = said(&receipt, &limits);
        failed |= receipt.status != Status::Ok
            || receipt.output.get("exit").and_then(Value::as_i64) != Some(0);
        ran += 1;
        if let Err(error) = keep(&root, &name, block, &receipt, &current) {
            fail(format_args!(
                "{file}: the output of {} is not kept: {error}",
                block.name
            ));
            failed = true;
            continue;
        }
        note(format_args!(
            "{}: {said} in {}",
            block.name,
            seconds(started.elapsed())
        ));
    }
    if ran == 0 {
        fail(format_args!("{file}: no block marked run can be run"));
        return ExitCode::from(1);
    }
    note(format_args!(
        "ran {} of {file}; output kept in {}",
        counted(ran, "block"),
        config::under(&root, runs::RECEIPTS)
    ));
    if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

/// The text of the page `file`, refused if it is larger than a page may
/// be or is not UTF-8.
fn read_page(file: &Utf8Path) -> Result<String, String> {
    use std::io::Read as _;
    let handle = std::fs::File::open(file).map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    handle
        .take(liminal_workspace::MAX_PAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > liminal_workspace::MAX_PAGE_BYTES {
        return Err(format!(
            "larger than the {} MiB a page may be",
            liminal_workspace::MAX_PAGE_BYTES >> 20
        ));
    }
    String::from_utf8(bytes).map_err(|_| "not UTF-8".to_owned())
}

/// The blocks of `blocks` that `names` asks for, all if it names none; or
/// what is wrong, with the exit status.
fn chosen<'b>(
    blocks: &'b [RunBlock],
    names: &[String],
    lines: &liminal_workspace::LineIndex,
) -> Result<Vec<&'b RunBlock>, (String, u8)> {
    if blocks.is_empty() {
        return Err((
            "no code block is marked run; write `run` after a block's language, as in \
             ```python run"
                .to_owned(),
            1,
        ));
    }
    if names.is_empty() {
        return Ok(blocks.iter().collect());
    }
    let known: Vec<&str> = blocks.iter().map(|block| block.name.as_str()).collect();
    if let Some(unknown) = names.iter().find(|name| !known.contains(&name.as_str())) {
        return Err((
            format!(
                "no block marked run is named {unknown:?}; the blocks are {}",
                known.join(", ")
            ),
            2,
        ));
    }
    // A name two blocks have cannot say which to run.
    for name in names {
        let at: Vec<String> = blocks
            .iter()
            .filter(|block| block.name == *name)
            .map(|block| (lines.line_col(block.range.start, Encoding::Utf8).line + 1).to_string())
            .collect();
        if at.len() > 1 {
            return Err((
                format!(
                    "blocks at lines {} are all named {name:?}; give each an id of its own",
                    at.join(", ")
                ),
                2,
            ));
        }
    }
    Ok(blocks
        .iter()
        .filter(|block| names.contains(&block.name))
        .collect())
}

/// The file a block's code is written to, in its scratch directory.
fn source_name(language: Language) -> &'static str {
    match language {
        Language::Sh | Language::Bash => "block.sh",
        Language::Python => "block.py",
        Language::C | Language::Tessel => "block.c",
        Language::Rust => "block.rs",
        Language::Lean => "Block.lean",
    }
}

/// What `lim run` says it used to run a block, for the receipt.
fn runner(program: &str) -> String {
    format!("lim {} ({program})", env!("CARGO_PKG_VERSION"))
}

/// The receipt of a block that could not be run, and why.
fn not_run(
    request: &str,
    mut output: Map<String, Value>,
    reason: String,
    program: &str,
) -> Receipt {
    output.insert("reason".to_owned(), Value::String(reason));
    Receipt {
        request: request.to_owned(),
        status: Status::Failed,
        output: Value::Object(output),
        runner: runner(program),
    }
}

/// `bytes`, as text, with a note if more was printed than `limits` keep.
fn text_of(bytes: &[u8], cut: bool, limits: &Limits) -> String {
    use std::fmt::Write as _;
    let mut text = String::from_utf8_lossy(bytes).into_owned();
    if cut {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        let _ = writeln!(
            text,
            "[output cut: only the first {} bytes are kept]",
            limits.max_output
        );
    }
    text
}

/// Put what `ran` printed and how it ended into `output`: the receipt's
/// status.
fn ended(output: &mut Map<String, Value>, ran: &Ran, limits: &Limits) -> Status {
    output.insert(
        "stdout".to_owned(),
        Value::String(text_of(&ran.stdout, ran.stdout_cut, limits)),
    );
    output.insert(
        "stderr".to_owned(),
        Value::String(text_of(&ran.stderr, ran.stderr_cut, limits)),
    );
    output.insert(
        "exit".to_owned(),
        ran.status
            .and_then(|status| status.code())
            .map_or(Value::Null, Value::from),
    );
    #[cfg(unix)]
    if let Some(signal) = ran
        .status
        .and_then(|status| std::os::unix::process::ExitStatusExt::signal(&status))
    {
        output.insert("signal".to_owned(), Value::from(signal));
    }
    if ran.stdout_cut || ran.stderr_cut {
        output.insert("truncated".to_owned(), Value::Bool(true));
    }
    if ran.timed_out() {
        output.insert("timed_out".to_owned(), Value::Bool(true));
        output.insert("timeout".to_owned(), Value::from(limits.timeout.as_secs()));
        Status::Gap
    } else {
        Status::Ok
    }
}

/// Run `command` by `deadline` under `limits`, as the step `program` of
/// running a block: what it printed and how it ended, or why it could not
/// start.
fn step(
    command: &mut Command,
    deadline: Instant,
    limits: &Limits,
    program: &str,
) -> Result<Ran, String> {
    process::run(command, deadline, limits.max_output).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            format!("`{program}` was not found; is it installed and on PATH?")
        } else {
            format!("could not start `{program}`: {error}")
        }
    })
}

/// The C that `code`, in Tessel, translates to; or its problems, a line
/// each.
fn tessel_to_c(code: &str) -> Result<String, String> {
    use std::fmt::Write as _;
    liminal_tessel::to_c_with_lines(code, &|line| line).map_err(|diagnostics| {
        let mut said = String::new();
        for diagnostic in diagnostics.iter().take(20) {
            let before = &code[..diagnostic.range.start.min(code.len())];
            let line = before.matches('\n').count() + 1;
            let _ = writeln!(said, "line {line}: {}", diagnostic.message);
        }
        said
    })
}

/// The compiler of a block in `language`, whose code is at `source`, and
/// its arguments, to make the program `program`; `None` for a language
/// that is not compiled. A compiler runs in the scratch directory, with
/// the environment a block has: what it reads of the environment can end
/// up in the program, as Rust's `option_env!` does.
fn compiler(
    language: Language,
    source: &Utf8Path,
    program: &Utf8Path,
) -> Option<(String, Vec<String>)> {
    let (tool, flags): (String, &[&str]) = match language {
        Language::C | Language::Tessel => (process::tool("CC", "cc"), &["-O2", "-std=gnu11"]),
        Language::Rust => (
            process::tool("RUSTC", "rustc"),
            &["--edition", "2024", "-O"],
        ),
        Language::Sh | Language::Bash | Language::Python | Language::Lean => return None,
    };
    let mut args: Vec<String> = flags.iter().map(|flag| (*flag).to_owned()).collect();
    args.extend(["-o".to_owned(), program.to_string(), source.to_string()]);
    Some((tool, args))
}

/// Run `code`, the block `block` of the page `file` written in `language`,
/// in `dir`, under `limits`: its receipt.
fn execute(
    block: &RunBlock,
    language: Language,
    code: &str,
    file: &str,
    dir: &Utf8Path,
    limits: &Limits,
) -> Receipt {
    let request = block
        .request
        .as_ref()
        .map_or_else(String::new, |request| request.id.clone());
    let mut output = Map::new();
    output.insert("file".to_owned(), Value::from(file));
    output.insert("block".to_owned(), Value::from(block.name.as_str()));
    output.insert("language".to_owned(), Value::from(language.name()));
    let deadline = Instant::now() + limits.timeout;
    let scratch = match Scratch::named("lim-run") {
        Ok(scratch) => scratch,
        Err(reason) => return not_run(&request, output, reason, "lim"),
    };
    let source = if language == Language::Tessel {
        match tessel_to_c(code) {
            Ok(c) => c,
            Err(said) => {
                output.insert("stdout".to_owned(), Value::from(""));
                output.insert("stderr".to_owned(), Value::String(said));
                output.insert("exit".to_owned(), Value::Null);
                output.insert("stage".to_owned(), Value::from("compile"));
                return Receipt {
                    request,
                    status: Status::Ok,
                    output: Value::Object(output),
                    runner: runner("tessel"),
                };
            }
        }
    } else {
        code.to_owned()
    };
    let path = scratch.path().join(source_name(language));
    if let Err(reason) = Output::at(&path).and_then(|out| out.write(source.as_bytes())) {
        return not_run(&request, output, reason, "lim");
    }
    let program_path = scratch
        .path()
        .join(if cfg!(windows) { "block.exe" } else { "block" });
    let compiler = compiler(language, &path, &program_path);
    if let Some((compiler, args)) = &compiler {
        let mut command = Command::new(compiler);
        command.args(args).current_dir(scratch.path());
        limits.environment(&mut command);
        let ran = match step(&mut command, deadline, limits, compiler) {
            Ok(ran) => ran,
            Err(reason) => return not_run(&request, output, reason, compiler),
        };
        if !ran.success() {
            let status = ended(&mut output, &ran, limits);
            output.insert("stage".to_owned(), Value::from("compile"));
            return Receipt {
                request,
                status,
                output: Value::Object(output),
                runner: runner(compiler),
            };
        }
    }
    let (program, args): (String, Vec<&str>) = match language {
        Language::Sh => (
            if cfg!(unix) { "/bin/sh" } else { "sh" }.to_owned(),
            vec![path.as_str()],
        ),
        Language::Bash => ("bash".to_owned(), vec![path.as_str()]),
        Language::Python => ("python3".to_owned(), vec![path.as_str()]),
        Language::Lean => (process::lean_program(), vec!["--run", path.as_str()]),
        Language::C | Language::Rust | Language::Tessel => (program_path.to_string(), Vec::new()),
    };
    let mut command = Command::new(&program);
    command.args(&args).current_dir(dir);
    limits.environment(&mut command);
    let shown = compiler
        .as_ref()
        .map_or(program.as_str(), |(compiler, _)| compiler);
    let ran = match step(&mut command, deadline, limits, &program) {
        Ok(ran) => ran,
        Err(reason) => return not_run(&request, output, reason, shown),
    };
    let status = ended(&mut output, &ran, limits);
    Receipt {
        request,
        status,
        output: Value::Object(output),
        runner: runner(shown),
    }
}

/// Print what a block printed, as it printed it, when people read
/// standard error; the language server reads JSON there, and the receipt
/// holds the output in any case.
fn show(receipt: &Receipt) {
    if !print::human() || print::quiet() {
        return;
    }
    let field = |key: &str| {
        receipt
            .output
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
    };
    let _ = std::io::stdout()
        .lock()
        .write_all(field("stdout").as_bytes());
    let _ = std::io::stdout().lock().flush();
    let _ = std::io::stderr()
        .lock()
        .write_all(field("stderr").as_bytes());
}

/// How a block's run ended, in words.
fn said(receipt: &Receipt, limits: &Limits) -> String {
    let output = &receipt.output;
    let number = |key: &str| output.get(key).and_then(Value::as_i64);
    if receipt.status == Status::Failed {
        let why = output.get("reason").and_then(Value::as_str).unwrap_or("");
        return format!("not run: {why}");
    }
    if output.get("timed_out") == Some(&Value::Bool(true)) {
        return format!("stopped after {} s", limits.timeout.as_secs());
    }
    let compile = output.get("stage").and_then(Value::as_str) == Some("compile");
    let what = if compile { "did not compile: " } else { "" };
    match (number("exit"), number("signal")) {
        (_, Some(signal)) => format!("{what}ended by signal {signal}"),
        (Some(exit), None) => format!("{what}exit status {exit}"),
        (None, None) => format!("{what}no exit status"),
    }
}

/// Make the directory `path` unless it is there, refusing anything in its
/// place that is not a directory, such as a symbolic link.
fn real_dir(path: &Utf8Path) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => Err(format!(
            "{path} is not a directory; lim run keeps receipts only in a directory of its own"
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir(path).map_err(|error| format!("create {path}: {error}"))
        }
        Err(error) => Err(format!("{path}: {error}")),
    }
}

/// Write `bytes` to `path`, a file of the receipts directory, all at once,
/// refusing anything in its place that is not a regular file, such as a
/// symbolic link that would lead the write elsewhere.
fn write_regular(path: &Utf8Path, bytes: &[u8]) -> Result<(), String> {
    if let Ok(meta) = std::fs::symlink_metadata(path)
        && !meta.is_file()
    {
        return Err(format!(
            "{path} is not a regular file; remove it, and lim run will write the receipt there"
        ));
    }
    Output::at(path).and_then(|out| out.write(bytes))
}

/// Keep `receipt`, of the block `block` of the page `file`, under `root`:
/// its receipt, and that it is what the block was last run for. The
/// receipt the block was last run for before goes, unless a block of the
/// page as it is now, or another block's last run, still uses it.
fn keep(
    root: &Utf8Path,
    file: &str,
    block: &RunBlock,
    receipt: &Receipt,
    current: &HashSet<&str>,
) -> Result<(), String> {
    if receipt.request.is_empty() {
        return Err("the block has no request".to_owned());
    }
    let liminal = config::under(root, ".liminal");
    let store = config::under(root, runs::RECEIPTS);
    let blocks = store.join(runs::LAST_RUNS);
    for dir in [&liminal, &store, &blocks] {
        real_dir(dir)?;
    }
    // A block whose name another has keeps no last run: it could be
    // either's.
    let before = if block.shared {
        None
    } else {
        RunReceipts::open(root).last_run(file, &block.name)
    };
    let receipts = Receipts {
        version: CONTRACT_VERSION,
        receipts: vec![receipt.clone()],
    };
    let mut bytes = serde_json::to_vec_pretty(&receipts).map_err(|error| error.to_string())?;
    bytes.push(b'\n');
    write_regular(&runs::receipt_path(root, &receipt.request), &bytes)?;
    let last = LastRun {
        file: file.to_owned(),
        block: block.name.clone(),
        request: receipt.request.clone(),
    };
    let mut bytes = serde_json::to_vec_pretty(&last).map_err(|error| error.to_string())?;
    bytes.push(b'\n');
    if !block.shared {
        write_regular(&runs::last_run_path(root, file, &block.name), &bytes)?;
    }
    if let Some(before) = before
        && before != receipt.request
        && !current.contains(before.as_str())
        && !used_elsewhere(&blocks, &before)
    {
        let old = runs::receipt_path(root, &before);
        if std::fs::symlink_metadata(&old).is_ok_and(|meta| meta.is_file()) {
            let _ = std::fs::remove_file(&old);
        }
    }
    Ok(())
}

/// Whether a file of `blocks`, the directory of what blocks were last run
/// for, names the request `id`; and so whether its receipt is still used.
/// Past [`PRUNE_LOOKS`] files, or if the directory cannot be read, it may
/// be.
fn used_elsewhere(blocks: &Utf8Path, id: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(blocks) else {
        return true;
    };
    for (looked, entry) in entries.enumerate() {
        if looked >= PRUNE_LOOKS {
            return true;
        }
        let Ok(entry) = entry else {
            return true;
        };
        let small = entry
            .metadata()
            .is_ok_and(|meta| meta.is_file() && meta.len() <= 64 << 10);
        if !small {
            continue;
        }
        let Ok(bytes) = std::fs::read(entry.path()) else {
            continue;
        };
        if serde_json::from_slice::<LastRun>(&bytes).is_ok_and(|last| last.request == id) {
            return true;
        }
    }
    false
}
