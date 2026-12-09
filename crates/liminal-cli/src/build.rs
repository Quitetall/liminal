//! `lim build`: every file of a directory through its dialect into one
//! graph, written out as a site of linked HTML pages.
//!
//! The steps, in order:
//!
//! 1. Walk the directory in sorted path order. Dot-directories and
//!    dot-files, directories named `target` and the output directory are
//!    skipped. Symbolic links are not followed.
//! 2. A UTF-8 file is a page, read by the dialect that claims its extension
//!    or else by the fallback dialect. Any other file is an asset, copied as
//!    it is.
//! 3. Every page is lowered and resolved against one workspace basis, and
//!    the per-page graphs are merged. A shared node, such as a chess
//!    position, is one node with a `contains` parent in each page that
//!    reaches it.
//! 4. A link to another page becomes a `liminal.links-to` relation to that
//!    page's document node. A link to a missing file is a diagnostic.
//! 5. Each page is rendered with its links pointing at the target pages'
//!    `.html`, with backlinks and the shared nodes it has in common with
//!    other pages. `index.html` lists every page and every node shared
//!    across files, and `graph.json` holds the merged graph.
//!
//! The output depends only on the directory's relative paths and contents:
//! no time stamps, and no ordering that depends on hashing.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::Component;

use anyhow::{Context, Result, bail};
use camino::{Utf8Path, Utf8PathBuf};
use liminal_cir::view::{GraphView, NodeRef};
use liminal_cir::workspace::{self, DebugSourceV2, MergeConflict};
use liminal_cir::{DerivedGraph, SourceProvenance};
use liminal_dialect::html::{Links, escape_html, page_path, render_document};
use liminal_dialect::{Dialect, Registry, Results, pipeline};
use liminal_hir::reserved;
use liminal_id::{ContentHash, JurisdictionKey, NodeId, PathId, SourceId};

use crate::compile::dialects;

/// The file that marks a directory as one `lim build` wrote, and so one it
/// may clear.
const MARKER: &str = ".liminal-site";

const MARKER_TEXT: &str = "This directory was written by lim build. \
Every build replaces its contents.\n";

/// What `lim build` reads and where it writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildOptions {
    /// The directory to read.
    pub root: Utf8PathBuf,
    /// The directory to write the site to.
    pub out: Utf8PathBuf,
    /// A receipts file from an effect runner, whose results are recorded.
    pub receipts: Option<Utf8PathBuf>,
}

/// The result of building a site.
#[derive(Debug, Clone)]
pub struct Built {
    /// The pages written, relative to the site root.
    pub pages: Vec<Utf8PathBuf>,
    /// The files copied as they are, relative to the site root.
    pub assets: Vec<Utf8PathBuf>,
    /// Problems found, one line each.
    pub diagnostics: Vec<String>,
    /// The merged graph of every page.
    pub graph: DerivedGraph,
}

/// One UTF-8 source of the site.
struct Source {
    /// Path relative to the root, `/`-separated.
    name: String,
    text: String,
    dialect: &'static dyn Dialect,
    /// Output path of its page, relative to the site root.
    page: String,
}

/// A file of the root, by relative name.
struct Walked {
    name: String,
    path: Utf8PathBuf,
}

/// `path` made absolute against the current directory and folded
/// lexically: `.` dropped and `name/..` removed. Symbolic links are not
/// resolved.
fn lexical(path: &Utf8Path) -> Result<Vec<String>> {
    let absolute =
        std::path::absolute(path).with_context(|| format!("cannot make {path} absolute"))?;
    let mut parts: Vec<String> = Vec::new();
    for component in absolute.components() {
        match component {
            Component::Prefix(prefix) => {
                parts.push(prefix.as_os_str().to_string_lossy().into_owned());
            }
            Component::RootDir => parts.push("/".to_owned()),
            Component::CurDir => {}
            Component::ParentDir => {
                if parts
                    .last()
                    .is_some_and(|last| last != "/" && !last.ends_with(':'))
                {
                    parts.pop();
                }
            }
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
        }
    }
    Ok(parts)
}

