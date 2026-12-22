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

mod anchors;
mod frame;
mod links;
mod outputs;
mod render;
mod walk;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::ops::Range;

use anyhow::{Context, Result, bail};
use camino::{Utf8Path, Utf8PathBuf};
use liminal_cir::DerivedGraph;
use liminal_cir::view::{GraphView, NodeRef};
use liminal_cir::workspace::{self, DebugSourceV2, MergeConflict};
use liminal_dialect::html::{Links, Page, page_path, render_into};
use liminal_dialect::{Code, Dialect, Problem, pipeline};
use liminal_hir::reserved;
use liminal_id::{ContentHash, JurisdictionKey, PathId, SourceId};

use self::anchors::{duplicate_places, html_ids};
use self::frame::{Frame, site_styles};
use self::links::{LinkOutcome, find_links, percent_decode};
pub(crate) use self::outputs::MARKER;
use self::outputs::{Content, GRAPH_JSON, MERGED_GRAPH, Outputs, prepare_out, read_receipts};
use self::render::{
    PageInfo, first_heading, index_section, page_sections, resolve_page, shared_counts,
};
pub(crate) use self::walk::hidden;
use self::walk::{Source, Walked, is_site_file, lexical, out_within_root, share_pages, walk};
use crate::compile::dialects;
use crate::config::{Config, FILE};
use crate::glob::Glob;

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
    /// Building a directory), besides those of `[build] exclude`. A
    /// pattern here that matches nothing is reported.
    pub exclude: Vec<String>,
    /// Stylesheets every page links after the default one and those of
    /// `[style] css`: a path from the directory read to a `.css` file in
    /// it, or a URL.
    pub styles: Vec<String>,
    /// Whether every page carries the default stylesheet.
    pub default_style: bool,
    /// The settings of the site's `Liminal.toml`, or none. The fields above
    /// are what the command line and the settings come to together; these
    /// add what only the settings say, and their problems, which are
    /// reported with the site's.
    pub config: Config,
}

impl BuildOptions {
    /// Every exclude pattern: those of the settings, then those given.
    pub(crate) fn excludes(&self) -> impl Iterator<Item = &str> {
        self.config
            .build
            .exclude
            .iter()
            .chain(&self.exclude)
            .map(String::as_str)
    }
}

/// The result of building a site.
#[derive(Debug, Clone)]
pub struct Built {
    /// The pages written, relative to the site root.
    pub pages: Vec<Utf8PathBuf>,
    /// The files copied as they are, relative to the site root.
    pub assets: Vec<Utf8PathBuf>,
    /// Problems found.
    pub diagnostics: Vec<Problem>,
    /// The files the diagnostics are in, by name relative to the directory
    /// read, or `Liminal.toml` for the settings.
    pub files_with_problems: BTreeSet<String>,
    /// How many files were read: pages, copied files and the settings.
    pub files_read: usize,
    /// How many of the diagnostics are in no one file: a file skipped for
    /// its name, receipts no page asks for, or a shared node that differs
    /// between pages.
    pub problems_in_no_file: usize,
    /// The merged graph of every page.
    pub graph: DerivedGraph,
}

impl Built {
    /// The line that counts the problems, for after them: `3 problems in 2
    /// of 193 files`, where 193 is every file read: pages, assets and the
    /// settings. With
    /// problems in no one file it is `3 problems: 2 in 1 of 193 files, 1
    /// not in any one file`, or `1 problem, not in any one file`. `None`
    /// when there were no problems.
    #[must_use]
    pub fn summary(&self) -> Option<String> {
        summary(
            self.diagnostics.len(),
            self.problems_in_no_file,
            self.files_with_problems.len(),
            self.files_read,
        )
    }
}

/// The byte range of the source a node was read from, or `0..0`.
fn node_range(node: NodeRef<'_>) -> Range<usize> {
    node.provenance().map_or(0..0, |p| {
        usize::try_from(p.range.start).unwrap_or(usize::MAX)
            ..usize::try_from(p.range.end).unwrap_or(usize::MAX)
    })
}

