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
//! - the Tessel blocks are one program, compiled by Liminal (Cranelift,
//!   or LLVM with `--backend llvm`) to an object file;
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

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use camino::{Utf8Path, Utf8PathBuf};
use liminal_codegen::{Backend, Target};
use liminal_dialect::pipeline;
use liminal_dialect::view::{GraphView, NodeRef};
use liminal_dialect::{Dialect, Problem, Registry};
use liminal_effect::{Declared, Receipt, Request, Status};
use liminal_grammar::{Grammar, GrammarDialect};
use liminal_id::ContentHash;
use liminal_workspace::config::program_name_ok;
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
    /// The language a grammar defines: the request's `languages` entry of
    /// this index.
    Defined(u16),
}

/// The language word of a code block's info string, lower-case, unless
/// the info string says `ignore` or `nobuild` after it.
fn info_word(info: &str) -> Option<String> {
    let mut words = info.split_ascii_whitespace();
    let first = words.next()?.to_ascii_lowercase();
    let first = first.strip_prefix("language-").unwrap_or(&first).to_owned();
    if words.any(|w| matches!(w, "ignore" | "nobuild" | ".ignore" | ".nobuild")) {
        return None;
    }
    Some(first)
}

/// The language a grammar in `registry` defines that `word` names, by
/// its name or one of its extensions.
fn defined_language(registry: &Registry, word: &str) -> Option<&'static GrammarDialect> {
    registry
        .all()
        .iter()
        .copied()
        .filter_map(GrammarDialect::of)
        .find(|dialect| {
            let grammar = dialect.grammar();
            grammar.language().eq_ignore_ascii_case(word)
                || grammar.extensions().iter().any(|e| e == word)
        })
}

impl Language {
    #[cfg(test)]
    fn of_info(info: &str) -> Option<Self> {
        Self::of_word(&info_word(info)?)
    }

    fn of_word(word: &str) -> Option<Self> {
        Some(match word {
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
            Self::Defined(_) => "defined",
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
    registry: &Registry,
    dialect: &'static dyn Dialect,
    name: &str,
    source: &str,
) -> Result<Option<Request>> {
    if dialect.id() == liminal_tessel::Tessel.id() {
        return Ok(tessel_request(name, source));
    }
    if let Some(defined) = GrammarDialect::of(dialect) {
        return Ok(defined_request(defined, name, source));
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
    let mut found = Found {
        registry,
        parts: Vec::new(),
        defined: Vec::new(),
    };
    found.collect(document, source);
    Ok(Some(request(
        &program,
        name,
        source,
        &found.parts,
        &found.defined,
    )))
}

/// The most bytes of a source file of a project's program that are read.
const MAX_SOURCE_BYTES: u64 = 8 << 20;

/// The programs the project at `root` declares in its `[programs]`, read
/// with the dialects of `registry`: each from its source files, in the
/// order given.
///
/// # Errors
///
/// Fails if a source cannot be read, or is in no language Liminal builds.
pub fn project_requests(
    root: &Utf8Path,
    config: &crate::Config,
    registry: &Registry,
) -> Result<Vec<Request>> {
    // Absolute, for the C compiler, which runs elsewhere; not canonical,
    // which on Windows is a verbatim path (`\\?\C:\…`) GCC cannot use.
    let root_dir = std::path::absolute(root)
        .ok()
        .and_then(|p| Utf8PathBuf::from_path_buf(p).ok())
        .with_context(|| format!("read {root}"))?;
    let mut requests = Vec::new();
    for (name, program) in &config.programs {
        let mut parts = Vec::new();
        let mut defined: Vec<&'static GrammarDialect> = Vec::new();
        let mut include: Vec<String> = Vec::new();
        for file in &program.sources {
            let source = liminal_workspace::read_inside(root, file, MAX_SOURCE_BYTES)
                .map_err(|why| anyhow::anyhow!("[programs.{name}] {file}: {why}"))?;
            let extension = Utf8Path::new(file)
                .extension()
                .unwrap_or_default()
                .to_ascii_lowercase();
            let language = if let Some(language) = Language::of_word(&extension) {
                if language == Language::C {
                    // `#include "x.h"` is looked for beside the file.
                    let dir =
                        root_dir.join(Utf8Path::new(file).parent().unwrap_or(Utf8Path::new("")));
                    if !include.contains(&dir.to_string()) {
                        include.push(dir.to_string());
                    }
                }
                language.name().to_owned()
            } else if let Some(dialect) = registry.for_file_name(file).and_then(GrammarDialect::of)
            {
                if !defined.iter().any(|d| std::ptr::eq(*d, dialect)) {
                    defined.push(dialect);
                }
                dialect.grammar().language().to_owned()
            } else {
                anyhow::bail!(
                    "[programs.{name}] {file}: Liminal builds C, Rust, Lean, Tessel and the \
                     languages of the grammars [languages] names, not .{extension} files"
                );
            };
            parts.push(json!({
                "language": language,
                "source": source,
                "line": 1,
                "file": file,
            }));
        }
        let mut request = request(name, crate::config::FILE, "", &parts, &defined);
        if !include.is_empty() {
            let mut input = request.input.clone();
            input["include"] = json!(include);
            request = Request::new(
                &request.kind,
                request.subject.clone(),
                input,
                request.declared.clone(),
                &request.result_kind,
                &request.relation,
            );
        }
        requests.push(request);
    }
    Ok(requests)
}

/// The code blocks of a document a program is built from.
struct Found<'a> {
    registry: &'a Registry,
    parts: Vec<Value>,
    /// The languages grammars define that blocks are in, each once.
    defined: Vec<&'static GrammarDialect>,
}

impl Found<'_> {
    /// The code blocks under `node`, in document order.
    fn collect(&mut self, node: NodeRef<'_>, source: &str) {
        for child in node.children() {
            if child.is_shared() {
                continue;
            }
            if child.is(liminal_prose::kinds::CODE_BLOCK)
                && let Some(language) = child
                    .str_attr("info")
                    .and_then(info_word)
                    .and_then(|word| self.language(&word))
            {
                let line = child.provenance().map_or(0, |p| {
                    line_of(source, usize::try_from(p.range.start).unwrap_or(0)) + 1
                });
                self.parts.push(json!({
                    "language": language,
                    "source": child.own_literal().unwrap_or(""),
                    "line": line,
                }));
                continue;
            }
            self.collect(child, source);
        }
    }

    /// The name of the language `word` names: one Liminal builds, or one
    /// a grammar defines.
    fn language(&mut self, word: &str) -> Option<String> {
        if let Some(language) = Language::of_word(word) {
            return Some(language.name().to_owned());
        }
        let defined = defined_language(self.registry, word)?;
        if !self.defined.iter().any(|d| std::ptr::eq(*d, defined)) {
            self.defined.push(defined);
        }
        Some(defined.grammar().language().to_owned())
    }
}

/// The program a file in a language a grammar defines asks for: one named
/// for the file, if it has an entry, such as `main`.
fn defined_request(dialect: &'static GrammarDialect, name: &str, source: &str) -> Option<Request> {
    let stem = Utf8Path::new(name).file_stem()?;
    if !program_name_ok(stem) {
        return None;
    }
    let reading = dialect.grammar().read(source);
    reading.checked.module.entry()?;
    let language = dialect.grammar().language();
    Some(request(
        stem,
        name,
        source,
        &[json!({ "language": language, "source": source, "line": 1 })],
        &[dialect],
    ))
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
            &[],
        )
    })
}