/// The output directory's name relative to the root, when it is inside
/// it. Fails when the two are the same directory, or the root is inside
/// the output directory, because clearing the output would delete sources.
fn out_within_root(root: &Utf8Path, out: &Utf8Path) -> Result<Option<String>> {
    let root_parts = lexical(root)?;
    let out_parts = lexical(out)?;
    if root_parts.starts_with(&out_parts) {
        bail!("the output directory {out} holds the directory being built, {root}");
    }
    if out_parts.starts_with(&root_parts) {
        return Ok(Some(out_parts[root_parts.len()..].join("/")));
    }
    Ok(None)
}

/// Every file under `root`, sorted by relative name in byte order.
fn walk(root: &Utf8Path, skip: Option<&str>, diagnostics: &mut Vec<String>) -> Result<Vec<Walked>> {
    let mut files = Vec::new();
    let mut stack = vec![String::new()];
    while let Some(dir) = stack.pop() {
        let path = if dir.is_empty() {
            root.to_owned()
        } else {
            root.join(&dir)
        };
        let entries = fs::read_dir(&path).with_context(|| format!("read {path}"))?;
        for entry in entries {
            let entry = entry.with_context(|| format!("read {path}"))?;
            let Ok(file_name) = entry.file_name().into_string() else {
                diagnostics.push(format!(
                    "{path}: skipped a file whose name is not UTF-8: {}",
                    entry.file_name().to_string_lossy()
                ));
                continue;
            };
            if file_name.starts_with('.') {
                continue;
            }
            let name = if dir.is_empty() {
                file_name.clone()
            } else {
                format!("{dir}/{file_name}")
            };
            let kind = entry
                .file_type()
                .with_context(|| format!("read {path}/{file_name}"))?;
            if kind.is_dir() {
                if file_name != "target" && Some(name.as_str()) != skip {
                    stack.push(name);
                }
            } else if kind.is_file() {
                files.push(Walked {
                    path: root.join(&name),
                    name,
                });
            }
        }
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(files)
}

/// `path:line:column` for byte `at` of `text`.
#[allow(clippy::naive_bytecount)]
fn position(path: &Utf8Path, text: &str, at: usize) -> String {
    let at = at.min(text.len());
    let before = &text.as_bytes()[..at];
    let line = before.iter().filter(|&&b| b == b'\n').count() + 1;
    let line_start = before
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |n| n + 1);
    let column = String::from_utf8_lossy(&before[line_start..])
        .chars()
        .count()
        + 1;
    format!("{path}:{line}:{column}")
}

/// Whether a link destination starts with a URI scheme, such as `https:`.
fn has_scheme(destination: &str) -> bool {
    let mut chars = destination.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    for c in chars {
        if c == ':' {
            return true;
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')) {
            return false;
        }
    }
    false
}

/// `%XX` escapes decoded. `None` if the result is not UTF-8.
fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = s.get(i + 1..i + 3)
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

/// What a link destination points at.
#[derive(Debug, PartialEq, Eq)]
enum Local {
    /// Not a file of the site: a URL with a scheme, a `//host` URL, or a
    /// fragment of the same page.
    Elsewhere,
    /// A root-relative file name.
    File(String),
    /// A local path that cannot name a file of the site.
    Outside,
}

/// Resolve `destination`, written on the page at `from` (a root-relative
/// name), to a root-relative file name. A leading `/` means the root.
fn local_target(from: &str, destination: &str) -> Local {
    if has_scheme(destination) || destination.starts_with("//") {
        return Local::Elsewhere;
    }
    let end = destination.find(['?', '#']).unwrap_or(destination.len());
    let path = &destination[..end];
    if path.is_empty() {
        return Local::Elsewhere;
    }
    let Some(path) = percent_decode(path) else {
        return Local::Outside;
    };
    let mut parts: Vec<&str> = Vec::new();
    let rest = if let Some(rest) = path.strip_prefix('/') {
        rest
    } else {
        if let Some((dir, _)) = from.rsplit_once('/') {
            parts.extend(dir.split('/'));
        }
        path.as_str()
    };
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Local::Outside;
                }
            }
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        return Local::Outside;
    }
    Local::File(parts.join("/"))
}

