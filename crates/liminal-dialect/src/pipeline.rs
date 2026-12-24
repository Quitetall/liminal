//! The one path from source text to graph and HTML that every caller takes:
//! `lim compile`, `lim convert`, `lim build` and the dialects' tests.
//!
//! Everything here is deterministic. A source's identity comes from its
//! root-relative name, worked out without touching the file system, and a
//! workspace basis's transaction id is derived from the names and hashes of
//! its files.

use std::collections::BTreeMap;

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cir::view::{GraphView, NodeRef, ViewError};
use liminal_cir::{ResolveError, ResolveOptions, ResolvedGraph};
use liminal_effect::{Attached, Receipt, Request};
use liminal_hir::{HirDocument, HirError, HirValue, SourceBasis, reserved};
use liminal_id::{ContentHash, JurisdictionKey, PathId, SourceId, TransactionId};
use liminal_revision::{BasisComponent, BasisPerspective, WorkspaceBasis};
use uuid::Uuid;

use crate::html::{HtmlBackend, Links, Page, Pieces, Rendered, render_document};
use crate::{Diagnostic, Dialect, Parsed, Part, Registry};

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
        transaction: TransactionId::from_uuid(liminal_id::uuid_v5(&Uuid::NAMESPACE_URL, &bytes)),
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

/// As [`lower_parsed`], for a file read only for its diagnostics: its Human
/// IR is the document alone, with none of its content (see
/// [`crate::lower_nothing`]). The diagnostics are the dialect's own:
/// regions in other dialects are not lowered, so it is for a dialect that
/// embeds none, and it answers no request.
///
/// # Errors
///
/// As [`lower_parsed`].
pub fn lower_bare(parsed: Box<dyn Parsed>, name: &str, text: &str) -> Result<Lowered, HirError> {
    let basis = source_basis(name, text.as_bytes());
    let hir = crate::lower_nothing(&basis, text.len() as u64)?;
    let diagnostics = crate::in_source_order(parsed.diagnostics(), Vec::new());
    Ok(Lowered {
        parsed,
        hir,
        diagnostics,
        effects: None,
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
        || Page::new(registry, Links::Verbatim).finish(),
        |document| render_document(registry, document, Links::Verbatim),
    );
    Ok(rendered)
}

/// How many source bytes a part of a document spans, about, when it is
/// rendered or written in parts: enough that setting up a graph for each
/// costs little.
pub const PART_SIZE: usize = 32 << 10;

/// The graphs of the parts of one source, made one at a time.
pub struct Parts<'a> {
    registry: &'a Registry,
    dialect: &'static dyn Dialect,
    name: &'a str,
    parsed: &'a dyn Parsed,
    source_len: u64,
    source_basis: SourceBasis,
    basis: WorkspaceBasis,
}

impl std::fmt::Debug for Parts<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Parts")
            .field("dialect", &self.dialect.id())
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl<'a> Parts<'a> {
    /// For `text`, the source called `name`, parsed as `parsed` by
    /// `dialect`.
    #[must_use]
    pub fn new(
        registry: &'a Registry,
        dialect: &'static dyn Dialect,
        name: &'a str,
        text: &str,
        parsed: &'a dyn Parsed,
    ) -> Self {
        let source_basis = source_basis(name, text.as_bytes());
        Self {
            registry,
            dialect,
            name,
            parsed,
            source_len: text.len() as u64,
            basis: workspace_basis([(name, source_basis.content_hash)]),
            source_basis,
        }
    }

    /// Lower one part. Returns its Human IR and what the dialects of its
    /// embedded regions found.
    pub fn lower(&self, part: &Part) -> Result<(HirDocument, Vec<Diagnostic>), HirError> {
        self.registry.lower_part(
            self.parsed,
            part,
            self.source_basis.clone(),
            self.source_len,
        )
    }

    /// Resolve one part to its graph. Returns it and what the dialects of
    /// its embedded regions found.
    pub fn graph(&self, part: &Part) -> Result<(ResolvedGraph, Vec<Diagnostic>), PipelineError> {
        let (hir, embedded) = self.lower(part).map_err(PipelineError::Lower)?;
        let resolved =
            resolve(self.dialect, self.name, &hir, &self.basis).map_err(PipelineError::Resolve)?;
        Ok((resolved, embedded))
    }
}

