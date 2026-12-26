//! Loading a directory into a [`Workspace`]: which files are pages and
//! which are copied as they are, as `lim build` decides, for the site
//! builder and the language server alike.
//!
//! [`load`] walks the root (see [`walk`]), reads each page and analyses
//! them all; [`Loaded::refresh`] walks it again after files changed and
//! reads only the files named. [`load_with`] and [`Loaded::refresh_with`]
//! do the same for a caller that holds the text of some files itself, such
//! as the language server with its open buffers, and wants to hear how far
//! a load is.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::Read as _;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use camino::{Utf8Path, Utf8PathBuf};
use liminal_dialect::{Code, Dialect, Problem, Receipt, Registry};

use crate::config::{Config, FILE, under};
use crate::glob::Glob;
use crate::run::RunReceipts;
use crate::walk::{Found, WalkOptions, Walked, hidden, is_site_file, out_within_root, walk};
use crate::{Changed, Render, Workspace, WorkspaceOptions};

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

impl Markdown {
    /// The dialect Markdown files are read with.
    #[must_use]
    pub fn dialect(self) -> &'static dyn Dialect {
        match self {
            Markdown::Gfm => &liminal_commonmark::Gfm,
            Markdown::CommonMark => &liminal_commonmark::CommonMark,
            Markdown::Gfmx => &liminal_commonmark::Gfmx,
        }
    }
}

/// Every dialect `lim` knows.
#[must_use]
pub fn dialects() -> Registry {
    let mut registry = Registry::new();
    registry.register(&liminal_commonmark::CommonMark);
    registry.register(&liminal_commonmark::Gfm);
    registry.register(&liminal_commonmark::Gfmx);
    registry.register(&liminal_chess::Pgn);
    registry.register(&liminal_chess::Fen);
    registry.register(&liminal_plaintext::Text);
    registry.register(&liminal_org::Org);
    registry.register(&liminal_data::Json);
    registry.register(&liminal_data::Csv);
    registry.register(&liminal_tessel::Tessel);
    registry.register(&liminal_grammar::GrammarFile);
    registry.register(liminal_grammar::interface());
    registry.register(liminal_grammar::bibtex());
    registry.register(liminal_grammar::fountain());
    registry.set_fallback(&liminal_plaintext::Text);
    registry
}

/// The most bytes of a grammar file a project names that are read.
const MAX_GRAMMAR_BYTES: u64 = 1 << 20;

/// Every dialect `lim` knows, with the languages the project at `root`
/// defines in its `[languages]`; and the problems of those that could not
/// be added.
#[must_use]
pub fn dialects_for(root: &Utf8Path, config: &Config) -> (Registry, Vec<Problem>) {
    let mut registry = dialects();
    let problems = add_languages(&mut registry, root, config);
    (registry, problems)
}

/// Adds to `registry` the languages the project at `root` defines in its
/// `[languages]`, read from their grammar files: problems, at the key,
/// for each that cannot be read, does not load, or clashes with a dialect
/// known.
pub fn add_languages(registry: &mut Registry, root: &Utf8Path, config: &Config) -> Vec<Problem> {
    let mut problems = Vec::new();
    for file in &config.languages.grammars {
        let problem = |message: String, help: String| {
            config.problem_with(
                "languages",
                "grammars",
                Problem::new(Code::ConfigValue, message).with_help(help),
            )
        };
        let text = match read_inside(root, file, MAX_GRAMMAR_BYTES) {
            Ok(text) => text,
            Err(why) => {
                problems.push(problem(
                    format!("cannot read the grammar {file}: {why}"),
                    "name a grammar file inside the project".to_owned(),
                ));
                continue;
            }
        };
        match liminal_grammar::intern(&text) {
            Ok(dialect) => {
                if let Err(why) = registry.try_register(dialect) {
                    problems.push(problem(
                        format!("the language of {file} is not read: {why}"),
                        "give the language another name, or its files another extension".to_owned(),
                    ));
                }
            }
            Err(found) => {
                let first = found.first().map_or_else(String::new, |p| {
                    let (line, column) = liminal_dialect::line_index::LineIndex::new(&text)
                        .line_col(p.span.start, liminal_dialect::line_index::Encoding::Utf32)
                        .one_based();
                    format!("; the first, at {line}:{column}: {}", p.message)
                });
                problems.push(problem(
                    format!(
                        "the grammar {file} has {} problem{}, so its language is not read{first}",
                        found.len(),
                        if found.len() == 1 { "" } else { "s" }
                    ),
                    format!("`lim compile {file}` lists them"),
                ));
            }
        }
    }
    problems
}

