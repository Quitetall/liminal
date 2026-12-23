//! `lim compile`: one file through its dialect (bytes → tree → Human IR →
//! graph) to a chosen output.

use std::fs;

use anyhow::{Context, Result, bail};
use camino::Utf8Path;
use liminal_dialect::line_index::LineIndex;
use liminal_dialect::{Code, Diagnostic, Dialect, Problem, Registry, pipeline};
use liminal_id::{ContentHash, JurisdictionKey, PathId};

/// What `lim compile` writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompileTarget {
    /// HTML.
    Html,
    /// An indented outline of the syntax tree with source byte ranges.
    Tree,
    /// The Human IR document as JSON.
    Hir,
    /// The resolved graph as stable debug JSON.
    Graph,
    /// The document converted to its own dialect through the graph, refused
    /// when the dialect has no emitter or the conversion would lose
    /// something.
    Canonical,
    /// As [`CompileTarget::Canonical`], written by the dialect's readable
    /// emitter (`--to canonical --readable`): what it writes to read
    /// naturally is listed as changes, which do not refuse it.
    ReadableCanonical,
}

/// The result of compiling one file.
#[derive(Debug)]
pub struct Compiled {
    /// The id of the dialect that read the file.
    pub dialect: &'static str,
    /// The requested output.
    pub output: Vec<u8>,
    /// Problems found in the file: by its dialect, by the dialects of its
    /// embedded regions and in resolving it, and that it was read by the
    /// fallback dialect or that its receipts could not all be used.
    pub diagnostics: Vec<Problem>,
    /// For [`CompileTarget::ReadableCanonical`], what was written to read
    /// naturally, as [`crate::Converted::changes`] has it. Empty otherwise.
    pub changes: Vec<Problem>,
    /// The changes counted, as in [`crate::Converted::summary`].
    pub summary: Vec<String>,
}

/// What `lim compile` writes, before it is written. A graph is serialized
/// as it is written, so its JSON is never held whole.
#[derive(Debug)]
pub enum Output {
    /// The bytes themselves.
    Bytes(Vec<u8>),
    /// A graph, checked, to be written as debug JSON v1.
    Graph(Box<liminal_cir::DebugGraphV1>),
}

impl Output {
    /// Write the output to `out`.
    ///
    /// # Errors
    ///
    /// Fails if `out` does.
    pub fn write_to(&self, out: &mut dyn std::io::Write) -> std::io::Result<()> {
        match self {
            Self::Bytes(bytes) => out.write_all(bytes),
            Self::Graph(graph) => liminal_cir::write_debug_v1(graph, out),
        }
    }

    /// The output's bytes.
    ///
    /// # Errors
    ///
    /// Fails if a graph cannot be serialized.
    pub fn into_bytes(self) -> Result<Vec<u8>> {
        match self {
            Self::Bytes(bytes) => Ok(bytes),
            Self::Graph(graph) => {
                let mut bytes = Vec::new();
                liminal_cir::write_debug_v1(&graph, &mut bytes)?;
                Ok(bytes)
            }
        }
    }
}

impl From<Compiled> for Streamed {
    fn from(compiled: Compiled) -> Self {
        Self {
            dialect: compiled.dialect,
            output: Output::Bytes(compiled.output),
            diagnostics: compiled.diagnostics,
            changes: compiled.changes,
            summary: compiled.summary,
        }
    }
}

/// The result of compiling one file, with its output not yet written.
#[derive(Debug)]
pub struct Streamed {
    /// The id of the dialect that read the file.
    pub dialect: &'static str,
    /// The requested output.
    pub output: Output,
    /// Problems found in the file, as [`Compiled::diagnostics`].
    pub diagnostics: Vec<Problem>,
    /// What was written to read naturally, as [`Compiled::changes`].
    pub changes: Vec<Problem>,
    /// The changes counted, as [`Compiled::summary`].
    pub summary: Vec<String>,
}

/// Why `lim compile --to canonical` wrote nothing: reading the file
/// reported problems, so the text was not read exactly as written, or the
/// dialect's emitter cannot carry everything that was read. `lim` exits 3
/// for it, as for a conversion refused for loss.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoCanonicalForm {
    /// What the refusal says: the refusal ([`Code::NoCanonicalForm`]),
    /// then the problems or losses that are its reason.
    pub problems: Vec<Problem>,
}