/// As [`html`], for `text` already parsed as `parsed`, with the graph made
/// and rendered one part of about `size` source bytes at a time. Only one
/// part's Human IR and graph are in memory at once, beside the syntax tree
/// and the HTML. Returns the HTML, the same as [`html`]'s, and, in source
/// order, what the dialects of embedded regions found and each element
/// whose author's id ([`crate::author::ID`]) another element is given too.
///
/// A long node at the top of the document, such as a CSV file's table, is
/// split when its backend can write it from pieces (see
/// [`HtmlBackend::pieces`]).
pub fn html_by_parts(
    registry: &Registry,
    dialect: &'static dyn Dialect,
    name: &str,
    text: &str,
    parsed: &dyn Parsed,
    size: usize,
) -> Result<(Rendered, Vec<Diagnostic>), PipelineError> {
    let source = Parts::new(registry, dialect, name, text, parsed);
    let backend = registry.primary_schema(dialect).map(|schema| schema.html);
    let mut page = Page::new(registry, Links::Verbatim);
    let mut diagnostics = Vec::new();
    let mut ids = Vec::new();
    let parts = parsed.parts(size);
    let mut at = 0;
    while let Some(part) = parts.get(at) {
        // The parts of one split node go together.
        let mut group = &parts[at..=at];
        if part.children.is_some() {
            let rest = &parts[at..];
            let length = rest.iter().take_while(|p| p.roots == part.roots).count();
            group = &rest[..length];
        }
        let found = match backend {
            Some(backend) if group.len() > 1 => {
                in_pieces(&source, backend, group, at == 0, &mut page, &mut ids)?
            }
            _ => None,
        };
        if let Some(found) = found {
            diagnostics.extend(found);
        } else {
            let whole = Part {
                roots: part.roots.clone(),
                children: None,
            };
            let (resolved, embedded) = source.graph(&whole)?;
            diagnostics.extend(embedded);
            let view = GraphView::new(&resolved.graph).map_err(PipelineError::View)?;
            if let Some(document) = view.documents().next() {
                let nodes = page.content_children(document);
                author_ids(&page, &nodes, &mut ids);
                match backend {
                    Some(backend) if at == 0 => backend.region(&nodes, &mut page),
                    Some(backend) => backend.more(&nodes, &mut page),
                    None => nodes.into_iter().for_each(|node| page.node(node)),
                }
            }
        }
        at += group.len();
    }
    diagnostics.extend(duplicate_ids(&ids));
    diagnostics.sort_by_key(|diagnostic| diagnostic.range.start);
    Ok((page.finish(), diagnostics))
}

/// Add the author's ids given to `nodes` and the content below them to
/// `ids`, each with where its node starts in the source.
fn author_ids(page: &Page<'_>, nodes: &[NodeRef<'_>], ids: &mut Vec<(usize, String)>) {
    let mut stack = nodes.to_vec();
    while let Some(node) = stack.pop() {
        author_id(node, ids);
        stack.extend(page.content_children(node));
    }
}

/// Add the author's id given to `node` itself, if it has one, to `ids`.
fn author_id(node: NodeRef<'_>, ids: &mut Vec<(usize, String)>) {
    if let Some(id) = node.str_attr(crate::author::ID)
        && !id.is_empty()
    {
        let at = node
            .provenance()
            .map_or(0, |p| usize::try_from(p.range.start).unwrap_or(usize::MAX));
        ids.push((at, id.to_owned()));
    }
}

/// A diagnostic at each element whose id another element is given too.
fn duplicate_ids(ids: &[(usize, String)]) -> Vec<Diagnostic> {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, id) in ids {
        *count.entry(id.as_str()).or_default() += 1;
    }
    let mut found: Vec<Diagnostic> = ids
        .iter()
        .filter(|(_, id)| count[id.as_str()] > 1)
        .map(|(at, id)| {
            Diagnostic::new(
                crate::Code::DuplicateId,
                *at..*at,
                format!(
                    "id #{} is given to more than one element",
                    crate::html::shown_id(id)
                ),
            )
        })
        .collect();
    found.sort_by_key(|diagnostic| diagnostic.range.start);
    found
}

/// Render one top-level node from `pieces`, the parts it is split into.
/// Returns what its embedded regions' dialects found, or `None`, with
/// nothing written, if `backend` cannot write the node from pieces.
fn in_pieces(
    source: &Parts<'_>,
    backend: &dyn HtmlBackend,
    pieces: &[Part],
    first: bool,
    page: &mut Page<'_>,
    ids: &mut Vec<(usize, String)>,
) -> Result<Option<Vec<Diagnostic>>, PipelineError> {
    let mut writer: Option<Box<dyn Pieces>> = None;
    loop {
        let mut diagnostics = Vec::new();
        let mut found = Vec::new();
        let mut stands = true;
        for (index, piece) in pieces.iter().enumerate() {
            let (resolved, embedded) = source.graph(piece)?;
            diagnostics.extend(embedded);
            let view = GraphView::new(&resolved.graph).map_err(PipelineError::View)?;
            let Some(node) = view
                .documents()
                .next()
                .and_then(|document| page.content_children(document).into_iter().next())
            else {
                return Ok(None);
            };
            let writer = match &mut writer {
                Some(writer) => writer,
                unset => {
                    let Some(new) = backend.pieces(node) else {
                        return Ok(None);
                    };
                    if first {
                        backend.region(&[], page);
                    }
                    unset.insert(new)
                }
            };
            // Each piece holds the node itself with some of its children.
            if index == 0 {
                author_id(node, &mut found);
            }
            author_ids(page, &page.content_children(node), &mut found);
            stands = writer.piece(node, page);
            if !stands {
                break;
            }
        }
        let Some(writer) = &mut writer else {
            return Ok(None);
        };
        if stands && writer.finish(page) {
            ids.extend(found);
            return Ok(Some(diagnostics));
        }
    }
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
