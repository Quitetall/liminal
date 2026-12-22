//! Loading a directory into a [`Workspace`]: which files are pages and
//! which are copied as they are, as `lim build` decides, for the site
//! builder and the language server alike.
//!
//! [`load`] walks the root (see [`walk`]), reads each page and analyses
//! them all; [`Loaded::refresh`] walks it again after files changed and
//! reads only the files named.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use camino::{Utf8Path, Utf8PathBuf};
use liminal_dialect::html::SiteOptions;
use liminal_dialect::{Code, Dialect, Problem, Receipt, Registry};

use crate::config::{Config, under};
use crate::glob::Glob;
use crate::walk::{Walked, is_site_file, out_within_root, walk};
use crate::{Changed, Workspace, WorkspaceOptions};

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
    registry.set_fallback(&liminal_plaintext::Text);
    registry
}

/// The most a file may hold to be read as a page: 8 MiB. A larger one is
/// copied as it is, with a warning, so that a tree of large generated files
/// a dialect claims is not all held in memory as text.
pub const MAX_PAGE_BYTES: u64 = 8 << 20;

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
    /// Render each page's body for a site with these options (see
    /// [`WorkspaceOptions::bodies`]).
    pub bodies: Option<SiteOptions>,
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
    /// Problems of single files, by name: too large, or not UTF-8.
    file_problems: BTreeMap<String, Problem>,
}

/// What a file of the root is.
enum Kind {
    /// A page, to read.
    Page,
    /// An asset, with the problem that made it one, if any.
    Asset(Option<Problem>),
}

/// Walk `root` with the settings `config`: the files it holds, the names
/// left out, and the problems of the walk.
fn walk_root(
    root: &Utf8Path,
    config: &Config,
    options: &LoadOptions,
    skip: Option<&str>,
) -> Result<(Vec<Walked>, BTreeSet<String>, Vec<Problem>)> {
    let exclude: Vec<Glob> = config
        .build
        .exclude
        .iter()
        .chain(&options.exclude)
        .map(|pattern| Glob::new(pattern))
        .collect();
    let mut used = vec![false; exclude.len()];
    let mut left_out = Vec::new();
    let mut problems = Vec::new();
    let walked = walk(
        root,
        skip,
        &exclude,
        &mut used,
        &mut left_out,
        &mut problems,
    )?;
    // A pattern of the settings may match nothing in some trees; one given
    // on the command line was meant for this one.
    let given = exclude.len() - options.exclude.len();
    for (glob, used) in exclude.iter().zip(&used).skip(given) {
        if !used {
            problems.push(
                Problem::new(
                    Code::ExcludeUnused,
                    format!("--exclude {} matched no file or directory", glob.written()),
                )
                .in_file(root),
            );
        }
    }
    Ok((walked, left_out.into_iter().collect(), problems))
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
        let says = format!(
            "{} MiB is more than the {} MiB a page may be; copied as an asset, not rendered",
            file.len.div_ceil(1 << 20),
            MAX_PAGE_BYTES >> 20
        );
        return Kind::Asset(Some(Problem::new(Code::TooLarge, says).in_file(&file.path)));
    }
    Kind::Page
}

/// The text of `file`, or the problem that makes it an asset: it is not
/// UTF-8.
fn read_page(file: &Walked) -> Result<Result<Arc<str>, Problem>> {
    let bytes = fs::read(&file.path).with_context(|| format!("read {}", file.path))?;
    Ok(match String::from_utf8(bytes) {
        Ok(text) => Ok(Arc::from(text)),
        Err(_) => Err(
            Problem::new(Code::NotUtf8, "not UTF-8; copied as an asset, not rendered")
                .in_file(&file.path),
        ),
    })
}

/// Load the directory `root` with its settings `config`: walk it as
/// `lim build` does, read every page and analyse it.
///
/// # Errors
///
/// Fails if the root does not exist, is not a directory or cannot be read,
/// if a page cannot be read, or if the output directory holds the root.
pub fn load(root: &Utf8Path, config: &Config, options: &LoadOptions) -> Result<Loaded> {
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
    let mut workspace = Workspace::new(
        dialects(),
        WorkspaceOptions {
            root: Some(root.to_owned()),
            keep_graphs: options.keep_graphs,
            receipts: options.receipts.clone(),
            bodies: options.bodies,
        },
    );
    if options.markdown != Markdown::Gfm {
        workspace.read_as(liminal_commonmark::Gfm.id(), options.markdown.dialect());
    }
    let mut loaded = Loaded {
        workspace,
        root: root.to_owned(),
        config: config.clone(),
        options: options.clone(),
        skip,
        walk_problems: Vec::new(),
        file_problems: BTreeMap::new(),
    };
    loaded.refresh(&BTreeSet::new())?;
    Ok(loaded)
}

impl Loaded {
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

    /// The problems of reading the directory: names that are not UTF-8,
    /// patterns given that matched nothing, and files copied because they
    /// are too large or not UTF-8. The settings' own problems are not
    /// among them (see [`Config::problems`]).
    #[must_use]
    pub fn problems(&self) -> Vec<Problem> {
        self.walk_problems
            .iter()
            .chain(self.file_problems.values())
            .cloned()
            .collect()
    }

    /// The files that [`Loaded::problems`] are in, by name. The other
    /// problems are in no one file.
    pub fn problem_files(&self) -> impl Iterator<Item = &str> {
        self.file_problems.keys().map(String::as_str)
    }

    /// Walk the root again, and read the files of `changed` (names from
    /// the root, of files added, changed or removed) and every file not
    /// seen before. Files that are gone are removed, and a page that
    /// became an asset, or an asset a page, is moved. What changed in the
    /// workspace is returned.
    ///
    /// # Errors
    ///
    /// Fails if the root or a page cannot be read.
    pub fn refresh(&mut self, changed: &BTreeSet<String>) -> Result<Changed> {
        let (walked, left_out, walk_problems) = walk_root(
            &self.root,
            &self.config,
            &self.options,
            self.skip.as_deref(),
        )?;
        self.walk_problems = walk_problems;
        let mut seen = HashSet::with_capacity(walked.len());
        let mut to_read = Vec::new();
        let mut assets = Vec::new();
        for file in walked {
            seen.insert(file.name.clone());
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
        let mut pages = Vec::with_capacity(to_read.len());
        for file in to_read {
            match read_page(&file)? {
                Ok(text) => {
                    self.file_problems.remove(&file.name);
                    pages.push((file.name, text));
                }
                Err(problem) => {
                    self.file_problems.insert(file.name.clone(), problem);
                    assets.push(file.name);
                }
            }
        }
        let removed: Vec<String> = self
            .workspace
            .files
            .keys()
            .chain(&self.workspace.assets)
            .filter(|name| !seen.contains(*name))
            .cloned()
            .collect();
        self.file_problems.retain(|name, _| seen.contains(name));
        Ok(self
            .workspace
            .change_all(pages, assets, removed, Some(left_out)))
    }
}
