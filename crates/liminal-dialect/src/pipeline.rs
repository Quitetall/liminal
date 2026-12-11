//! The one path from source text to graph and HTML that every caller takes:
//! `lim compile`, `lim convert`, `lim build` and the dialects' tests.
//!
//! Everything here is deterministic. A source's identity comes from its
//! root-relative name, worked out without touching the file system, and a
//! workspace basis's transaction id is derived from the names and hashes of
//! its files.

use std::collections::BTreeMap;

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cir::view::{GraphView, ViewError};
use liminal_cir::{ResolveError, ResolveOptions, ResolvedGraph};
use liminal_effect::{Attached, Receipt, Request};
use liminal_hir::{HirDocument, HirError, HirValue, SourceBasis, reserved};
use liminal_id::{ContentHash, JurisdictionKey, PathId, SourceId, TransactionId};
use liminal_revision::{BasisComponent, BasisPerspective, WorkspaceBasis};
use uuid::Uuid;

use crate::html::{Links, Rendered, render_document};
use crate::{Diagnostic, Dialect, Parsed, Registry};

/// A path split into an optional prefix (`/` or a drive such as `C:`) and
/// its components, with `.` dropped and `name/..` folded. A Windows
/// verbatim or device prefix (`\\?\`, `\\.\`, as `canonicalize` gives) is
/// dropped, so `\\?\C:\w` and `C:\w` name the same place; `\\?\UNC\`
/// becomes `//`. Drive letters are upper-cased.
fn normalize(path: &str) -> (String, Vec<String>) {
    let mut path = path.replace('\\', "/");
    if let Some(rest) = path
        .strip_prefix("//?/")
        .or_else(|| path.strip_prefix("//./"))
    {
        path = match rest.strip_prefix("UNC/") {
            Some(unc) => format!("//{unc}"),
            None => rest.to_owned(),
        };
    }
    let (prefix, rest) = if let Some(rest) = path.strip_prefix('/') {
        ("/".to_owned(), rest.to_owned())
    } else if path.len() >= 2
        && path.as_bytes()[1] == b':'
        && path.as_bytes()[0].is_ascii_alphabetic()
    {
        let rest = path[2..].trim_start_matches('/').to_owned();
        (format!("{}/", path[..2].to_ascii_uppercase()), rest)
    } else {
        (String::new(), path.clone())
    };
    let mut parts: Vec<String> = Vec::new();
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| last != "..") {
                    parts.pop();
                } else if prefix.is_empty() {
                    parts.push("..".to_owned());
                }
            }
            other => parts.push(other.to_owned()),
        }
    }
    (prefix, parts)
}

fn is_absolute(path: &str) -> bool {
    let path = path.replace('\\', "/");
    path.starts_with('/')
        || (path.len() >= 2
            && path.as_bytes()[1] == b':'
            && path.as_bytes()[0].is_ascii_alphabetic())
}

fn absolute(path: &Utf8Path, cwd: Option<&Utf8Path>) -> String {
    match cwd {
        Some(cwd) if !is_absolute(path.as_str()) => format!("{cwd}/{path}"),
        _ => path.as_str().to_owned(),
    }
}

/// The name of the source at `path` in the workspace rooted at `root`:
/// `/`-separated and relative to `root` when `path` is under it. Worked out
/// lexically: `\` becomes `/`, relative paths are joined to the current
/// directory, `.` is dropped and `name/..` folded. Symbolic links are never
/// resolved, so the same spelling gives the same name on every machine.
#[must_use]
pub fn source_name(root: &Utf8Path, path: &Utf8Path) -> String {
    let cwd = std::env::current_dir()
        .ok()
        .and_then(|cwd| Utf8PathBuf::from_path_buf(cwd).ok());
    let (root_prefix, root_parts) = normalize(&absolute(root, cwd.as_deref()));
    let (prefix, parts) = normalize(&absolute(path, cwd.as_deref()));
    if root_prefix == prefix && parts.len() > root_parts.len() && parts.starts_with(&root_parts) {
        return parts[root_parts.len()..].join("/");
    }
    format!("{prefix}{}", parts.join("/"))
}

/// The basis of a source with this name and these bytes.
#[must_use]
pub fn source_basis(name: &str, bytes: &[u8]) -> SourceBasis {
    SourceBasis {
        source: SourceId::from_name(name),
        content_hash: ContentHash::of(bytes),
    }
}