fn request(
    program: &str,
    name: &str,
    source: &str,
    parts: &[Value],
    defined: &[&'static GrammarDialect],
) -> Request {
    let mut input = json!({
        "name": program,
        "document": { "name": name, "text": source },
        "parts": parts,
    });
    // The grammars themselves, so that the request says all the build
    // depends on.
    if !defined.is_empty() {
        input["languages"] = defined
            .iter()
            .map(|d| json!({ "name": d.grammar().language(), "grammar": d.grammar().text() }))
            .collect();
    }
    Request::new(
        PROGRAM_BUILD,
        format!("program:{program}"),
        input,
        Declared {
            determinism: "Nondeterministic".to_owned(),
            effect: "Idempotent".to_owned(),
            partiality: "Atomic".to_owned(),
        },
        "program.binary",
        "program.built-from",
    )
}

/// `request`, a program to build, built with `backend`: the default
/// backend leaves it as it is.
#[must_use]
pub fn with_backend(request: &Request, backend: Backend) -> Request {
    if request.kind != PROGRAM_BUILD || backend == Backend::default() {
        return request.clone();
    }
    let mut input = request.input.clone();
    if let Some(fields) = input.as_object_mut() {
        fields.insert("backend".to_owned(), json!(backend.name()));
    }
    Request::new(
        &request.kind,
        request.subject.clone(),
        input,
        request.declared.clone(),
        &request.result_kind,
        &request.relation,
    )
}

/// The machine `lim` runs on, as `lim make` builds for it. On Windows
/// that is its `-gnu` triple: programs are linked by a GNU toolchain,
/// MinGW's gcc or `zig cc`, not by MSVC's.
#[must_use]
pub fn this_machine() -> Target {
    let host = Target::host();
    if host.os == liminal_codegen::Os::Windows {
        return windows_gnu(host.arch);
    }
    host
}

/// The `-gnu` Windows target of `arch`.
fn windows_gnu(arch: liminal_codegen::Arch) -> Target {
    let arch = if arch == liminal_codegen::Arch::Aarch64 {
        "aarch64"
    } else {
        "x86_64"
    };
    Target::parse(&format!("{arch}-pc-windows-gnu")).expect("a Windows target Liminal knows")
}

/// Why `lim make` does not build for `target`, if it does not: a Windows
/// target of MSVC's, whose libraries the GNU toolchain that links the
/// program cannot link.
#[must_use]
pub fn make_refuses(target: &Target) -> Option<String> {
    if target.os == liminal_codegen::Os::Windows && target.triple.ends_with("-msvc") {
        return Some(format!(
            "lim make builds Windows programs with a GNU toolchain (MinGW's gcc or zig cc), \
             not MSVC's: ask for {} instead of {}",
            windows_gnu(target.arch).triple,
            target.triple
        ));
    }
    None
}

/// The target rustc builds the Rust part for: `target`, in Rust's name
/// for it, when it is not this machine or is Windows, where rustc builds
/// for MSVC unless asked.
fn rust_target(target: &Target, cross: bool) -> Option<String> {
    if target.os == liminal_codegen::Os::Windows {
        return Some(
            if target.arch == liminal_codegen::Arch::Aarch64 {
                "aarch64-pc-windows-gnullvm"
            } else {
                "x86_64-pc-windows-gnu"
            }
            .to_owned(),
        );
    }
    cross.then(|| target.triple.clone())
}

/// `request` asking that the program be built for `target`, if it is a
/// program build and `target` is not the machine `lim` runs on.
#[must_use]
pub fn with_target(request: &Request, target: &Target) -> Request {
    if request.kind != PROGRAM_BUILD || *target == this_machine() {
        return request.clone();
    }
    let mut input = request.input.clone();
    if let Some(fields) = input.as_object_mut() {
        fields.insert("target".to_owned(), json!(target.triple));
    }
    Request::new(
        &request.kind,
        request.subject.clone(),
        input,
        request.declared.clone(),
        &request.result_kind,
        &request.relation,
    )
}

/// The machine a request asks the program be built for.
fn target_of(input: &Value) -> Result<Target, Failed> {
    let target = match input.get("target").and_then(Value::as_str) {
        None => this_machine(),
        Some(triple) => Target::parse(triple).map_err(|e| Failed::new("request", e.to_string()))?,
    };
    match make_refuses(&target) {
        Some(why) => Err(Failed::new("request", why)),
        None => Ok(target),
    }
}

/// A C compiler, and the arguments that come before any others: `zig`
/// with `cc -target …`, or a compiler with none.
struct CTool {
    program: String,
    first: Vec<String>,
}

impl CTool {
    /// `args`, after the arguments this compiler always takes.
    fn args<'a>(&'a self, args: &[&'a str]) -> Vec<&'a str> {
        self.first
            .iter()
            .map(String::as_str)
            .chain(args.iter().copied())
            .collect()
    }
}

/// Whether `program` is on `PATH`.
fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            let file = dir.join(program);
            file.is_file() || file.with_extension("exe").is_file()
        })
    })
}

