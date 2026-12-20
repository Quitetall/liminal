//! Programs written in documents: `lim make`.
//!
//! A Markdown document whose front matter names a program,
//!
//! ```text
//! ---
//! program: polyglot
//! ---
//! ```
//!
//! asks for that program to be built from its code blocks: every block in
//! C (`c`), Rust (`rust`, `rs`), Lean 4 (`lean`, `lean4`) or Tessel
//! (`tessel`), in document order, unless its info string says `ignore` or
//! `nobuild` after the language. A Tessel file that defines `main` asks for
//! a program named after the file.
//!
//! Like any other work a document calls for, the program is an effect
//! request ([`PROGRAM_BUILD`]): Liminal does not compile anything while it
//! reads a document. A runner does the work: `lim make` and `lim effects
//! run` here, BLUT later. The runner builds one native executable:
//!
//! - the C blocks are one C file, with `#line` marks so a compiler's message
//!   names the document's line;
//! - the Rust blocks are one crate, built as a static library;
//! - the Lean blocks are one module, compiled to C by `lean`, with a
//!   constructor that starts the Lean runtime before `main`;
//! - the Tessel blocks are one program, translated to C by Liminal;
//! - the document itself is in the program as the bytes `liminal_document`
//!   (and `liminal_document_size`), which any of the languages can read.
//!
//! Functions cross languages through the C ABI: Rust's `extern "C"`, Lean's
//! `@[export name]`, Tessel's `export fn` and `extern fn`. Everything is
//! linked by the C compiler, or by `leanc` when there is Lean, since that
//! brings the Lean runtime.
//!
//! Building runs compilers on the document's code, and elaborating Lean can
//! run code too (`#eval`, macros): build only documents you trust, as you
//! would run only their programs.

use std::fmt::Write as _;
use std::io::Read as _;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use camino::{Utf8Path, Utf8PathBuf};
use liminal_dialect::Dialect;
use liminal_dialect::pipeline;
use liminal_dialect::view::{GraphView, NodeRef};
use liminal_effect::{Declared, Receipt, Request, Status};
use liminal_id::ContentHash;
use serde_json::{Value, json};

/// The kind of request that builds a program.
pub const PROGRAM_BUILD: &str = "program.build";

/// How long one compiler or linker run may take.
const STEP_TIMEOUT: Duration = Duration::from_mins(10);

/// The most of a compiler's output a receipt keeps.
const LOG_LIMIT: usize = 16 * 1024;

/// A language a program may be written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    C,
    Rust,
    Lean,
    Tessel,
}

impl Language {
    fn of_info(info: &str) -> Option<Self> {
        let mut words = info.split_ascii_whitespace();
        let first = words.next()?.to_ascii_lowercase();
        let first = first.strip_prefix("language-").unwrap_or(&first);
        if words.any(|w| matches!(w, "ignore" | "nobuild" | ".ignore" | ".nobuild")) {
            return None;
        }
        Some(match first {
            "c" => Self::C,
            "rust" | "rs" => Self::Rust,
            "lean" | "lean4" => Self::Lean,
            "tessel" => Self::Tessel,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::C => "c",
            Self::Rust => "rust",
            Self::Lean => "lean",
            Self::Tessel => "tessel",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "c" => Self::C,
            "rust" => Self::Rust,
            "lean" => Self::Lean,
            "tessel" => Self::Tessel,
            _ => return None,
        })
    }
}

/// Whether `name` may name a program: letters, digits, `-` and `_`, not
/// starting with `-`.
fn program_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The 1-based line of byte `at` in `source`.
fn line_of(source: &str, at: usize) -> usize {
    1 + source[..at.min(source.len())].matches('\n').count()
}