/// The workspace basis of a set of files, given by name and content hash.
/// Its transaction id is UUIDv5 over the sorted names and hashes, so the
/// same files always give the same basis.
pub fn workspace_basis<'a>(
    files: impl IntoIterator<Item = (&'a str, ContentHash)>,
) -> WorkspaceBasis {
    let mut files: Vec<(&str, ContentHash)> = files.into_iter().collect();
    files.sort_by(|a, b| (a.0, a.1.0).cmp(&(b.0, b.1.0)));
    files.dedup();
    let mut bytes = Vec::from(&b"liminal:basis:v1\0"[..]);
    let mut components = BTreeMap::new();
    for (name, hash) in files {
        bytes.extend_from_slice(name.as_bytes());
        bytes.push(0);
        bytes.extend_from_slice(hash.to_hex().as_bytes());
        bytes.push(0);
        let path = PathId(name.into());
        components.insert(
            JurisdictionKey::Path(path.clone()),
            BasisComponent::FileContent { path, hash },
        );
    }
    WorkspaceBasis {
        transaction: TransactionId::from_uuid(Uuid::new_v5(&Uuid::NAMESPACE_URL, &bytes)),
        perspective: BasisPerspective::DurableOnly,
        components,
    }
}

/// A source parsed and lowered to Human IR.
pub struct Lowered {
    /// The parsed document.
    pub parsed: Box<dyn Parsed>,
    /// Its Human IR.
    pub hir: HirDocument,
    /// Problems found while parsing, in source order: the dialect's own
    /// and those the dialects of its embedded regions found there, at host
    /// ranges. `parsed.diagnostics()` gives the dialect's own alone.
    pub diagnostics: Vec<Diagnostic>,
    /// What was done with the receipts, if receipts were given.
    pub effects: Option<Attached>,
}

impl std::fmt::Debug for Lowered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lowered")
            .field("hir", &self.hir)
            .field("diagnostics", &self.diagnostics)
            .field("effects", &self.effects)
            .finish_non_exhaustive()
    }
}

/// Why the pipeline stopped.
#[derive(Debug, thiserror::Error)]
pub enum PipelineError {
    /// Lowering to Human IR failed.
    #[error(transparent)]
    Lower(HirError),
    /// Resolving the Human IR to a graph failed.
    #[error(transparent)]
    Resolve(ResolveError),
    /// The graph could not be viewed.
    #[error(transparent)]
    View(ViewError),
}

/// Parse `text` with `dialect` and lower it to Human IR, with regions in
/// other dialects lowered by the dialects of `registry`. `name` is the
/// source's name (see [`source_name`]). With `receipts`, the results of the
/// given requests are recorded in the Human IR.
pub fn lower(
    registry: &Registry,
    dialect: &'static dyn Dialect,
    name: &str,
    text: &str,
    receipts: Option<(&[Request], &[Receipt])>,
) -> Result<Lowered, HirError> {
    lower_parsed(registry, dialect.parse(text), name, text, receipts)
}

/// As [`lower`], for `text` already parsed as `parsed`.
pub fn lower_parsed(
    registry: &Registry,
    parsed: Box<dyn Parsed>,
    name: &str,
    text: &str,
    receipts: Option<(&[Request], &[Receipt])>,
) -> Result<Lowered, HirError> {
    let basis = source_basis(name, text.as_bytes());
    let (mut hir, embedded) = registry.lower_document(&*parsed, basis, text.len() as u64)?;
    let diagnostics = crate::in_source_order(parsed.diagnostics(), embedded);
    let effects =
        receipts.map(|(requests, receipts)| liminal_effect::attach(&mut hir, requests, receipts));
    Ok(Lowered {
        parsed,
        hir,
        diagnostics,
        effects,
    })
}

/// Resolve Human IR to a graph at `basis`. The document node records the
/// dialect (`liminal.dialect`) and the source's name (`liminal.path`).
pub fn resolve(
    dialect: &dyn Dialect,
    name: &str,
    hir: &HirDocument,
    basis: &WorkspaceBasis,
) -> Result<ResolvedGraph, ResolveError> {
    let options = ResolveOptions {
        document_attributes: BTreeMap::from([
            (
                reserved::DIALECT.to_owned(),
                HirValue::String(dialect.id().to_owned()),
            ),
            (reserved::PATH.to_owned(), HirValue::String(name.to_owned())),
        ]),
    };
    liminal_cir::resolve_with(hir, basis, &options)
}

