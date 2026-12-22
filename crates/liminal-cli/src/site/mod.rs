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
//! 3. Every page is read into a [`liminal_workspace::Workspace`]: lowered,
//!    resolved against the basis of its own source, and its body rendered,
//!    each on its own and in parallel. Its graph is not kept. A shared
//!    node, such as a chess position, is listed on every page that holds
//!    it; [`Built::graph`] merges the pages' graphs again, where it is one
//!    node with a `contains` parent in each page that reaches it.
//! 4. A link to another page, or to a directory with an index or README
//!    page, points at that page. A link to a missing file is a diagnostic,
//!    one into a file or directory left out is a warning, and so is a
//!    `#fragment` that matches no `id` of the page it names. A link
//!    that leaves the directory and comes back in through its name finds
//!    its page; one that stays outside is a diagnostic of its own. A
//!    `?query` is not part of the path, and a `:LINE` or `:LINE:COL` after
//!    the name of a file names the file.
//! 5. Each page is rendered with its links to sources pointing at the
//!    target pages' `.html` (percent-encoded), with backlinks and the shared nodes it has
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
//! A [`SiteBuilder`] keeps the site to build it again: after files change,
//! it reads only those, renders again only the pages they affect, and
//! writes only the files of the site whose bytes changed.
//!
//! The output depends only on the directory's relative paths and contents,
//! and on its own name and its parents' names for a link that climbs out of
//! it and back in (`../../docs/a.md`): no time stamps, and no ordering that
//! depends on hashing.

mod frame;
mod links;
mod merged;
mod outputs;
mod render;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use anyhow::Result;
use camino::{Utf8Path, Utf8PathBuf};
use liminal_cir::DerivedGraph;
use liminal_dialect::html::SiteOptions;
use liminal_dialect::{Code, Problem};
pub use liminal_workspace::Markdown;
use liminal_workspace::{Changed, LoadOptions, Loaded, Target, Workspace};

use self::frame::{Frame, dir_of, site_styles};
pub(crate) use self::outputs::MARKER;
use self::outputs::{
    Content, GRAPH_JSON, MERGED_GRAPH, Outputs, Written, prepare_out, read_receipts,
};
use self::render::{PageInfo, Shared, index_section, page_sections};
use crate::config::{Config, FILE};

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

    /// How the directory is loaded for these options.
    fn load_options(&self) -> Result<LoadOptions> {
        Ok(LoadOptions {
            markdown: self.markdown,
            exclude: self.exclude.clone(),
            out: self.out.clone(),
            receipts: read_receipts(self.receipts.as_deref())?.map(Arc::from),
            keep_graphs: false,
            bodies: Some(SiteOptions::ALL),
        })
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
    /// How many files were read: pages and copied files, and the settings
    /// when a problem is in them.
    pub files_read: usize,
    /// How many of the diagnostics are in no one file: a file skipped for
    /// its name, receipts no page asks for, or a shared node that differs
    /// between pages.
    pub problems_in_no_file: usize,
    /// How many files of the site were written: on a rebuild, only those
    /// whose bytes changed.
    pub files_written: usize,
    /// The directory read, for [`Built::graph`].
    site: Option<Arc<Loaded>>,
}

impl Built {
    /// The line that counts the problems, for after them: `3 problems in 2
    /// of 193 files`, where 193 is [`Built::files_read`]. With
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

    /// The directory read, with what was found in each file; `None` for a
    /// result of [`SiteBuilder::rebuild`] (see [`SiteBuilder::workspace`]).
    #[must_use]
    pub fn workspace(&self) -> Option<&Workspace> {
        self.site.as_deref().map(|site| &site.workspace)
    }