/// Each problem as the human format writes it, one after another.
impl std::fmt::Display for NoCanonicalForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        crate::report::Problems(self.problems.clone()).fmt(f)
    }
}

impl std::error::Error for NoCanonicalForm {}

pub use liminal_workspace::dialects;

/// The dialects `lim` knows, with the languages the project holding
/// `path` defines in its `[languages]`: the project of the nearest
/// `Liminal.toml` above it, found as `lim build` finds one. Also the
/// problems of those languages that could not be added.
#[must_use]
pub fn dialects_near(path: &Utf8Path) -> (Registry, Vec<Problem>) {
    let dir = if path.is_dir() {
        path
    } else {
        match path.parent() {
            Some(parent) if !parent.as_str().is_empty() => parent,
            _ => Utf8Path::new("."),
        }
    };
    match crate::config::find(crate::config::Settings::FindAbove(dir)) {
        Ok((root, config)) if config.file.is_some() => {
            liminal_workspace::dialects_for(&root, &config)
        }
        _ => (dialects(), Vec::new()),
    }
}

/// The receipts of `outcome` that could not be used, counted, as problems
/// of the file at `path`: requests with no receipt, receipts that report a
/// failure, receipts no request asks for (with `stale`) and receipts that
/// answer a request differently from the one before them.
pub(crate) fn receipt_problems(
    path: &Utf8Path,
    outcome: &liminal_effect::Attached,
    stale: bool,
) -> Vec<Problem> {
    [
        (
            Code::NoReceipt,
            outcome.missing,
            "requests with no receipt yet",
        ),
        (
            Code::FailedReceipt,
            outcome.failed,
            "receipts that report a failure",
        ),
        (
            Code::UnusedReceipt,
            if stale { outcome.stale } else { 0 },
            "receipts for work this file no longer asks for",
        ),
        (
            Code::ConflictingReceipts,
            outcome.conflicting,
            "receipts not used, because an earlier one answers the same request differently",
        ),
    ]
    .into_iter()
    .filter(|&(_, count, _)| count > 0)
    .map(|(code, count, what)| Problem::new(code, format!("{what}: {count}")).in_file(path))
    .collect()
}

/// The refusal of a canonical form of the file at `path` because it was
/// not read exactly as written.
pub(crate) fn misread_refusal(path: &Utf8Path) -> Problem {
    Problem::new(
        Code::NoCanonicalForm,
        "no canonical form: it was not read exactly as written, so its canonical form \
         would not be faithful",
    )
    .in_file(path)
    .with_help("fix the problems listed below, then compile it again")
}

/// The refusal of a canonical form of the file at `path` because its
/// dialect `id` cannot carry everything in it. The help gives the
/// `lim convert` command that writes it anyway (see
/// [`crate::lossy_convert_command`]).
pub(crate) fn lossy_refusal(registry: &Registry, path: &Utf8Path, id: &str) -> Problem {
    Problem::new(
        Code::NoCanonicalForm,
        format!("no canonical form: {id} cannot carry everything in it"),
    )
    .in_file(path)
    .with_help(format!(
        "`{}` writes it without what is listed below",
        crate::convert::lossy_convert_command(registry, path, id)
    ))
}

/// The dialect called `name`: its id, with or without the version, or else
/// a file extension it claims, with or without the dot (`md`, `pgn`).
///
/// # Errors
///
/// Fails, listing the dialects, if none is called `name`.
pub(crate) fn dialect_named(registry: &Registry, name: &str) -> Result<&'static dyn Dialect> {
    let extension = name.strip_prefix('.').unwrap_or(name);
    registry
        .by_id(name)
        .or_else(|| {
            (!extension.is_empty() && !extension.contains(['.', '/', '\\']))
                .then(|| registry.for_file_name(&format!("file.{extension}")))
                .flatten()
        })
        .with_context(|| {
            let ids: Vec<&str> = registry.all().iter().map(|dialect| dialect.id()).collect();
            format!(
                "no dialect is called {name:?}; the dialects are {} \
                 (or a file extension one of them claims; see `lim dialects`)",
                ids.join(", ")
            )
        })
}

