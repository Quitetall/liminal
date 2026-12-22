//! `lim build`: every file of a directory through its dialect into one
//! graph, written out as a site of linked HTML pages.
//!
//! The steps, in order:
//!
//! 1. Walk the directory in sorted path order. Dot-directories and
//!    dot-files, directories named `target`, the output directory (however
//!    the two are spelled, symbolic links resolved) and any directory
//!    holding the marker of an earlier build are skipped. Symbolic links
//!    inside the directory are not followed.
//! 2. A UTF-8 file is a page, read by the dialect that claims its extension
//!    or else, without a diagnostic, by the fallback dialect; Markdown (`.md`, `.markdown`) is read
//!    as GitHub Flavored Markdown or, with [`Markdown::CommonMark`], as
//!    strict CommonMark, or, with [`Markdown::Gfmx`], as the Markdown
//!    superset.
//!    Any other file is an asset, copied as it is, with a note when a
//!    dialect claims its extension, and so is an SVG image, stylesheet or
//!    script (`.svg`, `.css`, `.js`, `.mjs`) that no dialect claims.
//! 3. Every page is lowered and resolved against the basis of its own
//!    source, and the per-page graphs are merged at the workspace basis of
//!    every source. A shared node, such as a chess position, is one node
//!    with a `contains` parent in each page that reaches it.
//! 4. A link to another page becomes a `liminal.links-to` relation to that
//!    page's document node. A link to a missing file is a diagnostic, and
//!    so is a `#fragment` that matches no `id` of the page it names. A link
//!    that leaves the directory and comes back in through its name finds
//!    its page; one that stays outside is a diagnostic of its own.
//! 5. Each page is rendered with its links pointing at the target pages'
//!    `.html` (percent-encoded), with backlinks and the shared nodes it has
//!    in common with other pages (at most 20 pages per node; the index has
//!    them all). Headings get ids as GitHub gives them (see
//!    [`liminal_dialect::html::slug`]), so a `#fragment` can name one. An
//!    id an author wrote (`{#id}` in the Markdown superset) is written as
//!    it is and no slug takes it; one given to more than one element of a
//!    page, or that a footnote also has, is a diagnostic at each element
//!    that has it. A
//!    page's title is the `title` of its front matter, or else the text of
//!    its first heading, or else its path. `index.html` lists every page
//!    and every node shared across files. With [`BuildOptions::graph`],
//!    `graph.json` holds the merged graph as compact debug JSON; no page
//!    refers to it.
//! 6. Every page is framed alike: the default stylesheet (unless
//!    [`BuildOptions::default_style`] is off) and the stylesheets of
//!    [`BuildOptions::styles`], a bar of breadcrumbs to the index and the
//!    page's directories, and a sidebar of the pages and subdirectories of
//!    the page's own directory.
//!
//! The output depends only on the directory's relative paths and contents,
//! and on its own name and its parents' names for a link that climbs out of
//! it and back in (`../../docs/a.md`): no time stamps, and no ordering that
//! depends on hashing.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Component;

use anyhow::{Context, Result, bail};
use camino::{Utf8Path, Utf8PathBuf};
use liminal_cir::view::{GraphView, NodeRef};
use liminal_cir::workspace::{self, DebugSourceV2, MergeConflict};
use liminal_cir::{DerivedGraph, ResolveDiagnosticCode, SourceProvenance};
use liminal_dialect::html::{Links, Page, encode_path, escape_html, page_path, render_into};
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_hir::reserved;
use liminal_id::{ContentHash, JurisdictionKey, NodeId, PathId, SourceId};

use crate::compile::{CONFLICTING, Positions, describe, dialects};
use crate::glob::Glob;

/// The file that marks a directory as one `lim build` wrote, and so one it
/// may clear.
const MARKER: &str = ".liminal-site";

const MARKER_TEXT: &str = "This directory was written by lim build. \
Every build replaces its contents.\n";

/// Which Markdown `lim build` reads `.md` and `.markdown` files as.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Markdown {
    /// `gfm@0.29`, GitHub Flavored Markdown, which claims those extensions.
    #[default]
    Gfm,
    /// `commonmark@0.31.2`, strict CommonMark.
    CommonMark,
    /// `gfmx@1`, the Markdown superset: GFM with attributes, fenced divs,
    /// bracketed spans, definition lists, math and alerts.
    Gfmx,
}

/// What `lim build` reads and where it writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildOptions {
    /// The directory to read.
    pub root: Utf8PathBuf,
    /// The directory to write the site to.
    pub out: Utf8PathBuf,
    /// Also write the merged graph to `graph.json` in the site, as compact
    /// debug JSON on one line. No page refers to it.
    pub graph: bool,
    /// A receipts file from an effect runner, whose results are recorded.
    pub receipts: Option<Utf8PathBuf>,
    /// The Markdown that Markdown files are read as.
    pub markdown: Markdown,
    /// Files and directories not to read, as patterns (see the README,
    /// Building a directory). A pattern that matches nothing is reported.
    pub exclude: Vec<String>,
    /// Stylesheets every page links after the default one: a path from
    /// the directory read to a `.css` file in it, or a URL.
    pub styles: Vec<String>,
    /// Whether every page carries the default stylesheet.
    pub default_style: bool,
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
    /// The files the diagnostics are in, by name relative to the directory
    /// read.
    pub files_with_problems: BTreeSet<String>,
    /// How many of the diagnostics are in no one file: a file skipped for
    /// its name, receipts no page asks for, or a shared node that differs
    /// between pages.
    pub problems_in_no_file: usize,
    /// The merged graph of every page.
    pub graph: DerivedGraph,
}

impl Built {
    /// The line that counts the problems, for after them: `3 problems in 2
    /// of 193 files`, where 193 is every file read, pages and assets. With
    /// problems in no one file it is `3 problems: 2 in 1 of 193 files, 1
    /// not in any one file`, or `1 problem, not in any one file`. `None`
    /// when there were no problems.
    #[must_use]
    pub fn summary(&self) -> Option<String> {
        summary(
            self.diagnostics.len(),
            self.problems_in_no_file,
            self.files_with_problems.len(),
            self.pages.len() + self.assets.len(),
        )
    }
}

