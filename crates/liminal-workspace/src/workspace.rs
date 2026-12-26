//! The workspace: every file's analysis, and the answers across files.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cir::DerivedGraph;
use liminal_dialect::html::{page_path, shown_id};
use liminal_dialect::line_index::Encoding;
use liminal_dialect::{Code, Dialect, Problem, Receipt, Registry, Severity};
use liminal_id::ContentHash;

use crate::analysis::{
    AnalyzeOptions, Anchor, AnchorKind, FileAnalysis, Render, analyze, resolve_file,
};
use crate::code::CodeKind;
use crate::config::{AttributeType, ClassDecl};
use crate::element::Element;
use crate::index::Item;
use crate::run::RunReceipts;
use crate::target::{
    Local, Target, Via, has_scheme, is_org_search, lexical, local_target, needs_no_match, path_end,
    percent_decode, relative_path, resolve_path, strip_line_suffix,
};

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
    /// The receipts of `lim run`, for every page's code blocks marked
    /// `run` (see [`crate::run`]); `None` when the workspace has no
    /// receipts directory.
    pub runs: Option<Arc<RunReceipts>>,
    /// What of each page to render (see [`crate::AnalyzeOptions::render`]).
    pub render: Render,
    /// Read a longer data file only for its problems (see
    /// [`crate::AnalyzeOptions::bare_data_over`]).
    pub bare_data_over: Option<usize>,
    /// The classes `[classes]` declares, by name: a node with one whose
    /// attributes do not say what it declares has a problem (see
    /// [`Workspace::problems`]).
    pub classes: BTreeMap<String, ClassDecl>,
    /// Patterns of link paths, as written, that are not checked (see
    /// [`crate::config::LinksConfig::ignore`]).
    pub ignore_links: Vec<crate::glob::Glob>,
    /// The source files of each program `[programs]` declares, by name:
    /// the functions they share are checked (see [`crate::interop`]).
    pub programs: Vec<Vec<String>>,
    /// The CSL-JSON files `[cite] bibliography` lists, by name (see
    /// [`crate::AnalyzeOptions::bibliographies`]).
    pub bibliographies: Vec<String>,
}

/// What an update changed, so the site builder can render again only the
/// pages affected. Every set holds file names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changed {
    /// Files analysed again, added or removed, or whose page moved (when
    /// another file takes its page's name): their own pages change.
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
    /// Files whose [`FileAnalysis::elements`] or links changed, added or
    /// removed: what a query finds may have changed.
    pub items_changed: BTreeSet<String>,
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
        let mut all = BTreeSet::new();
        for set in [
            &self.files,
            &self.removed,
            &self.titles_changed,
            &self.anchors_changed,
            &self.backlinks_changed,
            &self.links_changed,
            &self.problems_changed,
            &self.items_changed,
        ] {
            all.extend(set.iter().cloned());
        }
        all
    }

    /// Fold `other`, a later change, into this one.
    pub fn merge(&mut self, other: Changed) {
        let Changed {
            files,
            removed,
            titles_changed,
            anchors_changed,
            backlinks_changed,
            links_changed,
            problems_changed,
            items_changed,
            names_changed,
        } = other;
        self.files.extend(files);
        self.removed.extend(removed);
        self.titles_changed.extend(titles_changed);
        self.anchors_changed.extend(anchors_changed);
        self.backlinks_changed.extend(backlinks_changed);
        self.links_changed.extend(links_changed);
        self.problems_changed.extend(problems_changed);
        self.items_changed.extend(items_changed);
        self.names_changed |= names_changed;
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

/// A work a citation can cite: an entry of a BibTeX file, or an item of
/// a CSL-JSON file `[cite] bibliography` lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Work<'a> {
    /// Its key.
    pub key: &'a str,
    /// The bibliography that gives it.
    pub file: &'a str,
    /// It there: where it is written, and it as a CSL item.
    pub item: &'a liminal_cite::Item,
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
    /// The title the file gives itself (see [`FileAnalysis::title`]), or
    /// else its name.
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
    pub(crate) registry: Arc<Registry>,
    pub(crate) options: WorkspaceOptions,
    /// The root as [`lexical`] gives it.
    root: Vec<String>,
    overrides: BTreeMap<&'static str, &'static dyn Dialect>,
    pub(crate) files: BTreeMap<String, Entry>,
    pub(crate) assets: BTreeSet<String>,
    /// Files and directories left out, by name.
    pub(crate) excluded: BTreeSet<String>,
    /// The page each source writes.
    pages: BTreeMap<String, String>,
    /// The source of each page.
    sources: HashMap<String, String>,
    /// The pages not at `page_path` of their source.
    renamed: BTreeMap<String, String>,
    /// Every directory that holds a file, with its index or README page,
    /// if it has one. The root is `""`.
    dirs: BTreeMap<String, Option<String>>,
    /// The links to each file: the file they are in and their index.
    incoming: HashMap<String, Vec<(String, u32)>>,
    /// The files whose links look up each name (see [`Entry::keys`]), so
    /// that when names change only the links they could change are
    /// resolved again.
    by_key: HashMap<String, BTreeSet<String>>,
    /// The bibliographies: the files whose works a citation can cite (see
    /// [`FileAnalysis::bibliography`]).
    bibliographies: BTreeSet<String>,
    /// Each work the bibliographies give, by key: the bibliography and
    /// the index of the work among its works ([`FileAnalysis::works`]).
    /// Where two give a key, the first by name has it.
    works: BTreeMap<String, (String, usize)>,
    /// Whether the root has files this workspace did not read (see
    /// [`Workspace::set_unread`]).
    unread: bool,
    /// When the workspace is read by a repository's rules, the paths the
    /// repository has that are not files of it (see [`Target::Tracked`]);
    /// `None` by a site's.
    tracked: Option<crate::walk::TrackedPaths>,
    /// Whether every link is to be resolved again at the next change: the
    /// rules or the tracked paths changed.
    retarget: bool,
}

/// A file's link targets, and the names they look up (see
/// [`Entry::keys`]).
type Resolved = (Vec<Target>, Vec<String>);

/// What changed of the workspace's names, for resolving links again.
#[derive(Debug, Default)]
struct Renamed {
    /// Names of files and assets added, removed, or moved between the
    /// two, and of documents that stopped being one or became one.
    touched: BTreeSet<String>,
    /// Whether the names left out changed: every link is resolved again.
    everything: bool,
}

impl Renamed {
    fn any(&self) -> bool {
        self.everything || !self.touched.is_empty()
    }
}

/// Add to `keys` each key whose value differs between `before` and
/// `after`, or that only one has.
fn changed_keys<'a, V: PartialEq + 'a>(
    before: impl IntoIterator<Item = (&'a String, &'a V)>,
    after: &impl Fn(&str) -> Option<&'a V>,
    after_keys: impl IntoIterator<Item = &'a String>,
    keys: &mut BTreeSet<String>,
) {
    let mut seen = HashSet::new();
    for (key, value) in before {
        seen.insert(key.as_str());
        if after(key) != Some(value) {
            keys.insert(key.clone());
        }
    }
    for key in after_keys {
        if !seen.contains(key.as_str()) {
            keys.insert(key.clone());
        }
    }
}