/// The program the document `source`, read with `dialect`, asks for, if it
/// asks for one.
///
/// # Errors
///
/// Fails if the document names a program the way no file can be called, or
/// if it cannot be lowered to a graph.
pub(crate) fn request_for(
    registry: &liminal_dialect::Registry,
    dialect: &'static dyn Dialect,
    name: &str,
    source: &str,
) -> Result<Option<Request>> {
    if dialect.id() == liminal_tessel::Tessel.id() {
        return Ok(tessel_request(name, source));
    }
    // Only YAML front matter can name a program; a file without it is not
    // lowered again here.
    if !source[liminal_dialect::text_start(source)..].starts_with("---") {
        return Ok(None);
    }
    let resolved = pipeline::graph(registry, dialect, name, source)
        .map_err(|error| anyhow::anyhow!("{name}: {error}"))?;
    let view = GraphView::new(&resolved.graph).with_context(|| format!("view {name}"))?;
    let Some(document) = view.documents().next() else {
        return Ok(None);
    };
    let Some(program) = liminal_prose::front_matter_string(document, "program") else {
        return Ok(None);
    };
    anyhow::ensure!(
        program_name_ok(&program),
        "{name}: `program: {program}` cannot name a program; use letters, digits, `-` and `_`"
    );
    let mut parts = Vec::new();
    collect(document, source, &mut parts);
    Ok(Some(request(&program, name, source, &parts)))
}

/// The code blocks under `node`, in document order.
fn collect(node: NodeRef<'_>, source: &str, parts: &mut Vec<Value>) {
    for child in node.children() {
        if child.is_shared() {
            continue;
        }
        if child.is(liminal_prose::kinds::CODE_BLOCK)
            && let Some(language) = child.str_attr("info").and_then(Language::of_info)
        {
            let line = child.provenance().map_or(0, |p| {
                line_of(source, usize::try_from(p.range.start).unwrap_or(0)) + 1
            });
            parts.push(json!({
                "language": language.name(),
                "source": child.own_literal().unwrap_or(""),
                "line": line,
            }));
            continue;
        }
        collect(child, source, parts);
    }
}

fn tessel_request(name: &str, source: &str) -> Option<Request> {
    let stem = Utf8Path::new(name).file_stem()?;
    if !program_name_ok(stem) {
        return None;
    }
    let defines_main = source
        .lines()
        .any(|line| line.starts_with("fn main(") || line.starts_with("export fn main("));
    defines_main.then(|| {
        request(
            stem,
            name,
            source,
            &[json!({ "language": "tessel", "source": source, "line": 1 })],
        )
    })
}

fn request(program: &str, name: &str, source: &str, parts: &[Value]) -> Request {
    Request::new(
        PROGRAM_BUILD,
        format!("program:{program}"),
        json!({
            "name": program,
            "document": { "name": name, "text": source },
            "parts": parts,
        }),
        Declared {
            determinism: "Nondeterministic".to_owned(),
            effect: "Idempotent".to_owned(),
            partiality: "Atomic".to_owned(),
        },
        "program.binary",
        "program.built-from",
    )
}

/// One part of a program as the runner reads it from a request.
struct Part {
    language: Language,
    source: String,
    line: usize,
}

/// A step that did not work.
struct Failed {
    step: String,
    reason: String,
    log: String,
}

impl Failed {
    fn new(step: &str, reason: impl Into<String>) -> Self {
        Self {
            step: step.to_owned(),
            reason: reason.into(),
            log: String::new(),
        }
    }
}

/// Build the program `request` asks for into `out`, and say how it went.
pub(crate) fn build(request: &Request, out: &Utf8Path) -> Receipt {
    let receipt = |status, output| Receipt {
        request: request.id.clone(),
        status,
        output,
        runner: format!("lim {}", env!("CARGO_PKG_VERSION")),
    };
    match build_inner(request, out) {
        Ok(output) => receipt(Status::Ok, output),
        Err(failed) => receipt(
            Status::Failed,
            json!({ "reason": failed.reason, "step": failed.step, "log": failed.log }),
        ),
    }
}