/// See [`Built::summary`]: `problems`, `in_no_file` of them in no one file,
/// the rest in `files` of the `read` files.
fn summary(problems: usize, in_no_file: usize, files: usize, read: usize) -> Option<String> {
    let counted = |count: usize, noun: &str| {
        if count == 1 {
            format!("1 {noun}")
        } else {
            format!("{count} {noun}s")
        }
    };
    let in_files = problems.saturating_sub(in_no_file);
    let all = counted(problems, "problem");
    let read = counted(read, "file");
    match (in_files, in_no_file) {
        (0, 0) => None,
        (_, 0) => Some(format!("{all} in {files} of {read}")),
        (0, _) => Some(format!("{all}, not in any one file")),
        _ => Some(format!(
            "{all}: {in_files} in {files} of {read}, {in_no_file} not in any one file"
        )),
    }
}

/// One UTF-8 source of the site.
struct Source {
    /// Path relative to the root, `/`-separated.
    name: String,
    text: String,
    dialect: &'static dyn Dialect,
    /// Output path of its page, relative to the site root.
    page: String,
    /// Whether it is a document: read by a dialect that claims it, whose
    /// primary schema is `prose@1`. Of sources that would share a page, a
    /// document keeps it.
    document: bool,
}

/// Give each page to one source. Of the sources that would write the
/// same page, a document keeps it, the first by name if there are several,
/// or the first by name if none is a document; the others keep their
/// extension (`report.json` writes `report.json.html`). Returns the pages
/// moved, by source name.
fn share_pages(sources: &mut [Source]) -> BTreeMap<String, String> {
    let mut by_page: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (at, source) in sources.iter().enumerate() {
        by_page.entry(source.page.clone()).or_default().push(at);
    }
    let mut renamed = BTreeMap::new();
    for sharing in by_page.into_values().filter(|sharing| sharing.len() > 1) {
        let keeps = sharing
            .iter()
            .copied()
            .min_by(|&a, &b| {
                sources[b]
                    .document
                    .cmp(&sources[a].document)
                    .then_with(|| sources[a].name.cmp(&sources[b].name))
            })
            .unwrap_or(sharing[0]);
        for at in sharing.into_iter().filter(|&at| at != keeps) {
            let page = format!("{}.html", sources[at].name);
            renamed.insert(sources[at].name.clone(), page.clone());
            sources[at].page = page;
        }
    }
    renamed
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
/// it, as spelled or with symbolic links resolved. Fails when the two are
/// the same directory, or the root is inside the output directory, because
/// clearing the output would delete sources.
fn out_within_root(root: &Utf8Path, out: &Utf8Path) -> Result<Option<String>> {
    let canonical = fs::canonicalize(root).ok().zip(fs::canonicalize(out).ok());
    let root_parts = lexical(root)?;
    let out_parts = lexical(out)?;
    if root_parts.starts_with(&out_parts)
        || canonical
            .as_ref()
            .is_some_and(|(root, out)| root.starts_with(out))
    {
        bail!("the output directory {out} holds the directory being built, {root}");
    }
    if out_parts.starts_with(&root_parts) {
        return Ok(Some(out_parts[root_parts.len()..].join("/")));
    }
    if let Some((root, out)) = &canonical
        && let Ok(inside) = out.strip_prefix(root)
    {
        let parts: Option<Vec<&str>> = inside
            .components()
            .map(|c| c.as_os_str().to_str())
            .collect();
        return Ok(parts.map(|parts| parts.join("/")));
    }
    Ok(None)
}

/// Every file under `root`, sorted by relative name in byte order.
///
/// A file or directory an `exclude` pattern matches is left out, and the
/// patterns that matched are marked in `used`.
fn walk(
    root: &Utf8Path,
    skip: Option<&str>,
    exclude: &[Glob],
    used: &mut [bool],
    diagnostics: &mut Vec<String>,
) -> Result<Vec<Walked>> {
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
            let mut excluded = false;
            for (glob, used) in exclude.iter().zip(used.iter_mut()) {
                if glob.matches(&name) {
                    *used = true;
                    excluded = true;
                }
            }
            if excluded {
                continue;
            }
            let kind = entry
                .file_type()
                .with_context(|| format!("read {path}/{file_name}"))?;
            if kind.is_dir() {
                if file_name != "target"
                    && Some(name.as_str()) != skip
                    && !root.join(&name).join(MARKER).is_file()
                {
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

/// `path:line:column` of byte offsets in the sources, under `root`. A
/// leading byte order mark is not a column. A source is read once for a
/// run of its offsets in order, not once per offset.
struct Places<'s> {
    root: &'s Utf8Path,
    sources: &'s [Source],
    current: Option<(usize, Positions<'s>)>,
}

impl<'s> Places<'s> {
    fn new(root: &'s Utf8Path, sources: &'s [Source]) -> Self {
        Self {
            root,
            sources,
            current: None,
        }
    }

    /// Where byte `at` of the source at index `page` is.
    fn of(&mut self, page: usize, at: usize) -> String {
        let source = &self.sources[page];
        let positions = match &mut self.current {
            Some((current, positions)) if *current == page => positions,
            current => &mut current.insert((page, Positions::new(&source.text))).1,
        };
        let (line, column) = positions.of(at);
        format!("{}:{line}:{column}", self.root.join(&source.name))
    }
}

/// Where each content node of `document` whose author's id is one of
/// `duplicates` starts, with the id, in source order.
fn duplicate_places<'v>(
    document: NodeRef<'v>,
    duplicates: &BTreeSet<String>,
) -> Vec<(usize, &'v str)> {
    let mut found = Vec::new();
    if duplicates.is_empty() {
        return found;
    }
    let mut stack: Vec<NodeRef<'v>> = document.children().collect();
    while let Some(node) = stack.pop() {
        if node.is_shared() {
            continue;
        }
        if let Some(id) = node.str_attr(liminal_dialect::author::ID)
            && duplicates.contains(id)
        {
            let at = node
                .provenance()
                .map_or(0, |p| usize::try_from(p.range.start).unwrap_or(usize::MAX));
            found.push((at, id));
        }
        stack.extend(node.children());
    }
    found.sort_unstable();
    found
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
    /// A local path that leaves the directory being built and does not come
    /// back into it.
    Beyond,
}

/// Whether `destination`, written in an Org file, is Org's search for a
/// heading or other text: `*Heading`, or `file:PATH::search`. It names no
/// file as it stands, and headings have no ids to point at yet, so the site
/// cannot resolve it.
fn is_org_search(source: &Source, destination: &str) -> bool {
    let org = source.dialect.id().split('@').next() == Some("org");
    org && (destination.starts_with('*')
        || destination
            .strip_prefix("file:")
            .is_some_and(|path| path.contains("::")))
}

/// Resolve `destination`, written on the page at `from` (a root-relative
/// name), to a root-relative file name. A leading `/` means the root.
///
/// `root` is the directory being built, as [`lexical`] gives it, so a
/// path that climbs out of it and back in through its own name, such as
/// `../../docs/a.md` from `notes/b.md` when the root is `…/docs`, names
/// `a.md`, as it does on GitHub. A path that stays outside is
/// [`Local::Beyond`].
fn local_target(root: &[String], from: &str, destination: &str) -> Local {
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
    let mut parts: Vec<&str> = root.iter().map(String::as_str).collect();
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
                    return Local::Beyond;
                }
            }
            other => parts.push(other),
        }
    }
    if parts.len() < root.len() || parts[..root.len()] != *root {
        return Local::Beyond;
    }
    if parts.len() == root.len() {
        return Local::Outside;
    }
    Local::File(parts[root.len()..].join("/"))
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