/// The text of the file `file`, under `root`, that the project's settings
/// name: where it leads, with every symbolic link followed, must be inside
/// the root, by no name that starts with `.`; and it must be a regular
/// file of at most `max_bytes`, in UTF-8.
///
/// # Errors
///
/// Says why it cannot be read.
pub fn read_inside(root: &Utf8Path, file: &str, max_bytes: u64) -> Result<String, String> {
    let root = fs::canonicalize(root).map_err(|_| "the project cannot be read".to_owned())?;
    let path = fs::canonicalize(root.join(file)).map_err(|_| "there is no such file".to_owned())?;
    let inside = path
        .strip_prefix(&root)
        .map_err(|_| "it leads out of the project".to_owned())?;
    let hidden = inside.components().any(|part| {
        matches!(part, std::path::Component::Normal(name)
            if name.as_encoded_bytes().first() == Some(&b'.'))
    });
    if hidden {
        return Err("it leads to a file or directory whose name starts with `.`".to_owned());
    }
    let opened = fs::File::open(&path).map_err(|e| e.to_string())?;
    if !opened.metadata().is_ok_and(|meta| meta.is_file()) {
        return Err("it is not a regular file".to_owned());
    }
    let mut bytes = Vec::new();
    opened
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > max_bytes {
        return Err(format!("it is larger than {max_bytes} bytes"));
    }
    String::from_utf8(bytes).map_err(|_| "it is not UTF-8".to_owned())
}

/// The most a file may hold to be read as a page: 8 MiB. A larger one is
/// copied as it is, with a warning, so that a tree of large generated files
/// a dialect claims is not all held in memory as text.
pub const MAX_PAGE_BYTES: u64 = 8 << 20;

/// How many entries of every kind (directories, hidden and excluded names
/// included) the walk looks at for each file [`LoadOptions::max_files`]
/// allows.
pub const ENTRIES_PER_FILE: usize = 10;

/// The rules a directory is read and its links checked by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Rules {
    /// A site's, which `lim build` writes: every file the walk finds but
    /// dot-files, symbolic links not followed, and a link to a directory
    /// needs its index or README page.
    #[default]
    Site,
    /// A repository's, as GitHub shows it, for a directory whose settings
    /// have no `[site]` table and in which git tracks files: only those
    /// files are read, tracked dot-files among them; a tracked symbolic
    /// link is a name for what it leads to inside the root; and a link to
    /// any tracked path is good (see [`crate::Target::Tracked`]).
    /// Elsewhere, a site's.
    Repository,
}

/// How to load a directory, beyond its settings.
#[derive(Debug, Clone, Default)]
pub struct LoadOptions {
    /// The Markdown that Markdown files are read as.
    pub markdown: Markdown,
    /// Files and directories not to read, as patterns (see the README,
    /// Building a directory), besides those of `[build] exclude`. A
    /// pattern here that matches nothing is a problem.
    pub exclude: Vec<String>,
    /// The directory the site is written to, left out of the reading when
    /// it is inside the root; empty for none.
    pub out: Utf8PathBuf,
    /// Receipts from an effect runner, whose results pages are given.
    pub receipts: Option<Arc<[Receipt]>>,
    /// Keep each page's graph (see [`WorkspaceOptions::keep_graphs`]).
    pub keep_graphs: bool,
    /// What of each page to render (see [`WorkspaceOptions::render`]).
    pub render: Render,
    /// Read a longer data file only for its problems (see
    /// [`WorkspaceOptions::bare_data_over`]).
    pub bare_data_over: Option<usize>,
    /// The dialects to read with, shared; [`dialects`] when none.
    pub registry: Option<Arc<Registry>>,
    /// Read only the root's own files, not its directories': each
    /// directory is left out, as an excluded one is.
    pub shallow: bool,
    /// The most files to read; a root with more is read only in part (see
    /// [`Loaded::truncated`]). The walk then also looks at no more than
    /// [`ENTRIES_PER_FILE`] times as many entries of every kind, so that
    /// a tree of many directories or hidden files is bounded too.
    pub max_files: Option<usize>,
    /// Pass over what cannot be read instead of failing: a directory
    /// other than the root, and a page that is gone or became a symbolic
    /// link after the walk found it, are left out.
    pub keep_going: bool,
    /// The rules to read by: [`Rules::Repository`] reads a repository by
    /// its rules, and any other directory by a site's.
    pub rules: Rules,
}