fn read_parts(input: &Value) -> Result<(String, String, String, Vec<Part>), Failed> {
    let bad = || Failed::new("request", "the request is not a program.build request");
    let name = input.get("name").and_then(Value::as_str).ok_or_else(bad)?;
    if !program_name_ok(name) {
        return Err(Failed::new(
            "request",
            format!("`{name}` cannot name a program"),
        ));
    }
    let document = input.get("document").ok_or_else(bad)?;
    let doc_name = document
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("document");
    let text = document.get("text").and_then(Value::as_str).unwrap_or("");
    let mut parts = Vec::new();
    for part in input
        .get("parts")
        .and_then(Value::as_array)
        .ok_or_else(bad)?
    {
        let language = part
            .get("language")
            .and_then(Value::as_str)
            .and_then(Language::from_name)
            .ok_or_else(bad)?;
        parts.push(Part {
            language,
            source: part
                .get("source")
                .and_then(Value::as_str)
                .ok_or_else(bad)?
                .to_owned(),
            line: part
                .get("line")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(0),
        });
    }
    if parts.is_empty() {
        return Err(Failed::new(
            "request",
            format!("{doc_name} has no C, Rust, Lean or Tessel code blocks to build `{name}` from"),
        ));
    }
    Ok((name.to_owned(), doc_name.to_owned(), text.to_owned(), parts))
}

/// A scratch directory, removed when dropped.
struct Scratch(Utf8PathBuf);

impl Scratch {
    /// A new directory under the system's temporary directory, made by
    /// this call and by no one else: its name is unpredictable, and making
    /// it fails if anything is already there, so no one can have put a
    /// directory or a link in its place. On Unix only its owner may use it.
    fn new() -> Result<Self, Failed> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let base = Utf8PathBuf::from_path_buf(std::env::temp_dir())
            .map_err(|_| Failed::new("setup", "the temporary directory's path is not UTF-8"))?;
        let mut last = None;
        for _ in 0..16 {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let seed = format!(
                "{}-{}-{nanos}-{:p}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
                &base
            );
            let name = ContentHash::of(seed.as_bytes()).to_hex();
            let dir = base.join(format!("lim-make-{}", &name[..24]));
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            match builder.create(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = Some(e),
                Err(e) => return Err(Failed::new("setup", format!("create {dir}: {e}"))),
            }
        }
        Err(Failed::new(
            "setup",
            format!(
                "could not make a new directory under {base}: {}",
                last.map_or_else(String::new, |e| e.to_string())
            ),
        ))
    }

    fn write(&self, file: &str, text: &str) -> Result<Utf8PathBuf, Failed> {
        let path = self.0.join(file);
        std::fs::write(&path, text)
            .map_err(|e| Failed::new("setup", format!("write {path}: {e}")))?;
        Ok(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Run one tool, in `dir`, and give its standard error, or why it failed.
fn run(step: &str, program: &str, args: &[&str], dir: &Utf8Path) -> Result<String, Failed> {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    let group = crate::effects::Group::start().ok();
    #[cfg(unix)]
    if let Some(group) = &group {
        group.admit(&mut command);
    }
    let mut child = command.spawn().map_err(|e| {
        Failed::new(
            step,
            format!("could not start `{program}`: {e}; is it installed and on PATH?"),
        )
    })?;
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let out_reader = std::thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(pipe) = stdout.as_mut() {
            let _ = pipe.read_to_end(&mut text);
        }
        text
    });
    let err_reader = std::thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(pipe) = stderr.as_mut() {
            let _ = pipe.read_to_end(&mut text);
        }
        text
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() > STEP_TIMEOUT => break None,
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(Failed::new(step, format!("wait for `{program}`: {e}"))),
        }
    };
    if status.is_none() {
        #[cfg(unix)]
        drop(group);
        let _ = child.kill();
        let _ = child.wait();
    }
    let mut log = String::from_utf8_lossy(&out_reader.join().unwrap_or_default()).into_owned();
    log.push_str(&String::from_utf8_lossy(
        &err_reader.join().unwrap_or_default(),
    ));
    match status {
        None => Err(Failed {
            step: step.to_owned(),
            reason: format!(
                "`{program}` did not finish within {} minutes",
                STEP_TIMEOUT.as_secs() / 60
            ),
            log: clip(log),
        }),
        Some(status) if status.success() => Ok(log),
        Some(status) => Err(Failed {
            step: step.to_owned(),
            reason: format!(
                "`{program} {}` failed ({status})",
                args.first().copied().unwrap_or("")
            ),
            log: clip(log),
        }),
    }
}

