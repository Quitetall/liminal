//! `lim compile`: one file through its dialect (bytes → tree → Human IR →
//! graph) to a chosen output.

use std::fs;

use anyhow::{Context, Result, bail};
use camino::Utf8Path;
use liminal_dialect::{Diagnostic, Dialect, Registry, pipeline};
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
    /// The document rewritten in its own dialect's canonical form.
    Canonical,
}

/// The result of compiling one file.
#[derive(Debug)]
pub struct Compiled {
    /// The id of the dialect that read the file.
    pub dialect: &'static str,
    /// The requested output.
    pub output: Vec<u8>,
    /// Problems the dialect found, as `path:line:column: message`.
    pub diagnostics: Vec<String>,
}

/// Every dialect `lim` knows.
#[must_use]
pub fn dialects() -> Registry {
    let mut registry = Registry::new();
    registry.register(&liminal_commonmark::CommonMark);
    registry.register(&liminal_chess::Pgn);
    registry.register(&liminal_chess::Fen);
    registry.register(&liminal_plaintext::Text);
    registry.register(&liminal_org::Org);
    registry.register(&liminal_data::Json);
    registry.register(&liminal_data::Csv);
    registry.set_fallback(&liminal_plaintext::Text);
    registry
}

/// The line and column, both from 1, of byte offset `at` in `source`. The
/// column counts characters.
#[allow(clippy::naive_bytecount)]
pub(crate) fn position(source: &str, at: usize) -> (usize, usize) {
    let at = at.min(source.len());
    let before = &source.as_bytes()[..at];
    let line = before.iter().filter(|&&b| b == b'\n').count() + 1;
    let line_start = before
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |n| n + 1);
    let column = String::from_utf8_lossy(&before[line_start..])
        .chars()
        .count()
        + 1;
    (line, column)
}

pub(crate) fn describe(path: &Utf8Path, source: &str, diagnostic: &Diagnostic) -> String {
    let (line, column) = position(source, diagnostic.range.start);
    format!("{path}:{line}:{column}: {}", diagnostic.message)
}

/// Count the receipts that could not be used as diagnostics.
fn report(path: &Utf8Path, outcome: liminal_effect::Attached, diagnostics: &mut Vec<String>) {
    for (count, what) in [
        (outcome.missing, "requests with no receipt yet"),
        (outcome.failed, "receipts that report a failure"),
        (
            outcome.stale,
            "receipts for work this file no longer asks for",
        ),
    ] {
        if count > 0 {
            diagnostics.push(format!("{path}: {what}: {count}"));
        }
    }
}

/// The dialect named by `dialect`, or else the one that claims the file's
/// extension, or else the fallback dialect.
pub(crate) fn choose_dialect(
    registry: &Registry,
    path: &Utf8Path,
    dialect: Option<&str>,
) -> Result<&'static dyn Dialect> {
    match dialect {
        Some(id) => registry
            .by_id(id)
            .with_context(|| format!("no dialect is called {id:?}; see `lim dialects`")),
        None => registry
            .for_file_name_or_fallback(path.as_str())
            .map(|(dialect, _)| dialect)
            .with_context(|| {
                format!("no dialect claims {path}; name one with --dialect (see `lim dialects`)")
            }),
    }
}

/// The diagnostic for a file read by the fallback dialect, if it was.
pub(crate) fn fallback_diagnostic(
    registry: &Registry,
    path: &Utf8Path,
    dialect: Option<&str>,
    chosen: &dyn Dialect,
) -> Option<String> {
    let fell_back = dialect.is_none() && registry.for_file_name(path.as_str()).is_none();
    fell_back.then(|| {
        format!(
            "{path}: no dialect claims this file; read as {}",
            chosen.id()
        )
    })
}

/// The receipts that answer the work a file asks for now: its requests and
/// the receipts read from the receipts file.
type Answered = (Vec<liminal_effect::Request>, Vec<liminal_effect::Receipt>);