/// The URL of `target` relative to the page at `from`, both site-relative
/// `/`-separated paths.
fn relative_url(from: &str, target: &str) -> String {
    let from_dirs: Vec<&str> = from.split('/').collect();
    let from_dirs = &from_dirs[..from_dirs.len().saturating_sub(1)];
    let target_parts: Vec<&str> = target.split('/').collect();
    let (target_dirs, file) = target_parts.split_at(target_parts.len().saturating_sub(1));
    let common = from_dirs
        .iter()
        .zip(target_dirs)
        .take_while(|(a, b)| a == b)
        .count();
    let mut url = String::new();
    for _ in common..from_dirs.len() {
        url.push_str("../");
    }
    for dir in &target_dirs[common..] {
        url.push_str(dir);
        url.push('/');
    }
    url.push_str(file.first().copied().unwrap_or(""));
    url
}

/// The attribute holding the URI a node points at, if its kind declares
/// one.
fn href_attribute(registry: &Registry, node: NodeRef<'_>) -> Option<&'static str> {
    registry
        .schema_for_kind(node.kind())?
        .kind(node.kind())?
        .href
}

/// The text of the first heading of a document, in reading order.
fn first_heading(document: NodeRef<'_>) -> Option<String> {
    let mut stack: Vec<NodeRef<'_>> = document.children().rev().collect();
    while let Some(node) = stack.pop() {
        if node.is_shared() {
            continue;
        }
        if node.is("heading") {
            let text = node.text();
            let text = text.trim();
            if !text.is_empty() {
                return Some(text.to_owned());
            }
        }
        stack.extend(node.children().rev());
    }
    None
}

/// The page facts the site's pages and index are written from.
struct PageInfo {
    /// Source name.
    name: String,
    /// Output path.
    page: String,
    dialect: &'static str,
    title: String,
}

/// The documents, other than `except`, that are parents of the shared node
/// `node`.
fn other_documents<'v>(node: NodeRef<'v>, except: Option<NodeId>) -> Vec<NodeRef<'v>> {
    node.parents()
        .filter(|parent| parent.is(reserved::DOCUMENT) && Some(parent.id()) != except)
        .collect()
}

/// Write `<a href="…">title</a>` for the page of `document`, relative to
/// `from`.
fn page_link(
    out: &mut String,
    from: &str,
    document: NodeRef<'_>,
    pages: &BTreeMap<String, PageInfo>,
) {
    let name = document.str_attr(reserved::PATH).unwrap_or("");
    let (target, title) = pages.get(name).map_or((page_path(name), name), |info| {
        (info.page.clone(), info.title.as_str())
    });
    out.push_str("<a href=\"");
    escape_html(&relative_url(from, &target), out);
    out.push_str("\">");
    escape_html(title, out);
    out.push_str("</a>");
}

/// A list item naming a shared node and the pages it appears in.
fn shared_item(
    out: &mut String,
    from: &str,
    node: NodeRef<'_>,
    documents: &[NodeRef<'_>],
    pages: &BTreeMap<String, PageInfo>,
) {
    out.push_str("<li><code>");
    escape_html(node.str_attr("id").unwrap_or(node.kind()), out);
    out.push_str("</code>: ");
    for (i, document) in documents.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        page_link(out, from, *document, pages);
    }
    out.push_str("</li>\n");
}

/// The start of a page, up to and including `<main>`.
fn frame_start(out: &mut String, page: &str, title: &str) {
    out.push_str("<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>");
    escape_html(title, out);
    out.push_str("</title>\n</head>\n<body>\n<nav class=\"liminal-nav\"><a href=\"");
    escape_html(&relative_url(page, "index.html"), out);
    out.push_str("\">Index</a></nav>\n<main>\n");
}

