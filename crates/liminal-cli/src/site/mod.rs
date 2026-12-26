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
//!    the name of a file names the file. A URL in raw HTML (an `href`,
//!    `src` or `poster`; see [`liminal_dialect::raw_html`]) is a link too.
//! 5. Each page is rendered with its links to sources pointing at the
//!    target pages' `.html` (percent-encoded), and links from the root
//!    (`/img/a.png`) made relative, with backlinks and the shared nodes it
//!    has in common with other pages (at most 20 pages per node; the index
//!    has them all). Headings get ids as GitHub gives them (see
//!    [`liminal_dialect::html::slug`]), so a `#fragment` can name one. An
//!    id an author wrote (`{#id}` in the Markdown superset) is written as
//!    it is and no slug takes it, nor one raw HTML gives; one given to
//!    more than one element of a page, or that a footnote also has, is a
//!    diagnostic at each element that has it. A page's title is the
//!    `title` of its front matter or an Org `#+TITLE:`, or else the text of
//!    its first heading, or else what a page of data says (a chess game's
//!    `Event`, a JSON object's `title`), or else its file's name as words
//!    (see `render::name_title`). A page whose
//!    front matter says `draft: true` is left out, unless `[build] drafts`
//!    is on, and a link to it is a warning. With [`BuildOptions::graph`],
//!    `graph.json` holds the merged graph as compact debug JSON; no page
//!    refers to it.
//! 6. Every page is framed alike (see [`frame`]): a head with its
//!    description, Open Graph tags and the stylesheets, a bar of
//!    breadcrumbs, a sidebar of the pages and subdirectories of the page's
//!    own directory in navigation order, a table of contents for a long
//!    page, and links to the previous and next pages; the `[site] head`
//!    and `footer` partials, their links written from the root made
//!    relative to the page. Where the site has
//!    no index page, or a directory has no index or README page, the site
//!    writes one, unless `[site] index = "off"`. The site also writes the
//!    built-in stylesheet and script under `_liminal/`, named for their
//!    bytes, `404.html`, `search-index.json` (with scripts on), and, with
//!    a base URL, `sitemap.xml`, `robots.txt` and the feed (see
//!    [`files`]). A `404.md` of the site's own is written to `404.html`
//!    only: no sidebar, pager, sitemap, feed or search index lists it.
//!
//! A [`SiteBuilder`] keeps the site to build it again: after files change,
//! it reads only those, renders again only the pages they affect, and
//! writes only the files of the site whose bytes changed.
//!
//! The output depends only on the directory's relative paths and contents,
//! and on its own name and its parents' names for a link that climbs out of
//! it and back in (`../../docs/a.md`): no time stamps, and no ordering that
//! depends on hashing.

mod files;
mod frame;
mod links;
mod merged;
mod outputs;
mod render;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use anyhow::Result;
use camino::{Utf8Path, Utf8PathBuf};
use liminal_cir::DerivedGraph;
use liminal_dialect::html::SiteOptions;
use liminal_dialect::{Code, Problem};
pub use liminal_workspace::Markdown;
use liminal_workspace::config::IndexPages;
use liminal_workspace::{
    Body, Changed, FileAnalysis, LoadOptions, Loaded, Render, Rules, Target, Workspace,
};