/// What the caller of [`load_with`] or [`Loaded::refresh_with`] holds
/// itself, and how it hears how far reading is.
#[derive(Clone, Copy)]
pub struct Reading<'a> {
    /// Whether the caller holds the text of the file `name`, such as an
    /// editor's open buffer: it is neither read from disk nor removed,
    /// whatever the disk holds.
    pub held: &'a dyn Fn(&str) -> bool,
    /// Told how many pages of how many are read and analysed, at the start
    /// and after each batch.
    pub progress: &'a dyn Fn(usize, usize),
}

fn held_by_none(_: &str) -> bool {
    false
}

fn unheard(_: usize, _: usize) {}

impl Default for Reading<'_> {
    fn default() -> Self {
        Self {
            held: &held_by_none,
            progress: &unheard,
        }
    }
}

impl std::fmt::Debug for Reading<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reading").finish_non_exhaustive()
    }
}

/// A loaded directory: its workspace, and what reading it found.
#[derive(Debug)]
pub struct Loaded {
    /// The pages and assets.
    pub workspace: Workspace,
    root: Utf8PathBuf,
    config: Config,
    options: LoadOptions,
    /// The output directory's name in the root, to leave out.
    skip: Option<String>,
    /// Problems of the walk: names that are not UTF-8, and patterns given
    /// that matched nothing.
    walk_problems: Vec<Problem>,
    /// Problems of the languages `[languages]` names.
    language_problems: Vec<Problem>,
    /// Problems of the bibliographies `[cite] bibliography` lists: each
    /// the workspace does not have, or has but not as CSL-JSON.
    cite_problems: Vec<Problem>,
    /// Problems of single files, by name: too large, or not UTF-8.
    file_problems: BTreeMap<String, Problem>,
    /// Whether the last walk stopped at [`LoadOptions::max_files`].
    truncated: bool,
    /// Whether the receipts of `lim run` have been read.
    runs_read: bool,
}

/// Whether a change to the file or directory `name`, from the root, may
/// change the receipts of `lim run` (see [`crate::run::RECEIPTS`]).
fn touches_runs(name: &str) -> bool {
    name == ".liminal" || name.starts_with(".liminal/")
}

/// What a file of the root is.
enum Kind {
    /// A page, to read.
    Page,
    /// An asset, with the problem that made it one, if any.
    Asset(Option<Problem>),
}

/// The patterns of files and directories left out: the settings', then
/// those of `options`.
fn excludes(config: &Config, options: &LoadOptions) -> Vec<Glob> {
    config
        .build
        .exclude
        .iter()
        .chain(&options.exclude)
        .map(|pattern| Glob::new(pattern))
        .collect()
}

/// Walk `root` with the settings `config`: the files it holds, the names
/// left out, the problems of the walk, and whether it stopped short.
fn walk_root(
    root: &Utf8Path,
    config: &Config,
    options: &LoadOptions,
    skip: Option<&str>,
) -> Result<(Found, BTreeSet<String>, Option<crate::walk::TrackedPaths>)> {
    let exclude = excludes(config, options);
    let walk_options = WalkOptions {
        skip,
        exclude: &exclude,
        shallow: options.shallow,
        max_files: options.max_files,
        max_entries: options
            .max_files
            .map(|most| most.saturating_mul(ENTRIES_PER_FILE)),
        keep_going: options.keep_going,
    };
    let repository = (options.rules == Rules::Repository && !config.is_site)
        .then(|| crate::walk::tracked(root, &walk_options))
        .flatten();
    let (mut found, tracked) = match repository {
        Some(tracked) => (tracked.found, Some(tracked.paths)),
        None => (walk(root, &walk_options)?, None),
    };
    // The settings file read, given with --config, is no file of the tree
    // even when it is in it, as the root's Liminal.toml is not.
    if let Some(file) = &config.file
        && let (Ok(file), Ok(base)) = (file.canonicalize_utf8(), root.canonicalize_utf8())
        && let Ok(name) = file.strip_prefix(&base)
    {
        let name = name.as_str().replace('\\', "/");
        found.files.retain(|walked| walked.name != name);
    }
    // A pattern of the settings may match nothing in some trees; one given
    // on the command line was meant for this one.
    let given = exclude.len() - options.exclude.len();
    for (glob, used) in exclude.iter().zip(&found.used).skip(given) {
        if !used {
            found.problems.push(
                Problem::new(
                    Code::ExcludeUnused,
                    format!("--exclude {} matched no file or directory", glob.written()),
                )
                .in_file(root),
            );
        }
    }
    let left_out = std::mem::take(&mut found.left_out).into_iter().collect();
    Ok((found, left_out, tracked))
}