/// The site index: every page, then every node shared across files.
fn index_section(out: &mut String, view: &GraphView<'_>, pages: &BTreeMap<String, PageInfo>) {
    out.push_str("<section class=\"liminal-index\">\n<h2>Pages</h2>\n<table>\n");
    out.push_str("<thead><tr><th>Path</th><th>Dialect</th><th>Title</th></tr></thead>\n<tbody>\n");
    for info in pages.values() {
        out.push_str("<tr><td><a href=\"");
        escape_html(&relative_url("index.html", &info.page), out);
        out.push_str("\">");
        escape_html(&info.name, out);
        out.push_str("</a></td><td>");
        escape_html(info.dialect, out);
        out.push_str("</td><td>");
        escape_html(&info.title, out);
        out.push_str("</td></tr>\n");
    }
    out.push_str("</tbody>\n</table>\n");
    let mut shared: Vec<(&str, NodeRef<'_>, Vec<NodeRef<'_>>)> = view
        .nodes()
        .filter(|node| node.is_shared())
        .filter_map(|node| {
            let documents = other_documents(node, None);
            (documents.len() >= 2).then(|| (node.str_attr("id").unwrap_or(""), node, documents))
        })
        .collect();
    shared.sort_by(|a, b| (a.0, a.1.id()).cmp(&(b.0, b.1.id())));
    if !shared.is_empty() {
        out.push_str("<h2>Shared across files</h2>\n<ul>\n");
        for (_, node, documents) in &shared {
            shared_item(out, "index.html", *node, documents, pages);
        }
        out.push_str("</ul>\n");
    }
    out.push_str("</section>\n");
}

/// Backlinks and shared nodes of one page.
fn page_sections(
    out: &mut String,
    document: NodeRef<'_>,
    info: &PageInfo,
    pages: &BTreeMap<String, PageInfo>,
) {
    let mut from: Vec<NodeRef<'_>> = document
        .incoming(reserved::LINKS_TO)
        .filter_map(|relation| relation.source().document())
        .filter(|source| source.id() != document.id())
        .collect();
    from.sort_by(|a, b| {
        (a.str_attr(reserved::PATH), a.id()).cmp(&(b.str_attr(reserved::PATH), b.id()))
    });
    from.dedup_by_key(|d| d.id());
    if !from.is_empty() {
        out.push_str("<nav class=\"liminal-backlinks\">\n<h2>Linked from</h2>\n<ul>\n");
        for source in from {
            out.push_str("<li>");
            page_link(out, &info.page, source, pages);
            out.push_str("</li>\n");
        }
        out.push_str("</ul>\n</nav>\n");
    }
    let shared: Vec<(NodeRef<'_>, Vec<NodeRef<'_>>)> = document
        .children()
        .filter(|child| child.is_shared())
        .filter_map(|node| {
            let others = other_documents(node, Some(document.id()));
            (!others.is_empty()).then_some((node, others))
        })
        .collect();
    if !shared.is_empty() {
        out.push_str(
            "<section class=\"liminal-shared\">\n<h2>Shared with other pages</h2>\n<ul>\n",
        );
        for (node, others) in &shared {
            shared_item(out, &info.page, *node, others, pages);
        }
        out.push_str("</ul>\n</section>\n");
    }
}

/// The site's files, by output path: their bytes and the source each came
/// from, to name both when two sources write the same file.
#[derive(Default)]
struct Outputs {
    files: BTreeMap<String, (Vec<u8>, String)>,
}

impl Outputs {
    fn add(&mut self, path: String, bytes: Vec<u8>, from: &str) -> Result<()> {
        if let Some((_, other)) = self.files.get(&path) {
            bail!("{other} and {from} would both be written to {path}");
        }
        self.files.insert(path, (bytes, from.to_owned()));
        Ok(())
    }
}