    /// The merged graph of every page: each page's graph, made again, and
    /// a `liminal.links-to` relation from each link to the page it points
    /// at. A shared node, such as a chess position, is one node with a
    /// `contains` parent in each page that reaches it.
    ///
    /// # Errors
    ///
    /// Fails if a page's graph cannot be made or viewed, or if this result
    /// came from [`SiteBuilder::rebuild`], which keeps the pages.
    pub fn graph(&self) -> Result<DerivedGraph> {
        match &self.site {
            Some(site) => merged::merged_graph(site),
            None => anyhow::bail!("the pages are kept by the site builder"),
        }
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

/// Build the site described by `options`.
///
/// Nothing is written until every page has been read, resolved and
/// rendered, so a failed build leaves the output directory as it was.
///
/// # Errors
///
/// Fails if the root cannot be read, a page cannot be read, two sources
/// would be written to the same file, the receipts file cannot be read, or
/// the output directory is not empty and was not written by `lim build`,
/// or holds the root; or if the output directory is the settings' `[build]
/// out` and leads out of the root (see
/// [`check_out`](crate::config::check_out)).
pub fn build_site(options: &BuildOptions) -> Result<Built> {
    let (builder, mut built) = SiteBuilder::new(options)?;
    built.site = Some(Arc::new(builder.loaded));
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
/// Fails if the root or a page cannot be read, the receipts file cannot be
/// read, or the output directory holds the root.
pub fn check_site(options: &BuildOptions) -> Result<Built> {
    let loaded = liminal_workspace::load(&options.root, &options.config, &options.load_options()?)?;
    let mut builder = SiteBuilder {
        options: options.clone(),
        loaded,
        written: Written::new(),
        shared: Shared::default(),
        layout: Layout::default(),
        problems: BTreeMap::new(),
    };
    let (mut built, outputs) = builder.make(None)?;
    let collisions = outputs.collisions();
    built.problems_in_no_file += collisions.len();
    built.diagnostics.extend(collisions);
    in_file_order(&mut built.diagnostics);
    built.site = Some(Arc::new(builder.loaded));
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

/// A site built, kept to build again after its files change: only the
/// files that changed are read again, only the pages they affect are
/// rendered again, and only the files of the site whose bytes changed are
/// written.
#[derive(Debug)]
pub struct SiteBuilder {
    options: BuildOptions,
    loaded: Loaded,
    /// What the last build wrote.
    written: Written,
    /// The nodes shared across pages, at the last build.
    shared: Shared,
    /// The pages and stylesheets, at the last build.
    layout: Layout,
    /// Each page's problems, at the last build.
    problems: BTreeMap<String, Vec<Problem>>,
}

/// What every page's frame is made from: the pages, by source name, the
/// stylesheets, and whether a page of the site is the index.
#[derive(Debug, Default)]
struct Layout {
    pages: BTreeMap<String, PageInfo>,
    styles: Vec<String>,
    has_index: bool,
}

/// The pages to render: all of them, or these by name, with the index if
/// `index`.
struct Affected {
    names: BTreeSet<String>,
    index: bool,
    /// Copied files to copy again.
    assets: BTreeSet<String>,
}

impl SiteBuilder {
    /// Build the site described by `options`, as [`build_site`] does, and
    /// keep it to build again.
    ///
    /// # Errors
    ///
    /// As [`build_site`].
    pub fn new(options: &BuildOptions) -> Result<(Self, Built)> {
        // Checked and written by one name: `site/` is `site`.
        let options = &BuildOptions {
            out: crate::config::normal(&options.out),
            ..options.clone()
        };
        check_output(options)?;
        let loaded =
            liminal_workspace::load(&options.root, &options.config, &options.load_options()?)?;
        let mut builder = Self {
            options: options.clone(),
            loaded,
            written: Written::new(),
            shared: Shared::default(),
            layout: Layout::default(),
            problems: BTreeMap::new(),
        };
        let (mut built, outputs) = builder.make(None)?;
        outputs.check()?;
        in_file_order(&mut built.diagnostics);
        prepare_out(&options.out)?;
        built.files_written = builder.write(&outputs)?;
        Ok((builder, built))
    }

    /// The options the site is built with.
    #[must_use]
    pub fn options(&self) -> &BuildOptions {
        &self.options
    }

    /// The directory read, with what was found in each file at the last
    /// build.
    #[must_use]
    pub fn workspace(&self) -> &Workspace {
        &self.loaded.workspace
    }

    /// Build the site again after the files `changed` (names from the
    /// root, of files added, changed or removed) changed: read them again,
    /// render again the pages they affect, and write the files of the site
    /// whose bytes changed. If the settings file changed, or the output
    /// directory is gone, everything is.
    ///
    /// # Errors
    ///
    /// As [`build_site`]. After an error, build anew with
    /// [`SiteBuilder::new`].
    pub fn rebuild(&mut self, changed: &BTreeSet<String>) -> Result<Built> {
        // Watching, the site is built again and again: the output directory
        // is checked each time, and anything in it that is not what the
        // last build wrote, such as a symbolic link, has it written anew.
        check_output(&self.options)?;
        let fresh = !outputs::intact(&self.options.out, &self.written);
        let what = self.loaded.refresh(changed)?;
        let affected = if fresh || changed.contains(FILE) {
            None
        } else {
            self.affected(&what)
        };
        if affected.is_some() {
            let again = what
                .problems_changed
                .iter()
                .chain(&what.files)
                .chain(&what.links_changed)
                .chain(&what.removed);
            for name in again {
                self.problems.remove(name);
            }
        } else {
            self.problems.clear();
        }
        let (mut built, outputs) = self.make(affected.as_ref())?;
        outputs.check()?;
        in_file_order(&mut built.diagnostics);
        if fresh {
            prepare_out(&self.options.out)?;
            self.written.clear();
        }
        built.files_written = self.write(&outputs)?;
        Ok(built)
    }

    /// The pages that what changed affects: the pages that changed; those
    /// whose links point elsewhere now; those whose backlinks or shared
    /// nodes involve a page that changed; those whose sidebar shows a title
    /// that changed, or whose backlinks name it; and the index if a title
    /// or a shared node changed. `None` for every page, when the
    /// stylesheets changed.
    fn affected(&self, what: &Changed) -> Option<Affected> {
        let workspace = &self.loaded.workspace;
        let layout = self.layout(&mut Vec::new());
        if layout.styles != self.layout.styles {
            return None;
        }
        let mut names: BTreeSet<String> = what
            .files
            .iter()
            .chain(&what.links_changed)
            .chain(&what.backlinks_changed)
            .filter(|name| workspace.file(name).is_some())
            .cloned()
            .collect();
        // The pages whose frame changed: those in a directory whose
        // sidebar or breadcrumbs show a page, title or landing page that
        // changed.
        let before = Frame::new(
            &self.options,
            Vec::new(),
            &self.layout.pages,
            !self.layout.has_index,
        );
        let after = Frame::new(&self.options, Vec::new(), &layout.pages, !layout.has_index);
        let dirs: BTreeSet<&str> = before.dirs().chain(after.dirs()).collect();
        let reframed: BTreeSet<&str> = dirs
            .into_iter()
            .filter(|dir| before.dir_frame(dir) != after.dir_frame(dir))
            .collect();
        for (name, info) in &layout.pages {
            if reframed.contains(dir_of(&info.page)) {
                names.insert(name.clone());
            }
        }
        let shared = Shared::of(workspace);
        let mut index = what.names_changed || !what.titles_changed.is_empty();
        for name in &what.files {
            let before = self.shared.partners(name);
            let after = shared.partners(name);
            index |= before != after
                || workspace
                    .file(name)
                    .is_some_and(|file| file.shared.iter().any(|node| node.top));
            names.extend(before);
            names.extend(after);
        }
        // A page whose title or place changed is shown by the pages it
        // links to (their backlinks) and those it shares nodes with.
        let moved = layout.pages.iter().filter(|(name, info)| {
            self.layout
                .pages
                .get(*name)
                .is_some_and(|old| old.page != info.page)
        });
        let shown: BTreeSet<&String> = what
            .titles_changed
            .iter()
            .chain(moved.map(|(name, _)| name))
            .collect();
        for name in shown {
            if let Some(file) = workspace.file(name) {
                for at in 0..file.links.len() {
                    if let Some(Target::File { name: target, .. }) = workspace.target(name, at)
                        && workspace.file(target).is_some()
                    {
                        names.insert(target.clone());
                    }
                }
            }
            names.extend(shared.partners(name));
        }
        let assets = what
            .files
            .iter()
            .filter(|name| workspace.contains(name) && workspace.file(name).is_none())
            .cloned()
            .collect();
        Some(Affected {
            names,
            index,
            assets,
        })
    }

    /// Render the pages `affected` names (every page if `None`), and find
    /// every problem: what was found, and the files of the site.
    #[allow(clippy::too_many_lines)]
    /// Write `outputs` to the output directory, rendering each page only as
    /// it is written (see [`Outputs::update`]).
    fn write(&mut self, outputs: &Outputs) -> Result<usize> {
        let Self {
            options,
            loaded,
            written,
            shared,
            layout,
            ..
        } = self;
        let workspace = &loaded.workspace;
        let pages = &layout.pages;
        let frame = Frame::new(options, layout.styles.clone(), pages, !layout.has_index);
        outputs.update(&options.out, written, &mut |content| {
            let mut html = String::new();
            match content {
                Content::Page(name) => {
                    let info = &pages[name];
                    let file = workspace.file(name).expect("a page of the workspace");
                    let body = render::body(workspace, name, &info.page);
                    html.reserve(body.len() + 8192);
                    frame.start(&mut html, &info.page, &info.title);
                    html.push_str(&body);
                    if !body.is_empty() && !body.ends_with('\n') {
                        html.push('\n');
                    }
                    html.push_str("</main>\n");
                    page_sections(&mut html, workspace, file, info, shared, pages);
                    if info.page == "index.html" {
                        index_section(&mut html, shared, pages);
                    }
                    Frame::end(&mut html);
                }
                Content::Index => {
                    frame.start(&mut html, "index.html", "Index");
                    html.push_str("<h1>Index</h1>\n</main>\n");
                    index_section(&mut html, shared, pages);
                    Frame::end(&mut html);
                }
                Content::Bytes(_) | Content::Copy(_) => {}
            }
            html.into_bytes()
        })
    }

    /// The layout of the site as the workspace stands, with the problems
    /// of its stylesheets added to `diagnostics`.
    fn layout(&self, diagnostics: &mut Vec<Problem>) -> Layout {
        let workspace = &self.loaded.workspace;
        let assets: BTreeSet<&str> = workspace.assets().collect();
        let styles = site_styles(&self.options, &assets, diagnostics);
        let pages: BTreeMap<String, PageInfo> = workspace
            .files()
            .map(|file| {
                let page = workspace.page_of(&file.name).unwrap_or(&file.name);
                (file.name.clone(), PageInfo::of(file, page))
            })
            .collect();
        let has_index = pages.values().any(|info| info.page == "index.html");
        Layout {
            pages,
            styles,
            has_index,
        }
    }

    fn make(&mut self, affected: Option<&Affected>) -> Result<(Built, Outputs)> {
        let options = &self.options;
        let root = &options.root;
        let workspace = &self.loaded.workspace;
        let mut diagnostics = options.config.problems.clone();
        let mut in_file = BTreeSet::new();
        if !diagnostics.is_empty() {
            in_file.insert(FILE.to_owned());
        }
        let read = self.loaded.problems();
        let mut in_no_file = read.len() - self.loaded.problem_files().count();
        in_file.extend(self.loaded.problem_files().map(str::to_owned));
        diagnostics.extend(read);
        for file in workspace.files() {
            let problems = self
                .problems
                .entry(file.name.clone())
                .or_insert_with(|| workspace.problems(&file.name));
            if !problems.is_empty() {
                in_file.insert(file.name.clone());
                diagnostics.extend(problems.iter().cloned());
            }
        }
        let site_problems = workspace.site_problems();
        in_no_file += site_problems.len();
        diagnostics.extend(site_problems);
        let conflicts = conflicts(root, workspace);
        in_no_file += conflicts.len();
        diagnostics.extend(conflicts);

        let assets: BTreeSet<&str> = workspace.assets().collect();
        let before_styles = diagnostics.len();
        let Layout {
            pages,
            styles,
            has_index,
        } = self.layout(&mut diagnostics);
        for problem in &diagnostics[before_styles..] {
            if problem.file.is_some() && problem.file == options.config.file {
                in_file.insert(FILE.to_owned());
            } else {
                in_no_file += 1;
            }
        }

        let shared = Shared::of(workspace);
        let index = affected.is_none_or(|affected| affected.index);
        let mut outputs = Outputs::default();
        let mut written_pages = Vec::with_capacity(pages.len());
        for (name, info) in &pages {
            let render = affected.is_none_or(|affected| affected.names.contains(name))
                || (index && info.page == "index.html");
            let content = render.then(|| Content::Page(name.clone()));
            outputs.add(info.page.clone(), content, name);
            written_pages.push(Utf8PathBuf::from(&info.page));
        }
        if !has_index {
            let content = index.then_some(Content::Index);
            outputs.add("index.html".to_owned(), content, "the site index");
        }
        let mut written_assets = Vec::with_capacity(assets.len());
        for name in &assets {
            let copy = affected.is_none_or(|affected| affected.assets.contains(*name));
            let content = copy.then(|| Content::Copy(self.loaded.path(name)));
            outputs.add((*name).to_owned(), content, name);
            written_assets.push(Utf8PathBuf::from(*name));
        }
        if options.graph {
            let json = merged::graph_json(&self.loaded)?;
            outputs.add(GRAPH_JSON.to_owned(), Some(json.into()), MERGED_GRAPH);
        }
        self.shared = shared;
        self.layout = Layout {
            pages,
            styles,
            has_index,
        };
        let built = Built {
            files_read: written_pages.len()
                + written_assets.len()
                + usize::from(in_file.contains(FILE)),
            pages: written_pages,
            assets: written_assets,
            diagnostics,
            files_with_problems: in_file,
            problems_in_no_file: in_no_file,
            files_written: 0,
            site: None,
        };
        Ok((built, outputs))
    }
}

/// Check that the site may be written to the output directory: one the
/// settings name must stay inside the root (only one given on the command
/// line may be elsewhere; see [`check_out`](crate::config::check_out)),
/// and it may not be a symbolic link.
fn check_output(options: &BuildOptions) -> Result<()> {
    if let (Some(file), Some(out)) = (&options.config.file, &options.config.build.out)
        && crate::config::under(&options.root, out) == options.out
    {
        crate::config::check_out(file, &options.root, &options.out)?;
    }
    outputs::check_out_dir(&options.out)
}

/// A problem for each page that holds a shared node with another payload
/// than the first page that holds it, by name: the first is kept.
fn conflicts(root: &Utf8Path, workspace: &Workspace) -> Vec<Problem> {
    let mut first: BTreeMap<_, (&str, _)> = BTreeMap::new();
    let mut problems = Vec::new();
    for file in workspace.files() {
        for node in &file.shared {
            let (kept, payload) = *first.entry(node.id).or_insert((&file.name, node.payload));
            if payload != node.payload {
                problems.push(
                    Problem::new(
                        Code::SharedNodeDiffers,
                        format!(
                            "shared node {} differs between pages; the one from {kept} is kept",
                            node.id
                        ),
                    )
                    .in_file(root),
                );
            }
        }
    }
    problems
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
}