/// Whether `file` is a page or an asset, by the settings `config`.
fn classify(registry: &Registry, config: &Config, file: &Walked) -> Kind {
    let matches = |globs: &[String]| globs.iter().any(|glob| Glob::new(glob).matches(&file.name));
    let claimed = registry.for_file_name(&file.name).is_some();
    // What a dialect claims is a page, and what none claims is copied as
    // it is, unless the settings say otherwise; a file a web host reads is
    // always copied.
    if matches(&config.build.copy)
        || is_site_file(&file.name)
        || !(claimed || matches(&config.build.pages))
    {
        return Kind::Asset(None);
    }
    if file.len > MAX_PAGE_BYTES {
        return Kind::Asset(Some(too_large(&file.path, file.len)));
    }
    Kind::Page
}

/// Open the file `file` found by the walk, refusing any other: on Unix,
/// one whose device and inode are not those the walk saw, as when the file
/// or a directory on its way was replaced by a symbolic link after the
/// walk; elsewhere, a symbolic link in the file's place.
fn open_file(file: &Walked) -> Result<fs::File> {
    let path = &file.path;
    if file.id.is_none() && !fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file()) {
        bail!("{path} is not a file");
    }
    let handle = fs::File::open(path).with_context(|| format!("read {path}"))?;
    #[cfg(unix)]
    if let Some(id) = file.id {
        use std::os::unix::fs::MetadataExt as _;
        let meta = handle.metadata().with_context(|| format!("read {path}"))?;
        if (meta.dev(), meta.ino()) != id {
            bail!("{path} changed while it was read");
        }
    }
    Ok(handle)
}

/// At most `cap` bytes of `reader`, or `None` if it holds more.
pub(crate) fn read_capped(
    reader: impl std::io::Read,
    cap: u64,
    expected: u64,
) -> std::io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::with_capacity(usize::try_from(expected.min(cap)).unwrap_or(0));
    reader.take(cap.saturating_add(1)).read_to_end(&mut bytes)?;
    Ok((bytes.len() as u64 <= cap).then_some(bytes))
}

/// The problem of a file larger than a page may be, `len` bytes or more.
fn too_large(path: &Utf8Path, len: u64) -> Problem {
    let says = format!(
        "{} MiB is more than the {} MiB a page may be; copied as an asset, not rendered",
        len.div_ceil(1 << 20),
        MAX_PAGE_BYTES >> 20
    );
    Problem::new(Code::TooLarge, says).in_file(path)
}

/// The text of `file`, or the problem that makes it an asset: it is not
/// UTF-8, or it grew past [`MAX_PAGE_BYTES`] since the walk.
fn read_page(file: &Walked) -> Result<Result<Arc<str>, Problem>> {
    let handle = open_file(file)?;
    let Some(bytes) = read_capped(handle, MAX_PAGE_BYTES, file.len)
        .with_context(|| format!("read {}", file.path))?
    else {
        return Ok(Err(too_large(&file.path, MAX_PAGE_BYTES + 1)));
    };
    Ok(match String::from_utf8(bytes) {
        Ok(text) => Ok(Arc::from(text)),
        Err(_) => Err(
            Problem::new(Code::NotUtf8, "not UTF-8; copied as an asset, not rendered")
                .in_file(&file.path),
        ),
    })
}

/// The output directory's name in `root`, to leave out, if it is inside.
fn skip_of(root: &Utf8Path, options: &LoadOptions) -> Result<Option<String>> {
    if options.out.as_str().is_empty() {
        Ok(None)
    } else {
        out_within_root(root, &options.out)
    }
}