/// `log`, cut to [`LOG_LIMIT`] bytes at a character boundary.
fn clip(mut log: String) -> String {
    if log.len() > LOG_LIMIT {
        let mut at = LOG_LIMIT;
        while !log.is_char_boundary(at) {
            at -= 1;
        }
        log.truncate(at);
        log.push_str("\n[cut]");
    }
    log
}

/// The first line a tool prints for `--version`.
fn version(program: &str) -> String {
    Command::new(program)
        .arg("--version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.lines().next().map(str::to_owned))
        .unwrap_or_else(|| program.to_owned())
}

/// The program to run for a tool: the environment variable `var`, or else
/// `default`.
fn tool(var: &str, default: &str) -> String {
    std::env::var(var)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| default.to_owned())
}

/// `lean`: `$LEAN`, or `lean` on PATH, or elan's.
fn lean_program() -> String {
    if let Ok(lean) = std::env::var("LEAN")
        && !lean.trim().is_empty()
    {
        return lean;
    }
    let on_path = Command::new("lean")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !on_path && let Some(home) = std::env::var_os("HOME") {
        let elan = std::path::Path::new(&home).join(".elan/bin/lean");
        if elan.is_file() {
            return elan.to_string_lossy().into_owned();
        }
    }
    "lean".to_owned()
}

/// C that holds `bytes` as `liminal_document`.
fn document_c(bytes: &[u8]) -> String {
    let mut c = String::from(
        "/* The document this program was built from. */\n\
         const unsigned long long liminal_document_size = ",
    );
    let _ = writeln!(c, "{}ULL;", bytes.len());
    c.push_str("const char liminal_document[] = {");
    for (i, b) in bytes.iter().enumerate() {
        if i % 16 == 0 {
            c.push_str("\n ");
        }
        let _ = write!(c, " 0x{b:02x},");
    }
    c.push_str("\n 0x00\n};\n");
    c
}

/// A C string literal for `text`.
fn c_string(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_ascii_graphic() || c == ' ' => out.push(c),
            c => {
                let mut buf = [0; 4];
                for b in c.encode_utf8(&mut buf).bytes() {
                    let _ = write!(out, "\\{b:03o}");
                }
            }
        }
    }
    out.push('"');
    out
}

/// The parts of one language as one file, and where each of its lines
/// came from.
struct Assembled {
    text: String,
    /// For each part: the file line its first line is on, and the
    /// document line it came from, both 1-based.
    map: Vec<(usize, usize)>,
}

impl Assembled {
    /// Join `parts`, each after a `comment` line naming where it came from.
    /// Lines for which `hoist` holds go to the top of the file, in order, and
    /// leave an empty line where they were, as `import` must in Lean.
    fn new(parts: &[&Part], doc_name: &str, comment: &str, hoist: &dyn Fn(&str) -> bool) -> Self {
        let mut head = String::new();
        let mut body = String::new();
        let mut body_lines = 0;
        let mut starts = Vec::new();
        for part in parts {
            let _ = writeln!(body, "{comment} {doc_name}, line {}", part.line);
            body_lines += 1;
            starts.push((body_lines + 1, part.line));
            for line in part.source.lines() {
                if hoist(line) {
                    head.push_str(line);
                    head.push('\n');
                    body.push('\n');
                } else {
                    body.push_str(line);
                    body.push('\n');
                }
                body_lines += 1;
            }
        }
        let shift = head.lines().count();
        Self {
            text: head + &body,
            map: starts
                .into_iter()
                .map(|(at, doc)| (at + shift, doc))
                .collect(),
        }
    }