/// The dialect named by `dialect`, or else the one that claims the file's
/// extension, or else the fallback dialect. Standard input has no
/// extension: it needs `dialect`.
pub(crate) fn choose_dialect(
    registry: &Registry,
    path: &Utf8Path,
    dialect: Option<&str>,
) -> Result<&'static dyn Dialect> {
    match dialect {
        Some(name) => dialect_named(registry, name),
        None if crate::source::is_stdin(path) => {
            bail!(
                "reading standard input (`-`) needs --dialect: name the dialect (see `lim dialects`)"
            )
        }
        None => registry
            .for_file_name_or_fallback(path.as_str())
            .map(|(dialect, _)| dialect)
            .with_context(|| {
                format!("no dialect claims {path}; name one with --dialect (see `lim dialects`)")
            }),
    }
}

/// The problem of a file read by the fallback dialect, if it was.
pub(crate) fn fallback_diagnostic(
    registry: &Registry,
    path: &Utf8Path,
    dialect: Option<&str>,
    chosen: &dyn Dialect,
) -> Option<Problem> {
    let fell_back = dialect.is_none() && registry.for_file_name(path.as_str()).is_none();
    fell_back.then(|| {
        Problem::new(
            Code::NoDialect,
            format!("no dialect claims this file; read as {}", chosen.id()),
        )
        .in_file(path)
    })
}

/// The receipts in the file at `path`.
fn read_receipts(path: &Utf8Path) -> Result<Vec<liminal_effect::Receipt>> {
    let text = fs::read_to_string(path).with_context(|| format!("read {path}"))?;
    let receipts: liminal_effect::Receipts =
        serde_json::from_str(&text).with_context(|| format!("parse {path}"))?;
    Ok(receipts.receipts)
}

/// The work a file asks for now: its requests, without duplicates.
fn requests(
    registry: &Registry,
    parsed: &dyn liminal_dialect::Parsed,
) -> Vec<liminal_effect::Request> {
    let mut seen = std::collections::HashSet::new();
    parsed
        .requests(&|name, text| registry.requests_embedded(name, text))
        .into_iter()
        .filter(|request| seen.insert(request.id.clone()))
        .collect()
}

/// The file converted to its own dialect, through the graph, by its
/// readable emitter if `readable` is set. It is refused when the dialect
/// has no emitter, or no readable one, when reading the file reported any
/// problem (then the graph is not what the file says, and its canonical
/// form would not be faithful), or when the emitter cannot carry everything
/// in the graph. The last two are a [`NoCanonicalForm`].
fn canonical(
    registry: &Registry,
    workspace: &Utf8Path,
    path: &Utf8Path,
    chosen: &'static dyn Dialect,
    dialect: Option<&str>,
    readable: bool,
) -> Result<Compiled> {
    if chosen.emitter().is_none() {
        bail!("{} has no canonical form: it has no emitter", chosen.id());
    }
    if readable && chosen.readable_emitter().is_none() {
        bail!(
            "{}",
            crate::convert::no_readable_form(registry, chosen.id())
        );
    }
    let options = crate::convert::ConvertOptions {
        accept_loss: false,
        readable,
    };
    let converted =
        crate::convert::convert_with(registry, workspace, path, chosen.id(), dialect, options)?;
    if !converted.misread.is_empty() {
        let mut problems = vec![misread_refusal(path)];
        problems.extend(converted.misread);
        return Err(NoCanonicalForm { problems }.into());
    }
    if converted.refused {
        let mut problems = vec![lossy_refusal(registry, path, chosen.id())];
        problems.extend(converted.losses);
        return Err(NoCanonicalForm { problems }.into());
    }
    let summary = converted
        .summary
        .into_iter()
        .filter(|line| line.contains(" changed: "))
        .collect();
    Ok(Compiled {
        dialect: chosen.id(),
        output: converted.output,
        diagnostics: converted.diagnostics,
        changes: converted.changes,
        summary,
    })
}