/// Load the directory `root` with its settings `config`: walk it as
/// `lim build` does, read every page and analyse it.
///
/// # Errors
///
/// Fails if the root does not exist, is not a directory or cannot be read,
/// if a page cannot be read, or if the output directory holds the root.
pub fn load(root: &Utf8Path, config: &Config, options: &LoadOptions) -> Result<Loaded> {
    load_with(root, config, options, Reading::default())
}

/// As [`load`], for a caller that holds some files' text itself and
/// hears how far the load is (see [`Reading`]).
///
/// # Errors
///
/// As [`load`].
pub fn load_with(
    root: &Utf8Path,
    config: &Config,
    options: &LoadOptions,
    reading: Reading<'_>,
) -> Result<Loaded> {
    match fs::metadata(root) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            bail!("{root} does not exist");
        }
        Err(error) => return Err(error).with_context(|| format!("read {root}")),
        Ok(meta) if !meta.is_dir() => bail!("{root} is not a directory"),
        Ok(_) => {}
    }
    let skip = skip_of(root, options)?;
    let mut loaded = Loaded::with_skip(root, config, options, skip);
    loaded.refresh_with(&BTreeSet::new(), reading)?;
    Ok(loaded)
}

impl Loaded {
    /// The directory `root`, with nothing read yet: [`Loaded::refresh`]
    /// reads it. An output directory that would hold the root, which
    /// [`load`] refuses, is not left out.
    #[must_use]
    pub fn new(root: &Utf8Path, config: &Config, options: &LoadOptions) -> Self {
        let skip = skip_of(root, options).ok().flatten();
        Self::with_skip(root, config, options, skip)
    }

    fn with_skip(
        root: &Utf8Path,
        config: &Config,
        options: &LoadOptions,
        skip: Option<String>,
    ) -> Self {
        let (registry, language_problems) = if let Some(registry) = &options.registry {
            (Arc::clone(registry), Vec::new())
        } else {
            let (registry, problems) = dialects_for(root, config);
            (Arc::new(registry), problems)
        };
        let mut workspace = Workspace::new(
            registry,
            WorkspaceOptions {
                root: Some(root.to_owned()),
                keep_graphs: options.keep_graphs,
                receipts: options.receipts.clone(),
                runs: None,
                render: options.render,
                bare_data_over: options.bare_data_over,
                classes: config.classes.clone(),
                ignore_links: config
                    .links
                    .ignore
                    .iter()
                    .map(String::as_str)
                    .map(Glob::new)
                    .collect(),
                programs: config
                    .programs
                    .values()
                    .map(|program| {
                        program
                            .sources
                            .iter()
                            .map(|source| source.trim_start_matches("./").replace('\\', "/"))
                            .collect()
                    })
                    .collect(),
                bibliographies: config.cite.bibliography.clone(),
            },
        );
        if options.markdown != Markdown::Gfm {
            workspace.read_as(liminal_commonmark::Gfm.id(), options.markdown.dialect());
        }
        Self {
            workspace,
            root: root.to_owned(),
            config: config.clone(),
            options: options.clone(),
            skip,
            walk_problems: Vec::new(),
            language_problems,
            cite_problems: Vec::new(),
            file_problems: BTreeMap::new(),
            truncated: false,
            runs_read: false,
        }
    }

    /// The directory loaded.
    #[must_use]
    pub fn root(&self) -> &Utf8Path {
        &self.root
    }

    /// The settings it was loaded with.
    #[must_use]
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// The options it was loaded with.
    #[must_use]
    pub fn options(&self) -> &LoadOptions {
        &self.options
    }

    /// Where the file `name`, a page or an asset, is read from.
    #[must_use]
    pub fn path(&self, name: &str) -> Utf8PathBuf {
        under(&self.root, name)
    }

    /// Whether the last walk stopped at [`LoadOptions::max_files`], so
    /// that the root holds more files than were read.
    #[must_use]
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    /// The problems of reading the directory: names that are not UTF-8,
    /// patterns given that matched nothing, files copied because they are
    /// too large or not UTF-8, and listed bibliographies the workspace does
    /// not have as CSL-JSON. The settings' own problems are not among them
    /// (see [`Config::problems`]).
    #[must_use]
    pub fn problems(&self) -> Vec<Problem> {
        self.language_problems
            .iter()
            .chain(&self.cite_problems)
            .chain(&self.walk_problems)
            .chain(self.file_problems.values())
            .cloned()
            .collect()
    }