/// The GNU or MinGW C compiler named for `target`, if there is a
/// convention for one (`aarch64-linux-gnu-gcc`), and the target as `zig
/// cc -target` names it (`aarch64-linux-gnu`).
fn cross_names(target: &Target) -> (String, String) {
    let arch = match target.arch {
        liminal_codegen::Arch::X86_64 => "x86_64",
        liminal_codegen::Arch::Aarch64 => "aarch64",
        liminal_codegen::Arch::Riscv64 => "riscv64",
    };
    let env = target.triple.rsplit('-').next().unwrap_or("gnu");
    match target.os {
        liminal_codegen::Os::Linux => {
            let env = if env.starts_with("gnu") || env.starts_with("musl") {
                env
            } else {
                "gnu"
            };
            (
                format!("{arch}-linux-{env}-gcc"),
                format!("{arch}-linux-{env}"),
            )
        }
        liminal_codegen::Os::Windows => (
            format!("{arch}-w64-mingw32-gcc"),
            format!("{arch}-windows-gnu"),
        ),
        liminal_codegen::Os::Macos => (String::new(), format!("{arch}-macos")),
    }
}

/// The C compiler, and linker, that builds for `target`: `$CC` or `cc`
/// for this machine. For another, `$CC`, or else a GNU or MinGW compiler
/// named for the target (`aarch64-linux-gnu-gcc`), or else `zig cc`.
fn c_tool(target: &Target) -> Result<CTool, Failed> {
    let plain = |program: String| CTool {
        program,
        first: Vec::new(),
    };
    if *target == this_machine() {
        return Ok(plain(crate::process::tool("CC", "cc")));
    }
    if let Some(cc) = std::env::var("CC").ok().filter(|v| !v.trim().is_empty()) {
        return Ok(plain(cc));
    }
    let (named, zig) = cross_names(target);
    if !named.is_empty() && on_path(&named) {
        return Ok(plain(named));
    }
    if on_path("zig") {
        return Ok(CTool {
            program: "zig".to_owned(),
            first: vec!["cc".to_owned(), "-target".to_owned(), zig],
        });
    }
    let try_named = if named.is_empty() {
        String::new()
    } else {
        format!("install {named}, ")
    };
    Err(Failed::new(
        "link",
        format!(
            "building for {} needs a C compiler and linker for it: {try_named}install zig, \
             which lim runs as `zig cc -target {zig}`, or set CC to one",
            target.triple
        ),
    ))
}