    /// The document line of `line` of the file, if it came from a part.
    fn document_line(&self, line: usize) -> Option<usize> {
        let &(start, doc) = self.map.iter().rev().find(|(start, _)| *start <= line)?;
        Some(doc + (line - start))
    }

    /// `log` with each `file:LINE` that came from a part written as
    /// `doc_name:LINE` of the document.
    fn relocate(&self, log: &str, file: &str, doc_name: &str) -> String {
        let mut out = String::with_capacity(log.len());
        let mut rest = log;
        let pattern = format!("{file}:");
        while let Some(at) = rest.find(&pattern) {
            out.push_str(&rest[..at]);
            let after = &rest[at + pattern.len()..];
            let digits = after.bytes().take_while(u8::is_ascii_digit).count();
            if let Some(line) = after[..digits]
                .parse::<usize>()
                .ok()
                .and_then(|n| self.document_line(n))
            {
                let _ = write!(out, "{doc_name}:{line}");
                rest = &after[digits..];
            } else {
                out.push_str(&pattern);
                rest = after;
            }
        }
        out.push_str(rest);
        out
    }
}

/// `result` with its log's places in `file` moved to the document.
fn relocated<T>(
    result: Result<T, Failed>,
    assembled: &Assembled,
    file: &str,
    doc_name: &str,
) -> Result<T, Failed> {
    result.map_err(|mut failed| {
        failed.log = assembled.relocate(&failed.log, file, doc_name);
        failed
    })
}