    /// The rules the directory was read by at the last walk: a
    /// repository's only when [`LoadOptions::rules`] asked for them and it
    /// is one (see [`Rules::Repository`]).
    #[must_use]
    pub fn rules(&self) -> Rules {
        if self.workspace.is_repository() {
            Rules::Repository
        } else {
            Rules::Site
        }
    }

    /// The problem that made the file `name` an asset, if any: it is too
    /// large, or not UTF-8.
    #[must_use]
    pub fn file_problem(&self, name: &str) -> Option<&Problem> {
        self.file_problems.get(name)
    }

    /// The files that [`Loaded::problems`] are in, by name. The other
    /// problems are in no one file.
    pub fn problem_files(&self) -> impl Iterator<Item = &str> {
        self.file_problems.keys().map(String::as_str)
    }

    /// Whether a file or directory `name`, from the root, could be one the
    /// walk reads, by its name alone, or could hold the receipts of `lim
    /// run`: a change to one that could not, such as a file under `.git`
    /// or an excluded directory, needs no [`Loaded::refresh`].
    #[must_use]
    pub fn may_hold(&self, name: &str) -> bool {
        if touches_runs(name) {
            return !name.split('/').any(|part| part.is_empty() || part == "..");
        }
        let parts: Vec<&str> = name.split('/').collect();
        if name == FILE
            || (self.options.shallow && parts.len() > 1)
            || parts
                .iter()
                .any(|part| part.is_empty() || *part == "." || *part == "..")
        {
            return false;
        }
        let exclude = excludes(&self.config, &self.options);
        let mut prefix = String::with_capacity(name.len());
        for (index, part) in parts.iter().enumerate() {
            if index > 0 {
                prefix.push('/');
            }
            prefix.push_str(part);
            let directory = index + 1 < parts.len();
            if hidden(part)
                || (directory && (*part == "target" || self.skip.as_deref() == Some(&*prefix)))
                || exclude.iter().any(|glob| glob.matches(&prefix))
            {
                return false;
            }
        }
        true
    }

    /// Walk the root again, and read the files of `changed` (names from
    /// the root, of files added, changed or removed) and every file not
    /// seen before. Files that are gone are removed, and a page that
    /// became an asset, or an asset a page, is moved. The receipts of `lim
    /// run` are read the first time, and again when `changed` names one.
    /// What changed in the workspace is returned.
    ///
    /// # Errors
    ///
    /// Fails if the root or a page cannot be read.
    pub fn refresh(&mut self, changed: &BTreeSet<String>) -> Result<Changed> {
        self.refresh_with(changed, Reading::default())
    }

    /// As [`Loaded::refresh`], for a caller that holds some files' text
    /// itself and hears how far reading is (see [`Reading`]).
    ///
    /// # Errors
    ///
    /// As [`Loaded::refresh`].
    pub fn refresh_with(
        &mut self,
        changed: &BTreeSet<String>,
        reading: Reading<'_>,
    ) -> Result<Changed> {
        let mut changed_runs = Changed::default();
        if !self.runs_read || changed.iter().any(|name| touches_runs(name)) {
            self.runs_read = true;
            let runs = RunReceipts::open(&self.root);
            changed_runs = self
                .workspace
                .set_runs(runs.is_present().then(|| Arc::new(runs)));
        }
        let (found, left_out, tracked) = walk_root(
            &self.root,
            &self.config,
            &self.options,
            self.skip.as_deref(),
        )?;
        self.walk_problems = found.problems;
        self.truncated = found.truncated;
        self.workspace.set_unread(found.truncated);
        self.workspace.set_tracked(tracked);
        let mut seen = HashSet::with_capacity(found.files.len());
        let mut to_read = Vec::new();
        let mut assets = Vec::new();
        for file in found.files {
            seen.insert(file.name.clone());
            if (reading.held)(&file.name) {
                continue;
            }
            let fresh = changed.contains(&file.name);
            match classify(self.workspace.registry(), &self.config, &file) {
                Kind::Asset(problem) => {
                    match problem {
                        Some(problem) => {
                            self.file_problems.insert(file.name.clone(), problem);
                        }
                        None => {
                            self.file_problems.remove(&file.name);
                        }
                    }
                    if fresh || !self.workspace.assets.contains(&file.name) {
                        assets.push(file.name);
                    }
                }
                Kind::Page => {
                    if fresh || !self.workspace.files.contains_key(&file.name) {
                        to_read.push(file);
                    }
                }
            }
        }
        let total = to_read.len();
        (reading.progress)(0, total);
        // About ten batches, so that a caller hears how far it is, each
        // large enough that analysing in parallel pays.
        let batch = (total / 10).max(256);
        let mut analysed = Vec::with_capacity(total);
        let mut done = 0;
        for files in to_read.chunks(batch) {
            let mut pages = Vec::with_capacity(files.len());
            for file in files {
                match read_page(file) {
                    Ok(Ok(text)) => {
                        self.file_problems.remove(&file.name);
                        pages.push((file.name.clone(), text));
                    }
                    Ok(Err(problem)) => {
                        self.file_problems.insert(file.name.clone(), problem);
                        assets.push(file.name.clone());
                    }
                    // Gone since the walk, or another file in its place:
                    // as if the walk had not found it.
                    Err(_) if self.options.keep_going => {
                        seen.remove(&file.name);
                    }
                    Err(error) => return Err(error),
                }
            }
            analysed.extend(self.workspace.analyse(pages));
            done += files.len();
            (reading.progress)(done, total);
        }
        let removed: Vec<String> = self
            .workspace
            .files
            .keys()
            .chain(&self.workspace.assets)
            .filter(|name| !seen.contains(*name) && !(reading.held)(name))
            .cloned()
            .collect();
        self.file_problems.retain(|name, _| seen.contains(name));
        changed_runs.merge(self.workspace.change_analysed(
            analysed,
            assets,
            removed,
            Some(left_out),
        ));
        self.cite_problems = self.bibliography_problems();
        Ok(changed_runs)
    }