/// The backend a request asks for.
fn backend_of(input: &Value) -> Result<Backend, Failed> {
    match input.get("backend").and_then(Value::as_str) {
        None => Ok(Backend::default()),
        Some(name) => Backend::from_name(name).ok_or_else(|| {
            Failed::new(
                "request",
                format!("no backend `{name}`: Liminal has `cranelift` and `llvm`"),
            )
        }),
    }
}

/// One part of a program as the runner reads it from a request.
struct Part {
    language: Language,
    source: String,
    line: usize,
    /// The file it is in, if not the document: in a project's program,
    /// each part is a file.
    file: Option<String>,
}

/// A program as the runner reads it from a request.
struct Program {
    name: String,
    /// The document's name, which places in parts without a file name.
    doc_name: String,
    /// The document, which the program holds as `liminal_document`.
    text: String,
    parts: Vec<Part>,
    /// The languages grammars define: each one's name and grammar.
    languages: Vec<(String, String)>,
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

fn read_parts(input: &Value) -> Result<Program, Failed> {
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
    let mut languages: Vec<(String, String)> = Vec::new();
    for language in input
        .get("languages")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
    {
        let field = |key: &str| language.get(key).and_then(Value::as_str);
        let (Some(name), Some(grammar)) = (field("name"), field("grammar")) else {
            return Err(bad());
        };
        // A grammar names its language with a word.
        let word = name
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
        if !word || name.len() > 64 {
            return Err(Failed::new(
                "request",
                format!("`{name}` cannot name a language"),
            ));
        }
        languages.push((name.to_owned(), grammar.to_owned()));
    }
    let mut parts = Vec::new();
    for part in input
        .get("parts")
        .and_then(Value::as_array)
        .ok_or_else(bad)?
    {
        let language = part
            .get("language")
            .and_then(Value::as_str)
            .and_then(|word| {
                Language::from_name(word).or_else(|| {
                    let index = languages.iter().position(|(name, _)| name == word)?;
                    u16::try_from(index).ok().map(Language::Defined)
                })
            })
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
            file: part.get("file").and_then(Value::as_str).map(str::to_owned),
        });
    }
    if parts.is_empty() {
        return Err(Failed::new(
            "request",
            format!("{doc_name} has no C, Rust, Lean or Tessel code blocks to build `{name}` from"),
        ));
    }
    Ok(Program {
        name: name.to_owned(),
        doc_name: doc_name.to_owned(),
        text: text.to_owned(),
        parts,
        languages,
    })
}

/// The scratch directory of one build, removed when dropped.
struct Scratch(crate::process::Scratch);

impl Scratch {
    fn new() -> Result<Self, Failed> {
        crate::process::Scratch::named("lim-make")
            .map(Self)
            .map_err(|reason| Failed::new("setup", reason))
    }

    fn write(&self, file: &str, text: &str) -> Result<Utf8PathBuf, Failed> {
        let path = self.0.path().join(file);
        std::fs::write(&path, text)
            .map_err(|e| Failed::new("setup", format!("write {path}: {e}")))?;
        Ok(path)
    }
}

/// The most bytes of each of a tool's standard output and standard error
/// read: more than [`LOG_LIMIT`], which is all that is kept of a failure,
/// so a tool that prints its answer (`lean --print-prefix`) is read whole,
/// and bounded, so one that prints without end cannot fill memory.
const READ_LIMIT: usize = 1 << 20;