/// What the dialects of a document's embedded regions find wrong in them.
/// The regions are lowered only for that, a part of the document at a time.
fn embedded_problems(
    registry: &Registry,
    chosen: &'static dyn Dialect,
    name: &str,
    source: &str,
    parsed: &dyn liminal_dialect::Parsed,
) -> Vec<Diagnostic> {
    let parts = pipeline::Parts::new(registry, chosen, name, source, parsed);
    liminal_dialect::whole_roots(parsed.parts(pipeline::PART_SIZE))
        .iter()
        .filter_map(|part| parts.lower(part).ok())
        .flat_map(|(_, found)| found)
        .collect()
}

/// Compile the file at `path` to `target`. The dialect is the one named by
/// `dialect`, or else the one that claims the file's extension.
///
/// # Errors
///
/// Fails if the file cannot be read, is not UTF-8, no dialect claims it, the
/// dialect has no such output, or it cannot be lowered or resolved.
pub fn compile_file(
    path: &Utf8Path,
    target: CompileTarget,
    dialect: Option<&str>,
) -> Result<Compiled> {
    compile_file_with(path, target, dialect, None)
}

/// As [`compile_file`], and the results in `receipts` (a receipts file from
/// an effect runner) are shown in the HTML and recorded in the Human IR and
/// the graph.
///
/// # Errors
///
/// As [`compile_file`], or if the receipts file cannot be read.
pub fn compile_file_with(
    path: &Utf8Path,
    target: CompileTarget,
    dialect: Option<&str>,
    receipts: Option<&Utf8Path>,
) -> Result<Compiled> {
    compile_in(Utf8Path::new("."), path, target, dialect, receipts)
}

/// As [`compile_file_with`], in the workspace rooted at `workspace`: the
/// source's identity in the Human IR and the graph is its name relative to
/// that root (see [`liminal_dialect::pipeline::source_name`]).
///
/// # Errors
///
/// As [`compile_file_with`].
pub fn compile_in(
    workspace: &Utf8Path,
    path: &Utf8Path,
    target: CompileTarget,
    dialect: Option<&str>,
    receipts: Option<&Utf8Path>,
) -> Result<Compiled> {
    let streamed = compile_streamed(workspace, path, target, dialect, receipts)?;
    Ok(Compiled {
        dialect: streamed.dialect,
        output: streamed.output.into_bytes()?,
        diagnostics: streamed.diagnostics,
        changes: streamed.changes,
        summary: streamed.summary,
    })
}