#[allow(clippy::too_many_lines)] // One build, step by step, reads best in one place.
fn build_inner(request: &Request, out: &Utf8Path) -> Result<Value, Failed> {
    let (name, doc_name, text, parts) = read_parts(&request.input)?;
    let scratch = Scratch::new()?;
    let dir = scratch.0.clone();
    let of = |language: Language| -> Vec<&Part> {
        parts.iter().filter(|p| p.language == language).collect()
    };
    let (c_parts, rust_parts, lean_parts, tessel_parts) = (
        of(Language::C),
        of(Language::Rust),
        of(Language::Lean),
        of(Language::Tessel),
    );
    let cc = tool("CC", "cc");
    let rustc = tool("RUSTC", "rustc");
    let mut tools = serde_json::Map::new();
    let mut objects: Vec<String> = Vec::new();
    let mut libraries: Vec<String> = Vec::new();
    let mut languages: Vec<&str> = Vec::new();
    let c_flags = ["-c", "-O2", "-std=gnu11"];
    let compile_c = |step: &str, file: &str, object: &str| -> Result<(), Failed> {
        let mut args: Vec<&str> = c_flags.to_vec();
        args.extend(["-o", object, file]);
        run(step, &cc, &args, &dir).map(|_| ())
    };

    let mut lean_link = None;
    if !lean_parts.is_empty() {
        languages.push("lean");
        let lean = lean_program();
        tools.insert("lean".to_owned(), json!(version(&lean)));
        let prefix = run("lean", &lean, &["--print-prefix"], &dir).map_err(|mut f| {
            f.reason = format!("Lean is needed for the Lean blocks: {}", f.reason);
            f
        })?;
        let prefix = prefix.trim().to_owned();
        let leanc = std::path::Path::new(&prefix)
            .join("bin/leanc")
            .to_string_lossy()
            .into_owned();
        // `import` lines must come first in a Lean module.
        let module = Assembled::new(&lean_parts, &doc_name, "--", &|line| {
            line.starts_with("import ")
        });
        scratch.write("LiminalProgram.lean", &module.text)?;
        relocated(
            run(
                "lean",
                &lean,
                &["-c", "lean_part.c", "LiminalProgram.lean"],
                &dir,
            ),
            &module,
            "LiminalProgram.lean",
            &doc_name,
        )?;
        run(
            "lean",
            &leanc,
            &["-c", "-O2", "-o", "lean_part.o", "lean_part.c"],
            &dir,
        )?;
        scratch.write(
            "lean_init.c",
            "#include <lean/lean.h>\n\
             extern lean_object* initialize_LiminalProgram(uint8_t builtin);\n\
             /* Start the Lean runtime and the module before main. */\n\
             __attribute__((constructor)) static void liminal_lean_init(void) {\n\
             \x20 lean_object* result = initialize_LiminalProgram(1);\n\
             \x20 lean_io_mark_end_initialization();\n\
             \x20 if (lean_io_result_is_ok(result)) { lean_dec_ref(result); }\n\
             \x20 else { lean_io_result_show_error(result); lean_dec_ref(result); }\n\
             }\n",
        )?;
        run(
            "lean",
            &leanc,
            &["-c", "-o", "lean_init.o", "lean_init.c"],
            &dir,
        )?;
        objects.extend(["lean_part.o".to_owned(), "lean_init.o".to_owned()]);
        lean_link = Some(leanc);
    }
    // The document is always in the program, as C.
    tools.insert("c".to_owned(), json!(version(&cc)));
    if !c_parts.is_empty() {
        languages.push("c");
        let mut c = String::new();
        for part in &c_parts {
            let _ = writeln!(c, "#line {} {}", part.line, c_string(&doc_name));
            c.push_str(&part.source);
            if !part.source.ends_with('\n') {
                c.push('\n');
            }
        }
        scratch.write("c_part.c", &format!("#include <stdint.h>\nextern const char liminal_document[];\nextern const unsigned long long liminal_document_size;\n{c}"))?;
        compile_c("c", "c_part.c", "c_part.o")?;
        objects.push("c_part.o".to_owned());
    }
    if !tessel_parts.is_empty() {
        languages.push("tessel");
        let program = Assembled::new(&tessel_parts, &doc_name, "--", &|_| false);
        let source = &program.text;
        let to_document = |line: usize| program.document_line(line).unwrap_or(line);
        let c = liminal_tessel::to_c_with_lines(source, &to_document).map_err(|diagnostics| {
            let mut log = String::new();
            for d in diagnostics.iter().take(20) {
                let line = line_of(source, d.range.start);
                let line = program.document_line(line).unwrap_or(line);
                let _ = writeln!(log, "{doc_name}:{line}: {}", d.message);
            }
            Failed {
                step: "tessel".to_owned(),
                reason: "the Tessel code has problems".to_owned(),
                log,
            }
        })?;
        scratch.write("tessel_part.c", &c)?;
        compile_c("tessel", "tessel_part.c", "tessel_part.o")?;
        objects.push("tessel_part.o".to_owned());
    }
    let mut native: Vec<String> = Vec::new();
    if !rust_parts.is_empty() {
        languages.push("rust");
        tools.insert("rust".to_owned(), json!(version(&rustc)));
        // Inner attributes must come first in a crate.
        let krate = Assembled::new(&rust_parts, &doc_name, "//", &|line| {
            line.trim_start().starts_with("#![")
        });
        scratch.write("rust_part.rs", &krate.text)?;
        let log = relocated(
            run(
                "rust",
                &rustc,
                &[
                    "--edition",
                    "2024",
                    "--crate-type",
                    "staticlib",
                    "--crate-name",
                    "liminal_program",
                    "-C",
                    "panic=abort",
                    "-C",
                    "opt-level=2",
                    "-o",
                    "librust_part.a",
                    "--print",
                    "native-static-libs",
                    "rust_part.rs",
                ],
                &dir,
            ),
            &krate,
            "rust_part.rs",
            &doc_name,
        )?;
        native = log
            .lines()
            .find_map(|l| {
                l.split_once("native-static-libs: ")
                    .map(|(_, libs)| libs.to_owned())
            })
            .map(|libs| libs.split_ascii_whitespace().map(str::to_owned).collect())
            .unwrap_or_default();
        libraries.push("librust_part.a".to_owned());
    }
    scratch.write("document.c", &document_c(text.as_bytes()))?;
    compile_c("document", "document.c", "document.o")?;
    objects.push("document.o".to_owned());

    std::fs::create_dir_all(out).map_err(|e| Failed::new("link", format!("create {out}: {e}")))?;
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let target = out.join(&file);
    let partial = out.join(format!(".{file}.lim-{}", std::process::id()));
    let partial_abs = if partial.is_absolute() {
        partial.clone()
    } else {
        Utf8PathBuf::from_path_buf(std::env::current_dir().unwrap_or_default())
            .unwrap_or_default()
            .join(&partial)
    };
    let mut args: Vec<String> = vec!["-o".to_owned(), partial_abs.to_string()];
    args.extend(objects.iter().cloned());
    args.extend(libraries.iter().cloned());
    args.extend(native.iter().filter(|l| *l != "-lc").cloned());
    let linker = lean_link.as_deref().unwrap_or(&cc);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if let Err(failed) = run("link", linker, &args, &dir) {
        let _ = std::fs::remove_file(&partial_abs);
        return Err(failed);
    }
    std::fs::rename(&partial_abs, &target)
        .map_err(|e| Failed::new("link", format!("move the program to {target}: {e}")))?;
    let bytes =
        std::fs::read(&target).map_err(|e| Failed::new("link", format!("read {target}: {e}")))?;
    Ok(json!({
        "program": name,
        "binary": target.as_str(),
        "bytes": bytes.len(),
        "blake3": ContentHash::of(&bytes).to_hex(),
        "languages": languages,
        "tools": tools,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_from_info_strings() {
        assert_eq!(Language::of_info("c"), Some(Language::C));
        assert_eq!(Language::of_info("Rust {.x}"), Some(Language::Rust));
        assert_eq!(Language::of_info("language-lean4"), Some(Language::Lean));
        assert_eq!(Language::of_info("tessel"), Some(Language::Tessel));
        assert_eq!(Language::of_info("rust ignore"), None);
        assert_eq!(Language::of_info("sh"), None);
        assert_eq!(Language::of_info(""), None);
    }

    #[test]
    fn program_names() {
        assert!(program_name_ok("poly-glot_2"));
        for bad in ["", "-x", "a/b", "..", "a b", "ü"] {
            assert!(!program_name_ok(bad), "{bad}");
        }
    }

    #[test]
    fn places_in_a_joined_file_are_places_in_the_document() {
        let parts = [
            Part {
                language: Language::Lean,
                source: "def a := 1\nimport Foo\n".to_owned(),
                line: 10,
            },
            Part {
                language: Language::Lean,
                source: "def b := 2\n".to_owned(),
                line: 20,
            },
        ];
        let refs: Vec<&Part> = parts.iter().collect();
        let joined = Assembled::new(&refs, "doc.md", "--", &|l| l.starts_with("import "));
        assert_eq!(
            joined.text,
            "import Foo\n-- doc.md, line 10\ndef a := 1\n\n-- doc.md, line 20\ndef b := 2\n"
        );
        assert_eq!(joined.document_line(3), Some(10));
        assert_eq!(joined.document_line(6), Some(20));
        assert_eq!(joined.document_line(1), None);
        assert_eq!(
            joined.relocate("X.lean:6:3: error\nX.lean:1:1: other", "X.lean", "doc.md"),
            "doc.md:20:3: error\nX.lean:1:1: other"
        );
    }

    #[test]
    fn c_strings_escape() {
        assert_eq!(c_string("a\"b\\c"), "\"a\\\"b\\\\c\"");
        assert_eq!(c_string("é"), "\"\\303\\251\"");
    }
}