    /// The problems of the bibliographies `[cite] bibliography` lists:
    /// each the workspace does not have, and each it has that is not
    /// read as JSON or BibTeX.
    fn bibliography_problems(&self) -> Vec<Problem> {
        let mut problems = Vec::new();
        for name in &self.config.cite.bibliography {
            let problem = match self.workspace.file(name) {
                Some(file) if file.bibliography => continue,
                Some(file) => Problem::new(
                    Code::NotABibliography,
                    format!(
                        "`[cite] bibliography` lists {name}, which is read as {}, not as \
                         CSL-JSON",
                        file.dialect
                    ),
                ),
                None if self.workspace.contains(name) => Problem::new(
                    Code::NotABibliography,
                    format!(
                        "`[cite] bibliography` lists {name}, which is copied as it is, not \
                         read as CSL-JSON"
                    ),
                ),
                None => Problem::new(
                    Code::SiteFileNotFound,
                    format!(
                        "`[cite] bibliography` lists {name}, which is no file of the directory \
                         being read"
                    ),
                ),
            };
            problems.push(self.config.problem_with("cite", "bibliography", problem));
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_stops_past_the_cap() {
        let long = vec![b'a'; 100];
        assert_eq!(
            read_capped(&long[..], 100, 10).expect("read"),
            Some(long.clone())
        );
        assert_eq!(read_capped(&long[..], 99, 1 << 40).expect("read"), None);
        // What was expected allocates no more than the cap.
        let read = read_capped(&long[..50], 64, u64::MAX)
            .expect("read")
            .expect("fits");
        assert_eq!(read.len(), 50);
        assert!(read.capacity() <= 64);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_replaced_after_the_walk_is_refused() {
        let dir = liminal_scratch::ScratchDir::new("load-swap").expect("scratch");
        let outside = liminal_scratch::ScratchDir::new("load-swap-outside").expect("scratch");
        let root = dir.path();
        fs::create_dir(root.join("sub")).expect("dir");
        fs::write(root.join("sub/a.md"), "# A\n").expect("write");
        fs::write(outside.path().join("a.md"), "# Secret\n").expect("write");
        let found = walk(root, &WalkOptions::default()).expect("walk");
        let file = &found.files[0];
        assert!(matches!(read_page(file), Ok(Ok(_))));
        // The directory on the way becomes a link out of the root.
        fs::rename(root.join("sub"), root.join("old")).expect("rename");
        std::os::unix::fs::symlink(outside.path(), root.join("sub")).expect("link");
        let error = read_page(file).expect_err("refused");
        assert!(
            format!("{error:#}").contains("changed while it was read"),
            "{error:#}"
        );
    }
}