/// As [`compile_in`], with the output not yet written: a graph is
/// written as it is serialized (see [`Output::write_to`]). HTML without
/// receipts is made a part of the file at a time (see
/// [`pipeline::html_by_parts`]). For the other outputs each stage's data is
/// dropped once the next is made, so the syntax tree, the Human IR and the
/// graph are not all held at once.
///
/// # Errors
///
/// As [`compile_in`].
#[allow(clippy::too_many_lines)]
pub fn compile_streamed(
    workspace: &Utf8Path,
    path: &Utf8Path,
    target: CompileTarget,
    dialect: Option<&str>,
    receipts: Option<&Utf8Path>,
) -> Result<Streamed> {
    let (registry, _) = dialects_near(path);
    let chosen = choose_dialect(&registry, path, dialect)?;
    let receipts = receipts.map(read_receipts).transpose()?;
    let dialect_id = chosen.id();
    let done = |output: Output, diagnostics: Vec<Problem>| Streamed {
        dialect: dialect_id,
        output,
        diagnostics,
        changes: Vec::new(),
        summary: Vec::new(),
    };
    if matches!(
        target,
        CompileTarget::Canonical | CompileTarget::ReadableCanonical
    ) {
        let readable = target == CompileTarget::ReadableCanonical;
        return Ok(canonical(&registry, workspace, path, chosen, dialect, readable)?.into());
    }
    let source = crate::source::read(path)?;
    let source = source.as_str();
    let bytes = source.as_bytes();
    let parsed = chosen.parse(source);
    let mut diagnostics: Vec<Problem> = fallback_diagnostic(&registry, path, dialect, chosen)
        .into_iter()
        .collect();
    let answered = receipts.map(|receipts| (requests(&registry, &*parsed), receipts));
    let name = crate::source::name(workspace, path);
    // The output of blocks marked `run`, read, never made.
    let runs = (target == CompileTarget::Html && liminal_workspace::run::may_hold_runs(source))
        .then(|| crate::runs::receipts_for(path))
        .flatten();
    // Indexed only if there is a diagnostic to place.
    let lines = std::cell::OnceCell::new();
    let lines = || lines.get_or_init(|| LineIndex::new(source));
    if target == CompileTarget::Tree
        || (target == CompileTarget::Html && answered.is_none() && runs.is_none())
    {
        let (output, found) = if target == CompileTarget::Tree {
            let found = embedded_problems(&registry, chosen, &name, source, &*parsed);
            (parsed.outline(), found)
        } else {
            html_in_parts(&registry, chosen, &name, source, &*parsed)
                .with_context(|| format!("render {path}"))?
        };
        diagnostics.extend(
            liminal_dialect::in_source_order(parsed.diagnostics(), found)
                .iter()
                .map(|diagnostic| Problem::of_diagnostic(path, lines(), diagnostic)),
        );
        return Ok(done(Output::Bytes(output.into_bytes()), diagnostics));
    }
    let holder = JurisdictionKey::Path(PathId(name.clone().into()));
    let pipeline::Lowered {
        parsed,
        hir,
        diagnostics: read,
        effects,
    } = pipeline::lower_parsed(
        &registry,
        parsed,
        &name,
        source,
        answered
            .as_ref()
            .map(|(requests, receipts)| (requests.as_slice(), receipts.as_slice())),
    )
    .with_context(|| format!("lower {path}"))?;
    drop(parsed);
    diagnostics.extend(
        read.iter()
            .map(|diagnostic| Problem::of_diagnostic(path, lines(), diagnostic)),
    );
    if target == CompileTarget::Html {
        // The receipt counts come from `Results::new`.
        if let Some((requests, receipts)) = &answered {
            let (_, outcome) = liminal_effect::Results::new(requests, receipts);
            diagnostics.extend(receipt_problems(path, &outcome, true));
        }
        let rendered = match &runs {
            Some((receipts, key)) => crate::runs::html_with_runs(
                &registry,
                chosen,
                &name,
                source,
                hir,
                (receipts, key),
                (path, lines()),
                &mut diagnostics,
            ),
            None => pipeline::html_of(&registry, chosen, &name, source, hir).map_err(Into::into),
        }
        .with_context(|| format!("render {path}"))?;
        diagnostics.extend(
            warnings(rendered.warnings).map(|found| Problem::of_diagnostic(path, lines(), &found)),
        );
        return Ok(done(Output::Bytes(rendered.html.into_bytes()), diagnostics));
    }
    if let Some(outcome) = effects {
        diagnostics.extend(receipt_problems(path, &outcome, true));
    }
    if target == CompileTarget::Hir {
        let mut json = serde_json::to_vec_pretty(&hir)?;
        json.push(b'\n');
        return Ok(done(Output::Bytes(json), diagnostics));
    }
    let basis = pipeline::workspace_basis([(name.as_str(), ContentHash::of(bytes))]);
    let resolved = pipeline::resolve(chosen, &name, &hir, &basis)
        .with_context(|| format!("resolve {path}"))?;
    drop(hir);
    let source_basis = pipeline::source_basis(&name, bytes);
    diagnostics.extend(
        resolved
            .diagnostics
            .iter()
            .map(|diagnostic| Problem::of_resolving(path, lines(), diagnostic)),
    );
    let graph = liminal_cir::into_debug_v1(resolved.graph, holder, source_basis);
    liminal_cir::check_debug_v1(&graph).map_err(|error| anyhow::anyhow!(error))?;
    Ok(done(Output::Graph(Box::new(graph)), diagnostics))
}

/// The HTML of `parsed`, a file of `dialect` named `name` whose text is
/// `source`, written in parts (see [`pipeline::html_by_parts`]), with what
/// was found in its embedded regions and what the page could not show as
/// it is meant, such as TeX that is not math, in order.
fn html_in_parts(
    registry: &Registry,
    dialect: &'static dyn Dialect,
    name: &str,
    source: &str,
    parsed: &dyn liminal_dialect::Parsed,
) -> Result<(String, Vec<Diagnostic>), pipeline::PipelineError> {
    let size = pipeline::PART_SIZE;
    let (rendered, mut found) =
        pipeline::html_by_parts(registry, dialect, name, source, parsed, size)?;
    found.extend(warnings(rendered.warnings));
    found.sort_by_key(|diagnostic| diagnostic.range.start);
    Ok((rendered.html, found))
}