/// Empty `out`, or create it, after checking that it is safe to clear: it
/// is empty, or it carries the [`MARKER`] of an earlier build.
fn prepare_out(out: &Utf8Path) -> Result<()> {
    match fs::symlink_metadata(out) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return fs::create_dir_all(out).with_context(|| format!("create {out}"));
        }
        Err(error) => return Err(error).with_context(|| format!("read {out}")),
        Ok(meta) if !meta.is_dir() => bail!("{out} exists and is not a directory"),
        Ok(_) => {}
    }
    let mut entries: Vec<_> = fs::read_dir(out)
        .with_context(|| format!("read {out}"))?
        .collect::<std::io::Result<_>>()
        .with_context(|| format!("read {out}"))?;
    if entries.is_empty() {
        return Ok(());
    }
    if !out.join(MARKER).is_file() {
        bail!(
            "refusing to write into {out}: it is not empty and has no {MARKER} file from an earlier lim build"
        );
    }
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        }
        .with_context(|| format!("remove {}", path.display()))?;
    }
    Ok(())
}

/// Effect results to record, read from the receipts file.
fn read_receipts(path: Option<&Utf8Path>) -> Result<Option<Vec<liminal_effect::Receipt>>> {
    let Some(path) = path else {
        return Ok(None);
    };
    let text = fs::read_to_string(path).with_context(|| format!("read {path}"))?;
    let receipts: liminal_effect::Receipts =
        serde_json::from_str(&text).with_context(|| format!("parse {path}"))?;
    Ok(Some(receipts.receipts))
}

/// A page lowered and resolved, with its HTML when its dialect has no
/// schema yet and so still renders from its syntax tree.
struct Resolved {
    graph: DerivedGraph,
    tree_html: Option<String>,
}

/// Lower and resolve one page against `basis`.
fn resolve_page(
    registry: &Registry,
    root: &Utf8Path,
    source: &Source,
    basis: &liminal_revision::WorkspaceBasis,
    receipts: Option<&[liminal_effect::Receipt]>,
    asked: &mut BTreeSet<String>,
    diagnostics: &mut Vec<String>,
) -> Result<Resolved> {
    let display = root.join(&source.name);
    let parsed = source.dialect.parse(&source.text);
    let requests = receipts.map(|_| {
        let mut seen = HashSet::new();
        parsed
            .requests(&|name, text| registry.requests_embedded(name, text))
            .into_iter()
            .filter(|request| seen.insert(request.id.clone()))
            .collect::<Vec<_>>()
    });
    if let Some(requests) = &requests {
        asked.extend(requests.iter().map(|request| request.id.clone()));
    }
    let answered = requests.as_deref().zip(receipts);
    let lowered = pipeline::lower(
        registry,
        source.dialect,
        &source.name,
        &source.text,
        answered,
    )
    .with_context(|| format!("lower {display}"))?;
    for diagnostic in &lowered.diagnostics {
        diagnostics.push(format!(
            "{}: {}",
            position(&display, &source.text, diagnostic.range.start),
            diagnostic.message
        ));
    }
    if let Some(outcome) = lowered.effects {
        for (count, what) in [
            (outcome.missing, "requests with no receipt yet"),
            (outcome.failed, "receipts that report a failure"),
        ] {
            if count > 0 {
                diagnostics.push(format!("{display}: {what}: {count}"));
            }
        }
    }
    let resolved = pipeline::resolve(source.dialect, &source.name, &lowered.hir, basis)
        .with_context(|| format!("resolve {display}"))?;
    diagnostics.extend(
        resolved
            .diagnostics
            .iter()
            .map(|diagnostic| format!("{display}: {}", diagnostic.message)),
    );
    let tree_html = source.dialect.schemas().is_empty().then(|| {
        let results = match answered {
            Some((requests, receipts)) => Results::new(requests, receipts).0,
            None => Results::none(),
        };
        parsed.html(&|name, text| registry.embed(name, text, &results), &results)
    });
    Ok(Resolved {
        graph: resolved.graph,
        tree_html,
    })
}