use self::frame::{
    DEFAULT_STYLE, Frame, NOT_FOUND, PageHead, SCRIPT, SiteParts, base_name, base_url, dir_of,
    page_url, script_path, site_styles, style_path,
};
pub(crate) use self::outputs::MARKER;
use self::outputs::{
    Content, GRAPH_JSON, MERGED_GRAPH, Outputs, Written, prepare_out, read_receipts,
};
use self::render::{PageInfo, Shared, index_page, page_sections};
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

    /// Whether pages carry the built-in script: unless `[scripts] enabled
    /// = false`. `lim serve` reloads pages after a build only when they do.
    #[must_use]
    pub fn scripts(&self) -> bool {
        self.config.scripts.enabled != Some(false)
    }

    /// Whether pages whose front matter says `draft: true` are built:
    /// with `[build] drafts = true`.
    #[must_use]
    pub fn drafts(&self) -> bool {
        self.config.build.drafts == Some(true)
    }

    /// How the directory is loaded for these options.
    fn load_options(&self) -> Result<LoadOptions> {
        Ok(LoadOptions {
            markdown: self.markdown,
            exclude: self.exclude.clone(),
            out: self.out.clone(),
            receipts: read_receipts(self.receipts.as_deref())?.map(Arc::from),
            keep_graphs: false,
            render: Render::Body(SiteOptions::ALL),
            ..LoadOptions::default()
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
    /// The drafts left out of the site, which its graph leaves out too.
    drafts: BTreeSet<String>,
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
    /// at. Drafts the site leaves out are left out of it too. A shared node, such as a chess position, is one node with a
    /// `contains` parent in each page that reaches it.
    ///
    /// # Errors
    ///
    /// Fails if a page's graph cannot be made or viewed, or if this result
    /// came from [`SiteBuilder::rebuild`], which keeps the pages.
    pub fn graph(&self) -> Result<DerivedGraph> {
        match &self.site {
            Some(site) => merged::merged_graph(site, &self.drafts),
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
/// Fails if the root cannot be read, a page cannot be read, the receipts
/// file cannot be read, or the output directory is not empty and was not written by `lim build`,
/// or holds the root; or if the output directory is the settings' `[build]
/// out` and leads out of the root (see
/// [`check_out`](crate::config::check_out)).
pub fn build_site(options: &BuildOptions) -> Result<Built> {
    let (builder, mut built) = SiteBuilder::new(options)?;
    built.site = Some(Arc::new(builder.loaded));
    Ok(built)
}

/// Read, resolve and render the site described by `options` as
/// [`build_site`] does, and report its problems, but write nothing. An
/// empty [`BuildOptions::out`] names no output directory to leave out of
/// the reading.
///
/// # Errors
///
/// Fails if the root or a page cannot be read, the receipts file cannot be
/// read, or the output directory holds the root.
pub fn check_site(options: &BuildOptions) -> Result<Built> {
    // Only the problems are wanted: those rendering finds, but not the
    // pages, and those of a large data file, but not its values. A
    // repository is read by its own rules.
    let load = LoadOptions {
        render: Render::Problems(SiteOptions::ALL),
        bare_data_over: Some(liminal_workspace::DATA_DETAIL_BYTES),
        rules: Rules::Repository,
        ..options.load_options()?
    };
    let loaded = liminal_workspace::load(&options.root, &options.config, &load)?;
    // A repository is checked as GitHub shows it: it writes no site, so no
    // page is a draft left out of one, and no two sources write one file.
    let repository = loaded.rules() == Rules::Repository;
    let mut options = options.clone();
    if repository {
        options.config.build.drafts = Some(true);
    }
    let mut builder = SiteBuilder {
        options,
        loaded,
        written: Written::new(),
        shared: Shared::default(),
        layout: Layout::default(),
        problems: BTreeMap::new(),
        citations: BTreeMap::new(),
        search: BTreeMap::new(),
        collided: false,
    };
    let (mut built, outputs) = builder.make(None)?;
    if !repository {
        let _ = collided(&mut built, &outputs);
    }
    in_file_order(&mut built.diagnostics);
    built.site = Some(Arc::new(builder.loaded));
    Ok(built)
}

/// Report each file of the site that two or more sources would write
/// (L0402) with the other problems of `built`. One such file does not stop
/// the build: it is written from one of them, which the problem names, as
/// a broken link does not stop it either. Whether there was one.
fn collided(built: &mut Built, outputs: &Outputs) -> bool {
    let collisions = outputs.collisions();
    built.problems_in_no_file += collisions.len();
    let any = !collisions.is_empty();
    built.diagnostics.extend(collisions);
    any
}

/// Read the directory `options` describe as [`check_site`] does, but
/// render no page and report nothing: what `lim query` searches. With it,
/// the pages the site leaves out as drafts (see [`BuildOptions::drafts`]).
///
/// # Errors
///
/// Fails if the root or a page cannot be read, or the receipts file
/// cannot be read.
pub fn read_site(options: &BuildOptions) -> Result<(Loaded, BTreeSet<String>)> {
    let load = LoadOptions {
        render: Render::Nothing,
        rules: Rules::Repository,
        ..options.load_options()?
    };
    let loaded = liminal_workspace::load(&options.root, &options.config, &load)?;
    // A repository has no drafts: it writes no site to leave them out of.
    let drafts = if options.drafts() || loaded.rules() == Rules::Repository {
        BTreeSet::new()
    } else {
        loaded
            .workspace
            .files()
            .filter(|file| {
                file.front
                    .draft
                    .as_deref()
                    .and_then(render::yaml_bool)
                    .unwrap_or(false)
            })
            .map(|file| file.name.clone())
            .collect()
    };
    Ok((loaded, drafts))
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
    /// The pages and what frames them, at the last build.
    layout: Layout,
    /// Each page's problems, at the last build.
    problems: BTreeMap<String, Vec<Problem>>,
    /// Each page's citations, formatted at the last build (`None` if they
    /// could not be), with the problems formatting them found: those of
    /// each page with citations.
    citations: BTreeMap<String, Cited>,
    /// Each page's entry in the search index, at the last build, with the
    /// body, page and title it was made from.
    search: BTreeMap<String, SearchEntry>,
    /// Whether two sources wrote one file at the last build (L0402). The
    /// next build is then made in full: the file holds what one source
    /// wrote, and an edit may leave another as its only source, unchanged
    /// and so not written again (a page made a draft beside a copied file
    /// of its name, which must then replace it).
    collided: bool,
}

/// A page's citations, formatted (`None` if they could not be), and the
/// problems formatting them found.
type Cited = (Option<Arc<liminal_cite::Formatted>>, Vec<Problem>);

/// A page's entry in the search index, and what it was made from.
#[derive(Debug)]
struct SearchEntry {
    body: Arc<Body>,
    page: String,
    title: String,
    entry: String,
}

/// What every page's frame is made from: the pages the site writes, by
/// source name, the drafts it leaves out, and what all pages share.
#[derive(Debug, Default)]
struct Layout {
    pages: BTreeMap<String, PageInfo>,
    drafts: BTreeSet<String>,
    site: SiteParts,
}

/// The pages to render: these by name, and copied files to copy again.
/// The pages the site makes itself, such as its index, are always made,
/// and written when their bytes change.
struct Affected {
    names: BTreeSet<String>,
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
            citations: BTreeMap::new(),
            search: BTreeMap::new(),
            collided: false,
        };
        let (mut built, outputs) = builder.make(None)?;
        builder.collided = collided(&mut built, &outputs);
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
        let affected = if fresh || changed.contains(FILE) || self.collided {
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
                self.citations.remove(name);
            }
        } else {
            self.problems.clear();
            self.citations.clear();
        }
        let (mut built, outputs) = self.make(affected.as_ref())?;
        self.collided = collided(&mut built, &outputs);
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
    /// nodes involve a page that changed; those whose sidebar or
    /// breadcrumbs show a page, title or order that changed, or whose
    /// previous or next page changed; those that a page whose title,
    /// place or draft status changed links to or shares nodes with; and
    /// those with a query block, when what a query may find changed; and
    /// those with citations whose problems may have changed, as they do
    /// when the bibliographies change. `None` for every page, when what
    /// all pages share changed, such as the stylesheets or the citation
    /// style.
    fn affected(&self, what: &Changed) -> Option<Affected> {
        let workspace = &self.loaded.workspace;
        let layout = self.layout(&mut Vec::new(), &mut Vec::new());
        if layout.site != self.layout.site {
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
        // changed, and those whose previous or next page changed.
        let before = Frame::new(&self.options, &self.layout.site, &self.layout.pages);
        let after = Frame::new(&self.options, &layout.site, &layout.pages);
        let dirs: BTreeSet<&str> = before.dirs().chain(after.dirs()).collect();
        let reframed: BTreeSet<&str> = dirs
            .into_iter()
            .filter(|dir| before.dir_frame(dir) != after.dir_frame(dir))
            .collect();
        for (name, info) in &layout.pages {
            if reframed.contains(dir_of(&info.page))
                || before.pager(&info.page) != after.pager(&info.page)
            {
                names.insert(name.clone());
            }
        }
        let shared = Shared::of(workspace, &layout.pages);
        for name in &what.files {
            names.extend(self.shared.partners(name));
            names.extend(shared.partners(name));
        }
        // A page whose title, place or draft status changed is shown by
        // the pages it links to (their backlinks) and those it shares
        // nodes with.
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
            .chain(self.layout.drafts.symmetric_difference(&layout.drafts))
            .collect();
        // A query block may find any page's elements, which link where the
        // pages' links point, on pages with their titles and places: when
        // any of those changed, every page with a query block is rendered
        // again.
        if !what.items_changed.is_empty() || !what.links_changed.is_empty() || !shown.is_empty() {
            names.extend(
                layout
                    .pages
                    .keys()
                    .filter(|name| {
                        workspace.file(name).is_some_and(|file| {
                            file.body
                                .as_ref()
                                .is_some_and(|body| !body.queries.is_empty())
                        })
                    })
                    .cloned(),
            );
        }
        // A page's citations are formatted with the works it cites: when
        // the bibliographies change, the problems of every page that cites
        // may, and so may its citations and bibliography.
        names.extend(
            what.problems_changed
                .iter()
                .filter(|name| layout.pages.contains_key(*name))
                .filter(|name| {
                    workspace
                        .file(name)
                        .is_some_and(|file| !file.citations.is_empty())
                })
                .cloned(),
        );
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
            names.extend(self.shared.partners(name));
            names.extend(shared.partners(name));
        }
        let assets = what
            .files
            .iter()
            .filter(|name| workspace.contains(name) && workspace.file(name).is_none())
            .cloned()
            .collect();
        Some(Affected { names, assets })
    }

    /// Write `outputs` to the output directory, rendering each page only as
    /// it is written (see [`Outputs::update`]).
    fn write(&mut self, outputs: &Outputs) -> Result<usize> {
        let Self {
            options,
            loaded,
            written,
            shared,
            layout,
            citations,
            ..
        } = self;
        let workspace = &loaded.workspace;
        let pages = &layout.pages;
        let frame = Frame::new(options, &layout.site, pages);
        let index = layout.site.generated.get("").map(String::as_str);
        outputs.update(&options.out, written, &mut |content| {
            let mut html = String::new();
            match content {
                Content::Page(name) => {
                    let _reading = liminal_workspace::reading::reading(name);
                    let info = &pages[name];
                    let file = workspace.file(name).expect("a page of the workspace");
                    let formatted = citations
                        .get(name)
                        .and_then(|(formatted, _)| formatted.as_deref());
                    let body = render::body(workspace, name, &info.page, pages, formatted);
                    let toc = render::toc(file, info);
                    html.reserve(body.len() + 8192);
                    let head = PageHead {
                        path: &info.page,
                        title: &info.title,
                        description: info.description.as_deref(),
                        article: true,
                        toc: toc.as_deref(),
                    };
                    frame.start(&mut html, &head);
                    // A page of data, such as a table or a game, or of
                    // plain text, has no heading of its own: it is headed
                    // with its title.
                    let plain = !file.prose || file.dialect.starts_with("text@");
                    if plain && !file.headings.iter().any(|heading| heading.level == 1) {
                        html.push_str("<h1>");
                        liminal_dialect::html::escape_html(&info.title, &mut html);
                        html.push_str("</h1>\n");
                    }
                    html.push_str(&body);
                    if !body.is_empty() && !body.ends_with('\n') {
                        html.push('\n');
                    }
                    page_sections(&mut html, workspace, file, info, shared, pages, index);
                    frame.end(&mut html, &info.page);
                }
                Content::Index(dir) => {
                    let path = &layout.site.generated[dir];
                    let site = &options.config.site;
                    let (title, description) = if dir.is_empty() {
                        (
                            site.title.as_deref().unwrap_or("Index"),
                            site.description.as_deref(),
                        )
                    } else {
                        (base_name(dir), None)
                    };
                    let head = PageHead {
                        path,
                        title,
                        description,
                        article: false,
                        toc: None,
                    };
                    frame.start(&mut html, &head);
                    index_page(&mut html, &head, dir, &frame, shared, pages);
                    frame.end(&mut html, path);
                }
                Content::NotFound => {
                    let head = PageHead {
                        path: NOT_FOUND,
                        title: "Page not found",
                        description: None,
                        article: false,
                        toc: None,
                    };
                    frame.start(&mut html, &head);
                    html.push_str("<h1>Page not found</h1>\n<p>There is no page at this address.");
                    if let Some(landing) = frame.landing("") {
                        html.push_str(" Go to the <a href=\"");
                        liminal_dialect::html::escape_html(
                            &page_url(NOT_FOUND, landing),
                            &mut html,
                        );
                        html.push_str("\">index</a>");
                        if layout.site.scripts {
                            html.push_str(", or search the site");
                        }
                        html.push('.');
                    }
                    html.push_str("</p>\n");
                    frame.end(&mut html, NOT_FOUND);
                }
                Content::Bytes(_) | Content::Copy(_) => {}
            }
            html.into_bytes()
        })
    }

    /// The layout of the site as the workspace stands, with the problems
    /// of the settings' files (stylesheets, partials, icon) added to
    /// `diagnostics` and those of pages' front matter to `pages_said`.
    fn layout(&self, diagnostics: &mut Vec<Problem>, pages_said: &mut Vec<Problem>) -> Layout {
        let options = &self.options;
        let workspace = &self.loaded.workspace;
        let assets: BTreeSet<&str> = workspace.assets().collect();
        let styles = site_styles(options, &assets, diagnostics);
        let mut pages = BTreeMap::new();
        let mut drafts = BTreeSet::new();
        for file in workspace.files() {
            let page = workspace.page_of(&file.name).unwrap_or(&file.name);
            let shown = crate::config::under(&options.root, &file.name);
            let info = PageInfo::of(file, page, &shown, pages_said);
            if info.draft && !options.drafts() {
                drafts.insert(file.name.clone());
            } else {
                pages.insert(file.name.clone(), info);
            }
        }
        let site = &options.config.site;
        let written: BTreeSet<&str> = pages.values().map(|info| info.page.as_str()).collect();
        let mut generated = BTreeMap::new();
        if site.index != Some(IndexPages::Off) {
            let mut dirs: BTreeSet<&str> = BTreeSet::from([""]);
            for page in &written {
                let mut dir = dir_of(page);
                while !dir.is_empty() && dirs.insert(dir) {
                    dir = dir_of(dir);
                }
            }
            for dir in dirs {
                let path = if dir.is_empty() {
                    "index.html".to_owned()
                } else {
                    format!("{dir}/index.html")
                };
                let has_own = written.iter().any(|page| {
                    dir_of(page) == dir
                        && (base_name(page) == "index.html"
                            || !dir.is_empty()
                                && base_name(page).eq_ignore_ascii_case("README.html"))
                });
                if !has_own && !assets.contains(path.as_str()) && !written.contains(path.as_str()) {
                    generated.insert(dir.to_owned(), path);
                }
            }
        }
        let partial = |text: String| partial_links(workspace, text);
        let parts = SiteParts {
            styles,
            head: self
                .partial("head", site.head.as_deref(), diagnostics)
                .map(partial),
            footer: self
                .partial("footer", site.footer.as_deref(), diagnostics)
                .map(partial),
            favicon: self.favicon(&assets, diagnostics),
            generated,
            not_found: !written.contains(NOT_FOUND) && !assets.contains(NOT_FOUND),
            feed: site.feed == Some(true) && site.base_url.is_some(),
            scripts: options.scripts(),
            cite_style: self.cite_style(diagnostics),
        };
        Layout {
            pages,
            drafts,
            site: parts,
        }
    }

    /// The text of `[site] KEY`, the file at `path` in the root, if the
    /// site may show it (see [`read_partial`]). Else a problem in
    /// `diagnostics`.
    fn partial(
        &self,
        key: &str,
        path: Option<&str>,
        diagnostics: &mut Vec<Problem>,
    ) -> Option<String> {
        let path = path?;
        match read_partial(&self.options.root, path) {
            Ok(text) => Some(text),
            Err(why) => {
                self.settings_problem(
                    key,
                    format!("`[site] {key}` names {path}, {why}"),
                    diagnostics,
                );
                None
            }
        }
    }

    /// The CSL style `[cite] style` names, read from the root, if the site
    /// may read it (see [`read_partial`]) and it is one. Else a problem in
    /// `diagnostics`.
    fn cite_style(&self, diagnostics: &mut Vec<Problem>) -> Option<liminal_cite::Style> {
        let path = self.options.config.cite.style.as_deref()?;
        let problem = match read_partial(&self.options.root, path) {
            Ok(text) => match liminal_cite::Style::read(&text) {
                Ok(style) => return Some(style),
                Err(why) => Problem::new(
                    Code::NotAStyle,
                    format!("`[cite] style` names {path}, which is not a CSL style: {why}"),
                ),
            },
            Err(why) => Problem::new(
                Code::SiteFileNotFound,
                format!("`[cite] style` names {path}, {why}"),
            ),
        };
        diagnostics.push(self.options.config.problem_with("cite", "style", problem));
        None
    }

    /// The site's icon: `[site] favicon`, a URL or a file the site copies,
    /// or else the root's `favicon.ico` if it has one. A path that names no
    /// file the site copies is a problem in `diagnostics`.
    fn favicon(&self, assets: &BTreeSet<&str>, diagnostics: &mut Vec<Problem>) -> Option<String> {
        let Some(icon) = self.options.config.site.favicon.as_deref() else {
            return assets
                .contains("favicon.ico")
                .then(|| "favicon.ico".to_owned());
        };
        if links::has_scheme(icon) || icon.starts_with("//") {
            return Some(icon.to_owned());
        }
        let path = icon.trim_start_matches("./").trim_start_matches('/');
        if assets.contains(path) {
            return Some(path.to_owned());
        }
        self.settings_problem(
            "favicon",
            format!("`[site] favicon` names {icon}, which is no file the site copies"),
            diagnostics,
        );
        None
    }

    /// A [`Code::SiteFileNotFound`] problem with `[site] key`.
    fn settings_problem(&self, key: &str, says: String, diagnostics: &mut Vec<Problem>) {
        let problem = Problem::new(Code::SiteFileNotFound, says);
        diagnostics.push(self.options.config.problem_with("site", key, problem));
    }

    /// Render the pages `affected` names (every page if `None`), and find
    /// every problem: what was found, and the files of the site.
    #[allow(clippy::too_many_lines)]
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
        let mut pages_said = Vec::new();
        let Layout {
            pages,
            drafts,
            site,
        } = self.layout(&mut diagnostics, &mut pages_said);
        for problem in &diagnostics[before_styles..] {
            if problem.file.is_some() && problem.file == options.config.file {
                in_file.insert(FILE.to_owned());
            } else {
                in_no_file += 1;
            }
        }
        let names_by_shown: BTreeMap<Utf8PathBuf, &str> = workspace
            .files()
            .map(|file| (crate::config::under(root, &file.name), file.name.as_str()))
            .collect();
        for problem in &pages_said {
            if let Some(name) = problem
                .file
                .as_ref()
                .and_then(|file| names_by_shown.get(file))
            {
                in_file.insert((*name).to_owned());
            }
        }
        diagnostics.append(&mut pages_said);
        // Each page's citations, formatted in the site's style: those of
        // pages not formatted since they changed, together.
        let citing: Vec<&FileAnalysis> = pages
            .keys()
            .filter_map(|name| workspace.file(name))
            .filter(|file| !file.citations.is_empty())
            .collect();
        self.citations.retain(|name, _| {
            pages.contains_key(name)
                && workspace
                    .file(name)
                    .is_some_and(|file| !file.citations.is_empty())
        });
        let fresh: Vec<&FileAnalysis> = citing
            .iter()
            .filter(|file| !self.citations.contains_key(&file.name))
            .copied()
            .collect();
        let formatted = liminal_workspace::format_pages(
            workspace,
            &fresh,
            site.cite_style.as_ref(),
            options.config.site.lang.as_deref(),
            &|name| crate::config::under(root, name),
        );
        for (file, (formatted, problems)) in fresh.iter().zip(formatted) {
            self.citations
                .insert(file.name.clone(), (formatted.map(Arc::new), problems));
        }
        for (name, (_, problems)) in &self.citations {
            if !problems.is_empty() {
                in_file.insert(name.clone());
                diagnostics.extend(problems.iter().cloned());
            }
        }
        if !drafts.is_empty() {
            for file in workspace
                .files()
                .filter(|file| pages.contains_key(&file.name))
            {
                for (at, link) in file.links.iter().enumerate() {
                    if let Some(Target::File { name: target, .. }) =
                        workspace.target(&file.name, at)
                        && drafts.contains(target)
                    {
                        in_file.insert(file.name.clone());
                        diagnostics.push(
                            Problem::new(
                                Code::BrokenLink,
                                format!(
                                    "link to a draft, which the site leaves out: {}",
                                    link.destination
                                ),
                            )
                            .with_severity(liminal_dialect::Severity::Warning)
                            .in_file(crate::config::under(root, &file.name))
                            .at(link.range.clone(), &file.lines)
                            .with_help(
                                "build drafts too with [build] drafts = true in Liminal.toml, \
                                 or say draft: false in the page's front matter",
                            ),
                        );
                    }
                }
            }
        }

        let shared = Shared::of(workspace, &pages);
        let mut outputs = Outputs::default();
        let mut written_pages = Vec::with_capacity(pages.len());
        for (name, info) in &pages {
            let render = affected.is_none_or(|affected| affected.names.contains(name));
            let content = render.then(|| Content::Page(name.clone()));
            outputs.add(info.page.clone(), content, name);
            written_pages.push(Utf8PathBuf::from(&info.page));
        }
        for (dir, path) in &site.generated {
            let from = if dir.is_empty() {
                "the site index".to_owned()
            } else {
                format!("the index of {dir}")
            };
            outputs.add(path.clone(), Some(Content::Index(dir.clone())), &from);
        }
        if site.not_found {
            outputs.add(
                NOT_FOUND.to_owned(),
                Some(Content::NotFound),
                "the page for a missing page",
            );
        }
        // The partials are not copied, however their paths are written.
        let partials: Vec<String> = [&options.config.site.head, &options.config.site.footer]
            .into_iter()
            .flatten()
            .map(|path| {
                let parts = Utf8Path::new(path).components();
                let parts = parts.filter(|part| *part != camino::Utf8Component::CurDir);
                parts
                    .map(|part| part.as_str())
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .collect();
        let mut written_assets = Vec::with_capacity(assets.len());
        for name in &assets {
            if partials.iter().any(|partial| partial == name) {
                continue;
            }
            let copy = affected.is_none_or(|affected| affected.assets.contains(*name));
            let content = copy.then(|| Content::Copy(self.loaded.path(name)));
            // A file left out for a page at its path is not copied.
            if outputs.add((*name).to_owned(), content, name) {
                written_assets.push(Utf8PathBuf::from(*name));
            }
        }
        if options.default_style {
            let bytes = DEFAULT_STYLE.as_bytes().to_vec();
            outputs.add(
                style_path().to_owned(),
                Some(bytes.into()),
                "the built-in stylesheet",
            );
        }
        if site.scripts {
            let bytes = SCRIPT.as_bytes().to_vec();
            outputs.add(
                script_path().to_owned(),
                Some(bytes.into()),
                "the built-in script",
            );
            let index = search_index(workspace, &mut self.search, &pages);
            outputs.add(
                files::SEARCH_INDEX.to_owned(),
                Some(index.into()),
                "the search index",
            );
        }
        if let Some(base) = base_url(options) {
            let paths = pages
                .values()
                .filter(|info| info.listed())
                .map(|info| info.page.as_str())
                .chain(site.generated.values().map(String::as_str));
            outputs.add(
                files::SITEMAP.to_owned(),
                Some(files::sitemap(&base, paths).into()),
                "the sitemap",
            );
            if !assets.contains(files::ROBOTS) {
                outputs.add(
                    files::ROBOTS.to_owned(),
                    Some(files::robots(&base).into()),
                    "robots.txt",
                );
            }
            if site.feed {
                let title = options.config.site.title.as_deref().unwrap_or("Feed");
                outputs.add(
                    files::FEED.to_owned(),
                    Some(files::feed(&base, title, &pages).into()),
                    "the feed",
                );
            }
        }
        if options.graph {
            let json = merged::graph_json(&self.loaded, &drafts)?;
            outputs.add(GRAPH_JSON.to_owned(), Some(json.into()), MERGED_GRAPH);
        }
        // `Liminal.toml` counts as a file read only when it has problems.
        let files_read =
            workspace.files().count() + assets.len() + usize::from(in_file.contains(FILE));
        self.shared = shared;
        let built = Built {
            drafts: drafts.clone(),
            files_read,
            pages: written_pages,
            assets: written_assets,
            diagnostics,
            files_with_problems: in_file,
            problems_in_no_file: in_no_file,
            files_written: 0,
            site: None,
        };
        self.layout = Layout {
            pages,
            drafts,
            site,
        };
        Ok((built, outputs))
    }
}

/// The text of the file at `path` in `root`, for `[site] head` or `footer`,
/// whose text goes into every page as it is. The settings may come from a
/// directory someone else wrote, so the file must be what it seems: with
/// symbolic links resolved, a regular file inside the root, with no file
/// or directory on the way whose name starts with `.`, such as `.env` or
/// `.git`. The file checked is the file read. Else why not.
fn read_partial(root: &Utf8Path, path: &str) -> Result<String, &'static str> {
    use std::io::Read as _;
    let root =
        std::fs::canonicalize(root).map_err(|_| "but the directory being built cannot be read")?;
    let file = std::fs::canonicalize(root.join(path))
        .map_err(|_| "which is no file in the directory being built")?;
    let inside = file
        .strip_prefix(&root)
        .map_err(|_| "which leads out of the directory being built")?;
    let hidden = inside.components().any(|part| {
        matches!(part, std::path::Component::Normal(name)
            if name.as_encoded_bytes().first() == Some(&b'.'))
    });
    if hidden {
        return Err("which leads to a file or directory whose name starts with `.`");
    }
    let mut opened =
        std::fs::File::open(&file).map_err(|_| "which is no file in the directory being built")?;
    let regular = opened.metadata().is_ok_and(|meta| meta.is_file());
    if !regular {
        return Err("which is not a regular file");
    }
    let mut text = String::new();
    opened
        .read_to_string(&mut text)
        .map_err(|_| "which cannot be read as UTF-8 text")?;
    Ok(text)
}

/// The search index of `pages`: each page's entry made again only when
/// its body, place or title changed since it was kept in `kept`.
fn search_index(
    workspace: &Workspace,
    kept: &mut BTreeMap<String, SearchEntry>,
    pages: &BTreeMap<String, PageInfo>,
) -> Vec<u8> {
    kept.retain(|name, _| pages.get(name).is_some_and(PageInfo::listed));
    for (name, info) in pages.iter().filter(|(_, info)| info.listed()) {
        let Some(body) = workspace.file(name).and_then(|file| file.body.as_ref()) else {
            kept.remove(name);
            continue;
        };
        let fresh = kept.get(name).is_some_and(|entry| {
            Arc::ptr_eq(&entry.body, body) && entry.page == info.page && entry.title == info.title
        });
        if !fresh {
            let url = liminal_dialect::html::encode_path(&info.page);
            let entry = files::search_entry(&info.title, &url, &without_queries(body));
            kept.insert(
                name.clone(),
                SearchEntry {
                    body: Arc::clone(body),
                    page: info.page.clone(),
                    title: info.title.clone(),
                    entry,
                },
            );
        }
    }
    files::search_index(kept.values().map(|entry| entry.entry.as_str()))
}

/// The partial whose text is `text`, with each URL in its tags that names
/// a path in the site, written from its root (`notes/a.md`, `/theme.css`,
/// `../x.png` is not one), noted to be written relative to each page. A
/// path to a source with a page names the page. A URL with a scheme or
/// that starts with `//`, `#` or `?` is kept as written.
fn partial_links(workspace: &Workspace, text: String) -> frame::Partial {
    let mut links = Vec::new();
    for attribute in liminal_dialect::raw_html::attributes(&text) {
        if !attribute.is_link() {
            continue;
        }
        let written = &text[attribute.value.clone()];
        let path_length = written.find(['?', '#']).unwrap_or(written.len());
        let path = liminal_dialect::raw_html::value(&written[..path_length]);
        if path.is_empty() || path.starts_with("//") || links::has_scheme(&path) {
            continue;
        }
        let Some(decoded) = liminal_workspace::percent_decode(&path) else {
            continue;
        };
        let Some(mut to) = from_root(&decoded) else {
            continue;
        };
        if let Some(page) = workspace.page_of(&to) {
            page.clone_into(&mut to);
        }
        let start = attribute.value.start;
        links.push((start..start + path_length, to));
    }
    frame::Partial { text, links }
}

/// `path`, written from the root of the site, as a site path: without a
/// leading `/`, `.` or `..` (`None` if one climbs out of the root). A
/// directory keeps its trailing `/`.
fn from_root(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let last = segments.len() - 1;
    for (at, segment) in segments.into_iter().enumerate() {
        match segment {
            "." => {}
            "" if at < last => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(segment),
        }
    }
    let mut site = parts.join("/");
    let directory =
        path.ends_with('/') || path.ends_with("/.") || path.ends_with("/..") || path == ".";
    if directory && !site.is_empty() && !site.ends_with('/') {
        site.push('/');
    }
    Some(site)
}

/// A page's body without its `lim-query` blocks, for the search index: a
/// block's query is not what the page shows, and the items it finds are
/// found on their own pages.
fn without_queries(body: &Body) -> Cow<'_, str> {
    if body.queries.is_empty() {
        return Cow::Borrowed(&body.html);
    }
    let mut html = String::with_capacity(body.html.len());
    let mut at = 0;
    for (range, _) in &body.queries {
        html.push_str(body.html.get(at..range.start).unwrap_or_default());
        at = range.end.max(at);
    }
    html.push_str(body.html.get(at..).unwrap_or_default());
    Cow::Owned(html)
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