/// What a conflict in merging the pages' graphs says, in the directory
/// `root` whose pages are `sources`.
fn conflict_problem(root: &Utf8Path, sources: &[Source], conflict: &MergeConflict) -> Problem {
    let MergeConflict::SharedPayloadDiffers { node, kept_source } = conflict;
    let kept = sources
        .iter()
        .find(|source| SourceId::from_name(&source.name) == *kept_source)
        .map_or_else(|| kept_source.to_string(), |source| source.name.clone());
    Problem::new(
        Code::SharedNodeDiffers,
        format!("shared node {node} differs between pages; the one from {kept} is kept"),
    )
    .in_file(root)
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
/// by `lim build`, or holds the root; or if the output directory is the
/// settings' `[build] out` and leads out of the root (see
/// [`check_out`](crate::config::check_out)).
pub fn build_site(options: &BuildOptions) -> Result<Built> {
    // An output directory the settings name must be inside the root; only
    // one given on the command line may be elsewhere.
    if let (Some(file), Some(out)) = (&options.config.file, &options.config.build.out)
        && crate::config::under(&options.root, out) == options.out
    {
        crate::config::check_out(file, &options.root, &options.out)?;
    }
    let (mut built, outputs) = make_site(options)?;
    outputs.check()?;
    in_file_order(&mut built.diagnostics);
    prepare_out(&options.out)?;
    outputs.write(&options.out)?;
    Ok(built)
}

/// Read, resolve and render the site described by `options` as
/// [`build_site`] does, and report its problems, but write nothing. Two
/// sources that would write the same file are a problem here, not a
/// failure. An empty [`BuildOptions::out`] names no output directory to
/// leave out of the reading.
///
/// # Errors
///
/// Fails if the root cannot be read, a page cannot be lowered, resolved or
/// viewed, the receipts file cannot be read, or the output directory holds
/// the root.
pub fn check_site(options: &BuildOptions) -> Result<Built> {
    let (mut built, outputs) = make_site(options)?;
    let collisions = outputs.collisions();
    built.problems_in_no_file += collisions.len();
    built.diagnostics.extend(collisions);
    in_file_order(&mut built.diagnostics);
    Ok(built)
}

/// Sort `problems` by file, then by where each starts, so that a file's
/// problems read from top to bottom. A problem about a whole file comes
/// before those placed in it, and one about no file first of all; problems
/// at one place keep the order they were found in.
fn in_file_order(problems: &mut [Problem]) {
    let start = |problem: &Problem| problem.span.as_ref().map(|span| span.range.start);
    problems.sort_by(|a, b| a.file.cmp(&b.file).then_with(|| start(a).cmp(&start(b))));
}

/// The most a file may hold to be read as a page: 8 MiB. A larger one is
/// copied as it is, with a warning, so that a tree of large generated files
/// a dialect claims is not all held in memory as text.
const MAX_PAGE_BYTES: u64 = 8 << 20;

/// `file` read as a page: by the dialect that claims it, with `.md` read as
/// `markdown`, or else as plain text. `None` if it is not UTF-8.
fn read_page(
    registry: &liminal_dialect::Registry,
    markdown: Markdown,
    file: &Walked,
) -> Result<Option<Source>> {
    let bytes = fs::read(&file.path).with_context(|| format!("read {}", file.path))?;
    let Ok(text) = String::from_utf8(bytes) else {
        return Ok(None);
    };
    let Some((mut dialect, fell_back)) = registry.for_file_name_or_fallback(&file.name) else {
        bail!("no dialect reads {}", file.path);
    };
    if dialect.id() == liminal_commonmark::Gfm.id() {
        match markdown {
            Markdown::Gfm => {}
            Markdown::CommonMark => dialect = &liminal_commonmark::CommonMark,
            Markdown::Gfmx => dialect = &liminal_commonmark::Gfmx,
        }
    }
    // A file made a page by `[build] pages` is plain text, not a document.
    let document = !fell_back
        && registry
            .primary_schema(dialect)
            .is_some_and(|schema| schema.id == liminal_prose::PROSE.id);
    Ok(Some(Source {
        page: page_path(&file.name),
        name: file.name.clone(),
        text,
        dialect,
        document,
        lines: std::cell::OnceCell::new(),
    }))
}

/// The site described by `options`, read, resolved and rendered: what was
/// found, and the files to write.
#[allow(clippy::too_many_lines)]
fn make_site(options: &BuildOptions) -> Result<(Built, Outputs)> {
    let root = &options.root;
    match fs::metadata(root) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            bail!("{root} does not exist");
        }
        Err(error) => return Err(error).with_context(|| format!("read {root}")),
        Ok(meta) if !meta.is_dir() => bail!("{root} is not a directory"),
        Ok(_) => {}
    }
    let skip = if options.out.as_str().is_empty() {
        None
    } else {
        out_within_root(root, &options.out)?
    };
    let registry = dialects();
    let mut diagnostics = options.config.problems.clone();
    let mut in_file = BTreeSet::new();
    if !diagnostics.is_empty() {
        in_file.insert(FILE.to_owned());
    }
    let receipts = read_receipts(options.receipts.as_deref())?;

    let mut sources = Vec::new();
    let mut asset_files = Vec::new();
    let exclude: Vec<Glob> = options.excludes().map(Glob::new).collect();
    let mut used = vec![false; exclude.len()];
    let walked = walk(root, skip.as_deref(), &exclude, &mut used, &mut diagnostics)?;
    // A pattern of the settings may match nothing in some trees; one given
    // on the command line was meant for this one.
    let given = exclude.len() - options.exclude.len();
    for (glob, used) in exclude.iter().zip(&used).skip(given) {
        if !used {
            diagnostics.push(
                Problem::new(
                    Code::ExcludeUnused,
                    format!("--exclude {} matched no file or directory", glob.written()),
                )
                .in_file(root),
            );
        }
    }
    let mut in_no_file = diagnostics.len() - options.config.problems.len();
    let copy: Vec<Glob> = options
        .config
        .build
        .copy
        .iter()
        .map(|glob| Glob::new(glob))
        .collect();
    let as_pages: Vec<Glob> = options
        .config
        .build
        .pages
        .iter()
        .map(|glob| Glob::new(glob))
        .collect();
    for file in walked {
        let matches = |globs: &[Glob]| globs.iter().any(|glob| glob.matches(&file.name));
        let claimed = registry.for_file_name(&file.name).is_some();
        // What a dialect claims is a page, and what none claims is copied
        // as it is, unless the settings say otherwise; a file a web host
        // reads is always copied.
        if matches(&copy) || is_site_file(&file.name) || !(claimed || matches(&as_pages)) {
            asset_files.push((file.name, file.path));
            continue;
        }
        if file.len > MAX_PAGE_BYTES {
            let says = format!(
                "{} MiB is more than the {} MiB a page may be; copied as an asset, not rendered",
                file.len.div_ceil(1 << 20),
                MAX_PAGE_BYTES >> 20
            );
            diagnostics.push(Problem::new(Code::TooLarge, says).in_file(&file.path));
            in_file.insert(file.name.clone());
            asset_files.push((file.name, file.path));
            continue;
        }
        if let Some(source) = read_page(&registry, options.markdown, &file)? {
            sources.push(source);
        } else {
            diagnostics.push(
                Problem::new(Code::NotUtf8, "not UTF-8; copied as an asset, not rendered")
                    .in_file(&file.path),
            );
            in_file.insert(file.name.clone());
            asset_files.push((file.name, file.path));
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
            diagnostics.push(
                Problem::new(
                    Code::UnusedReceipt,
                    format!("receipts for work no page asks for: {unasked}"),
                )
                .in_file(root),
            );
            in_no_file += 1;
        }
    }

    let merged = pages_merged.finish(basis);
    let mut graph = merged.graph;
    for conflict in &merged.conflicts {
        diagnostics.push(conflict_problem(root, &sources, conflict));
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
                range,
                destination,
                beyond,
            } => {
                let (code, says) = if beyond {
                    (
                        Code::LinkOutsideRoot,
                        "local link leaves the directory being built: ",
                    )
                } else {
                    (Code::BrokenLink, "broken local link to ")
                };
                broken.push((page, range.start, range.end, code, says, destination));
            }
            LinkOutcome::Search {
                page,
                range,
                destination,
            } => broken.push((
                page,
                range.start,
                range.end,
                Code::OrgSearchLink,
                "Org heading and search links are not resolved; left as written: ",
                destination,
            )),
            LinkOutcome::Fragment {
                page,
                range,
                target,
                fragment,
            } => fragments.push((page, range.start, range.end, target, fragment)),
        }
    }
    workspace::add_relations(&mut graph, reserved::LINKS_TO, links_to);
    broken.sort();
    for (page, start, end, code, says, destination) in broken {
        let source = &sources[page];
        diagnostics.push(source.problem(root, start..end, code, format!("{says}{destination}")));
        in_file.insert(source.name.clone());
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
    for problem in &diagnostics[before_styles..] {
        if problem.file.is_some() && problem.file == options.config.file {
            in_file.insert(FILE.to_owned());
        } else {
            in_no_file += 1;
        }
    }
    let frame = Frame::new(options, styles, &pages, !has_index);
    let counts = shared_counts(&view);
    let mut outputs = Outputs::default();
    let mut ids = Vec::with_capacity(sources.len());
    let mut written_pages = Vec::new();
    for source in &sources {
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
        for (range, id) in duplicate_places(document, &rendered.duplicate_ids) {
            let shown = liminal_dialect::html::shown_id(id);
            let says = format!(
                "id #{shown} is given to more than one element of {}",
                source.page
            );
            diagnostics.push(source.problem(root, range, Code::DuplicateId, says));
            in_file.insert(source.name.clone());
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
        outputs.add(source.page.clone(), html.into_bytes().into(), &source.name);
        written_pages.push(Utf8PathBuf::from(&source.page));
    }
    if !has_index {
        let mut html = String::new();
        frame.start(&mut html, "index.html", "Index");
        html.push_str("<h1>Index</h1>\n</main>\n");
        index_section(&mut html, &view, &pages);
        Frame::end(&mut html);
        outputs.add(
            "index.html".to_owned(),
            html.into_bytes().into(),
            "the site index",
        );
    }
    let mut written_assets = Vec::new();
    for (name, path) in asset_files {
        outputs.add(name.clone(), Content::Copy(path), &name);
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
        outputs.add(GRAPH_JSON.to_owned(), json.into(), MERGED_GRAPH);
    }
    drop(view);

    fragments.sort();
    fragments.dedup();
    for (page, start, end, target, fragment) in fragments {
        let decoded = percent_decode(&fragment).unwrap_or_else(|| fragment.clone());
        if ids[target].contains(&decoded) || ids[target].contains(&fragment) {
            continue;
        }
        let source = &sources[page];
        let says = format!(
            "link fragment #{fragment} matches nothing in {}",
            sources[target].page
        );
        diagnostics.push(source.problem(root, start..end, Code::MissingFragment, says));
        in_file.insert(source.name.clone());
    }

    let built = Built {
        files_read: written_pages.len()
            + written_assets.len()
            + usize::from(options.config.file.is_some()),
        pages: written_pages,
        assets: written_assets,
        diagnostics,
        files_with_problems: in_file,
        problems_in_no_file: in_no_file,
        graph,
    };
    Ok((built, outputs))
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
    fn a_shared_node_that_differs_names_the_page_kept() {
        let source = Source {
            name: "a.md".to_owned(),
            text: String::new(),
            dialect: &liminal_commonmark::Gfm,
            page: "a.html".to_owned(),
            document: true,
            lines: std::cell::OnceCell::new(),
        };
        let node = liminal_cir::shared_node_id("chess.position:k");
        let conflict = MergeConflict::SharedPayloadDiffers {
            node,
            kept_source: SourceId::from_name("a.md"),
        };
        let problem = conflict_problem(Utf8Path::new("docs"), &[source], &conflict);
        assert_eq!(
            problem.to_string(),
            format!(
                "docs: warning[L0405]: shared node {node} differs between pages; the one from \
                 a.md is kept"
            )
        );
    }
}