/// A `liminal.links-to` relation to add, or a broken link to report.
enum LinkOutcome {
    To {
        link: NodeId,
        target: NodeId,
        provenance: SourceProvenance,
    },
    Broken {
        page: usize,
        at: usize,
        destination: String,
    },
}

/// Find every link from one page to another, and every local link that
/// names no file of the site.
fn find_links(
    registry: &Registry,
    view: &GraphView<'_>,
    sources: &[Source],
    by_name: &BTreeMap<&str, usize>,
    assets: &BTreeSet<&str>,
) -> Vec<LinkOutcome> {
    let mut found = Vec::new();
    for node in view.nodes() {
        let Some(attribute) = href_attribute(registry, node) else {
            continue;
        };
        let Some(destination) = node.str_attr(attribute) else {
            continue;
        };
        let Some(document) = node.document() else {
            continue;
        };
        let Some(&page) = document
            .str_attr(reserved::PATH)
            .and_then(|path| by_name.get(path))
        else {
            continue;
        };
        let at = node
            .provenance()
            .map_or(0, |p| usize::try_from(p.range.start).unwrap_or(usize::MAX));
        match local_target(&sources[page].name, destination) {
            Local::Elsewhere => {}
            Local::File(name) if assets.contains(name.as_str()) => {}
            Local::File(name) if by_name.contains_key(name.as_str()) => {
                let target = liminal_cir::document_node_id(SourceId::from_name(&name));
                let provenance = node.provenance().or_else(|| document.provenance()).cloned();
                if let Some(provenance) = provenance {
                    found.push(LinkOutcome::To {
                        link: node.id(),
                        target,
                        provenance,
                    });
                }
            }
            Local::File(_) | Local::Outside => found.push(LinkOutcome::Broken {
                page,
                at,
                destination: destination.to_owned(),
            }),
        }
    }
    found
}