/// Run one tool, in `dir`, and give its standard error, or why it failed.
fn run(step: &str, program: &str, args: &[&str], dir: &Utf8Path) -> Result<String, Failed> {
    let mut command = Command::new(program);
    command.args(args).current_dir(dir);
    let ran = crate::process::run(&mut command, Instant::now() + STEP_TIMEOUT, READ_LIMIT)
        .map_err(|e| {
            Failed::new(
                step,
                format!("could not start `{program}`: {e}; is it installed and on PATH?"),
            )
        })?;
    let mut log = String::from_utf8_lossy(&ran.stdout).into_owned();
    if ran.stdout_cut {
        log.push_str("\n[cut]\n");
    }
    log.push_str(&String::from_utf8_lossy(&ran.stderr));
    match ran.status {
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
    crate::process::probe(program)
        .filter(|line| !line.is_empty())
        .unwrap_or_else(|| program.to_owned())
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
    /// For each part: the line of the joined file its first line is on,
    /// the line it starts on where it came from, both 1-based, and the
    /// file it came from.
    map: Vec<(usize, usize, String)>,
}

impl Assembled {
    /// Join `parts`, each after a line naming where it came from: a
    /// `comment` line, or an empty one. Lines for which `hoist` holds go to
    /// the top of the file, in order, and leave an empty line where they
    /// were, as `import` must in Lean. A part with no file of its own came
    /// from `doc_name`.
    fn new(
        parts: &[&Part],
        doc_name: &str,
        comment: Option<&str>,
        hoist: &dyn Fn(&str) -> bool,
    ) -> Self {
        let mut head = String::new();
        let mut body = String::new();
        let mut body_lines = 0;
        let mut starts = Vec::new();
        for part in parts {
            let file = part.file.as_deref().unwrap_or(doc_name);
            match comment {
                Some(comment) => {
                    let _ = writeln!(body, "{comment} {file}, line {}", part.line);
                }
                None => body.push('\n'),
            }
            body_lines += 1;
            starts.push((body_lines + 1, part.line, file.to_owned()));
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
                .map(|(at, line, file)| (at + shift, line, file))
                .collect(),
        }
    }

    /// The file and line that `line` of the joined file came from, if it
    /// came from a part.
    fn place(&self, line: usize) -> Option<(&str, usize)> {
        let (start, first, file) = self.map.iter().rev().find(|(start, ..)| *start <= line)?;
        Some((file, first + (line - start)))
    }

    /// `log` with each `file:LINE` that came from a part written as the
    /// place it came from.
    fn relocate(&self, log: &str, file: &str) -> String {
        let mut out = String::with_capacity(log.len());
        let mut rest = log;
        let pattern = format!("{file}:");
        while let Some(at) = rest.find(&pattern) {
            out.push_str(&rest[..at]);
            let after = &rest[at + pattern.len()..];
            let digits = after.bytes().take_while(u8::is_ascii_digit).count();
            if let Some((from, line)) = after[..digits]
                .parse::<usize>()
                .ok()
                .and_then(|n| self.place(n))
            {
                let _ = write!(out, "{from}:{line}");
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

/// `result` with its log's places in `file` moved to where they came from.
fn relocated<T>(result: Result<T, Failed>, assembled: &Assembled, file: &str) -> Result<T, Failed> {
    result.map_err(|mut failed| {
        failed.log = assembled.relocate(&failed.log, file);
        failed
    })
}

/// The parts of a program in one language Liminal compiles, joined and
/// read into checked IR.
struct ReadGroup {
    /// The step that reads and compiles it, as receipts name it.
    step: String,
    /// The start of its object file's name.
    file_stem: String,
    /// The language, as messages name it.
    label: String,
    program: Assembled,
    lines: liminal_grammar::Lines,
    reading: liminal_grammar::Reading,
    /// The name of a place in a part with no file of its own.
    doc_name: String,
    /// The text of each file a part came from, by name, to give a place's
    /// byte offset in it.
    texts: BTreeMap<String, String>,
}

impl ReadGroup {
    /// The file, line and column, from 1, of byte `at` of the joined code.
    fn place(&self, at: usize) -> crate::interop::Place {
        let line = self.lines.line_of(at);
        let text = &self.program.text;
        let at = at.min(text.len());
        let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
        let column = text[start..at].chars().count() + 1;
        let (file, line) = match usize::try_from(line)
            .ok()
            .and_then(|l| self.program.place(l))
        {
            Some((file, from)) => (file.to_owned(), from),
            None => (
                self.doc_name.clone(),
                usize::try_from(line).unwrap_or(usize::MAX),
            ),
        };
        // The same line, and the same bytes into it, in the file.
        let byte = self.texts.get(&file).map_or(0, |text| {
            let line_start = if line <= 1 {
                0
            } else {
                text.match_indices('\n')
                    .nth(line - 2)
                    .map_or(text.len(), |(i, _)| i + 1)
            };
            (line_start + (at - start)).min(text.len())
        });
        crate::interop::Place {
            file,
            line,
            column,
            byte,
        }
    }
}

/// `parts`, in the language `grammar` defines, joined and read: refused
/// with their problems, a line each, if they have any. `step` names the
/// step and `file_stem` its object file; `label` names the language.
fn read_defined(
    (step, file_stem): (&str, &str),
    label: &str,
    grammar: &Grammar,
    parts: &[&Part],
    (doc_name, doc_text): (&str, &str),
) -> Result<ReadGroup, Failed> {
    let mut texts = BTreeMap::new();
    for part in parts {
        match &part.file {
            Some(file) => texts.insert(file.clone(), part.source.clone()),
            None => texts.insert(doc_name.to_owned(), doc_text.to_owned()),
        };
    }
    let program = Assembled::new(parts, doc_name, None, &|_| false);
    let lines = liminal_grammar::Lines::new(&program.text);
    let line_of = |at: usize| -> u64 {
        let line = lines.line_of(at);
        usize::try_from(line)
            .ok()
            .and_then(|l| program.place(l))
            .map_or(line, |(_, from)| from as u64)
    };
    let reading = grammar.read_with_lines(&program.text, &line_of);
    let group = ReadGroup {
        step: step.to_owned(),
        file_stem: file_stem.to_owned(),
        label: label.to_owned(),
        program,
        lines,
        reading,
        doc_name: doc_name.to_owned(),
        texts,
    };
    if group.reading.diagnostics.is_empty() {
        return Ok(group);
    }
    let mut log = String::new();
    for d in group.reading.diagnostics.iter().take(20) {
        let _ = writeln!(log, "{}: {}", group.place(d.range.start), d.message);
    }
    Err(Failed {
        step: step.to_owned(),
        reason: format!("the {label} code has problems"),
        log,
    })
}

/// The object file of `group` for `target`, compiled by `backend` in
/// `dir`, and its name; none if it defines nothing, as an interface file
/// does.
fn compile_group(
    group: &ReadGroup,
    (backend, target): (Backend, &Target),
    dir: &Utf8Path,
) -> Result<Option<String>, Failed> {
    let module = &group.reading.checked.module;
    if module.functions.iter().all(|f| f.body.is_none()) && module.globals.is_empty() {
        return Ok(None);
    }
    let object =
        crate::native::compile(module, target, backend, dir.as_std_path()).map_err(|refused| {
            Failed {
                step: group.step.clone(),
                reason: format!(
                    "the {backend} backend could not compile the {} code",
                    group.label
                ),
                log: refused.describe(&|at| group.place(at).to_string()),
            }
        })?;
    let file = format!("{}_part.{}", group.file_stem, target.object_extension());
    std::fs::write(dir.join(&file), object)
        .map_err(|e| Failed::new(&group.step, format!("write {file}: {e}")))?;
    Ok(Some(file))
}

/// The parts of `program` in languages Liminal compiles, each language
/// read, then checked against the others for the functions they share.
fn read_groups(program: &Program) -> Result<Vec<ReadGroup>, Failed> {
    let mut groups = Vec::new();
    let tessel: Vec<&Part> = program
        .parts
        .iter()
        .filter(|p| p.language == Language::Tessel)
        .collect();
    if !tessel.is_empty() {
        groups.push(read_defined(
            ("tessel", "tessel"),
            "Tessel",
            liminal_tessel::dialect().grammar(),
            &tessel,
            (&program.doc_name, &program.text),
        )?);
    }
    for (index, (language, grammar)) in program.languages.iter().enumerate() {
        let of_language: Vec<&Part> = program
            .parts
            .iter()
            .filter(|p| matches!(p.language, Language::Defined(i) if usize::from(i) == index))
            .collect();
        if of_language.is_empty() {
            continue;
        }
        let dialect = liminal_grammar::intern(grammar).map_err(|problems| Failed {
            step: language.clone(),
            reason: format!("the grammar of {language} does not load"),
            log: problems.iter().take(20).fold(String::new(), |mut log, p| {
                let _ = writeln!(log, "{}", p.message);
                log
            }),
        })?;
        if dialect.grammar().language() != language {
            return Err(Failed::new(
                language,
                format!(
                    "the grammar given for {language} defines {}",
                    dialect.grammar().language()
                ),
            ));
        }
        groups.push(read_defined(
            (language, &format!("defined_{index}")),
            language,
            dialect.grammar(),
            &of_language,
            (&program.doc_name, &program.text),
        )?);
    }
    Ok(groups)
}

/// The problems of `groups` with the functions they share.
fn interop_problems(groups: &[ReadGroup]) -> Vec<Problem> {
    let places: Vec<Box<dyn Fn(usize) -> crate::interop::Place + '_>> = groups
        .iter()
        .map(|g| Box::new(move |at| g.place(at)) as Box<dyn Fn(usize) -> _>)
        .collect();
    let units: Vec<crate::interop::Unit<'_>> = groups
        .iter()
        .zip(&places)
        .map(|(g, place)| crate::interop::Unit {
            checked: &g.reading.checked,
            place: place.as_ref(),
        })
        .collect();
    crate::interop::check(&units)
}

/// The problems of the functions the parts of the program `request` asks
/// for share across languages, as `lim make` finds them before it
/// compiles anything. Problems within a part are not among them.
#[must_use]
pub fn interop_check(request: &Request) -> Vec<Problem> {
    let Ok(program) = read_parts(&request.input) else {
        return Vec::new();
    };
    read_groups(&program).map_or_else(|_| Vec::new(), |groups| interop_problems(&groups))
}

#[allow(clippy::too_many_lines)] // One build, step by step, reads best in one place.
fn build_inner(request: &Request, out: &Utf8Path) -> Result<Value, Failed> {
    let program = read_parts(&request.input)?;
    let backend = backend_of(&request.input)?;
    let target = target_of(&request.input)?;
    // Before anything is compiled: the code Liminal compiles, read and
    // checked, and the functions the parts share.
    let groups = read_groups(&program)?;
    let problems = interop_problems(&groups);
    if !problems.is_empty() {
        return Err(Failed {
            step: "interop".to_owned(),
            reason: "the parts of the program do not agree on the functions they share".to_owned(),
            log: problems.iter().take(20).fold(String::new(), |mut log, p| {
                let _ = writeln!(log, "{}", crate::report::human(p));
                log
            }),
        });
    }
    let Program {
        name,
        doc_name,
        text,
        parts,
        languages: _,
    } = program;
    let scratch = Scratch::new()?;
    let dir = scratch.0.path().to_owned();
    let of = |language: Language| -> Vec<&Part> {
        parts.iter().filter(|p| p.language == language).collect()
    };
    let (c_parts, rust_parts, lean_parts) =
        (of(Language::C), of(Language::Rust), of(Language::Lean));
    let cc = c_tool(&target)?;
    let cross = target != this_machine();
    let rustc = crate::process::tool("RUSTC", "rustc");
    let mut tools = serde_json::Map::new();
    let mut objects: Vec<String> = Vec::new();
    let mut libraries: Vec<String> = Vec::new();
    let mut languages: Vec<String> = Vec::new();
    let mut c_flags = vec!["-c", "-O2", "-std=gnu11"];
    for dir in request
        .input
        .get("include")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(Value::as_str)
    {
        c_flags.extend(["-iquote", dir]);
    }
    let compile_c = |step: &str, file: &str, object: &str| -> Result<(), Failed> {
        let mut args: Vec<&str> = c_flags.clone();
        args.extend(["-o", object, file]);
        run(step, &cc.program, &cc.args(&args), &dir).map(|_| ())
    };

    let mut lean_link = None;
    if !lean_parts.is_empty() {
        if cross {
            return Err(Failed::new(
                "lean",
                format!(
                    "Lean blocks are built for this machine only, not {}: build without \
                     --target, or without the Lean",
                    target.triple
                ),
            ));
        }
        languages.push("lean".to_owned());
        let lean = crate::process::lean_program();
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
        let module = Assembled::new(&lean_parts, &doc_name, Some("--"), &|line| {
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
    tools.insert("c".to_owned(), json!(version(&cc.program)));
    if !c_parts.is_empty() {
        languages.push("c".to_owned());
        let mut c = String::new();
        for part in &c_parts {
            let file = part.file.as_deref().unwrap_or(&doc_name);
            let _ = writeln!(c, "#line {} {}", part.line, c_string(file));
            c.push_str(&part.source);
            if !part.source.ends_with('\n') {
                c.push('\n');
            }
        }
        scratch.write("c_part.c", &format!("#include <stdint.h>\nextern const char liminal_document[];\nextern const unsigned long long liminal_document_size;\n{c}"))?;
        compile_c("c", "c_part.c", "c_part.o")?;
        objects.push("c_part.o".to_owned());
    }
    for group in &groups {
        // An interface file describes code; it has none of its own.
        if let Some(object) = compile_group(group, (backend, &target), &dir)? {
            languages.push(group.step.clone());
            tools.insert(group.step.clone(), json!(backend.name()));
            objects.push(object);
        }
    }
    // What Liminal compiles may call the C library's maths, such as
    // `fmod` for the remainder of floats.
    let maths = !groups.is_empty() && target.os == liminal_codegen::Os::Linux;
    let mut native: Vec<String> = Vec::new();
    if !rust_parts.is_empty() {
        languages.push("rust".to_owned());
        tools.insert("rust".to_owned(), json!(version(&rustc)));
        // Inner attributes must come first in a crate.
        let krate = Assembled::new(&rust_parts, &doc_name, Some("//"), &|line| {
            line.trim_start().starts_with("#![")
        });
        scratch.write("rust_part.rs", &krate.text)?;
        let mut rust_args: Vec<&str> = vec![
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
        ];
        let rust_triple = rust_target(&target, cross);
        if let Some(triple) = &rust_triple {
            rust_args.extend(["--target", triple]);
        }
        let log = relocated(
            run("rust", &rustc, &rust_args, &dir),
            &krate,
            "rust_part.rs",
        )?;
        native = log
            .lines()
            .find_map(|l| {
                l.split_once("native-static-libs: ")
                    .map(|(_, libs)| libs.to_owned())
            })
            .map_or_default(|libs| libs.split_ascii_whitespace().map(str::to_owned).collect());
        libraries.push("librust_part.a".to_owned());
    }
    scratch.write("document.c", &document_c(text.as_bytes()))?;
    compile_c("document", "document.c", "document.o")?;
    objects.push("document.o".to_owned());

    std::fs::create_dir_all(out).map_err(|e| Failed::new("link", format!("create {out}: {e}")))?;
    let file = format!("{name}{}", target.exe_suffix());
    let triple = target.triple.clone();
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
    if maths {
        args.push("-lm".to_owned());
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let linked = match &lean_link {
        Some(leanc) => run("link", leanc, &args, &dir),
        None => run("link", &cc.program, &cc.args(&args), &dir),
    };
    if let Err(failed) = linked {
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
        "target": triple,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cross_compiler_is_named_for_its_target() {
        let names = |triple: &str| cross_names(&Target::parse(triple).unwrap());
        assert_eq!(
            names("aarch64-unknown-linux-gnu"),
            (
                "aarch64-linux-gnu-gcc".to_owned(),
                "aarch64-linux-gnu".to_owned()
            )
        );
        assert_eq!(
            names("x86_64-unknown-linux-musl"),
            (
                "x86_64-linux-musl-gcc".to_owned(),
                "x86_64-linux-musl".to_owned()
            )
        );
        assert_eq!(
            names("riscv64gc-unknown-linux-gnu"),
            (
                "riscv64-linux-gnu-gcc".to_owned(),
                "riscv64-linux-gnu".to_owned()
            )
        );
        assert_eq!(
            names("x86_64-pc-windows-msvc"),
            (
                "x86_64-w64-mingw32-gcc".to_owned(),
                "x86_64-windows-gnu".to_owned()
            )
        );
        assert_eq!(
            names("aarch64-apple-darwin"),
            (String::new(), "aarch64-macos".to_owned())
        );
    }

    #[test]
    fn windows_programs_are_built_for_the_gnu_environment() {
        let target = |triple: &str| Target::parse(triple).unwrap();
        let msvc = target("x86_64-pc-windows-msvc");
        assert!(
            make_refuses(&msvc).is_some_and(|why| why.contains("ask for x86_64-pc-windows-gnu"))
        );
        assert_eq!(make_refuses(&this_machine()), None);
        let gnu = target("x86_64-pc-windows-gnu");
        assert_eq!(make_refuses(&gnu), None);
        // rustc builds for MSVC on Windows unless asked, even here.
        assert_eq!(
            rust_target(&gnu, false).as_deref(),
            Some("x86_64-pc-windows-gnu")
        );
        assert_eq!(
            rust_target(&target("aarch64-pc-windows-gnu"), true).as_deref(),
            Some("aarch64-pc-windows-gnullvm")
        );
        let linux = target("aarch64-unknown-linux-gnu");
        assert_eq!(
            rust_target(&linux, true).as_deref(),
            Some("aarch64-unknown-linux-gnu")
        );
        assert_eq!(rust_target(&linux, false), None);
    }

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
                file: None,
            },
            Part {
                language: Language::Lean,
                source: "def b := 2\n".to_owned(),
                line: 20,
                file: Some("b.lean".to_owned()),
            },
        ];
        let refs: Vec<&Part> = parts.iter().collect();
        let joined = Assembled::new(&refs, "doc.md", Some("--"), &|l| l.starts_with("import "));
        assert_eq!(
            joined.text,
            "import Foo\n-- doc.md, line 10\ndef a := 1\n\n-- b.lean, line 20\ndef b := 2\n"
        );
        assert_eq!(joined.place(3), Some(("doc.md", 10)));
        assert_eq!(joined.place(6), Some(("b.lean", 20)));
        assert_eq!(joined.place(1), None);
        assert_eq!(
            joined.relocate(
                "X.lean:6:3: error\nX.lean:3:1: other\nX.lean:1:1: none",
                "X.lean"
            ),
            "b.lean:20:3: error\ndoc.md:10:1: other\nX.lean:1:1: none"
        );
    }

    #[test]
    fn c_strings_escape() {
        assert_eq!(c_string("a\"b\\c"), "\"a\\\"b\\\\c\"");
        assert_eq!(c_string("é"), "\"\\303\\251\"");
    }
}
