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
    /// The document converted to its own dialect through the graph, refused
    /// when the dialect has no emitter or the conversion would lose
    /// something.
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

/// Why `lim compile --to canonical` wrote nothing: reading the file
/// reported problems, so the text was not read exactly as written, or the
/// dialect's emitter cannot carry everything that was read. `lim` exits 2
/// for it, as for a conversion refused for loss.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoCanonicalForm {
    /// What the refusal says, one line each.
    pub lines: Vec<String>,
}

impl std::fmt::Display for NoCanonicalForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.lines.join("\n"))
    }
}

impl std::error::Error for NoCanonicalForm {}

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

/// Lines and columns of byte offsets in one source. A leading byte order
/// mark is not a column. A lookup goes on from the previous one when the
/// offset is not before it, so a run of lookups in source order, such as
/// sorted diagnostics or losses, reads the source once instead of once per
/// lookup.
pub(crate) struct Positions<'s> {
    source: &'s str,
    at: usize,
    line: usize,
    column: usize,
}

impl<'s> Positions<'s> {
    pub(crate) fn new(source: &'s str) -> Self {
        Self {
            source,
            at: liminal_dialect::text_start(source),
            line: 1,
            column: 1,
        }
    }

    /// The line and column, both from 1, of byte offset `at`. The column
    /// counts characters.
    pub(crate) fn of(&mut self, at: usize) -> (usize, usize) {
        let at = at
            .min(self.source.len())
            .max(liminal_dialect::text_start(self.source));
        if at < self.at {
            *self = Self::new(self.source);
        }
        for &byte in &self.source.as_bytes()[self.at..at] {
            if byte == b'\n' {
                self.line += 1;
                self.column = 1;
            } else if byte & 0xC0 != 0x80 {
                // Each byte that starts a character.
                self.column += 1;
            }
        }
        self.at = at;
        (self.line, self.column)
    }
}

pub(crate) fn describe(
    path: &Utf8Path,
    positions: &mut Positions<'_>,
    diagnostic: &Diagnostic,
) -> String {
    let (line, column) = positions.of(diagnostic.range.start);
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
/// extension, or else the fallback dialect.
pub(crate) fn choose_dialect(
    registry: &Registry,
    path: &Utf8Path,
    dialect: Option<&str>,
) -> Result<&'static dyn Dialect> {
    match dialect {
        Some(name) => dialect_named(registry, name),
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

/// HTML for one file, rendered from its graph with the receipts recorded
/// in it. The receipt counts come from `Results::new`, as `diagnostics`.
fn html(
    registry: &Registry,
    workspace: &Utf8Path,
    path: &Utf8Path,
    chosen: &'static dyn Dialect,
    source: &str,
    answered: Option<&Answered>,
    diagnostics: &mut Vec<String>,
) -> Result<String> {
    if let Some((requests, receipts)) = answered {
        let (_, outcome) = liminal_effect::Results::new(requests, receipts);
        report(path, outcome, diagnostics);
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

/// The file converted to its own dialect, through the graph. It is refused
/// when the dialect has no emitter, when reading the file reported any
/// problem (then the graph is not what the file says, and its canonical
/// form would not be faithful), or when the emitter cannot carry everything
/// in the graph. The last two are a [`NoCanonicalForm`].
fn canonical(
    registry: &Registry,
    workspace: &Utf8Path,
    path: &Utf8Path,
    chosen: &'static dyn Dialect,
    dialect: Option<&str>,
) -> Result<Compiled> {
    if chosen.emitter().is_none() {
        bail!("{} has no canonical form: it has no emitter", chosen.id());
    }
    let (converted, read) =
        crate::convert::convert_read(registry, workspace, path, chosen.id(), dialect, false)?;
    if !read.is_empty() {
        let mut lines = vec![format!(
            "{path}: no canonical form: it was not read exactly as written, \
             so its canonical form would not be faithful:"
        )];
        lines.extend(read);
        return Err(NoCanonicalForm { lines }.into());
    }
    if converted.refused {
        let mut lines = vec![format!(
            "{path}: no canonical form: {} cannot carry everything in it:",
            chosen.id()
        )];
        lines.extend(converted.losses);
        return Err(NoCanonicalForm { lines }.into());
    }
    Ok(Compiled {
        dialect: chosen.id(),
        output: converted.output,
        diagnostics: converted.diagnostics,
    })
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
    let source = crate::source::read(path)?;
    let source = source.as_str();
    let bytes = source.as_bytes();
    let parsed = chosen.parse(source);
    let mut diagnostics: Vec<String> = fallback_diagnostic(&registry, path, dialect, chosen)
        .into_iter()
        .collect();
    let mut positions = Positions::new(source);
    diagnostics.extend(
        parsed
            .diagnostics()
            .iter()
            .map(|diagnostic| describe(path, &mut positions, diagnostic)),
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
                source,
                answered.as_ref(),
                &mut diagnostics,
            )?;
            return Ok(done(html.into_bytes(), diagnostics));
        }
        CompileTarget::Tree => return Ok(done(parsed.outline().into_bytes(), diagnostics)),
        CompileTarget::Canonical => return canonical(&registry, workspace, path, chosen, dialect),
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
    let basis = pipeline::workspace_basis([(name.as_str(), ContentHash::of(bytes))]);
    let resolved = pipeline::resolve(chosen, &name, &hir, &basis)
        .with_context(|| format!("resolve {path}"))?;
    let source_basis = pipeline::source_basis(&name, bytes);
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

    #[test]
    fn positions_count_lines_and_characters_in_any_order() {
        let source = "ab\n\u{e9}x\n\nend";
        let mut positions = Positions::new(source);
        assert_eq!(positions.of(0), (1, 1));
        assert_eq!(positions.of(2), (1, 3));
        assert_eq!(positions.of(3), (2, 1));
        assert_eq!(positions.of(5), (2, 2));
        assert_eq!(positions.of(4), (2, 2), "inside a character");
        assert_eq!(positions.of(1), (1, 2), "backwards");
        assert_eq!(positions.of(8), (4, 1));
        assert_eq!(positions.of(99), (4, 4), "past the end");
        let mut positions = Positions::new("\u{feff}ab\nc");
        assert_eq!(positions.of(3), (1, 1), "a byte order mark is not a column");
        assert_eq!(positions.of(4), (1, 2));
        assert_eq!(positions.of(0), (1, 1), "inside the byte order mark");
        assert_eq!(positions.of(6), (2, 1));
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
        )
        .expect_err("refused");
        assert_eq!(
            error.to_string(),
            "mute@1 has no canonical form: it has no emitter"
        );
    }
}
