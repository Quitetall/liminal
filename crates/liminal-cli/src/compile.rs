//! `lim compile`: one file through its dialect (bytes → tree → Human IR →
//! graph) to a chosen output.

use std::collections::BTreeMap;
use std::fs;

use anyhow::{Context, Result, bail};
use camino::Utf8Path;
use liminal_dialect::{Diagnostic, Dialect, Registry};
use liminal_id::{ContentHash, JurisdictionKey, PathId, SourceId, TransactionId};
use liminal_revision::{BasisComponent, BasisPerspective, WorkspaceBasis};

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
    registry
}

fn describe(path: &Utf8Path, source: &str, diagnostic: &Diagnostic) -> String {
    let at = diagnostic.range.start.min(source.len());
    let before = &source.as_bytes()[..at];
    let line = before.iter().filter(|&&b| b == b'\n').count() + 1;
    let line_start = before.iter().rposition(|&b| b == b'\n').map_or(0, |n| n + 1);
    let column = String::from_utf8_lossy(&before[line_start..]).chars().count() + 1;
    format!("{path}:{line}:{column}: {}", diagnostic.message)
}

/// Count the receipts that could not be used as diagnostics.
fn report(path: &Utf8Path, outcome: liminal_effect::Attached, diagnostics: &mut Vec<String>) {
    for (count, what) in [
        (outcome.missing, "requests with no receipt yet"),
        (outcome.failed, "receipts that report a failure"),
        (outcome.stale, "receipts for work this file no longer asks for"),
    ] {
        if count > 0 {
            diagnostics.push(format!("{path}: {what}: {count}"));
        }
    }
}

/// The dialect named by `dialect`, or else the one that claims the file's
/// extension.
pub(crate) fn choose_dialect(
    registry: &Registry,
    path: &Utf8Path,
    dialect: Option<&str>,
) -> Result<&'static dyn Dialect> {
    match dialect {
        Some(id) => registry
            .by_id(id)
            .with_context(|| format!("no dialect is called {id:?}; see `lim dialects`")),
        None => registry.for_file_name(path.as_str()).with_context(|| {
            format!("no dialect claims {path}; name one with --dialect (see `lim dialects`)")
        }),
    }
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
    let registry = dialects();
    let chosen = choose_dialect(&registry, path, dialect)?;
    let bytes = fs::read(path).with_context(|| format!("read {path}"))?;
    let source =
        std::str::from_utf8(&bytes).with_context(|| format!("{path}: source must be UTF-8"))?;
    let parsed = chosen.parse(source);
    let diagnostics: Vec<String> = parsed
        .diagnostics()
        .iter()
        .map(|diagnostic| describe(path, source, diagnostic))
        .collect();
    let mut diagnostics = diagnostics;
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
            let results = match &answered {
                Some((requests, receipts)) => {
                    let (results, outcome) = liminal_effect::Results::new(requests, receipts);
                    report(path, outcome, &mut diagnostics);
                    results
                }
                None => liminal_effect::Results::none(),
            };
            let html = parsed.html(&|name, text| registry.embed(name, text, &results), &results);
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
    let name = path.as_str().trim_start_matches("./").to_owned();
    let path_id = PathId(name.clone().into());
    let holder = JurisdictionKey::Path(path_id.clone());
    let source_basis = liminal_source::SourceBasis {
        source: SourceId::from_name(&name),
        content_hash: ContentHash::of(&bytes),
    };
    let hir = parsed
        .lower(source_basis.clone(), bytes.len() as u64, &|name, text, basis| {
            registry.lower_embedded(name, text, basis)
        })
        .with_context(|| format!("lower {path}"))?;
    let mut hir = hir;
    if let Some((requests, receipts)) = &answered {
        let outcome = liminal_effect::attach(&mut hir, requests, receipts);
        report(path, outcome, &mut diagnostics);
    }
    if target == CompileTarget::Hir {
        let mut json = serde_json::to_vec_pretty(&hir)?;
        json.push(b'\n');
        return Ok(done(json, diagnostics));
    }
    let basis = WorkspaceBasis {
        transaction: TransactionId::new(),
        perspective: BasisPerspective::DurableOnly,
        components: BTreeMap::from([(
            holder.clone(),
            BasisComponent::FileContent {
                path: path_id,
                hash: source_basis.content_hash,
            },
        )]),
    };
    let resolved = liminal_cir::resolve(&hir, &basis).with_context(|| format!("resolve {path}"))?;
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