/// A file to analyse: its name, text and dialect.
type ToAnalyse = (String, Arc<str>, &'static dyn Dialect);

/// A page of the workspace.
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    pub(crate) analysis: Arc<FileAnalysis>,
    /// Whether it is a document: read by a dialect that claims its name,
    /// whose primary schema is `prose@1`. Of sources that would write the
    /// same page, a document keeps it.
    document: bool,
    /// Where each of its links points.
    pub(crate) targets: Vec<Target>,
    /// The names its links look up in the tables of names: each local
    /// path from the root (`""` for the root itself), sorted, once each.
    keys: Vec<String>,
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

/// Whether a link's fragment, as written, names `id`: it is `id`, or its
/// percent-decoding is.
pub(crate) fn fragment_names(fragment: &str, id: &str) -> bool {
    fragment == id || percent_decode(fragment).is_some_and(|decoded| decoded == id)
}

/// Whether what a query finds in a file is the same in `old` and `new`,
/// wherever it moved in the text: its elements' kinds, ids, classes,
/// attributes and texts, its links' destinations, and which of those links
/// each element holds.
fn same_items(old: &FileAnalysis, new: &FileAnalysis) -> bool {
    if old.elements.len() != new.elements.len() || old.links.len() != new.links.len() {
        return false;
    }
    let by_start = |file: &FileAnalysis| {
        let mut order: Vec<usize> = (0..file.links.len()).collect();
        order.sort_by_key(|&at| (file.links[at].range.start, file.links[at].range.end));
        order
    };
    let (old_order, new_order) = (by_start(old), by_start(new));
    if old_order
        .iter()
        .zip(&new_order)
        .any(|(&a, &b)| old.links[a].destination != new.links[b].destination)
    {
        return false;
    }
    // The links an element holds, as the bounds of a run of those in
    // order of where each starts.
    let held = |file: &FileAnalysis, order: &[usize], element: &Element| {
        let extent = element.extent();
        let starts = |at: &usize| file.links[*at].range.start;
        let first = order.partition_point(|at| starts(at) < extent.start);
        let last = order.partition_point(|at| starts(at) < extent.end);
        (first, last)
    };
    old.elements.iter().zip(&new.elements).all(|(a, b)| {
        a.kind == b.kind
            && a.id == b.id
            && a.classes == b.classes
            && a.attributes == b.attributes
            && a.text == b.text
            && held(old, &old_order, a) == held(new, &new_order, b)
    })
}

/// The problems of the elements of `file`, shown as `display`, whose
/// attributes do not say what the classes `declared` declare: a value of
/// the wrong type or not allowed, or an attribute required and missing.
fn class_problems(
    file: &FileAnalysis,
    display: &Utf8PathBuf,
    declared: &BTreeMap<String, ClassDecl>,
) -> Vec<Problem> {
    let mut found = Vec::new();
    for element in &file.elements {
        for class in &element.classes {
            let Some(declaration) = declared.get(class) else {
                continue;
            };
            for (key, wanted) in &declaration.attributes {
                let Some(value) = element.attribute(key) else {
                    continue;
                };
                if wanted.allows(value) {
                    continue;
                }
                let (code, says, help) = wrong_value(class, key, value, wanted);
                let mut problem = Problem::new(code, says)
                    .in_file(display)
                    .at(attribute_place(file, element, key), &file.lines);
                if let Some(help) = help {
                    problem = problem.with_help(help);
                }
                found.push(problem);
            }
            for key in &declaration.required {
                if element.attribute(key).is_some() {
                    continue;
                }
                found.push(
                    Problem::new(
                        Code::MissingClassAttribute,
                        format!(
                            "this {} has the class .{class}, which needs the attribute `{key}`",
                            element.kind.name()
                        ),
                    )
                    .in_file(display)
                    .at(first_line(file, element), &file.lines)
                    .with_help(format!(
                        "add {key}=… to its attributes, or take `{key}` out of `required` \
                         under [classes.{class}] in Liminal.toml"
                    )),
                );
            }
        }
    }
    found
}

/// The code, message and help of a problem with `key=value`, an attribute
/// of a node of `class`, which declares it `wanted`.
fn wrong_value(
    class: &str,
    key: &str,
    value: &str,
    wanted: &AttributeType,
) -> (Code, String, Option<String>) {
    let (what, help) = match wanted {
        AttributeType::OneOf(allowed) => {
            let quoted: Vec<String> = allowed.iter().map(|value| format!("{value:?}")).collect();
            let list = match quoted.split_last() {
                Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
                _ => quoted.join(""),
            };
            return (
                Code::ClassAttributeValue,
                format!("`{key}` of .{class} must be {list}, not {value:?}"),
                None,
            );
        }
        AttributeType::Date => (
            "a date",
            Some(format!(
                "write the date as YYYY-MM-DD, such as {key}=2026-12-31"
            )),
        ),
        AttributeType::Number => ("a number", Some(format!("write a number, such as {key}=3"))),
        AttributeType::Bool => (
            "true or false",
            Some(format!("write {key}=true or {key}=false")),
        ),
        // Any text is a string; this is not reached.
        AttributeType::String => ("text", None),
    };
    (
        Code::ClassAttributeType,
        format!("`{key}` of .{class} must be {what}, not {value:?}"),
        help,
    )
}

/// Where `key=` is written among the attributes of `element` of `file`
/// (in its own bytes, not a heading's section), or else its first line.
fn attribute_place(file: &FileAnalysis, element: &Element, key: &str) -> Range<usize> {
    let text = &file.text;
    let Some(own) = text.get(element.range.clone()) else {
        return first_line(file, element);
    };
    let pattern = format!("{key}=");
    for (at, _) in own.match_indices(&pattern) {
        let before = own[..at].chars().next_back();
        if before.is_some_and(|c| c == '{' || c.is_whitespace()) {
            let start = element.range.start + at;
            let rest = &text[start + pattern.len()..element.range.end];
            let value = match rest.strip_prefix('"') {
                Some(quoted) => quoted.find('"').map_or(rest.len(), |end| end + 2),
                None => rest
                    .find(|c: char| c.is_whitespace() || c == '}')
                    .unwrap_or(rest.len()),
            };
            return start..start + pattern.len() + value;
        }
    }
    first_line(file, element)
}

/// The first line of `element` of `file`.
fn first_line(file: &FileAnalysis, element: &Element) -> Range<usize> {
    let start = element.range.start;
    let line = file.lines.line_col(start, Encoding::Utf8).line;
    let end = file
        .lines
        .line(line)
        .map_or(element.range.end, |range| range.end.min(element.range.end));
    start..end.max(start)
}

/// The files a file's targets point at, other than itself.
fn target_files<'t>(name: &str, targets: &'t [Target]) -> BTreeSet<&'t str> {
    targets
        .iter()
        .filter_map(Target::file)
        .filter(|target| *target != name)
        .collect()
}

/// What analysing a page takes, apart from the workspace: the dialects,
/// how each file is read and the workspace's options. It analyses on any
/// thread, so that a caller such as the language server can analyse a
/// large file away from the thread that answers requests, and then put
/// the result in with [`Workspace::insert`].
#[derive(Clone)]
pub struct Analyzer {
    registry: Arc<Registry>,
    overrides: BTreeMap<&'static str, &'static dyn Dialect>,
    keep_graph: bool,
    receipts: Option<Arc<[Receipt]>>,
    runs: Option<Arc<RunReceipts>>,
    render: Render,
    bare_data_over: Option<usize>,
    bibliographies: Arc<[String]>,
}

impl std::fmt::Debug for Analyzer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Analyzer")
            .field("registry", &self.registry)
            .field("keep_graph", &self.keep_graph)
            .finish_non_exhaustive()
    }
}

impl Analyzer {
    /// The dialect the file `name` is read with (see
    /// [`Workspace::dialect_for`]).
    #[must_use]
    pub fn dialect_for(&self, name: &str) -> Option<&'static dyn Dialect> {
        let (dialect, _) = self.registry.for_file_name_or_fallback(name)?;
        Some(self.overrides.get(dialect.id()).copied().unwrap_or(dialect))
    }

    /// The analysis of the page `name` whose text is `text`, as
    /// [`Workspace::update`] would make it; `None` if no dialect reads it.
    #[must_use]
    pub fn analyze(&self, name: &str, text: impl Into<Arc<str>>) -> Option<FileAnalysis> {
        let dialect = self.dialect_for(name)?;
        Some(analyze(
            &self.registry,
            name,
            text.into(),
            dialect,
            &self.options(),
        ))
    }

    fn options(&self) -> AnalyzeOptions<'_> {
        AnalyzeOptions {
            keep_graph: self.keep_graph,
            receipts: self.receipts.as_deref(),
            runs: self.runs.as_deref(),
            render: self.render,
            bare_data_over: self.bare_data_over,
            bibliographies: &self.bibliographies,
        }
    }
}

impl Workspace {
    /// An empty workspace whose files are read with the dialects of
    /// `registry`, which may be shared with other workspaces and threads.
    #[must_use]
    pub fn new(registry: impl Into<Arc<Registry>>, options: WorkspaceOptions) -> Self {
        let root = options.root.as_deref().map_or_else(Vec::new, lexical);
        Self {
            registry: registry.into(),
            options,
            root,
            overrides: BTreeMap::new(),
            files: BTreeMap::new(),
            assets: BTreeSet::new(),
            excluded: BTreeSet::new(),
            pages: BTreeMap::new(),
            sources: HashMap::new(),
            renamed: BTreeMap::new(),
            dirs: BTreeMap::new(),
            incoming: HashMap::new(),
            by_key: HashMap::new(),
            bibliographies: BTreeSet::new(),
            works: BTreeMap::new(),
            unread: false,
            tracked: None,
            retarget: false,
        }
    }

    /// Say whether the root has files this workspace did not read, because
    /// a walk stopped at its limit. A link to a file that was not read is
    /// then looked for on disk, and is not called broken when it is there.
    pub fn set_unread(&mut self, unread: bool) {
        self.unread = unread;
    }

    /// Read the workspace by a repository's rules, with `tracked` the paths
    /// it has that are not files of the workspace (see
    /// [`Target::Tracked`]), or by a site's with `None`. Links are resolved
    /// again at the next change.
    pub(crate) fn set_tracked(&mut self, tracked: Option<crate::walk::TrackedPaths>) {
        if tracked != self.tracked {
            self.tracked = tracked;
            self.retarget = true;
        }
    }

    /// Whether the workspace is read by a repository's rules (see
    /// [`crate::Rules::Repository`]).
    #[must_use]
    pub fn is_repository(&self) -> bool {
        self.tracked.is_some()
    }

