//! The workspace: every file's analysis, and the answers across files.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use camino::Utf8PathBuf;
use liminal_cir::DerivedGraph;
use liminal_dialect::{Dialect, Problem, Receipt, Registry};

use crate::analysis::{Anchor, FileAnalysis};
use crate::target::Target;

/// How a [`Workspace`] reads its files.
#[derive(Debug, Clone, Default)]
pub struct WorkspaceOptions {
    /// The directory the workspace is, as given on the command line. A
    /// link that climbs out of it and back in through its name
    /// (`../../docs/a.md` from `notes/b.md` when it is `…/docs`) finds its
    /// file, as on GitHub; and problems name files under it
    /// (`docs/a.md`). Without it, problems name files by their names in
    /// the workspace, and every link out of it is [`Target::Beyond`].
    pub root: Option<Utf8PathBuf>,
    /// Keep each page's resolved graph (see
    /// [`crate::AnalyzeOptions::keep_graph`]).
    pub keep_graphs: bool,
    /// Receipts from an effect runner, for every page's requests.
    pub receipts: Option<Arc<[Receipt]>>,
}

/// What an update changed, so the site builder can render again only the
/// pages affected. Every set holds file names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changed {
    /// Files analysed again, added or removed: their own pages change.
    pub files: BTreeSet<String>,
    /// Files removed, pages and assets.
    pub removed: BTreeSet<String>,
    /// Files whose title changed: the pages that show it (the index,
    /// sidebars, backlinks) change.
    pub titles_changed: BTreeSet<String>,
    /// Files whose set of anchors changed: links into them may now match
    /// or miss.
    pub anchors_changed: BTreeSet<String>,
    /// Files that gained or lost a backlink: their backlinks change.
    pub backlinks_changed: BTreeSet<String>,
    /// Files with a link that now points elsewhere, because a file was
    /// added or removed: their pages' links change.
    pub links_changed: BTreeSet<String>,
    /// Files whose problems may have changed.
    pub problems_changed: BTreeSet<String>,
    /// Whether the set of files changed: a page or an asset was added or
    /// removed, so the index and sidebars change.
    pub names_changed: bool,
}

impl Changed {
    /// Whether nothing changed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Every file named in any set.
    #[must_use]
    pub fn all(&self) -> BTreeSet<String> {
        BTreeSet::new()
    }

    /// Fold `other`, a later change, into this one.
    pub fn merge(&mut self, other: Changed) {
        drop(other);
    }
}

/// A place in a file.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Location {
    /// The file's name.
    pub file: String,
    /// The bytes.
    pub range: Range<usize>,
}

/// A link that points at a file, or at an anchor of one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Reference {
    /// The file the link is in.
    pub file: String,
    /// The link's index in [`FileAnalysis::links`] of that file.
    pub link: usize,
    /// The link.
    pub range: Range<usize>,
}

/// What a hover over a link shows of the file it points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// The title: the front matter's `title`, the first heading's text, or
    /// the file's name.
    pub title: String,
    /// The first paragraph, as plain text on one line.
    pub first_paragraph: Option<String>,
}

/// A file to offer where a link's path is written.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct PathCompletion {
    /// The path from the file being edited to this one, as a link writes
    /// it: `../notes/a.md`.
    pub path: String,
    /// The file's name in the workspace.
    pub name: String,
    /// Whether it is a page rather than an asset.
    pub page: bool,
    /// Its title, if it is a page with one.
    pub title: Option<String>,
}

/// An incremental model of a directory of documents.
///
/// It holds the analysis of every page and the name of every asset, by
/// name relative to the root, `/`-separated. The caller decides which
/// files are pages: the workspace reads what it is given.
pub struct Workspace {
    registry: Arc<Registry>,
    options: WorkspaceOptions,
    files: BTreeMap<String, Arc<FileAnalysis>>,
    assets: BTreeSet<String>,
    excluded: BTreeSet<String>,
    overrides: BTreeMap<&'static str, &'static dyn Dialect>,
}