/// The text of a heading: its literals in order, a soft or hard line break
/// as a space and raw inline HTML left out (the text between tags is
/// kept), with runs of white space collapsed to one space.
fn heading_text(heading: NodeRef<'_>) -> String {
    let mut text = String::new();
    let mut stack = vec![heading];
    while let Some(node) = stack.pop() {
        if node.is("html-inline") {
            continue;
        }
        if node.is("soft-break") || node.is("hard-break") {
            text.push(' ');
            continue;
        }
        if let Some(literal) = node.literal() {
            text.push_str(literal);
        }
        stack.extend(node.children().rev());
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text of the first heading of a document, in reading order.
fn first_heading(document: NodeRef<'_>) -> Option<String> {
    let mut stack: Vec<NodeRef<'_>> = document.children().rev().collect();
    while let Some(node) = stack.pop() {
        if node.is_shared() {
            continue;
        }
        if node.is("heading") {
            let text = heading_text(node);
            if !text.is_empty() {
                return Some(text);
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
fn other_documents(node: NodeRef<'_>, except: Option<NodeId>) -> impl Iterator<Item = NodeRef<'_>> {
    node.parents()
        .filter(move |parent| parent.is(reserved::DOCUMENT) && Some(parent.id()) != except)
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
    escape_html(&encode_path(&relative_url(from, &target)), out);
    out.push_str("\">");
    escape_html(title, out);
    out.push_str("</a>");
}

/// How many of the other pages that have a shared node a page lists under
/// it. The index lists them all, once; if every page did, N pages sharing a
/// node would hold N² links.
const LISTED_PAGES: usize = 20;

/// The number of documents each shared node is in, if more than one.
type SharedCounts = HashMap<NodeId, usize>;

fn shared_counts(view: &GraphView<'_>) -> SharedCounts {
    view.nodes()
        .filter(|node| node.is_shared())
        .map(|node| (node.id(), other_documents(node, None).count()))
        .filter(|&(_, count)| count > 1)
        .collect()
}

/// A list item naming a shared node and the pages it appears in; `more`
/// counts those left out, which the index lists.
fn shared_item(
    out: &mut String,
    from: &str,
    node: NodeRef<'_>,
    documents: &[NodeRef<'_>],
    more: usize,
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
    if more > 0 {
        out.push_str(" and <a href=\"");
        escape_html(&encode_path(&relative_url(from, "index.html")), out);
        let _ = write!(out, "\">{more} more</a>");
    }
    out.push_str("</li>\n");
}

/// The stylesheet every page carries in a `<style>` element, unless
/// [`BuildOptions::default_style`] is off.
const DEFAULT_STYLE: &str = include_str!("site.css");

/// How many pages of its own directory a page's sidebar lists; the index
/// lists them all.
const SIDEBAR_PAGES: usize = 100;

/// What every page's frame is written from: the stylesheets and the pages
/// by directory, for the breadcrumbs and the sidebar.
struct Frame<'p> {
    default_style: bool,
    /// Stylesheets after the default one: site paths, or URLs as given.
    styles: Vec<String>,
    /// Output paths of the pages in each directory (`""` is the root),
    /// sorted, with the generated index in the root if it is written.
    by_dir: BTreeMap<&'p str, Vec<&'p str>>,
    /// Every directory that holds a page, at any depth, with its parents.
    dirs: BTreeSet<&'p str>,
    titles: BTreeMap<&'p str, &'p str>,
}

/// The directory part of a site path, `""` for the root.
fn dir_of(page: &str) -> &str {
    page.rsplit_once('/').map_or("", |(dir, _)| dir)
}

impl<'p> Frame<'p> {
    fn new(
        options: &BuildOptions,
        styles: Vec<String>,
        pages: &'p BTreeMap<String, PageInfo>,
        generated_index: bool,
    ) -> Self {
        let mut by_dir: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        let mut dirs = BTreeSet::new();
        let mut titles = BTreeMap::new();
        for info in pages.values() {
            by_dir
                .entry(dir_of(&info.page))
                .or_default()
                .push(&info.page);
            titles.insert(info.page.as_str(), info.title.as_str());
            let mut dir = dir_of(&info.page);
            while !dir.is_empty() && dirs.insert(dir) {
                dir = dir_of(dir);
            }
        }
        if generated_index {
            by_dir.entry("").or_default().push("index.html");
            titles.insert("index.html", "Index");
        }
        for list in by_dir.values_mut() {
            list.sort_unstable();
        }
        Frame {
            default_style: options.default_style,
            styles,
            by_dir,
            dirs,
            titles,
        }
    }

    /// The page a directory opens on: its `index.html`, else the page of its
    /// README, if there is one.
    fn landing(&self, dir: &str) -> Option<&'p str> {
        let pages = self.by_dir.get(dir)?;
        let named = |file: &str| {
            pages.iter().copied().find(|page| {
                page.rsplit('/')
                    .next()
                    .is_some_and(|f| f.eq_ignore_ascii_case(file))
            })
        };
        named("index.html").or_else(|| named("README.html"))
    }

    /// The start of a page, up to and including `<main>`.
    fn start(&self, out: &mut String, page: &str, title: &str) {
        out.push_str(
            "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>",
        );
        escape_html(title, out);
        out.push_str("</title>\n");
        if self.default_style {
            out.push_str("<style>\n");
            out.push_str(DEFAULT_STYLE);
            out.push_str("</style>\n");
        }
        for style in &self.styles {
            out.push_str("<link rel=\"stylesheet\" href=\"");
            if has_scheme(style) {
                escape_html(style, out);
            } else {
                escape_html(&encode_path(&relative_url(page, style)), out);
            }
            out.push_str("\">\n");
        }
        out.push_str("</head>\n<body>\n");
        self.breadcrumbs(out, page);
        out.push_str("<div class=\"liminal-layout\">\n");
        self.sidebar(out, page);
        out.push_str("<div class=\"liminal-content\">\n<main>\n");
    }

    /// Close what [`Frame::start`] opened, after `</main>` and the page's
    /// own sections.
    fn end(out: &mut String) {
        out.push_str("</div>\n</div>\n</body>\n</html>\n");
    }

    fn link(out: &mut String, from: &str, to: &str, text: &str) {
        out.push_str("<a href=\"");
        escape_html(&encode_path(&relative_url(from, to)), out);
        if from == to {
            out.push_str("\" aria-current=\"page");
        }
        out.push_str("\">");
        escape_html(text, out);
        out.push_str("</a>");
    }

    /// `Index › guide › setup`: the index, then each directory of `page`,
    /// linked to its landing page if it has one.
    fn breadcrumbs(&self, out: &mut String, page: &str) {
        out.push_str("<nav class=\"liminal-nav\">");
        Self::link(out, page, "index.html", "Index");
        let dir = dir_of(page);
        if !dir.is_empty() {
            let mut at = 0;
            for part in dir.split('/') {
                at += part.len();
                let prefix = &dir[..at];
                at += 1;
                out.push_str("<span aria-hidden=\"true\">›</span>");
                match self.landing(prefix) {
                    Some(landing) if landing != page => Self::link(out, page, landing, part),
                    _ => escape_html(part, out),
                }
            }
        }
        out.push_str("</nav>\n");
    }

    /// The pages of `page`'s own directory, then its subdirectories.
    fn sidebar(&self, out: &mut String, page: &str) {
        let dir = dir_of(page);
        out.push_str("<aside class=\"liminal-pages\">\n<h2>");
        escape_html(if dir.is_empty() { "Pages" } else { dir }, out);
        out.push_str("</h2>\n<ul>\n");
        let pages = self.by_dir.get(dir).map_or(&[][..], Vec::as_slice);
        for &other in pages.iter().take(SIDEBAR_PAGES) {
            out.push_str("<li>");
            let title = self.titles.get(other).copied().unwrap_or(other);
            Self::link(out, page, other, title);
            out.push_str("</li>\n");
        }
        if pages.len() > SIDEBAR_PAGES {
            out.push_str("<li>");
            let more = format!("{} more", pages.len() - SIDEBAR_PAGES);
            Self::link(out, page, "index.html", &more);
            out.push_str("</li>\n");
        }
        let children = self
            .dirs
            .iter()
            .copied()
            .filter(|child| dir_of(child) == dir && *child != dir);
        for child in children {
            let name = child.rsplit('/').next().unwrap_or(child);
            out.push_str("<li class=\"liminal-dir\">");
            if let Some(landing) = self.landing(child) {
                Self::link(out, page, landing, &format!("{name}/"));
            } else {
                escape_html(name, out);
                out.push('/');
            }
            out.push_str("</li>\n");
        }
        out.push_str("</ul>\n</aside>\n");
    }
}

/// The stylesheets of [`BuildOptions::styles`] as pages link them: a URL as
/// it is, a path as a site path, which must name a file the site copies.
fn site_styles(
    options: &BuildOptions,
    assets: &BTreeSet<&str>,
    diagnostics: &mut Vec<String>,
) -> Vec<String> {
    let mut styles = Vec::new();
    for style in &options.styles {
        if has_scheme(style) || style.starts_with("//") {
            styles.push(style.clone());
            continue;
        }
        let path = style.trim_start_matches("./").replace('\\', "/");
        if assets.contains(path.as_str()) {
            styles.push(path);
        } else {
            diagnostics.push(format!(
                "{}: --style {style} names no file the site copies; give a path from {} to a .css file in it, or a URL",
                options.root, options.root
            ));
        }
    }
    styles
}

/// The site index: every page, then every node shared across files.
fn index_section(out: &mut String, view: &GraphView<'_>, pages: &BTreeMap<String, PageInfo>) {
    out.push_str("<section class=\"liminal-index\">\n<h2>Pages</h2>\n<table>\n");
    out.push_str("<thead><tr><th>Path</th><th>Dialect</th><th>Title</th></tr></thead>\n<tbody>\n");
    for info in pages.values() {
        out.push_str("<tr><td><a href=\"");
        escape_html(&encode_path(&relative_url("index.html", &info.page)), out);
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
            let documents: Vec<_> = other_documents(node, None).collect();
            (documents.len() >= 2).then(|| (node.str_attr("id").unwrap_or(""), node, documents))
        })
        .collect();
    shared.sort_by(|a, b| (a.0, a.1.id()).cmp(&(b.0, b.1.id())));
    if !shared.is_empty() {
        out.push_str("<h2>Shared across files</h2>\n<ul>\n");
        for (_, node, documents) in &shared {
            shared_item(out, "index.html", *node, documents, 0, pages);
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
    counts: &SharedCounts,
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
    let shared: Vec<(NodeRef<'_>, usize)> = document
        .children()
        .filter_map(|node| Some((node, counts.get(&node.id())? - 1)))
        .collect();
    if !shared.is_empty() {
        out.push_str(
            "<section class=\"liminal-shared\">\n<h2>Shared with other pages</h2>\n<ul>\n",
        );
        for &(node, count) in &shared {
            let others: Vec<_> = other_documents(node, Some(document.id()))
                .take(LISTED_PAGES)
                .collect();
            let more = count - others.len();
            shared_item(out, &info.page, node, &others, more, pages);
        }
        out.push_str("</ul>\n</section>\n");
    }
}

/// Where `--graph` writes the merged graph in the site.
const GRAPH_JSON: &str = "graph.json";

/// The source [`Outputs`] names for the merged graph.
const MERGED_GRAPH: &str = "the merged graph";

/// The site's files, by output path: their bytes and the source each came
/// from, to name every source when two or more write the same file.
#[derive(Default)]
struct Outputs {
    files: BTreeMap<String, (Vec<u8>, String)>,
    /// Output paths more than one source would write, with every source.
    collisions: BTreeMap<String, Vec<String>>,
}

impl Outputs {
    fn add(&mut self, path: String, bytes: Vec<u8>, from: &str) {
        if let Some((_, first)) = self.files.get(&path) {
            let first = first.clone();
            self.collisions
                .entry(path)
                .or_insert_with(|| vec![first])
                .push(from.to_owned());
            return;
        }
        self.files.insert(path, (bytes, from.to_owned()));
    }

    /// Fail, naming every collision, if two sources write one file.
    fn check(&self) -> Result<()> {
        if self.collisions.is_empty() {
            return Ok(());
        }
        let mut lines = Vec::new();
        for (path, sources) in &self.collisions {
            let mut sources = sources.clone();
            sources.sort();
            let Some((last, rest)) = sources.split_last() else {
                continue;
            };
            let both = if rest.len() == 1 { "both" } else { "all" };
            lines.push(format!(
                "{} and {last} would {both} be written to {path}",
                rest.join(", ")
            ));
        }
        if self
            .collisions
            .values()
            .any(|sources| sources.iter().any(|from| from == MERGED_GRAPH))
        {
            lines.push(format!(
                "hint: --graph writes the merged graph to {GRAPH_JSON}; leave out --graph, \
                 or rename or move the input file {GRAPH_JSON}"
            ));
        }
        if self
            .collisions
            .values()
            .any(|sources| sources.iter().all(|from| from != MERGED_GRAPH))
        {
            lines.push(
                "hint: rename one of the files that collide, move it to another directory, \
                 or leave it out with --exclude, so that each writes a page of its own"
                    .to_owned(),
            );
        }
        bail!("{}", lines.join("\n"))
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
        Ok(meta) if meta.file_type().is_symlink() => {
            bail!("{out} is a symbolic link; give the real directory")
        }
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

/// Lower and resolve one page against the basis of its own source. The
/// merge puts the workspace basis of every source on the merged graph, so
/// a page's graph need not carry it: with N pages, that would be N² basis
/// entries held until the merge.
fn resolve_page(
    registry: &Registry,
    root: &Utf8Path,
    source: &Source,
    receipts: Option<&[liminal_effect::Receipt]>,
    asked: &mut BTreeSet<String>,
    diagnostics: &mut Vec<String>,
) -> Result<DerivedGraph> {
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
    // The syntax tree is lowered once and dropped before the page is
    // resolved, so a long file's tree and graph are not held together.
    let pipeline::Lowered {
        parsed,
        hir,
        diagnostics: found,
        effects,
    } = pipeline::lower_parsed(registry, parsed, &source.name, &source.text, answered)
        .with_context(|| format!("lower {display}"))?;
    drop(parsed);
    let mut positions = Positions::new(&source.text);
    for diagnostic in &found {
        diagnostics.push(describe(&display, &mut positions, diagnostic));
    }
    drop(found);
    if let Some(outcome) = effects {
        for (count, what) in [
            (outcome.missing, "requests with no receipt yet"),
            (outcome.failed, "receipts that report a failure"),
            (outcome.conflicting, CONFLICTING),
        ] {
            if count > 0 {
                diagnostics.push(format!("{display}: {what}: {count}"));
            }
        }
    }
    let basis = pipeline::workspace_basis([(
        source.name.as_str(),
        ContentHash::of(source.text.as_bytes()),
    )]);
    let resolved = pipeline::resolve(source.dialect, &source.name, &hir, &basis)
        .with_context(|| format!("resolve {display}"))?;
    // An author's id given twice is reported where the page is rendered,
    // with the place of each element that has it.
    let shared = |subject: Option<liminal_hir::HirId>| {
        subject
            .and_then(|id| {
                let items = &hir.items;
                items
                    .binary_search_by_key(&id, |item| item.id)
                    .ok()
                    .map(|at| &items[at])
            })
            .is_some_and(|item| {
                matches!(
                    item.attributes.get(reserved::SHARED),
                    Some(liminal_hir::HirValue::Bool(true))
                )
            })
    };
    diagnostics.extend(
        resolved
            .diagnostics
            .iter()
            .filter(|diagnostic| {
                diagnostic.code != ResolveDiagnosticCode::DuplicateExplicitId
                    || shared(diagnostic.subject)
            })
            .map(|diagnostic| format!("{display}: {}", diagnostic.message)),
    );
    Ok(resolved.graph)
}

/// A `liminal.links-to` relation to add, a broken link to report, or a
/// `#fragment` to look for among the ids of a page.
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
        /// Whether the path leaves the directory being built.
        beyond: bool,
    },
    /// An Org heading link or other search, left as written (see
    /// [`is_org_search`]).
    Search {
        page: usize,
        at: usize,
        destination: String,
    },
    Fragment {
        /// The page the link is on.
        page: usize,
        at: usize,
        /// The page the fragment is looked for in.
        target: usize,
        /// The fragment as written, without its `#`.
        fragment: String,
    },
}

/// Whether a link's fragment needs no element to match: it is empty, or
/// `top`, which a browser takes as the top of the page.
fn needs_no_match(fragment: &str) -> bool {
    fragment.is_empty() || fragment.eq_ignore_ascii_case("top")
}

/// `&amp;`, `&lt;`, `&gt;`, `&quot;` and `&#x27;` or `&#39;` decoded.
fn unescape_attribute(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The values of every `id` and `name` attribute of the tags of `html`: the
/// fragments a link to the page can name.
fn html_ids(html: &str) -> BTreeSet<String> {
    let b = html.as_bytes();
    let skip_space = |mut i: usize| {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        i
    };
    let mut ids = BTreeSet::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'<' || !b.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
            i += 1;
            continue;
        }
        i += 1;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'>' | b'/') {
            i += 1;
        }
        loop {
            while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
                i += 1;
            }
            if i >= b.len() || b[i] == b'>' {
                break;
            }
            let start = i;
            while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'>' | b'/')
            {
                i += 1;
            }
            let name = &html[start..i];
            let mut j = skip_space(i);
            if j >= b.len() || b[j] != b'=' {
                i = j;
                continue;
            }
            j = skip_space(j + 1);
            let value = if j < b.len() && matches!(b[j], b'"' | b'\'') {
                let quote = char::from(b[j]);
                let from = j + 1;
                let end = html[from..].find(quote).map_or(b.len(), |n| from + n);
                i = (end + 1).min(b.len());
                &html[from..end]
            } else {
                let from = j;
                while j < b.len() && !b[j].is_ascii_whitespace() && b[j] != b'>' {
                    j += 1;
                }
                i = j;
                &html[from..j]
            };
            if name.eq_ignore_ascii_case("id") || name.eq_ignore_ascii_case("name") {
                ids.insert(unescape_attribute(value));
            }
        }
    }
    ids
}

/// Find every link from one page to another, every local link that names no
/// file of the site, and every Org search.
fn find_links(
    registry: &Registry,
    view: &GraphView<'_>,
    sources: &[Source],
    by_name: &BTreeMap<&str, usize>,
    assets: &BTreeSet<&str>,
    root: &[String],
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
        if is_org_search(&sources[page], destination) {
            found.push(LinkOutcome::Search {
                page,
                at,
                destination: destination.to_owned(),
            });
            continue;
        }
        let fragment = destination
            .split_once('#')
            .map(|(_, fragment)| fragment)
            .filter(|fragment| !needs_no_match(fragment));
        match local_target(root, &sources[page].name, destination) {
            Local::Elsewhere => {
                if destination.starts_with('#')
                    && let Some(fragment) = fragment
                {
                    found.push(LinkOutcome::Fragment {
                        page,
                        at,
                        target: page,
                        fragment: fragment.to_owned(),
                    });
                }
            }
            Local::File(name) if assets.contains(name.as_str()) => {}
            Local::File(name) if by_name.contains_key(name.as_str()) => {
                if let Some(fragment) = fragment {
                    found.push(LinkOutcome::Fragment {
                        page,
                        at,
                        target: by_name[name.as_str()],
                        fragment: fragment.to_owned(),
                    });
                }
                let target = liminal_cir::document_node_id(SourceId::from_name(&name));
                let provenance = node.provenance().or_else(|| document.provenance());
                if let Some(provenance) = provenance {
                    found.push(LinkOutcome::To {
                        link: node.id(),
                        target,
                        provenance,
                    });
                }
            }
            local @ (Local::File(_) | Local::Outside | Local::Beyond) => {
                found.push(LinkOutcome::Broken {
                    page,
                    at,
                    destination: destination.to_owned(),
                    beyond: local == Local::Beyond,
                });
            }
        }
    }
    found
}

/// Extensions of text files a browser uses as they are: an image in
/// `<img src="diagram.svg">`, a stylesheet or a script. Unless a dialect
/// claims one, such a file is copied as an asset, not read as a text page,
/// so the page that uses it gets the file.
const WEB_ASSETS: [&str; 4] = ["svg", "css", "js", "mjs"];

/// Whether the file `name` is a [`WEB_ASSETS`] file, by its extension in
/// any case.
fn is_web_asset(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.is_empty()
            && !stem.ends_with('/')
            && WEB_ASSETS
                .iter()
                .any(|asset| extension.eq_ignore_ascii_case(asset))
    })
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
    match fs::metadata(root) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            bail!("{root} does not exist");
        }
        Err(error) => return Err(error).with_context(|| format!("read {root}")),
        Ok(meta) if !meta.is_dir() => bail!("{root} is not a directory"),
        Ok(_) => {}
    }
    let skip = out_within_root(root, &options.out)?;
    let registry = dialects();
    let mut diagnostics = Vec::new();
    let receipts = read_receipts(options.receipts.as_deref())?;

    let mut sources = Vec::new();
    let mut asset_files = Vec::new();
    let exclude: Vec<Glob> = options.exclude.iter().map(|g| Glob::new(g)).collect();
    let mut used = vec![false; exclude.len()];
    let walked = walk(root, skip.as_deref(), &exclude, &mut used, &mut diagnostics)?;
    for (glob, used) in exclude.iter().zip(&used) {
        if !used {
            diagnostics.push(format!(
                "{root}: --exclude {} matched no file or directory",
                glob.written()
            ));
        }
    }
    let mut in_no_file = diagnostics.len();
    let mut in_file = BTreeSet::new();
    for file in walked {
        let bytes = fs::read(&file.path).with_context(|| format!("read {}", file.path))?;
        if is_web_asset(&file.name) && registry.for_file_name(&file.name).is_none() {
            asset_files.push((file.name, bytes));
            continue;
        }
        match String::from_utf8(bytes) {
            Ok(text) => {
                let Some((mut dialect, fell_back)) = registry.for_file_name_or_fallback(&file.name)
                else {
                    bail!("no dialect reads {}", file.path);
                };
                if dialect.id() == liminal_commonmark::Gfm.id() {
                    match options.markdown {
                        Markdown::Gfm => {}
                        Markdown::CommonMark => dialect = &liminal_commonmark::CommonMark,
                        Markdown::Gfmx => dialect = &liminal_commonmark::Gfmx,
                    }
                }
                // A file no dialect claims, such as a `.toml` beside the
                // documents, is a page of plain text and not a problem: a
                // folder of documents holds such files, and `--strict` would
                // otherwise fail on almost every real one.
                let document = !fell_back
                    && registry
                        .primary_schema(dialect)
                        .is_some_and(|schema| schema.id == liminal_prose::PROSE.id);
                sources.push(Source {
                    page: page_path(&file.name),
                    name: file.name,
                    text,
                    dialect,
                    document,
                });
            }
            Err(error) => {
                if registry.for_file_name(&file.name).is_some() {
                    diagnostics.push(format!(
                        "{}: not UTF-8; copied as an asset, not rendered",
                        file.path
                    ));
                    in_file.insert(file.name.clone());
                }
                asset_files.push((file.name, error.into_bytes()));
            }
        }
    }

    let renamed = share_pages(&mut sources);

    let basis = pipeline::workspace_basis(sources.iter().map(|source| {
        (
            source.name.as_str(),
            ContentHash::of(source.text.as_bytes()),
        )
    }));
    // Each page's graph is folded into the merge as soon as it is made, so
    // the pages' graphs are not all held beside the merged one.
    let mut pages_merged = workspace::Merger::default();
    let mut asked = BTreeSet::new();
    for source in &sources {
        let before = diagnostics.len();
        let graph = resolve_page(
            &registry,
            root,
            source,
            receipts.as_deref(),
            &mut asked,
            &mut diagnostics,
        )?;
        if diagnostics.len() > before {
            in_file.insert(source.name.clone());
        }
        pages_merged.add(graph);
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
            in_no_file += 1;
        }
    }

    let merged = pages_merged.finish(basis);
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
        in_no_file += 1;
    }

    let by_name: BTreeMap<&str, usize> = sources
        .iter()
        .enumerate()
        .map(|(i, source)| (source.name.as_str(), i))
        .collect();
    let assets: BTreeSet<&str> = asset_files.iter().map(|(name, _)| name.as_str()).collect();
    let links = {
        let view = GraphView::new(&graph).context("view the merged graph")?;
        find_links(
            &registry,
            &view,
            &sources,
            &by_name,
            &assets,
            &lexical(root)?,
        )
    };
    let mut broken = Vec::new();
    let mut fragments = Vec::new();
    let mut links_to = Vec::new();
    for outcome in links {
        match outcome {
            LinkOutcome::To {
                link,
                target,
                provenance,
            } => links_to.push((link, target, provenance)),
            LinkOutcome::Broken {
                page,
                at,
                destination,
                beyond,
            } => broken.push((
                page,
                at,
                destination,
                if beyond {
                    "local link leaves the directory being built: "
                } else {
                    "broken local link to "
                },
            )),
            LinkOutcome::Search {
                page,
                at,
                destination,
            } => broken.push((
                page,
                at,
                destination,
                "Org heading and search links are not resolved; left as written: ",
            )),
            LinkOutcome::Fragment {
                page,
                at,
                target,
                fragment,
            } => fragments.push((page, at, target, fragment)),
        }
    }
    workspace::add_relations(&mut graph, reserved::LINKS_TO, links_to);
    broken.sort();
    let mut places = Places::new(root, &sources);
    for (page, at, destination, problem) in broken {
        diagnostics.push(format!("{}: {problem}{destination}", places.of(page, at)));
        in_file.insert(sources[page].name.clone());
    }

    let view = GraphView::new(&graph).context("view the merged graph")?;
    let before_styles = diagnostics.len();
    let mut pages = BTreeMap::new();
    for source in &sources {
        let document = view.document_at(&source.name);
        let title = document
            .and_then(liminal_prose::front_matter_title)
            .or_else(|| document.and_then(first_heading))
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

    let has_index = sources.iter().any(|source| source.page == "index.html");
    let styles = site_styles(options, &assets, &mut diagnostics);
    in_no_file += diagnostics.len() - before_styles;
    let frame = Frame::new(options, styles, &pages, !has_index);
    let counts = shared_counts(&view);
    let mut outputs = Outputs::default();
    let mut ids = Vec::with_capacity(sources.len());
    let mut written_pages = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        let info = &pages[&source.name];
        let Some(document) = view.document_at(&source.name) else {
            bail!("{}: no document in the merged graph", source.name);
        };
        let mut page = Page::new(
            &registry,
            Links::Site {
                page: &source.page,
                renamed: &renamed,
            },
        )
        .with_heading_ids()
        .with_site(liminal_dialect::html::SiteOptions::ALL);
        render_into(document, &mut page);
        let rendered = page.finish();
        for (at, id) in duplicate_places(document, &rendered.duplicate_ids) {
            diagnostics.push(format!(
                "{}: id #{} is given to more than one element of {}",
                places.of(index, at),
                liminal_dialect::html::shown_id(id),
                source.page
            ));
        }
        let body = rendered.html;
        let mut html = String::new();
        frame.start(&mut html, &source.page, &info.title);
        html.push_str(&body);
        if !body.is_empty() && !body.ends_with('\n') {
            html.push('\n');
        }
        html.push_str("</main>\n");
        page_sections(&mut html, document, info, &counts, &pages);
        if source.page == "index.html" {
            index_section(&mut html, &view, &pages);
        }
        Frame::end(&mut html);
        ids.push(html_ids(&html));
        outputs.add(source.page.clone(), html.into_bytes(), &source.name);
        written_pages.push(Utf8PathBuf::from(&source.page));
    }
    if !has_index {
        let mut html = String::new();
        frame.start(&mut html, "index.html", "Index");
        html.push_str("<h1>Index</h1>\n</main>\n");
        index_section(&mut html, &view, &pages);
        Frame::end(&mut html);
        outputs.add("index.html".to_owned(), html.into_bytes(), "the site index");
    }
    let mut written_assets = Vec::new();
    for (name, bytes) in asset_files {
        outputs.add(name.clone(), bytes, &name);
        written_assets.push(Utf8PathBuf::from(name));
    }
    if options.graph {
        let debug_sources = sources
            .iter()
            .map(|source| DebugSourceV2 {
                holder: JurisdictionKey::Path(PathId(source.name.clone().into())),
                source: pipeline::source_basis(&source.name, source.text.as_bytes()),
            })
            .collect();
        let json =
            workspace::serialize_debug_v2_compact(&workspace::to_debug_v2(&graph, debug_sources))
                .map_err(|error| anyhow::anyhow!("graph.json: {error}"))?;
        outputs.add(GRAPH_JSON.to_owned(), json, MERGED_GRAPH);
    }
    drop(view);
    outputs.check()?;

    fragments.sort();
    fragments.dedup();
    for (page, at, target, fragment) in fragments {
        let decoded = percent_decode(&fragment).unwrap_or_else(|| fragment.clone());
        if ids[target].contains(&decoded) || ids[target].contains(&fragment) {
            continue;
        }
        diagnostics.push(format!(
            "{}: link fragment #{fragment} matches nothing in {}",
            places.of(page, at),
            sources[target].page
        ));
        in_file.insert(sources[page].name.clone());
    }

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
        files_with_problems: in_file,
        problems_in_no_file: in_no_file,
        graph,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_counts_problems_and_the_files_they_are_in() {
        assert_eq!(summary(0, 0, 0, 193), None);
        assert_eq!(
            summary(3, 0, 2, 193).as_deref(),
            Some("3 problems in 2 of 193 files")
        );
        assert_eq!(
            summary(1, 0, 1, 1).as_deref(),
            Some("1 problem in 1 of 1 file")
        );
        assert_eq!(
            summary(3, 1, 1, 193).as_deref(),
            Some("3 problems: 2 in 1 of 193 files, 1 not in any one file")
        );
        assert_eq!(
            summary(1, 1, 0, 5).as_deref(),
            Some("1 problem, not in any one file")
        );
        assert_eq!(
            summary(2, 2, 0, 0).as_deref(),
            Some("2 problems, not in any one file")
        );
    }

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
                local_target(&[], "a.md", destination),
                Local::Elsewhere,
                "{destination}"
            );
        }
    }

    #[test]
    fn local_paths_resolve_against_the_page_directory() {
        let root = ["/", "repo", "docs"].map(str::to_owned);
        let at = |from: &str, destination: &str| local_target(&root, from, destination);
        let file = |s: &str| Local::File(s.to_owned());
        assert_eq!(at("notes/a.md", "b.md"), file("notes/b.md"));
        assert_eq!(at("notes/a.md", "../index.md#x"), file("index.md"));
        assert_eq!(at("notes/a.md", "/games/g.pgn?x"), file("games/g.pgn"));
        assert_eq!(at("notes/a.md", "./c%20d.md"), file("notes/c d.md"));
        assert_eq!(at("a.md", "x/../y.md"), file("y.md"));
        assert_eq!(at("a.md", "/"), Local::Outside);
        assert_eq!(at("a.md", "%ff.md"), Local::Outside);
    }

    /// A path out of the root comes back in through the root's own name,
    /// as it does on GitHub; any other path out of it is beyond the site.
    #[test]
    fn local_paths_may_climb_out_of_the_root_and_back() {
        let root = ["/", "repo", "docs"].map(str::to_owned);
        let at = |from: &str, destination: &str| local_target(&root, from, destination);
        let file = |s: &str| Local::File(s.to_owned());
        assert_eq!(at("notes/a.md", "../../docs/b.md"), file("b.md"));
        assert_eq!(at("a.md", "../docs/notes/c.md#x"), file("notes/c.md"));
        assert_eq!(at("a.md", "../docs"), Local::Outside);
        assert_eq!(at("notes/a.md", "../../up.md"), Local::Beyond);
        assert_eq!(at("a.md", "../other/docs/b.md"), Local::Beyond);
        assert_eq!(at("a.md", "../../../../../b.md"), Local::Beyond);
        assert_eq!(local_target(&[], "a.md", "../b.md"), Local::Beyond);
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
    fn ids_are_read_from_tags_only() {
        let ids = html_ids(
            "<h2 id=\"a&amp;b\">x</h2><a name='n' href=\"#q\">id=\"no\"</a>\
             <p>id=&quot;no&quot;</p><span\nID=bare>",
        );
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        assert_eq!(ids, ["a&b", "bare", "n"]);
        assert!(html_ids("<p id=\"open").contains("open"));
        assert!(html_ids("<").is_empty());
    }

    /// Finding 95: a page's graph carries the basis of its own source, not
    /// of every source of the site, so N pages hold N basis entries before
    /// the merge and not N².
    #[test]
    fn a_page_graph_holds_only_its_own_basis() {
        let registry = dialects();
        let sources: Vec<Source> = ["a.md", "b.md", "c.md"]
            .into_iter()
            .map(|name| Source {
                name: name.to_owned(),
                text: format!("# {name}\n"),
                dialect: registry.for_file_name(name).unwrap(),
                page: page_path(name),
                document: true,
            })
            .collect();
        let graph = resolve_page(
            &registry,
            Utf8Path::new("/w"),
            &sources[1],
            None,
            &mut BTreeSet::new(),
            &mut Vec::new(),
        )
        .unwrap();
        assert_eq!(graph.basis.components.len(), 1);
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