    /// Whether a link to `destination` is not checked: its path, as written
    /// and without a leading `/`, matches a pattern of
    /// [`WorkspaceOptions::ignore_links`].
    fn link_ignored(&self, destination: &str) -> bool {
        if self.options.ignore_links.is_empty() {
            return false;
        }
        let path = destination[..path_end(destination)].trim_start_matches('/');
        !path.is_empty()
            && self
                .options
                .ignore_links
                .iter()
                .any(|glob| glob.matches(path))
    }

    /// Whether `name`, a file the workspace did not read, is on disk under
    /// a root not read in full.
    fn unread_on_disk(&self, name: &str) -> bool {
        self.unread && self.on_disk(name) == Some(false)
    }

    /// Whether `name`, a path the workspace did not read, is a file
    /// (`Some(false)`) or a directory (`Some(true)`) on disk under the
    /// root. Only a plain name from the root is looked for (no `..`, no
    /// root or drive, no `\\` or `:`, so nothing outside the root, such as
    /// a network share, is touched), and each part is looked at without
    /// following a symbolic link, as the walk does.
    fn on_disk(&self, name: &str) -> Option<bool> {
        let root = self.options.root.as_ref()?;
        let plain = |part: &str| {
            !part.is_empty() && part != "." && part != ".." && !part.contains(['\\', ':', '\0'])
        };
        if !name.split('/').all(plain) {
            return None;
        }
        let mut path = root.clone();
        let mut parts = name.split('/').peekable();
        while let Some(part) = parts.next() {
            path.push(part);
            let meta = std::fs::symlink_metadata(&path).ok()?;
            if parts.peek().is_none() {
                return (meta.is_file() || meta.is_dir()).then_some(meta.is_dir());
            }
            if !meta.is_dir() {
                return None;
            }
        }
        None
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

    /// What analysing a page takes, to analyse on another thread and put
    /// the result in with [`Workspace::insert`]. It reads files as the
    /// workspace reads them now: a later [`Workspace::read_as`] is not
    /// seen.
    #[must_use]
    pub fn analyzer(&self) -> Analyzer {
        Analyzer {
            registry: Arc::clone(&self.registry),
            overrides: self.overrides.clone(),
            keep_graph: self.options.keep_graphs,
            receipts: self.options.receipts.clone(),
            runs: self.options.runs.clone(),
            render: self.options.render,
            bare_data_over: self.options.bare_data_over,
            bibliographies: self.options.bibliographies.clone().into(),
        }
    }

    fn analyze_options(&self) -> AnalyzeOptions<'_> {
        AnalyzeOptions {
            keep_graph: self.options.keep_graphs,
            receipts: self.options.receipts.as_deref(),
            runs: self.options.runs.as_deref(),
            render: self.options.render,
            bare_data_over: self.options.bare_data_over,
            bibliographies: &self.options.bibliographies,
        }
    }

    /// Read code blocks marked `run` with the receipts `runs` from now on,
    /// and analyse again every page that has such a block, since what it
    /// shows and its problems may change. `None` is a workspace with no
    /// receipts directory.
    pub fn set_runs(&mut self, runs: Option<Arc<RunReceipts>>) -> Changed {
        self.options.runs = runs;
        let registry = Arc::clone(&self.registry);
        let options = self.analyze_options();
        let again: Vec<FileAnalysis> = self
            .files
            .values()
            .filter(|entry| !entry.analysis.run_blocks.is_empty())
            .filter_map(|entry| {
                let file = &entry.analysis;
                let dialect = self.dialect_for(&file.name)?;
                Some(analyze(
                    &registry,
                    &file.name,
                    Arc::clone(&file.text),
                    dialect,
                    &options,
                ))
            })
            .collect();
        if again.is_empty() {
            return Changed::default();
        }
        self.put(again)
    }

    /// Whether the text and dialect are those `name` was analysed with.
    fn unchanged(&self, name: &str, text: &str, dialect: &'static dyn Dialect) -> bool {
        self.files.get(name).is_some_and(|entry| {
            entry.analysis.dialect == dialect.id()
                && entry.analysis.hash == ContentHash::of(text.as_bytes())
        })
    }

    /// Add the pages `files`, by name and text, all at once: as
    /// [`Workspace::update`] for each, with the files analysed in parallel
    /// and the tables across files made once.
    pub fn load(&mut self, files: Vec<(String, Arc<str>)>) -> Changed {
        self.change(files, Vec::new(), Vec::new())
    }

    /// Change many files at once: add or change the pages `pages`, by name
    /// and text (analysed in parallel); make the files `assets` assets (an
    /// asset named again counts as changed, for a caller that copies
    /// them); and remove the files `removed`. The tables across files are
    /// made once.
    pub fn change(
        &mut self,
        pages: Vec<(String, Arc<str>)>,
        assets: Vec<String>,
        removed: Vec<String>,
    ) -> Changed {
        self.change_all(pages, assets, removed, None)
    }

    /// As [`Workspace::change`], and with `left_out`, the names of every
    /// file and directory left out.
    pub(crate) fn change_all(
        &mut self,
        pages: Vec<(String, Arc<str>)>,
        assets: Vec<String>,
        removed: Vec<String>,
        left_out: Option<BTreeSet<String>>,
    ) -> Changed {
        let analysed = self.analyse(pages);
        self.change_analysed(analysed, assets, removed, left_out)
    }

    /// As [`Workspace::change_all`], with the pages analysed already.
    pub(crate) fn change_analysed(
        &mut self,
        analysed: Vec<FileAnalysis>,
        assets: Vec<String>,
        removed: Vec<String>,
        left_out: Option<BTreeSet<String>>,
    ) -> Changed {
        let mut changed = Changed::default();
        let mut names = Renamed::default();
        if let Some(left_out) = left_out
            && left_out != self.excluded
        {
            self.excluded = left_out;
            names.everything = true;
        }
        names.everything |= std::mem::take(&mut self.retarget);
        for name in removed {
            if !self.assets.remove(&name) {
                let Some(old) = self.files.remove(&name) else {
                    continue;
                };
                for target in target_files(&name, &old.targets) {
                    changed.backlinks_changed.insert(target.to_owned());
                }
                self.unlink(&name, &old.targets, &old.keys);
                changed.titles_changed.insert(name.clone());
                changed.items_changed.insert(name.clone());
            }
            names.touched.insert(name.clone());
            changed.files.insert(name.clone());
            changed.removed.insert(name);
        }
        for name in assets {
            if self.assets.contains(&name) {
                changed.files.insert(name);
                continue;
            }
            if let Some(old) = self.files.remove(&name) {
                for target in target_files(&name, &old.targets) {
                    changed.backlinks_changed.insert(target.to_owned());
                }
                self.unlink(&name, &old.targets, &old.keys);
                changed.titles_changed.insert(name.clone());
                changed.items_changed.insert(name.clone());
            }
            self.assets.insert(name.clone());
            names.touched.insert(name.clone());
            changed.files.insert(name);
        }
        if analysed.is_empty() && !names.any() {
            return changed;
        }
        self.insert_into(analysed, names, &mut changed);
        let removed = &changed.removed;
        let kept: BTreeSet<String> = changed
            .files
            .iter()
            .filter(|file| removed.contains(*file) || self.contains(file))
            .cloned()
            .collect();
        changed.files = kept;
        changed
    }