/// What a page could not show as it is meant (see
/// [`liminal_dialect::html::Rendered::warnings`]), as diagnostics.
fn warnings(
    warnings: Vec<(std::ops::Range<usize>, Code, String)>,
) -> impl Iterator<Item = Diagnostic> {
    warnings
        .into_iter()
        .map(|(range, code, why)| Diagnostic::new(code, range, why))
}

#[cfg(test)]
mod tests {
    use liminal_dialect::{
        Diagnostic, EmbedLower, HirDocument, HirError, Parsed, SourceBasis, lower_tree,
    };

    use super::*;

    /// A dialect with no emitter, whose documents are empty.
    struct Mute;

    struct Nothing;

    impl liminal_dialect::SyntaxNode for Nothing {
        fn span(&self) -> std::ops::Range<usize> {
            0..0
        }
        fn children(&self) -> &[Self] {
            &[]
        }
        fn form(&self) -> liminal_dialect::Form<'_> {
            liminal_dialect::Form::Literal("")
        }
    }

    impl Parsed for Nothing {
        fn outline(&self) -> String {
            String::new()
        }
        fn diagnostics(&self) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn lower(
            &self,
            basis: SourceBasis,
            source_len: u64,
            embed: &EmbedLower<'_>,
        ) -> Result<HirDocument, HirError> {
            lower_tree::<Nothing>(&[], basis, source_len, embed)
        }
    }

    impl Dialect for Mute {
        fn id(&self) -> &'static str {
            "mute@1"
        }
        fn summary(&self) -> &'static str {
            "no emitter"
        }
        fn extensions(&self) -> &'static [&'static str] {
            &["mute"]
        }
        fn parse(&self, _source: &str) -> Box<dyn Parsed> {
            Box::new(Nothing)
        }
    }

    /// `path:line:column` of byte offset `at` of the source `lines` indexes.
    fn place(path: &Utf8Path, lines: &LineIndex, at: usize) -> String {
        let problem = Problem::new(Code::Parse, "x")
            .in_file(path)
            .at(at..at, lines);
        let shown = problem.to_string();
        shown[..shown.len() - ": error[L0102]: x".len()].to_owned()
    }

    #[test]
    fn places_count_lines_and_characters_from_one() {
        let source = "ab\n\u{e9}x\n\nend\rlast";
        let lines = LineIndex::new(source);
        let at = |offset| place(Utf8Path::new("a"), &lines, offset);
        assert_eq!(at(0), "a:1:1");
        assert_eq!(at(2), "a:1:3");
        assert_eq!(at(3), "a:2:1");
        assert_eq!(at(5), "a:2:2");
        assert_eq!(at(4), "a:2:1", "inside a character");
        assert_eq!(at(8), "a:4:1");
        assert_eq!(at(12), "a:5:1", "a lone \\r ends a line");
        assert_eq!(at(99), "a:5:5", "past the end");
        let lines = LineIndex::new("\u{feff}ab\nc");
        let at = |offset| place(Utf8Path::new("a"), &lines, offset);
        assert_eq!(at(3), "a:1:1", "a byte order mark is not a column");
        assert_eq!(at(4), "a:1:2");
        assert_eq!(at(0), "a:1:1", "inside the byte order mark");
        assert_eq!(at(6), "a:2:1");
    }

    #[test]
    fn a_dialect_without_an_emitter_has_no_canonical_form() {
        let mut registry = Registry::new();
        registry.register(&Mute);
        let error = canonical(
            &registry,
            Utf8Path::new("."),
            Utf8Path::new("a.mute"),
            &Mute,
            None,
            false,
        )
        .expect_err("refused");
        assert_eq!(
            error.to_string(),
            "mute@1 has no canonical form: it has no emitter"
        );
    }
}