/// Build the site described by `options`.
///
/// Nothing is written until every page has been read, resolved and
/// rendered, so a failed build leaves the output directory as it was.
///
/// # Errors
///
/// Fails if the root cannot be read, a page cannot be lowered, resolved or
/// viewed, two sources would be written to the same file, the receipts file
/// cannot be read, or the output directory is not empty and was not written
/// by `lim build`, or holds the root.
#[allow(clippy::too_many_lines)]
pub fn build_site(options: &BuildOptions) -> Result<Built> {
    let root = &options.root;
    if !root.is_dir() {
        bail!("{root} is not a directory");
    }
    let skip = out_within_root(root, &options.out)?;
    let registry = dialects();
    let mut diagnostics = Vec::new();
    let receipts = read_receipts(options.receipts.as_deref())?;

    let mut sources = Vec::new();
    let mut asset_files = Vec::new();
    for file in walk(root, skip.as_deref(), &mut diagnostics)? {
        let bytes = fs::read(&file.path).with_context(|| format!("read {}", file.path))?;
        match String::from_utf8(bytes) {
            Ok(text) => {
                let Some((dialect, fell_back)) = registry.for_file_name_or_fallback(&file.name)
                else {
                    bail!("no dialect reads {}", file.path);
                };
                if fell_back {
                    diagnostics.push(format!(
                        "{}: no dialect claims this file; read as {}",
                        file.path,
                        dialect.id()
                    ));
                }
                sources.push(Source {
                    page: page_path(&file.name),
                    name: file.name,
                    text,
                    dialect,
                });
            }
            Err(error) => asset_files.push((file.name, error.into_bytes())),
        }
    }

    let basis = pipeline::workspace_basis(sources.iter().map(|source| {
        (
            source.name.as_str(),
            ContentHash::of(source.text.as_bytes()),
        )
    }));
    let mut graphs = Vec::with_capacity(sources.len());
    let mut tree_html = Vec::with_capacity(sources.len());
    let mut asked = BTreeSet::new();
    for source in &sources {
        let resolved = resolve_page(
            &registry,
            root,
            source,
            &basis,
            receipts.as_deref(),
            &mut asked,
            &mut diagnostics,
        )?;
        graphs.push(resolved.graph);
        tree_html.push(resolved.tree_html);
    }
    if let Some(receipts) = &receipts {
        let unasked = receipts
            .iter()
            .filter(|receipt| !asked.contains(&receipt.request))
            .count();
        if unasked > 0 {
            diagnostics.push(format!(
                "{root}: receipts for work no page asks for: {unasked}"
            ));
        }
    }

    let merged = workspace::merge(basis, graphs);
    let mut graph = merged.graph;
    for conflict in merged.conflicts {
        let MergeConflict::SharedPayloadDiffers { node, kept_source } = conflict;
        let kept = sources
            .iter()
            .find(|source| SourceId::from_name(&source.name) == kept_source)
            .map_or_else(|| kept_source.to_string(), |source| source.name.clone());
        diagnostics.push(format!(
            "{root}: shared node {node} differs between pages; the one from {kept} is kept"
        ));
    }

    let by_name: BTreeMap<&str, usize> = sources
        .iter()
        .enumerate()
        .map(|(i, source)| (source.name.as_str(), i))
        .collect();
    let assets: BTreeSet<&str> = asset_files.iter().map(|(name, _)| name.as_str()).collect();
    let links = {
        let view = GraphView::new(&graph).context("view the merged graph")?;
        find_links(&registry, &view, &sources, &by_name, &assets)
    };
    let mut broken = Vec::new();
    for outcome in links {
        match outcome {
            LinkOutcome::To {
                link,
                target,
                provenance,
            } => workspace::add_relation(&mut graph, reserved::LINKS_TO, link, target, provenance),
            LinkOutcome::Broken {
                page,
                at,
                destination,
            } => broken.push((page, at, destination)),
        }
    }
    broken.sort();
    for (page, at, destination) in broken {
        let source = &sources[page];
        diagnostics.push(format!(
            "{}: broken local link to {destination}",
            position(&root.join(&source.name), &source.text, at)
        ));
    }

    let view = GraphView::new(&graph).context("view the merged graph")?;
    let mut pages = BTreeMap::new();
    for source in &sources {
        let title = view
            .document_at(&source.name)
            .and_then(first_heading)
            .unwrap_or_else(|| source.name.clone());
        pages.insert(
            source.name.clone(),
            PageInfo {
                name: source.name.clone(),
                page: source.page.clone(),
                dialect: source.dialect.id(),
                title,
            },
        );
    }

    let mut outputs = Outputs::default();
    let mut written_pages = Vec::new();
    let mut has_index = false;
    for (source, tree) in sources.iter().zip(&tree_html) {
        let info = &pages[&source.name];
        let Some(document) = view.document_at(&source.name) else {
            bail!("{}: no document in the merged graph", source.name);
        };
        let body = match tree {
            Some(html) => html.clone(),
            None => render_document(&registry, document, Links::Site { page: &source.page }).html,
        };
        let mut html = String::new();
        frame_start(&mut html, &source.page, &info.title);
        html.push_str(&body);
        if !body.is_empty() && !body.ends_with('\n') {
            html.push('\n');
        }
        html.push_str("</main>\n");
        page_sections(&mut html, document, info, &pages);
        if source.page == "index.html" {
            index_section(&mut html, &view, &pages);
            has_index = true;
        }
        html.push_str("</body>\n</html>\n");
        outputs.add(source.page.clone(), html.into_bytes(), &source.name)?;
        written_pages.push(Utf8PathBuf::from(&source.page));
    }
    if !has_index {
        let mut html = String::new();
        frame_start(&mut html, "index.html", "Index");
        html.push_str("<h1>Index</h1>\n</main>\n");
        index_section(&mut html, &view, &pages);
        html.push_str("</body>\n</html>\n");
        outputs.add("index.html".to_owned(), html.into_bytes(), "the site index")?;
    }
    let mut written_assets = Vec::new();
    for (name, bytes) in asset_files {
        outputs.add(name.clone(), bytes, &name)?;
        written_assets.push(Utf8PathBuf::from(name));
    }
    let debug_sources = sources
        .iter()
        .map(|source| DebugSourceV2 {
            holder: JurisdictionKey::Path(PathId(source.name.clone().into())),
            source: pipeline::source_basis(&source.name, source.text.as_bytes()),
        })
        .collect();
    let json = workspace::serialize_debug_v2(&workspace::to_debug_v2(&graph, debug_sources))
        .map_err(|error| anyhow::anyhow!("graph.json: {error}"))?;
    outputs.add("graph.json".to_owned(), json, "the merged graph")?;
    drop(view);

    let out = &options.out;
    prepare_out(out)?;
    fs::write(out.join(MARKER), MARKER_TEXT).with_context(|| format!("write {out}/{MARKER}"))?;
    for (path, (bytes, _)) in &outputs.files {
        let target = out.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).with_context(|| format!("create {parent}"))?;
        }
        fs::write(&target, bytes).with_context(|| format!("write {target}"))?;
    }
    Ok(Built {
        pages: written_pages,
        assets: written_assets,
        diagnostics,
        graph,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schemes_and_network_paths_are_not_local() {
        for destination in [
            "https://example.com/a.md",
            "mailto:a@b",
            "//example.com/a",
            "#top",
            "?q=1",
        ] {
            assert_eq!(
                local_target("a.md", destination),
                Local::Elsewhere,
                "{destination}"
            );
        }
    }

    #[test]
    fn local_paths_resolve_against_the_page_directory() {
        let file = |s: &str| Local::File(s.to_owned());
        assert_eq!(local_target("notes/a.md", "b.md"), file("notes/b.md"));
        assert_eq!(
            local_target("notes/a.md", "../index.md#x"),
            file("index.md")
        );
        assert_eq!(
            local_target("notes/a.md", "/games/g.pgn?x"),
            file("games/g.pgn")
        );
        assert_eq!(
            local_target("notes/a.md", "./c%20d.md"),
            file("notes/c d.md")
        );
        assert_eq!(local_target("a.md", "x/../y.md"), file("y.md"));
        assert_eq!(local_target("notes/a.md", "../../up.md"), Local::Outside);
        assert_eq!(local_target("a.md", "/"), Local::Outside);
        assert_eq!(local_target("a.md", "%ff.md"), Local::Outside);
    }

    #[test]
    fn percent_decoding_leaves_stray_percents() {
        assert_eq!(percent_decode("a%2Fb").as_deref(), Some("a/b"));
        assert_eq!(percent_decode("100%").as_deref(), Some("100%"));
        assert_eq!(percent_decode("%zz%4").as_deref(), Some("%zz%4"));
        assert_eq!(percent_decode("%C3%A9").as_deref(), Some("é"));
    }

    #[test]
    fn relative_urls_climb_and_descend() {
        assert_eq!(relative_url("index.html", "notes/a.html"), "notes/a.html");
        assert_eq!(relative_url("notes/a.html", "index.html"), "../index.html");
        assert_eq!(relative_url("a/b/c.html", "a/d/e.html"), "../d/e.html");
    }

    #[test]
    fn the_output_may_not_hold_the_root() {
        let root = Utf8Path::new("/w/site");
        assert!(out_within_root(root, Utf8Path::new("/w/site")).is_err());
        assert!(out_within_root(root, Utf8Path::new("/w")).is_err());
        assert_eq!(
            out_within_root(root, Utf8Path::new("/w/site/./out/x/..")).unwrap(),
            Some("out".to_owned())
        );
        assert_eq!(
            out_within_root(root, Utf8Path::new("/w/other")).unwrap(),
            None
        );
    }
}