    /// Analyse `files`, in parallel, but for those whose text and dialect
    /// are those they were analysed with.
    pub(crate) fn analyse(&self, files: Vec<(String, Arc<str>)>) -> Vec<FileAnalysis> {
        let mut work: Vec<ToAnalyse> = files
            .into_iter()
            .filter_map(|(name, text)| {
                let dialect = self.dialect_for(&name)?;
                (!self.unchanged(&name, &text, dialect)).then_some((name, text, dialect))
            })
            .collect();
        if work.is_empty() {
            return Vec::new();
        }
        let threads = std::thread::available_parallelism()
            .map_or(1, std::num::NonZero::get)
            .min(work.len().div_ceil(8))
            .max(1);
        let registry = &*self.registry;
        let options = self.analyze_options();
        if threads == 1 {
            return work
                .into_iter()
                .map(|(name, text, dialect)| analyze(registry, &name, text, dialect, &options))
                .collect();
        }
        let mut parts: Vec<Vec<ToAnalyse>> = (0..threads).map(|_| Vec::new()).collect();
        for (at, file) in work.drain(..).enumerate() {
            parts[at % threads].push(file);
        }
        std::thread::scope(|scope| {
            let running: Vec<_> = parts
                .into_iter()
                .map(|part| {
                    let options = &options;
                    scope.spawn(move || {
                        part.into_iter()
                            .map(|(name, text, dialect)| {
                                analyze(registry, &name, text, dialect, options)
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            running
                .into_iter()
                .flat_map(|thread| thread.join().unwrap_or_default())
                .collect()
        })
    }

    /// Add or change the page `name`, read with [`Workspace::dialect_for`].
    /// Text the same as before changes nothing and costs a hash. A name
    /// that was an asset becomes a page.
    pub fn update(&mut self, name: &str, text: impl Into<Arc<str>>) -> Changed {
        match self.dialect_for(name) {
            Some(dialect) => self.update_with(name, text, dialect),
            None => Changed::default(),
        }
    }

    /// As [`Workspace::update`], read with `dialect`.
    pub fn update_with(
        &mut self,
        name: &str,
        text: impl Into<Arc<str>>,
        dialect: &'static dyn Dialect,
    ) -> Changed {
        let text = text.into();
        if self.unchanged(name, &text, dialect) {
            return Changed::default();
        }
        let analysis = analyze(&self.registry, name, text, dialect, &self.analyze_options());
        self.put(vec![analysis])
    }

    /// Put in `analysis`, made by [`Workspace::analyzer`] (perhaps on
    /// another thread), as [`Workspace::update`] would have made it: the
    /// page is added or changed, and what changed across files is worked
    /// out. An analysis of the text and dialect the page has already
    /// changes nothing. The caller sees to it that the analysis is not
    /// older than the page's text: one made before a later update undoes
    /// that update.
    pub fn insert(&mut self, analysis: FileAnalysis) -> Changed {
        let same = self.files.get(&analysis.name).is_some_and(|entry| {
            entry.analysis.dialect == analysis.dialect && entry.analysis.hash == analysis.hash
        });
        if same {
            return Changed::default();
        }
        self.put(vec![analysis])
    }

    /// Put analyses in, and make the tables across files again.
    fn put(&mut self, analyses: Vec<FileAnalysis>) -> Changed {
        let mut changed = Changed::default();
        self.insert_into(analyses, Renamed::default(), &mut changed);
        changed
    }

    /// Put analyses in, after the names of the workspace changed if
    /// `names`, and resolve the links that may point elsewhere now.
    fn insert_into(
        &mut self,
        analyses: Vec<FileAnalysis>,
        mut names: Renamed,
        changed: &mut Changed,
    ) {
        let mut before = Vec::with_capacity(analyses.len());
        for analysis in analyses {
            let name = analysis.name.clone();
            let was_asset = self.assets.remove(&name);
            let document = analysis.prose && self.registry.for_file_name(&name).is_some();
            let entry = Entry {
                analysis: Arc::new(analysis),
                document,
                targets: Vec::new(),
                keys: Vec::new(),
            };
            let old = self.files.insert(name.clone(), entry);
            match &old {
                // A document that stops being one may give up its page.
                Some(old) => {
                    if was_asset || old.document != document {
                        names.touched.insert(name.clone());
                    }
                    // Its links are resolved again, under new keys.
                    self.unlink(&name, &[], &old.keys);
                }
                None => {
                    names.touched.insert(name.clone());
                }
            }
            before.push((name, old));
        }
        for (name, old) in &before {
            let new = &self.files[name].analysis;
            changed.files.insert(name.clone());
            changed.problems_changed.insert(name.clone());
            let old = old.as_ref().map(|old| &old.analysis);
            if old.map(|old| &old.title) != Some(&new.title) {
                changed.titles_changed.insert(name.clone());
            }
            let ids = |analysis: &FileAnalysis| {
                analysis
                    .anchor_ids()
                    .map(str::to_owned)
                    .collect::<BTreeSet<_>>()
            };
            if old.is_none_or(|old| ids(old) != ids(new)) {
                changed.anchors_changed.insert(name.clone());
            }
            if old.is_none_or(|old| !same_items(old, new)) {
                changed.items_changed.insert(name.clone());
            }
        }
        if names.any() {
            let mut olds: HashMap<String, Vec<Target>> = HashMap::new();
            let mut fresh = Vec::with_capacity(before.len());
            for (name, old) in before {
                if let Some(old) = old {
                    olds.insert(name.clone(), old.targets);
                }
                fresh.push(name);
            }
            if names.everything || self.by_key.is_empty() {
                self.relink_all(olds, changed);
            } else {
                self.relink_touched(olds, &fresh, names.touched, changed);
            }
            changed.names_changed = true;
        } else {
            for (name, old) in before {
                let old = old.map_or_else(Vec::new, |old| old.targets);
                self.relink(&name, &old, changed);
            }
        }
        self.gather_works(changed);
        self.after(changed);
    }

    /// Gather the works of the bibliographies again if a file that
    /// changed is or was one. The problems of every file that cites may
    /// change then.
    fn gather_works(&mut self, changed: &mut Changed) {
        let touched = changed.files.iter().any(|name| {
            self.bibliographies.contains(name)
                || self
                    .files
                    .get(name)
                    .is_some_and(|entry| entry.analysis.bibliography)
        });
        if !touched {
            return;
        }
        self.bibliographies.clear();
        self.works.clear();
        for (name, entry) in &self.files {
            if !entry.analysis.bibliography {
                continue;
            }
            self.bibliographies.insert(name.clone());
            for (index, work) in entry.analysis.works.iter().enumerate() {
                self.works
                    .entry(work.key.clone())
                    .or_insert_with(|| (name.clone(), index));
            }
        }
        changed.problems_changed.extend(
            self.files
                .iter()
                .filter(|(_, entry)| !entry.analysis.cites.is_empty())
                .map(|(name, _)| name.clone()),
        );
    }

    /// The problems of the cites of `file`, shown as `display`: each key
    /// no bibliography gives.
    fn cite_problems(&self, file: &FileAnalysis, display: &Utf8Path) -> Vec<Problem> {
        file.cites
            .iter()
            .filter(|cite| !self.works.contains_key(&cite.key))
            .map(|cite| {
                let key = shown_key(&cite.key);
                let problem = Problem::new(
                    Code::UnknownCitation,
                    format!("no bibliography of the workspace gives {key}"),
                )
                .in_file(display)
                .at(cite.key_range.clone(), &file.lines);
                let files: Vec<&str> = self.bibliographies.iter().map(String::as_str).collect();
                let near =
                    crate::near::closest(&cite.key, self.works.keys().map(String::as_str), 1);
                let help = match (files.split_last(), near.first()) {
                    (None, _) => format!(
                        "add a BibTeX file (.bib) with an entry {key} to the workspace, or list \
                         a CSL-JSON file with an item {key} under `[cite] bibliography` in \
                         Liminal.toml; or, if this is not a citation, write \\[ for its [ to \
                         keep it as text"
                    ),
                    (Some(_), Some(near)) => format!(
                        "did you mean {}? A key must match exactly, case and all",
                        shown_key(near)
                    ),
                    (Some((last, [])), None) => format!("add {key} to {last}"),
                    (Some((last, first)), None) => {
                        format!("add {key} to {} or {last}", first.join(", "))
                    }
                };
                problem.with_help(help)
            })
            .collect()
    }

    /// The linkers of files whose anchors changed, and the other files of
    /// a changed file's program, may have problems that changed.
    fn after(&self, changed: &mut Changed) {
        let mut more = BTreeSet::new();
        for name in &changed.anchors_changed {
            if let Some(links) = self.incoming.get(name) {
                more.extend(links.iter().map(|(from, _)| from.clone()));
            }
        }
        more.extend(changed.links_changed.iter().cloned());
        // The other files of a program share functions with a changed one.
        for sources in &self.options.programs {
            if changed.files.iter().any(|name| sources.contains(name)) {
                more.extend(
                    sources
                        .iter()
                        .filter(|source| self.files.contains_key(source.as_str()))
                        .cloned(),
                );
            }
        }
        changed.problems_changed.extend(more);
    }

    /// Resolve one file's links again, the names of the workspace being
    /// the same; `old` is where they pointed before.
    /// The targets of the links of every file, by file name: resolved on
    /// several threads, since each file's are its own.
    fn all_link_targets(&self) -> Vec<(String, Resolved)> {
        let files: Vec<(&String, &FileAnalysis)> = self
            .files
            .iter()
            .map(|(name, entry)| (name, &*entry.analysis))
            .collect();
        let threads = std::thread::available_parallelism()
            .map_or(1, std::num::NonZero::get)
            .min(files.len().div_ceil(64))
            .max(1);
        let resolve = |part: &[(&String, &FileAnalysis)]| {
            part.iter()
                .map(|(name, analysis)| ((*name).clone(), self.link_targets(analysis)))
                .collect::<Vec<_>>()
        };
        if threads == 1 {
            return resolve(&files);
        }
        std::thread::scope(|scope| {
            let running: Vec<_> = files
                .chunks(files.len().div_ceil(threads))
                .map(|part| scope.spawn(move || resolve(part)))
                .collect();
            running
                .into_iter()
                .flat_map(|thread| match thread.join() {
                    Ok(targets) => targets,
                    Err(panic) => std::panic::resume_unwind(panic),
                })
                .collect()
        })
    }

    fn relink(&mut self, name: &str, old: &[Target], changed: &mut Changed) -> bool {
        let Some(entry) = self.files.get(name) else {
            return false;
        };
        let analysis = Arc::clone(&entry.analysis);
        let old_keys = entry.keys.clone();
        let (targets, keys) = self.link_targets(&analysis);
        self.unlink(name, old, &old_keys);
        for key in &keys {
            self.by_key
                .entry(key.clone())
                .or_default()
                .insert(name.to_owned());
        }
        for (at, target) in targets.iter().enumerate() {
            if let Some(target) = target.file() {
                self.incoming
                    .entry(target.to_owned())
                    .or_default()
                    .push((name.to_owned(), u32::try_from(at).unwrap_or(u32::MAX)));
            }
        }
        for target in target_files(name, old).symmetric_difference(&target_files(name, &targets)) {
            changed.backlinks_changed.insert((*target).to_owned());
        }
        let moved = old != targets.as_slice();
        if let Some(entry) = self.files.get_mut(name) {
            entry.targets = targets;
            entry.keys = keys;
        }
        moved
    }

    /// Forget the links of file `name`, which pointed at `targets` and
    /// looked up `keys`: gone from [`Workspace::incoming`] and the index
    /// of keys.
    fn unlink(&mut self, name: &str, targets: &[Target], keys: &[String]) {
        for target in targets.iter().filter_map(Target::file) {
            if let Some(links) = self.incoming.get_mut(target) {
                links.retain(|(from, _)| from != name);
                if links.is_empty() {
                    self.incoming.remove(target);
                }
            }
        }
        for key in keys {
            if let Some(files) = self.by_key.get_mut(key) {
                files.remove(name);
                if files.is_empty() {
                    self.by_key.remove(key);
                }
            }
        }
    }

    /// Make the tables of names again, and resolve every link: after a
    /// file was added or removed. `olds` holds the targets of files
    /// analysed again, from before.
    fn relink_all(&mut self, mut olds: HashMap<String, Vec<Target>>, changed: &mut Changed) {
        let pages_before = std::mem::take(&mut self.pages);
        self.tables();
        for (name, page) in &self.pages {
            if pages_before.get(name).is_some_and(|before| before != page) {
                changed.files.insert(name.clone());
            }
        }
        let mut incoming: HashMap<String, Vec<(String, u32)>> = HashMap::new();
        let mut by_key: HashMap<String, BTreeSet<String>> = HashMap::new();
        for (name, (targets, keys)) in self.all_link_targets() {
            for key in &keys {
                by_key.entry(key.clone()).or_default().insert(name.clone());
            }
            for (at, target) in targets.iter().enumerate() {
                if let Some(target) = target.file() {
                    incoming
                        .entry(target.to_owned())
                        .or_default()
                        .push((name.clone(), u32::try_from(at).unwrap_or(u32::MAX)));
                }
            }
            let entry = self.files.get_mut(&name).map(|entry| &mut entry.targets);
            let Some(slot) = entry else { continue };
            let old = olds.remove(&name).unwrap_or_else(|| std::mem::take(slot));
            if !changed.files.contains(&name) && old != targets {
                changed.links_changed.insert(name.clone());
            }
            for target in
                target_files(&name, &old).symmetric_difference(&target_files(&name, &targets))
            {
                changed.backlinks_changed.insert((*target).to_owned());
            }
            *slot = targets;
            if let Some(entry) = self.files.get_mut(&name) {
                entry.keys = keys;
            }
        }
        // The links to a page that moved point at it under its new name.
        for (name, page) in &self.pages {
            if pages_before.get(name).is_some_and(|before| before != page)
                && let Some(links) = incoming.get(name)
            {
                changed
                    .links_changed
                    .extend(links.iter().map(|(from, _)| from.clone()));
            }
        }
        for removed in &changed.removed {
            if let Some(links) = self.incoming.get(removed) {
                changed
                    .links_changed
                    .extend(links.iter().map(|(from, _)| from.clone()));
            }
        }
        changed
            .links_changed
            .retain(|name| self.files.contains_key(name));
        self.incoming = incoming;
        self.by_key = by_key;
    }

    /// Make the tables of names again, and resolve again the links that
    /// look up a name whose entry changed (see [`Entry::keys`]), and
    /// those of the files `fresh`, analysed again; `olds` holds the
    /// targets of those, from before. What [`Workspace::relink_all`]
    /// does, for the links a change of names could change.
    fn relink_touched(
        &mut self,
        mut olds: HashMap<String, Vec<Target>>,
        fresh: &[String],
        touched: BTreeSet<String>,
        changed: &mut Changed,
    ) {
        let pages_before = std::mem::take(&mut self.pages);
        let sources_before = std::mem::take(&mut self.sources);
        let dirs_before = std::mem::take(&mut self.dirs);
        self.tables();
        let mut keys = touched;
        changed_keys(
            &sources_before,
            &|key| self.sources.get(key),
            self.sources.keys(),
            &mut keys,
        );
        changed_keys(
            &dirs_before,
            &|key| self.dirs.get(key),
            self.dirs.keys(),
            &mut keys,
        );
        let mut moved_pages = Vec::new();
        for (name, page) in &self.pages {
            if pages_before.get(name).is_some_and(|before| before != page) {
                changed.files.insert(name.clone());
                moved_pages.push(name.clone());
            }
        }
        for removed in &changed.removed {
            if let Some(links) = self.incoming.get(removed) {
                changed
                    .links_changed
                    .extend(links.iter().map(|(from, _)| from.clone()));
            }
        }
        let mut again: BTreeSet<String> = fresh.iter().cloned().collect();
        for key in &keys {
            if let Some(files) = self.by_key.get(key) {
                again.extend(files.iter().cloned());
            }
        }
        for name in again {
            let Some(entry) = self.files.get(&name) else {
                continue;
            };
            let old = olds.remove(&name).unwrap_or_else(|| entry.targets.clone());
            if self.relink(&name, &old, changed) && !changed.files.contains(&name) {
                changed.links_changed.insert(name);
            }
        }
        // The links to a page that moved point at it under its new name.
        for name in moved_pages {
            if let Some(links) = self.incoming.get(&name) {
                changed
                    .links_changed
                    .extend(links.iter().map(|(from, _)| from.clone()));
            }
        }
        changed
            .links_changed
            .retain(|name| self.files.contains_key(name));
    }

    /// The tables of names: each source's page, the directories, and each
    /// directory's index or README page.
    fn tables(&mut self) {
        let mut by_page: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for name in self.files.keys() {
            by_page.entry(page_path(name)).or_default().push(name);
        }
        let mut pages = BTreeMap::new();
        let mut renamed = BTreeMap::new();
        for (page, sharing) in by_page {
            let keeps = sharing
                .iter()
                .copied()
                .min_by(|a, b| {
                    self.files[*b]
                        .document
                        .cmp(&self.files[*a].document)
                        .then_with(|| a.cmp(b))
                })
                .unwrap_or(sharing[0]);
            for name in sharing {
                if name == keeps {
                    pages.insert(name.to_owned(), page.clone());
                } else {
                    let moved = format!("{name}.html");
                    renamed.insert(name.to_owned(), moved.clone());
                    pages.insert(name.to_owned(), moved);
                }
            }
        }
        self.sources = pages
            .iter()
            .map(|(name, page)| (page.clone(), name.clone()))
            .collect();
        let mut dirs: BTreeMap<String, Option<String>> = BTreeMap::new();
        dirs.insert(String::new(), None);
        for name in self.files.keys().chain(&self.assets) {
            let mut at = name.as_str();
            while let Some((dir, _)) = at.rsplit_once('/') {
                if dirs.insert(dir.to_owned(), None).is_some() {
                    break;
                }
                at = dir;
            }
        }
        for (dir, page) in &mut dirs {
            let prefix = if dir.is_empty() {
                String::new()
            } else {
                format!("{dir}/")
            };
            *page = self.sources.get(&format!("{prefix}index.html")).cloned();
            if page.is_some() {
                continue;
            }
            // A README, a document first, then the first by name.
            *page = self
                .files
                .range(prefix.clone()..)
                .take_while(|(name, _)| name.starts_with(&prefix))
                .filter(|(name, _)| {
                    let file = &name[prefix.len()..];
                    !file.contains('/')
                        && file
                            .split_once('.')
                            .map_or(file, |(stem, _)| stem)
                            .eq_ignore_ascii_case("readme")
                })
                .min_by(|(a, x), (b, y)| y.document.cmp(&x.document).then_with(|| a.cmp(b)))
                .map(|(name, _)| name.clone());
        }
        self.pages = pages;
        self.renamed = renamed;
        self.dirs = dirs;
    }

    /// Where each link of `analysis` points.
    fn link_targets(&self, analysis: &FileAnalysis) -> Resolved {
        let org = analysis.dialect.split('@').next() == Some("org");
        let mut keys = Vec::new();
        let targets = analysis
            .links
            .iter()
            .map(|link| self.resolve_keyed(&analysis.name, org, &link.destination, &mut keys))
            .collect();
        keys.sort_unstable();
        keys.dedup();
        (targets, keys)
    }

    /// Remove the page or asset `name`.
    pub fn remove(&mut self, name: &str) -> Changed {
        self.change_all(Vec::new(), Vec::new(), vec![name.to_owned()], None)
    }

    /// Add the asset `name`: a file that is not a page, such as an image.
    /// A name that was a page becomes an asset.
    pub fn add_asset(&mut self, name: &str) -> Changed {
        if self.assets.contains(name) {
            return Changed::default();
        }
        self.change_all(Vec::new(), vec![name.to_owned()], Vec::new(), None)
    }

    /// Leave the file or directory `path` out: a link to it, or into it,
    /// is [`Target::Excluded`], not [`Target::Missing`]. Files and
    /// directories whose names start with `.` are left out without being
    /// named.
    pub fn exclude(&mut self, path: &str) -> Changed {
        let path = path.trim_matches('/');
        if path.is_empty() || !self.excluded.insert(path.to_owned()) {
            return Changed::default();
        }
        let mut changed = Changed::default();
        self.relink_all(HashMap::new(), &mut changed);
        self.after(&mut changed);
        changed
    }

    /// Whether `path` is left out: hidden, or excluded or under an
    /// excluded directory.
    fn is_excluded(&self, path: &str) -> bool {
        // A repository's dot-files are read when it tracks them.
        if self.tracked.is_none()
            && path
                .split('/')
                .any(|part| part != "." && part != ".." && crate::walk::hidden(part))
        {
            return true;
        }
        let mut at = path;
        loop {
            if self.excluded.contains(at) {
                return true;
            }
            match at.rsplit_once('/') {
                Some((dir, _)) => at = dir,
                None => return false,
            }
        }
    }

    /// The analysis of page `name`.
    #[must_use]
    pub fn file(&self, name: &str) -> Option<&FileAnalysis> {
        self.files.get(name).map(|entry| entry.analysis.as_ref())
    }

    /// Every page's analysis, by name.
    pub fn files(&self) -> impl Iterator<Item = &FileAnalysis> {
        self.files.values().map(|entry| entry.analysis.as_ref())
    }

    /// Every class the author gave a node of any page (see
    /// [`FileAnalysis::classes`]), sorted, each with how many pages use it.
    #[must_use]
    pub fn classes(&self) -> BTreeMap<&str, usize> {
        let mut classes = BTreeMap::new();
        for file in self.files() {
            for class in &file.classes {
                *classes.entry(class.as_str()).or_insert(0) += 1;
            }
        }
        classes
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
        let dir = dir.trim_matches('/');
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        let mut found: Vec<&str> = self
            .files
            .range(prefix.clone()..)
            .map(|(name, _)| name.as_str())
            .take_while(|name| name.starts_with(&prefix))
            .chain(
                self.assets
                    .range(prefix.clone()..)
                    .map(String::as_str)
                    .take_while(|name| name.starts_with(&prefix)),
            )
            .collect();
        found.sort_unstable();
        found
    }

    /// The path, relative to the site root, of the page that `name`
    /// writes: `a.html` for `a.md`, or `a.json.html` when another source
    /// takes `a.html`.
    #[must_use]
    pub fn page_of(&self, name: &str) -> Option<&str> {
        self.pages.get(name).map(String::as_str)
    }

    /// The pages whose output path is not [`liminal_dialect::html::page_path`]
    /// of their name, by source name, as `lim build` renders links to
    /// them.
    #[must_use]
    pub fn renamed_pages(&self) -> &BTreeMap<String, String> {
        &self.renamed
    }

    /// Where `destination`, written in file `from`, points.
    #[must_use]
    pub fn resolve(&self, from: &str, destination: &str) -> Target {
        let dialect = self
            .file(from)
            .map(|file| file.dialect)
            .or_else(|| self.dialect_for(from).map(Dialect::id));
        let org = dialect.and_then(|id| id.split('@').next()) == Some("org");
        self.resolve_in(from, org, destination)
    }

    /// Where `destination`, written in file `from` (an Org file if `org`),
    /// points.
    pub(crate) fn resolve_in(&self, from: &str, org: bool, destination: &str) -> Target {
        self.resolve_keyed(from, org, destination, &mut Vec::new())
    }

    /// As [`Workspace::resolve_in`], adding to `keys` each name looked up
    /// in the tables of names.
    fn resolve_keyed(
        &self,
        from: &str,
        org: bool,
        destination: &str,
        keys: &mut Vec<String>,
    ) -> Target {
        if org && is_org_search(destination) {
            return Target::OrgSearch;
        }
        if let Some(path) = strip_line_suffix(destination)
            && !has_scheme(path)
            && !path.starts_with("//")
            && let Local::File(name) = local_target(&self.root, from, path)
            && let Some(Target::File { name, .. }) = {
                keys.push(name.clone());
                self.file_target(name)
            }
        {
            return Target::File {
                name,
                via: Via::LineSuffix,
            };
        }
        match local_target(&self.root, from, destination) {
            Local::Elsewhere => {
                if destination.starts_with('#') {
                    Target::SamePage
                } else if has_scheme(destination) || destination.starts_with("//") {
                    Target::External
                } else {
                    Target::Empty
                }
            }
            Local::Root => {
                keys.push(String::new());
                self.directory_target("")
            }
            Local::File(name) => {
                keys.push(name.clone());
                if let Some(target) = self.linked(&name) {
                    keys.push(target.to_owned());
                }
                self.file_target(name.clone()).unwrap_or_else(|| {
                    if self.is_excluded(&name) {
                        Target::Excluded { path: name }
                    } else {
                        Target::Missing {
                            path: name,
                            directory: false,
                        }
                    }
                })
            }
            // The path as written, escapes and all, from the root.
            Local::Unreadable => {
                let written = &destination[..path_end(destination)];
                match resolve_path(&self.root, from, written) {
                    Local::Beyond => Target::Beyond,
                    Local::File(path) => Target::Missing {
                        path,
                        directory: false,
                    },
                    _ => Target::Missing {
                        path: written.to_owned(),
                        directory: false,
                    },
                }
            }
            Local::Beyond => Target::Beyond,
        }
    }

    /// The file a root-relative path names: by its source name, by its
    /// page, or as a directory with an index or README page. `None` if it
    /// names nothing.
    fn file_target(&self, name: String) -> Option<Target> {
        if let Some(found) = self.read_target(&name) {
            return Some(found);
        }
        let tracked = self.tracked.as_ref()?;
        // A symbolic link leads where it leads, which has no link on the
        // way, so it is followed once and never to another link.
        if let Some(target) = tracked.links.get(&name)
            && let Some(found) = self.read_target(target)
            && !matches!(found, Target::Tracked { .. })
        {
            return Some(found);
        }
        // A path in a submodule is another repository's.
        let in_module = name
            .match_indices('/')
            .any(|(at, _)| tracked.modules.contains(&name[..at]));
        (in_module || tracked.others.contains(&name) || tracked.links.contains_key(&name))
            .then_some(Target::Tracked { path: name })
    }

    /// What a link to `name` points at among what the workspace read: a
    /// file, a page a file writes, the site's index or a directory.
    fn read_target(&self, name: &str) -> Option<Target> {
        if self.contains(name) {
            return Some(Target::File {
                name: name.to_owned(),
                via: Via::Source,
            });
        }
        if let Some(source) = self.sources.get(name) {
            return Some(Target::File {
                name: source.clone(),
                via: Via::Page,
            });
        }
        if name == "index.html" {
            return Some(Target::SiteIndex);
        }
        if self.dirs.contains_key(name) {
            return Some(self.directory_target(name));
        }
        None
    }

    /// Where the tracked symbolic link `name` leads, if it is one that
    /// leads inside the root.
    fn linked(&self, name: &str) -> Option<&str> {
        self.tracked.as_ref()?.links.get(name).map(String::as_str)
    }

    /// What a link to the directory `dir` points at: its index or README
    /// page, or the site's index for the root.
    fn directory_target(&self, dir: &str) -> Target {
        match self.dirs.get(dir).cloned().flatten() {
            Some(name) => Target::File {
                name,
                via: Via::Directory,
            },
            None if dir.is_empty() => Target::SiteIndex,
            // A repository shows a list of the directory's files.
            None if self.tracked.is_some() => Target::Tracked {
                path: dir.to_owned(),
            },
            None => Target::Missing {
                path: dir.to_owned(),
                directory: true,
            },
        }
    }

    /// Where link `link` of file `from` points.
    #[must_use]
    pub fn target(&self, from: &str, link: usize) -> Option<&Target> {
        self.files.get(from)?.targets.get(link)
    }

    /// How problems name the file `name`.
    fn display(&self, name: &str) -> Utf8PathBuf {
        match &self.options.root {
            Some(root) => crate::config::under(root, name),
            None => Utf8PathBuf::from(name),
        }
    }

    /// The problems, at file `name` (`display` for messages), of the
    /// functions the files of each program that holds it share.
    fn program_problems(&self, name: &str, display: &Utf8Path) -> Vec<Problem> {
        let mut found: Vec<Problem> = Vec::new();
        for sources in &self.options.programs {
            if !sources.iter().any(|source| source == name) {
                continue;
            }
            let parts: Vec<crate::interop::Part<'_>> = sources
                .iter()
                .filter_map(|source| self.file(source))
                .filter_map(|file| {
                    let code = file.code.as_ref()?;
                    Some(code_part(file, code, &self.display(&file.name)))
                })
                .collect();
            for problem in crate::interop::check(&parts) {
                if problem.file.as_deref() == Some(display) && !found.contains(&problem) {
                    found.push(problem);
                }
            }
        }
        found
    }

    /// The page `name` writes, for messages.
    fn page_name(&self, name: &str) -> String {
        self.pages
            .get(name)
            .cloned()
            .unwrap_or_else(|| page_path(name))
    }

    /// The problems of file `name`: its own (see
    /// [`FileAnalysis::problems`]), each id it gives twice, and each of
    /// its links that points at nothing, out of the root, or at a fragment
    /// the target page does not have. In source order.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn problems(&self, name: &str) -> Vec<Problem> {
        let Some(entry) = self.files.get(name) else {
            return Vec::new();
        };
        let file = &entry.analysis;
        let display = self.display(name);
        let lines = &file.lines;
        let mut found: Vec<Problem> = file
            .problems
            .iter()
            .map(|problem| {
                let mut problem = problem.clone();
                if self.options.root.is_some() {
                    problem.file = Some(display.clone());
                }
                problem
            })
            .collect();
        let page = self.page_name(name);
        let mut fragments = Vec::new();
        for (link, target) in file.links.iter().zip(&entry.targets) {
            if self.link_ignored(&link.destination) {
                continue;
            }
            let at = |code: Code, says: String| {
                Problem::new(code, says)
                    .in_file(&display)
                    .at(link.range.clone(), lines)
            };
            let destination = &link.destination;
            let checked = match target {
                Target::Missing {
                    path,
                    directory: false,
                } if self.unread_on_disk(path) => None,
                // On disk, but not in the repository where it is published.
                Target::Missing {
                    path,
                    directory: false,
                } if self.is_repository() && self.on_disk(path).is_some() => {
                    found.push(
                        at(
                            Code::BrokenLink,
                            format!("link to a path git does not track: {destination}"),
                        )
                        .with_help(format!(
                            "add {path} to the repository with git add, or the link is broken \
                             where the repository is published"
                        )),
                    );
                    None
                }
                Target::Missing { path, directory } => {
                    let problem = at(
                        Code::BrokenLink,
                        format!("broken local link to {destination}"),
                    );
                    found.push(if *directory {
                        problem.with_help(format!(
                            "{path} is a directory with no index or README page; link to a \
                             file in it"
                        ))
                    } else {
                        problem
                    });
                    None
                }
                Target::Excluded { .. } => {
                    found.push(
                        at(
                            Code::BrokenLink,
                            format!("link to a file left out of the build: {destination}"),
                        )
                        .with_severity(Severity::Warning)
                        .with_help(
                            "files and directories whose names start with a dot, and those \
                             excluded, are not built; link to a file that is, or stop leaving \
                             it out",
                        ),
                    );
                    None
                }
                Target::Beyond => {
                    found.push(at(
                        Code::LinkOutsideRoot,
                        format!("local link leaves the directory being built: {destination}"),
                    ));
                    None
                }
                Target::OrgSearch => {
                    found.push(at(
                        Code::OrgSearchLink,
                        format!(
                            "Org heading and search links are not resolved; left as written: \
                             {}",
                            // Decoded to read, but with any control
                            // character escaped, so `%1b` cannot reach a
                            // terminal as an escape.
                            shown_id(
                                &percent_decode(destination).unwrap_or_else(|| destination.clone())
                            )
                        ),
                    ));
                    None
                }
                Target::SamePage => Some(name),
                Target::File { name: target, .. } => {
                    self.files.contains_key(target).then_some(target.as_str())
                }
                Target::SiteIndex | Target::Tracked { .. } | Target::External | Target::Empty => {
                    None
                }
            };
            if let Some(target) = checked
                && let Some(fragment) = link.fragment.as_deref().filter(|f| !needs_no_match(f))
                && let Some(page) = self.files.get(target)
                && !page.analysis.has_fragment(fragment)
            {
                let problem = at(
                    Code::MissingFragment,
                    format!(
                        "link fragment #{} matches nothing in {target}",
                        shown_id(fragment)
                    ),
                );
                fragments.push(if let Some(near) = page.analysis.near_fragment(fragment) {
                    problem.with_help(format!(
                        "did you mean #{}? A fragment must match an id exactly, case and all",
                        shown_id(&near.id)
                    ))
                } else if page.analysis.writes_unread_id(fragment) {
                    problem.with_help(format!(
                        "{target} writes {{#{}}}, which only the Markdown superset reads; set \
                         markdown = \"gfmx\" under [build] in Liminal.toml",
                        shown_id(fragment)
                    ))
                } else {
                    problem.with_help(ids_to_link(target, &page.analysis.anchors))
                });
            }
        }
        for (range, id) in &file.duplicate_ids {
            let says = format!(
                "id #{} is given to more than one element of {page}",
                shown_id(id)
            );
            found.push(
                Problem::new(Code::DuplicateId, says)
                    .in_file(&display)
                    .at(range.clone(), lines),
            );
        }
        found.append(&mut fragments);
        if !self.options.classes.is_empty() {
            found.extend(class_problems(file, &display, &self.options.classes));
        }
        found.extend(self.program_problems(name, &display));
        found.extend(self.cite_problems(file, &display));
        // As `lim build` lists them: by where each starts, and at one
        // place, the file's own, then links', ids', and fragments'.
        found.sort_by_key(|problem| problem.span.as_ref().map(|span| span.range.start));
        found
    }

    /// The problems of every file, by file name, then problems in no one
    /// file (see [`Workspace::site_problems`]).
    #[must_use]
    pub fn all_problems(&self) -> Vec<Problem> {
        let mut found: Vec<Problem> = self
            .files
            .keys()
            .flat_map(|name| self.problems(name))
            .collect();
        found.extend(self.site_problems());
        found
    }

    /// The problems in no one file: receipts no page asks for.
    #[must_use]
    pub fn site_problems(&self) -> Vec<Problem> {
        let mut found = Vec::new();
        if let Some(receipts) = &self.options.receipts {
            let asked: BTreeSet<&str> = self
                .files
                .values()
                .flat_map(|entry| entry.analysis.requests.iter().map(String::as_str))
                .collect();
            let unasked = receipts
                .iter()
                .filter(|receipt| !asked.contains(receipt.request.as_str()))
                .count();
            if unasked > 0 {
                let mut problem = Problem::new(
                    Code::UnusedReceipt,
                    format!("receipts for work no page asks for: {unasked}"),
                );
                if let Some(root) = &self.options.root {
                    problem = problem.in_file(root);
                }
                found.push(problem);
            }
        }
        found
    }

    /// Every link in the workspace that points at file `name`, or, with
    /// `anchor`, at that id of it (its fragment, or the fragment's
    /// percent-decoding, is the id). In file and source order.
    #[must_use]
    pub fn references(&self, name: &str, anchor: Option<&str>) -> Vec<Reference> {
        let mut found = Vec::new();
        let mut push = |file: &str, link: usize| {
            if let Some(entry) = self.files.get(file)
                && let Some(found_link) = entry.analysis.links.get(link)
                && anchor.is_none_or(|id| {
                    found_link
                        .fragment
                        .as_deref()
                        .is_some_and(|fragment| fragment_names(fragment, id))
                })
            {
                found.push(Reference {
                    file: file.to_owned(),
                    link,
                    range: found_link.range.clone(),
                });
            }
        };
        if let Some(links) = self.incoming.get(name) {
            for (from, at) in links {
                push(from, *at as usize);
            }
        }
        if anchor.is_some()
            && let Some(entry) = self.files.get(name)
        {
            for (at, target) in entry.targets.iter().enumerate() {
                if *target == Target::SamePage {
                    push(name, at);
                }
            }
        }
        found.sort_by(|a, b| {
            (&a.file, a.range.start, a.link).cmp(&(&b.file, b.range.start, b.link))
        });
        found.dedup();
        found
    }

    /// The files with a link to file `name`, other than itself, sorted.
    #[must_use]
    pub fn backlinks(&self, name: &str) -> Vec<&str> {
        let mut found: Vec<&str> = self
            .incoming
            .get(name)
            .into_iter()
            .flatten()
            .map(|(from, _)| from.as_str())
            .filter(|from| *from != name)
            .collect();
        found.sort_unstable();
        found.dedup();
        found
    }

    /// The work the bibliographies give under `key`.
    #[must_use]
    pub fn work(&self, key: &str) -> Option<Work<'_>> {
        let (key, (file, index)) = self.works.get_key_value(key)?;
        let item = self.files.get(file)?.analysis.works.get(*index)?;
        Some(Work { key, file, item })
    }

    /// Every work the bibliographies give, by key.
    pub fn works(&self) -> impl Iterator<Item = Work<'_>> {
        self.works.keys().filter_map(|key| self.work(key))
    }

    /// The key of the work written at byte `offset` of file `name`, if it
    /// is a bibliography.
    #[must_use]
    pub fn work_at(&self, name: &str, offset: usize) -> Option<&str> {
        let works = &self.files.get(name)?.analysis.works;
        // The works are in source order, and none holds another.
        let after = works.partition_point(|work| work.range.start <= offset);
        let work = works.get(after.checked_sub(1)?)?;
        work.range.contains(&offset).then_some(work.key.as_str())
    }

    /// Every cite of the work `key`, at its key, file by file.
    #[must_use]
    pub fn citations(&self, key: &str) -> Vec<Location> {
        self.files
            .iter()
            .flat_map(|(name, entry)| {
                entry
                    .analysis
                    .cites
                    .iter()
                    .filter(move |cite| cite.key == key)
                    .map(move |cite| Location {
                        file: name.clone(),
                        range: cite.key_range.clone(),
                    })
            })
            .collect()
    }

    /// Where what is at byte `offset` of file `name` is defined: a link's
    /// target file (at its anchor, for a fragment), a footnote
    /// reference's definition, a reference link's definition, or a cited
    /// work's record.
    #[must_use]
    pub fn definition(&self, name: &str, offset: usize) -> Option<Location> {
        let entry = self.files.get(name)?;
        let file = &entry.analysis;
        if let Some(code) = &file.code
            && let Some((symbol, _)) = code.symbol_at(offset)
        {
            let symbol = &code.symbols[symbol];
            // A function from elsewhere is defined where a part exports
            // it, or else described where an interface file does.
            if matches!(symbol.kind, CodeKind::Import | CodeKind::Interface)
                && let Some(found) = self.shared_definition(&symbol.name, name)
            {
                return Some(found);
            }
            return Some(Location {
                file: name.to_owned(),
                range: symbol.range.clone(),
            });
        }
        for item in file.at(offset) {
            match item {
                Item::Link(at) => {
                    let link = &file.links[at];
                    let target = match &entry.targets[at] {
                        Target::File { name, .. } => name.as_str(),
                        Target::SamePage => name,
                        _ => return None,
                    };
                    let range = self
                        .file(target)
                        .zip(link.fragment.as_deref())
                        .and_then(|(target, fragment)| target.anchor_for(fragment))
                        .map_or(0..0, |anchor| anchor.range.clone());
                    return Some(Location {
                        file: target.to_owned(),
                        range,
                    });
                }
                Item::Cite(at) => {
                    let work = self.work(&file.cites[at].key)?;
                    return Some(Location {
                        file: work.file.to_owned(),
                        range: work.item.range.clone(),
                    });
                }
                Item::FootnoteReference(at) => {
                    let label = &file.footnote_references[at].label;
                    return file
                        .footnotes
                        .iter()
                        .find(|footnote| &footnote.label == label)
                        .map(|footnote| Location {
                            file: name.to_owned(),
                            range: footnote.range.clone(),
                        });
                }
                _ => {}
            }
        }
        None
    }

    /// Where the function `symbol` that a file other than `from` shares is
    /// defined: exported by a file of code, or else described by an
    /// interface file.
    fn shared_definition(&self, symbol: &str, from: &str) -> Option<Location> {
        let mut described = None;
        for file in self.files() {
            let Some(code) = &file.code else {
                continue;
            };
            for found in code.symbols.iter().filter(|s| s.name == symbol) {
                let at = || Location {
                    file: file.name.clone(),
                    range: found.range.clone(),
                };
                match found.kind {
                    CodeKind::Exported | CodeKind::Entry => return Some(at()),
                    CodeKind::Interface if file.name != from && described.is_none() => {
                        described = Some(at());
                    }
                    _ => {}
                }
            }
        }
        described
    }

    /// Every place the name of code written at `offset` in file `name` is
    /// defined (if `declare`) and used: in that file for a name of its
    /// own, and in every file of code for a function parts of a program
    /// share. `None` if no name of code is written there.
    #[must_use]
    pub fn code_references(
        &self,
        name: &str,
        offset: usize,
        declare: bool,
    ) -> Option<Vec<Location>> {
        let code = self.file(name)?.code.as_ref()?;
        let (symbol, _) = code.symbol_at(offset)?;
        let wanted = &code.symbols[symbol];
        let mut found = Vec::new();
        let mut add = |file: &str, range: &Range<usize>| {
            found.push(Location {
                file: file.to_owned(),
                range: range.clone(),
            });
        };
        if wanted.kind.is_shared() {
            for file in self.files() {
                let Some(code) = &file.code else {
                    continue;
                };
                for (index, other) in code.symbols.iter().enumerate() {
                    if !other.kind.is_shared() || other.name != wanted.name {
                        continue;
                    }
                    if declare {
                        add(&file.name, &other.range);
                    }
                    for range in code.uses_of(index) {
                        add(&file.name, range);
                    }
                }
            }
        } else {
            if declare {
                add(name, &wanted.range);
            }
            for range in code.uses_of(symbol) {
                add(name, range);
            }
        }
        Some(found)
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
        self.file(name).map_or_else(Vec::new, |file| {
            file.footnotes
                .iter()
                .map(|footnote| footnote.label.as_str())
                .collect()
        })
    }

    /// Every page and asset other than `from`, with the path a link in
    /// `from` writes to it, sorted by path.
    #[must_use]
    pub fn path_completions(&self, from: &str) -> Vec<PathCompletion> {
        let mut found: Vec<PathCompletion> = self
            .files
            .iter()
            .filter(|(name, _)| name.as_str() != from)
            .map(|(name, entry)| PathCompletion {
                path: relative_path(from, name),
                name: name.clone(),
                page: true,
                title: entry.analysis.title.clone(),
            })
            .chain(
                self.assets
                    .iter()
                    .filter(|name| name.as_str() != from)
                    .map(|name| PathCompletion {
                        path: relative_path(from, name),
                        name: name.clone(),
                        page: false,
                        title: None,
                    }),
            )
            .collect();
        found.sort();
        found
    }

    /// The title and first paragraph of page `name`, for a hover over a
    /// link to it.
    #[must_use]
    pub fn summary(&self, name: &str) -> Option<Summary> {
        let file = self.file(name)?;
        Some(Summary {
            title: file.title.clone().unwrap_or_else(|| name.to_owned()),
            first_paragraph: file.summary.clone(),
        })
    }

    /// The resolved graph of page `name`: the one kept, or else made again
    /// from its text.
    #[must_use]
    pub fn graph(&self, name: &str) -> Option<Arc<DerivedGraph>> {
        let file = self.file(name)?;
        if let Some(graph) = &file.graph {
            return Some(Arc::clone(graph));
        }
        let dialect = self.registry.by_id(file.dialect)?;
        resolve_file(
            &self.registry,
            name,
            &file.text,
            file.hash,
            dialect,
            self.options.receipts.as_deref(),
            false,
            &file.lines,
            &mut Vec::new(),
            &mut Vec::new(),
        )
        .map(Arc::new)
    }
}

/// `key` as a citation writes it: `@knuth84`, or `@{Knuth and Plass}`.
fn shown_key(key: &str) -> String {
    format!("@{}", liminal_prose::cite::named(key))
}

/// Help for a `#fragment` that matches nothing in `target`: the ids a
/// link could name there, its headings', those written and those its
/// dialect gives (a BibTeX entry's key), each once, the first few. A
/// footnote's are not among them.
fn ids_to_link(target: &str, anchors: &[Anchor]) -> String {
    const SHOWN: usize = 5;
    let mut seen = HashSet::new();
    let ids: Vec<String> = anchors
        .iter()
        .filter(|anchor| {
            matches!(
                anchor.kind,
                AnchorKind::Slug | AnchorKind::Explicit | AnchorKind::Html | AnchorKind::Other
            ) && seen.insert(anchor.id.as_str())
        })
        .map(|anchor| format!("#{}", shown_id(&anchor.id)))
        .collect();
    let listed = match ids.as_slice() {
        [] => return format!("{target} has no ids to link to; link to the page itself"),
        [one] => one.clone(),
        [first @ .., last] if ids.len() <= SHOWN => format!("{} and {last}", first.join(", ")),
        _ => format!("{} and {} more", ids[..SHOWN].join(", "), ids.len() - SHOWN),
    };
    format!("link to an id {target} has: {listed}")
}

/// What the file of code `file` shares with the other parts of a program:
/// the functions it exports, those it imports, and those its interface
/// describes. `display` names it in messages.
fn code_part<'a>(
    file: &FileAnalysis,
    code: &'a crate::Code,
    display: &Utf8Path,
) -> crate::interop::Part<'a> {
    let mut part = crate::interop::Part::default();
    for symbol in &code.symbols {
        let Some(sig) = &symbol.sig else {
            continue;
        };
        let at = file.lines.line_col(symbol.range.start, Encoding::Utf32);
        let shared = crate::interop::Shared {
            name: &symbol.name,
            sig,
            place: crate::interop::Place {
                file: display.to_string(),
                line: at.line + 1,
                column: at.column + 1,
                byte: symbol.range.start,
            },
        };
        match symbol.kind {
            CodeKind::Exported => part.defines.push(shared),
            CodeKind::Interface => part.describes.push(shared),
            CodeKind::Import => part.imports.push(shared),
            _ => {}
        }
    }
    part
}