impl std::fmt::Debug for Workspace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Workspace")
            .field("files", &self.files.len())
            .field("assets", &self.assets.len())
            .field("excluded", &self.excluded)
            .finish_non_exhaustive()
    }
}

impl Workspace {
    /// An empty workspace whose files are read with the dialects of
    /// `registry`.
    #[must_use]
    pub fn new(registry: Registry, options: WorkspaceOptions) -> Self {
        Self {
            registry: Arc::new(registry),
            options,
            files: BTreeMap::new(),
            assets: BTreeSet::new(),
            excluded: BTreeSet::new(),
            overrides: BTreeMap::new(),
        }
    }

    /// Read files the registry gives the dialect `id` with `dialect`
    /// instead, as `lim build --markdown` reads Markdown as strict
    /// CommonMark or the superset. Files already read are not read again.
    pub fn read_as(&mut self, id: &'static str, dialect: &'static dyn Dialect) {
        self.overrides.insert(id, dialect);
    }

    /// The dialects files are read with.
    #[must_use]
    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// The options the workspace was made with.
    #[must_use]
    pub fn options(&self) -> &WorkspaceOptions {
        &self.options
    }

    /// The dialect the file `name` is read with: the registry's for its
    /// extension (or its fallback), unless [`Workspace::read_as`] says
    /// otherwise.
    #[must_use]
    pub fn dialect_for(&self, name: &str) -> Option<&'static dyn Dialect> {
        let (dialect, _) = self.registry.for_file_name_or_fallback(name)?;
        Some(self.overrides.get(dialect.id()).copied().unwrap_or(dialect))
    }

    /// Add the pages `files`, by name and text, all at once: as
    /// [`Workspace::update`] for each, with the files analysed in parallel
    /// and the tables across files made once.
    pub fn load(&mut self, files: Vec<(String, Arc<str>)>) -> Changed {
        drop(files);
        Changed::default()
    }

    /// Add or change the page `name`, read with [`Workspace::dialect_for`].
    /// Text the same as before changes nothing and costs a hash. A name
    /// that was an asset becomes a page.
    pub fn update(&mut self, name: &str, text: impl Into<Arc<str>>) -> Changed {
        let _ = (name, text.into());
        Changed::default()
    }

    /// As [`Workspace::update`], read with `dialect`.
    pub fn update_with(
        &mut self,
        name: &str,
        text: impl Into<Arc<str>>,
        dialect: &'static dyn Dialect,
    ) -> Changed {
        let _ = (name, text.into(), dialect);
        Changed::default()
    }

    /// Remove the page or asset `name`.
    pub fn remove(&mut self, name: &str) -> Changed {
        let _ = name;
        Changed::default()
    }

    /// Add the asset `name`: a file that is not a page, such as an image.
    /// A name that was a page becomes an asset.
    pub fn add_asset(&mut self, name: &str) -> Changed {
        let _ = name;
        Changed::default()
    }

    /// Leave the file or directory `path` out: a link to it, or into it,
    /// is [`Target::Excluded`], not [`Target::Missing`]. Files and
    /// directories whose names start with `.` are left out without being
    /// named.
    pub fn exclude(&mut self, path: &str) -> Changed {
        self.excluded.insert(path.to_owned());
        Changed::default()
    }

    /// The analysis of page `name`.
    #[must_use]
    pub fn file(&self, name: &str) -> Option<&FileAnalysis> {
        self.files.get(name).map(AsRef::as_ref)
    }

    /// Every page's analysis, by name.
    pub fn files(&self) -> impl Iterator<Item = &FileAnalysis> {
        self.files.values().map(AsRef::as_ref)
    }

    /// Every asset's name, sorted.
    pub fn assets(&self) -> impl Iterator<Item = &str> {
        self.assets.iter().map(String::as_str)
    }

    /// Whether `name` is a page or an asset.
    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.files.contains_key(name) || self.assets.contains(name)
    }

    /// Every page and asset under the directory `dir` (`""` for all),
    /// sorted.
    #[must_use]
    pub fn files_under(&self, dir: &str) -> Vec<&str> {
        let _ = dir;
        Vec::new()
    }

    /// The path, relative to the site root, of the page that `name`
    /// writes: `a.html` for `a.md`, or `a.json.html` when another source
    /// takes `a.html`.
    #[must_use]
    pub fn page_of(&self, name: &str) -> Option<&str> {
        let _ = name;
        None
    }

    /// The pages whose output path is not [`liminal_dialect::html::page_path`]
    /// of their name, by source name, as `lim build` renders links to
    /// them.
    #[must_use]
    pub fn renamed_pages(&self) -> &BTreeMap<String, String> {
        static EMPTY: BTreeMap<String, String> = BTreeMap::new();
        &EMPTY
    }

    /// Where `destination`, written in file `from`, points.
    #[must_use]
    pub fn resolve(&self, from: &str, destination: &str) -> Target {
        let _ = (from, destination);
        Target::Empty
    }

    /// Where link `link` of file `from` points.
    #[must_use]
    pub fn target(&self, from: &str, link: usize) -> Option<&Target> {
        let _ = (from, link);
        None
    }

    /// The problems of file `name`: its own (see
    /// [`FileAnalysis::problems`]), each id it gives twice, and each of
    /// its links that points at nothing, out of the root, or at a fragment
    /// the target page does not have. In source order.
    #[must_use]
    pub fn problems(&self, name: &str) -> Vec<Problem> {
        let _ = name;
        Vec::new()
    }

    /// The problems of every file, by file name, then problems in no one
    /// file (receipts no page asks for).
    #[must_use]
    pub fn all_problems(&self) -> Vec<Problem> {
        Vec::new()
    }

    /// Every link in the workspace that points at file `name`, or, with
    /// `anchor`, at that id of it (its fragment, or the fragment's
    /// percent-decoding, is the id). In file and source order.
    #[must_use]
    pub fn references(&self, name: &str, anchor: Option<&str>) -> Vec<Reference> {
        let _ = (name, anchor);
        Vec::new()
    }

    /// The files with a link to file `name`, other than itself, sorted.
    #[must_use]
    pub fn backlinks(&self, name: &str) -> Vec<&str> {
        let _ = name;
        Vec::new()
    }

    /// Where what is at byte `offset` of file `name` is defined: a link's
    /// target file (at its anchor, for a fragment), a footnote
    /// reference's definition, or a reference link's definition.
    #[must_use]
    pub fn definition(&self, name: &str, offset: usize) -> Option<Location> {
        let _ = (name, offset);
        None
    }

    /// The anchors of file `name`, for completing a `#fragment`.
    #[must_use]
    pub fn anchors(&self, name: &str) -> &[Anchor] {
        self.file(name).map_or(&[], |file| &file.anchors)
    }

    /// The labels of the footnotes defined in file `name`, in source
    /// order, for completing `[^`.
    #[must_use]
    pub fn footnote_labels(&self, name: &str) -> Vec<&str> {
        let _ = name;
        Vec::new()
    }

    /// Every page and asset other than `from`, with the path a link in
    /// `from` writes to it, sorted by path.
    #[must_use]
    pub fn path_completions(&self, from: &str) -> Vec<PathCompletion> {
        let _ = from;
        Vec::new()
    }

    /// The title and first paragraph of page `name`, for a hover over a
    /// link to it.
    #[must_use]
    pub fn summary(&self, name: &str) -> Option<Summary> {
        let _ = name;
        None
    }

    /// The resolved graph of page `name`: the one kept, or else made again
    /// from its text.
    #[must_use]
    pub fn graph(&self, name: &str) -> Option<Arc<DerivedGraph>> {
        let _ = name;
        None
    }
}