/// One source straight to its graph, at a basis of that source alone.
pub fn graph(
    registry: &Registry,
    dialect: &'static dyn Dialect,
    name: &str,
    text: &str,
) -> Result<ResolvedGraph, PipelineError> {
    let lowered = lower(registry, dialect, name, text, None).map_err(PipelineError::Lower)?;
    let basis = workspace_basis([(name, ContentHash::of(text.as_bytes()))]);
    resolve(dialect, name, &lowered.hir, &basis).map_err(PipelineError::Resolve)
}

/// One source straight to HTML through its graph, with link destinations
/// as written.
pub fn html(
    registry: &Registry,
    dialect: &'static dyn Dialect,
    name: &str,
    text: &str,
) -> Result<Rendered, PipelineError> {
    html_with(registry, dialect, name, text, None)
}

/// As [`html`], and with `receipts` the results of the given requests are
/// recorded in the graph first (see [`lower`]), so the HTML shows them.
pub fn html_with(
    registry: &Registry,
    dialect: &'static dyn Dialect,
    name: &str,
    text: &str,
    receipts: Option<(&[Request], &[Receipt])>,
) -> Result<Rendered, PipelineError> {
    let Lowered { parsed, hir, .. } =
        lower(registry, dialect, name, text, receipts).map_err(PipelineError::Lower)?;
    drop(parsed);
    html_of(registry, dialect, name, text, hir)
}

/// HTML for `hir`, the Human IR of the source `text` called `name`, through
/// its graph, with link destinations as written. The Human IR is dropped
/// once the graph is made.
pub fn html_of(
    registry: &Registry,
    dialect: &'static dyn Dialect,
    name: &str,
    text: &str,
    hir: HirDocument,
) -> Result<Rendered, PipelineError> {
    let basis = workspace_basis([(name, ContentHash::of(text.as_bytes()))]);
    let resolved = resolve(dialect, name, &hir, &basis).map_err(PipelineError::Resolve)?;
    drop(hir);
    let view = GraphView::new(&resolved.graph).map_err(PipelineError::View)?;
    let rendered = view.documents().next().map_or_else(
        || crate::html::Page::new(registry, Links::Verbatim).finish(),
        |document| render_document(registry, document, Links::Verbatim),
    );
    Ok(rendered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_lexical_and_root_relative() {
        let name = |root: &str, path: &str| source_name(Utf8Path::new(root), Utf8Path::new(path));
        assert_eq!(name(".", "examples/a.md"), "examples/a.md");
        assert_eq!(name(".", "./examples/a.md"), "examples/a.md");
        assert_eq!(name(".", "examples/./x/../a.md"), "examples/a.md");
        assert_eq!(name("/w", "/w/notes/a.md"), "notes/a.md");
        assert_eq!(name("/w/", "/w/./notes//a.md"), "notes/a.md");
        assert_eq!(name("/w", "/other/a.md"), "/other/a.md");
        assert_eq!(name("/w", "/w/../w/a.md"), "a.md");
        assert_eq!(name("C:\\w", "C:\\w\\notes\\a.md"), "notes/a.md");
        assert_eq!(name("C:\\w", "\\\\?\\C:\\w\\notes\\a.md"), "notes/a.md");
        assert_eq!(name("\\\\?\\C:\\w", "c:\\w\\notes\\a.md"), "notes/a.md");
        assert_eq!(name("C:\\w", "\\\\?\\D:\\a.md"), "D:/a.md");
        assert_eq!(
            name("\\\\server\\share", "\\\\?\\UNC\\server\\share\\a.md"),
            "a.md"
        );
        let cwd = std::env::current_dir().unwrap();
        let absolute = Utf8PathBuf::from_path_buf(cwd)
            .unwrap()
            .join("examples/a.md");
        assert_eq!(name(".", absolute.as_str()), "examples/a.md");
    }

    #[test]
    fn the_basis_depends_only_on_names_and_hashes() {
        let a = ContentHash::of(b"a");
        let b = ContentHash::of(b"b");
        let one = workspace_basis([("x.md", a), ("y.md", b)]);
        let two = workspace_basis([("y.md", b), ("x.md", a)]);
        assert_eq!(one, two);
        let three = workspace_basis([("x.md", b), ("y.md", a)]);
        assert_ne!(one.transaction, three.transaction);
        assert_eq!(one.components.len(), 2);
    }
}