/// HTML for one file. A dialect with a schema renders from the graph, with
/// the receipts recorded in it. A dialect without one still renders from
/// its syntax tree. Either way the receipt counts come from
/// `Results::new`, as `diagnostics`.
#[allow(clippy::too_many_arguments)]
fn html(
    registry: &Registry,
    workspace: &Utf8Path,
    path: &Utf8Path,
    chosen: &'static dyn Dialect,
    parsed: &dyn liminal_dialect::Parsed,
    source: &str,
    answered: Option<&Answered>,
    diagnostics: &mut Vec<String>,
) -> Result<String> {
    let results = match answered {
        Some((requests, receipts)) => {
            let (results, outcome) = liminal_effect::Results::new(requests, receipts);
            report(path, outcome, diagnostics);
            results
        }
        None => liminal_effect::Results::none(),
    };
    if chosen.schemas().is_empty() {
        return Ok(parsed.html(&|name, text| registry.embed(name, text, &results), &results));
    }
    let name = pipeline::source_name(workspace, path);
    let rendered = pipeline::html_with(
        registry,
        chosen,
        &name,
        source,
        answered.map(|(requests, receipts)| (requests.as_slice(), receipts.as_slice())),
    )
    .with_context(|| format!("render {path}"))?;
    Ok(rendered.html)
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
    let registry = dialects();
    let chosen = choose_dialect(&registry, path, dialect)?;
    let bytes = fs::read(path).with_context(|| format!("read {path}"))?;
    let source =
        std::str::from_utf8(&bytes).with_context(|| format!("{path}: source must be UTF-8"))?;
    let parsed = chosen.parse(source);
    let mut diagnostics: Vec<String> = fallback_diagnostic(&registry, path, dialect, chosen)
        .into_iter()
        .collect();
    diagnostics.extend(
        parsed
            .diagnostics()
            .iter()
            .map(|diagnostic| describe(path, source, diagnostic)),
    );
    // The receipts that answer the work this file asks for now.
    let answered = match receipts {
        None => None,
        Some(receipts_path) => {
            let text = fs::read_to_string(receipts_path)
                .with_context(|| format!("read {receipts_path}"))?;
            let receipts: liminal_effect::Receipts =
                serde_json::from_str(&text).with_context(|| format!("parse {receipts_path}"))?;
            let mut seen = std::collections::HashSet::new();
            let requests: Vec<_> = parsed
                .requests(&|name, text| registry.requests_embedded(name, text))
                .into_iter()
                .filter(|request| seen.insert(request.id.clone()))
                .collect();
            Some((requests, receipts.receipts))
        }
    };
    let dialect_id = chosen.id();
    let done = |output: Vec<u8>, diagnostics: Vec<String>| Compiled {
        dialect: dialect_id,
        output,
        diagnostics,
    };
    match target {
        CompileTarget::Html => {
            let html = html(
                &registry,
                workspace,
                path,
                chosen,
                parsed.as_ref(),
                source,
                answered.as_ref(),
                &mut diagnostics,
            )?;
            return Ok(done(html.into_bytes(), diagnostics));
        }
        CompileTarget::Tree => return Ok(done(parsed.outline().into_bytes(), diagnostics)),
        CompileTarget::Canonical => {
            let Some(text) = parsed.canonical() else {
                bail!("{} has no canonical form yet", chosen.id());
            };
            return Ok(done(text.into_bytes(), diagnostics));
        }
        CompileTarget::Hir | CompileTarget::Graph => {}
    }
    let name = pipeline::source_name(workspace, path);
    let holder = JurisdictionKey::Path(PathId(name.clone().into()));
    let lowered = pipeline::lower(
        &registry,
        chosen,
        &name,
        source,
        answered
            .as_ref()
            .map(|(requests, receipts)| (requests.as_slice(), receipts.as_slice())),
    )
    .with_context(|| format!("lower {path}"))?;
    if let Some(outcome) = lowered.effects {
        report(path, outcome, &mut diagnostics);
    }
    let hir = lowered.hir;
    if target == CompileTarget::Hir {
        let mut json = serde_json::to_vec_pretty(&hir)?;
        json.push(b'\n');
        return Ok(done(json, diagnostics));
    }
    let basis = pipeline::workspace_basis([(name.as_str(), ContentHash::of(&bytes))]);
    let resolved = pipeline::resolve(chosen, &name, &hir, &basis)
        .with_context(|| format!("resolve {path}"))?;
    let source_basis = pipeline::source_basis(&name, &bytes);
    let graph = liminal_cir::to_debug_v1(&resolved.graph, holder, source_basis);
    let json = liminal_cir::serialize_debug_v1(&graph).map_err(|error| anyhow::anyhow!(error))?;
    diagnostics.extend(
        resolved
            .diagnostics
            .iter()
            .map(|diagnostic| format!("{path}: {}", diagnostic.message)),
    );
    Ok(done(json, diagnostics))
}
