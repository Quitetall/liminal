//! What the server holds: a [`Folder`] for each workspace root, with its
//! workspace, and the open [`Document`]s.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use camino::Utf8PathBuf;
use liminal_dialect::{Problem, Registry};
use liminal_workspace::config::{self, Settings};
use liminal_workspace::{Changed, Markdown, Workspace, WorkspaceOptions};
use lsp_types::{Diagnostic, Uri};

use crate::convert;
use crate::walk::{self, Found, Read, Unread};

/// A buffer the client has open: its text stands in for the file's.
#[derive(Debug)]
pub(crate) struct Document {
    /// The URI as the client gave it.
    pub(crate) uri: Uri,
    /// The client's version of the text.
    pub(crate) version: i32,
    /// The text.
    pub(crate) text: String,
    /// Whether the text changed since the workspace last read it.
    pub(crate) pending: bool,
}

/// A workspace root and what is known of the files under it.
pub(crate) struct Folder {
    /// The root, absolute, as the client spells it.
    pub(crate) root: PathBuf,
    /// The root with symbolic links resolved, if that differs.
    pub(crate) canonical: Option<PathBuf>,
    /// The root with symbolic links resolved.
    pub(crate) real_root: PathBuf,
    /// Every file under the root.
    pub(crate) workspace: Workspace,
    /// Whether only the root's own files are read, not its directories': a
    /// folder made for a file opened outside every root.
    pub(crate) shallow: bool,
    /// Whether the files are still being read for the first time.
    pub(crate) loading: bool,
    /// Which load the folder waits for: a load that ends after another
    /// started is dropped.
    pub(crate) generation: u64,
    /// Pages that could not be read as text, with their problems.
    pub(crate) unread: Unread,
    /// Files changed on disk while loading, to read again once loaded.
    pub(crate) dirty: BTreeSet<String>,
    /// The diagnostics last published for each file.
    pub(crate) published: HashMap<String, Vec<Diagnostic>>,
}

impl std::fmt::Debug for Folder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Folder")
            .field("root", &self.root)
            .field("loading", &self.loading)
            .finish_non_exhaustive()
    }
}

/// The options of a workspace rooted at `root`.
pub(crate) fn options(root: &Path) -> WorkspaceOptions {
    WorkspaceOptions {
        root: Utf8PathBuf::from_path_buf(root.to_owned()).ok(),
        ..WorkspaceOptions::default()
    }
}

/// Where the root of a folder is, as [`discover`] finds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Discovered {
    /// The root: the directory of a trusted `Liminal.toml`, or else the
    /// folder itself.
    pub(crate) root: PathBuf,
    /// Whether a trusted `Liminal.toml` marks the root.
    pub(crate) marked: bool,
    /// Why a `Liminal.toml` found was refused, to tell the user.
    pub(crate) refused: Option<String>,
}

/// The root for the folder `dir`: the nearest directory at or above it
/// holding a `Liminal.toml`, looked for as `lim build` looks: not in the
/// user's home directory or above it, nor across a file system boundary,
/// and a symbolic link is none. The file found must pass `lim build`'s
/// checks of who may have written it (`config::find`, which fails closed);
/// a refused one marks nothing, and the root is the folder itself.
///
/// To be replaced by a shared search in `liminal-workspace` that starts
/// from a given directory, when there is one: `config::find` searches only
/// from the current directory.
pub(crate) fn discover(dir: &Path) -> Discovered {
    let unmarked = |refused: Option<String>| Discovered {
        root: dir.to_owned(),
        marked: false,
        refused,
    };
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .and_then(|home| fs::canonicalize(home).ok());
    let Ok(start) = fs::canonicalize(dir) else {
        return unmarked(None);
    };
    let device = device_of(&start);
    for (levels, at) in start.ancestors().enumerate() {
        let stop = levels > 0
            && (home.as_deref() == Some(at) || device.is_some() && device != device_of(at));
        if stop {
            break;
        }
        let file = at.join(config::FILE);
        if !fs::symlink_metadata(&file).is_ok_and(|meta| meta.is_file()) {
            continue;
        }
        let checked = match camino::Utf8Path::from_path(at) {
            Some(utf8) => config::find(Settings::Find(Some(utf8)))
                .map(|_| ())
                .map_err(|error| format!("{error:#}")),
            None => Err("its path is not UTF-8".to_owned()),
        };
        if let Err(error) = checked {
            return unmarked(Some(format!(
                "{} is not used: {error}. Files are read from {} alone.",
                file.display(),
                dir.display()
            )));
        }
        // The folder as the client spells it, `levels` up, if that is the
        // directory checked; else the checked directory itself.
        let root = dir
            .ancestors()
            .nth(levels)
            .filter(|lexical| fs::canonicalize(lexical).is_ok_and(|real| real == at))
            .map_or_else(|| at.to_owned(), Path::to_owned);
        return Discovered {
            root,
            marked: true,
            refused: None,
        };
    }
    unmarked(None)
}

/// The device `dir` is on, where the system says.
fn device_of(dir: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        fs::metadata(dir).ok().map(|meta| meta.dev())
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        None
    }
}

/// The Markdown the `Liminal.toml` in `root` says to read `.md` files as,
/// read with `lim build`'s checks; GFM when there is none, or it cannot be
/// read or trusted.
pub(crate) fn markdown(root: &Path) -> Markdown {
    let Some(root) = camino::Utf8Path::from_path(root) else {
        return Markdown::Gfm;
    };
    match config::find(Settings::Find(Some(root))) {
        Ok((_, settings)) => settings.build.markdown.unwrap_or_default(),
        Err(error) => {
            crate::transport::log(format_args!("lim lsp: {root}/{}: {error:#}", config::FILE));
            Markdown::Gfm
        }
    }
}

/// A new workspace rooted at `root`, reading Markdown as `markdown`.
pub(crate) fn workspace(registry: Registry, root: &Path, markdown: Markdown) -> Workspace {
    let mut workspace = Workspace::new(registry, options(root));
    if markdown != Markdown::Gfm {
        workspace.read_as(Markdown::Gfm.dialect().id(), markdown.dialect());
    }
    workspace
}

/// What syncing files from disk changed.
#[derive(Debug, Default)]
pub(crate) struct Synced {
    /// What the workspace says changed.
    pub(crate) changed: Changed,
    /// Files whose problems changed outside the workspace: pages that are
    /// not UTF-8, or no longer.
    pub(crate) unread: BTreeSet<String>,
}

impl Folder {
    /// A folder for `root`, empty until loaded.
    pub(crate) fn new(root: PathBuf, registry: Registry, shallow: bool) -> Self {
        let real_root = fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
        let canonical = Some(real_root.clone()).filter(|c| *c != root);
        Self {
            real_root,
            workspace: workspace(registry, &root, markdown(&root)),
            root,
            canonical,
            shallow,
            loading: false,
            generation: 0,
            unread: Unread::new(),
            dirty: BTreeSet::new(),
            published: HashMap::new(),
        }
    }

    /// The name in the workspace of the file at `path`, if it is under the
    /// root (and, for a shallow folder, in the root itself).
    pub(crate) fn name_of(&self, path: &Path) -> Option<String> {
        let relative = path
            .strip_prefix(&self.root)
            .ok()
            .or_else(|| path.strip_prefix(self.canonical.as_ref()?).ok())?;
        let mut parts = Vec::new();
        for component in relative.components() {
            match component {
                Component::Normal(part) => parts.push(part.to_str()?),
                Component::CurDir => {}
                _ => return None,
            }
        }
        if parts.is_empty() || (self.shallow && parts.len() > 1) {
            return None;
        }
        Some(parts.join("/"))
    }

    /// The path of the file `name`.
    pub(crate) fn path_of(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    /// The URI of the file `name`, if it is a clean name (see
    /// [`walk::is_clean_name`]).
    pub(crate) fn uri_of(&self, name: &str) -> Option<Uri> {
        if !walk::is_clean_name(name) {
            return None;
        }
        convert::path_to_uri(&self.path_of(name))
    }

    /// Whether the file `name` is under the root on disk: a clean name
    /// whose path, as far as it exists, resolves to the resolved root
    /// joined with the name. A symbolic link anywhere on the way, the file
    /// itself included, makes it not.
    pub(crate) fn inside(&self, name: &str) -> bool {
        if !walk::is_clean_name(name) {
            return false;
        }
        let mut parts: Vec<&str> = name.split('/').collect();
        loop {
            // Joined part by part: a Windows verbatim path keeps a `/`.
            let path = parts
                .iter()
                .fold(self.root.clone(), |path, part| path.join(part));
            let expected = parts
                .iter()
                .fold(self.real_root.clone(), |path, part| path.join(part));
            match fs::canonicalize(&path) {
                Ok(real) => return real == expected,
                Err(_) => {
                    if parts.pop().is_none() {
                        return false;
                    }
                }
            }
        }
    }

    /// Read the file or directory `name` again from disk, unless `open`
    /// says a buffer stands in for it: a page is read again, an asset
    /// added, and what is gone removed.
    pub(crate) fn sync(&mut self, name: &str, open: &dyn Fn(&str) -> bool) -> Synced {
        let mut synced = Synced::default();
        if walk::ignored(name) || !walk::is_clean_name(name) {
            return synced;
        }
        let path = self.path_of(name);
        // A symbolic link, or a path through one, is as good as absent:
        // nothing outside the root is read.
        let meta = fs::symlink_metadata(&path)
            .ok()
            .filter(|_| self.inside(name));
        match meta {
            Some(meta) if meta.is_dir() => {
                if self.shallow {
                    return synced;
                }
                let walked = walk::walk(&path, self.workspace.registry(), false);
                let mut seen = BTreeSet::new();
                for found in walked.files {
                    let (under, page) = match found {
                        Found::Page(under) => (under, true),
                        Found::Asset(under) => (under, false),
                    };
                    let full = format!("{name}/{under}");
                    self.sync_file(&full, page, open, &mut synced);
                    seen.insert(full);
                }
                let gone: Vec<String> = self
                    .workspace
                    .files_under(name)
                    .into_iter()
                    .filter(|file| !seen.contains(*file))
                    .map(str::to_owned)
                    .collect();
                for file in gone {
                    self.forget(&file, open, &mut synced);
                }
            }
            Some(meta) if meta.is_file() => {
                let page =
                    meta.len() <= walk::MAX_PAGE && walk::is_page(self.workspace.registry(), name);
                self.sync_file(name, page, open, &mut synced);
            }
            _ => {
                let under: Vec<String> = self
                    .workspace
                    .files_under(name)
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                for file in under {
                    self.forget(&file, open, &mut synced);
                }
                self.forget(name, open, &mut synced);
            }
        }
        synced
    }

    fn sync_file(
        &mut self,
        name: &str,
        page: bool,
        open: &dyn Fn(&str) -> bool,
        synced: &mut Synced,
    ) {
        if open(name) {
            return;
        }
        if !page {
            if self.workspace.file(name).is_some() || !self.workspace.contains(name) {
                synced.changed.merge(self.workspace.add_asset(name));
            }
            if self.unread.remove(name).is_some() {
                synced.unread.insert(name.to_owned());
            }
            return;
        }
        match walk::read_page(&self.path_of(name), name) {
            Read::Text(text) => {
                synced.changed.merge(self.workspace.update(name, text));
                if self.unread.remove(name).is_some() {
                    synced.unread.insert(name.to_owned());
                }
            }
            Read::NotUtf8(problem) => {
                synced.changed.merge(self.workspace.add_asset(name));
                self.unread.insert(name.to_owned(), problem);
                synced.unread.insert(name.to_owned());
            }
            Read::Gone => self.forget(name, open, synced),
        }
    }

    fn forget(&mut self, name: &str, open: &dyn Fn(&str) -> bool, synced: &mut Synced) {
        if open(name) {
            return;
        }
        if self.workspace.contains(name) {
            synced.changed.merge(self.workspace.remove(name));
        }
        if self.unread.remove(name).is_some() {
            synced.unread.insert(name.to_owned());
        }
    }
}

/// What a load read.
pub(crate) struct Loaded {
    /// The folder's index.
    pub(crate) folder: usize,
    /// The folder's generation when the load started.
    pub(crate) generation: u64,
    /// Every file under the root.
    pub(crate) workspace: Workspace,
    /// Pages that are not UTF-8.
    pub(crate) unread: Unread,
    /// Whether the root has more files than were read.
    pub(crate) truncated: bool,
}

/// How far a load is.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Progress {
    /// Pages read.
    pub(crate) done: usize,
    /// Pages to read.
    pub(crate) total: usize,
}

/// Read every file under `root` into a new workspace, saying how far it is
/// with `progress` after each batch.
pub(crate) fn load(
    root: &Path,
    registry: Registry,
    shallow: bool,
    progress: &dyn Fn(Progress),
) -> (Workspace, Unread, bool) {
    let mut workspace = workspace(registry, root, markdown(root));
    let walked = walk::walk(root, workspace.registry(), shallow);
    for dir in &walked.skipped {
        let _ = workspace.exclude(dir);
    }
    let mut pages = Vec::new();
    // Assets first, while there are no pages whose links they could change.
    for found in walked.files {
        match found {
            Found::Page(name) => pages.push(name),
            Found::Asset(name) => {
                let _ = workspace.add_asset(&name);
            }
        }
    }
    let mut unread = Unread::new();
    let total = pages.len();
    progress(Progress { done: 0, total });
    // About ten batches, so the client hears how far it is, each large
    // enough that analysing in parallel pays.
    let batch = (total / 10).max(256);
    let mut done = 0;
    for names in pages.chunks(batch) {
        let mut texts: Vec<(String, Arc<str>)> = Vec::with_capacity(names.len());
        for name in names {
            match walk::read_page(&root.join(name), name) {
                Read::Text(text) => texts.push((name.clone(), text)),
                Read::NotUtf8(problem) => {
                    let _ = workspace.add_asset(name);
                    unread.insert(name.clone(), problem);
                }
                Read::Gone => {}
            }
        }
        let _ = workspace.load(texts);
        done += names.len();
        progress(Progress { done, total });
    }
    (workspace, unread, walked.truncated)
}

/// The problems of file `name` of `folder`: the workspace's, or the one
/// that says it could not be read.
pub(crate) fn problems(folder: &Folder, name: &str) -> Vec<Problem> {
    let mut problems = folder.workspace.problems(name);
    if let Some(problem) = folder.unread.get(name) {
        problems.push(problem.clone());
    }
    problems
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    fn registry() -> Registry {
        let mut registry = Registry::new();
        registry.register(&liminal_commonmark::Gfm);
        registry
    }

    #[test]
    fn nothing_is_read_through_a_symbolic_link_or_out_of_the_root() {
        let root_dir = liminal_scratch::ScratchDir::new("lsp-state-root").expect("root");
        let outside = liminal_scratch::ScratchDir::new("lsp-state-outside").expect("outside");
        let root: &Path = root_dir.as_ref();
        let out: &Path = outside.as_ref();
        fs::write(out.join("secret.md"), "# Secret\n").expect("write");
        fs::write(root.join("real.md"), "# Real\n").expect("write");
        fs::create_dir(root.join("sub")).expect("dir");
        fs::write(root.join("sub/page.md"), "# Page\n").expect("write");
        symlink(out.join("secret.md"), root.join("link.md")).expect("link");
        symlink(out, root.join("dir")).expect("link");
        let mut folder = Folder::new(root.to_owned(), registry(), false);
        let closed = |_: &str| false;
        for name in ["real.md", "sub/page.md"] {
            let _ = folder.sync(name, &closed);
            assert!(folder.workspace.file(name).is_some(), "{name}");
            assert!(folder.inside(name), "{name}");
        }
        for name in [
            "link.md",
            "dir/secret.md",
            "dir",
            "../secret.md",
            "sub/../real.md",
            "a\\b.md",
        ] {
            let _ = folder.sync(name, &closed);
            assert!(!folder.workspace.contains(name), "{name}");
            assert!(!folder.inside(name), "{name}");
        }
        // A name not yet on disk is inside when its nearest directory is.
        assert!(folder.inside("sub/new.md"));
        assert!(folder.inside("new/deeper.md"));
        assert!(!folder.inside("dir/new.md"));
        // A file that turns into a link is forgotten.
        fs::remove_file(root.join("real.md")).expect("remove");
        symlink(out.join("secret.md"), root.join("real.md")).expect("link");
        let _ = folder.sync("real.md", &closed);
        assert!(!folder.workspace.contains("real.md"));
    }

    #[test]
    fn the_root_is_the_nearest_trusted_marked_directory() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = liminal_scratch::ScratchDir::new("lsp-state-marked").expect("root");
        let root = fs::canonicalize(dir.as_std_path()).expect("canonical");
        fs::create_dir_all(root.join("site/notes/deep")).expect("dirs");
        fs::write(root.join("site/Liminal.toml"), "").expect("write");
        let found = discover(&root.join("site/notes/deep"));
        assert_eq!((found.root, found.marked), (root.join("site"), true));
        assert_eq!(discover(&root.join("site")).root, root.join("site"));
        // Opened through a symbolic link into the site: the root is the
        // site as checked, not the directory above the link.
        symlink(root.join("site/notes"), root.join("notes-link")).expect("link");
        let found = discover(&root.join("notes-link"));
        assert_eq!((found.root, found.marked), (root.join("site"), true));
        // A Liminal.toml that is a symbolic link marks nothing.
        fs::create_dir(root.join("other")).expect("dir");
        symlink(
            root.join("site/Liminal.toml"),
            root.join("other/Liminal.toml"),
        )
        .expect("link");
        let found = discover(&root.join("other"));
        assert_eq!(
            (found.root.clone(), found.marked),
            (root.join("other"), false)
        );
        // One that anyone may write is refused, and the folder is its own
        // root.
        let file = root.join("site/Liminal.toml");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o666)).expect("mode");
        let found = discover(&root.join("site/notes"));
        assert_eq!((found.root, found.marked), (root.join("site/notes"), false));
        assert!(
            found
                .refused
                .is_some_and(|why| why.contains("Liminal.toml"))
        );
        let found = discover(&root.join("site"));
        assert_eq!((found.root, found.marked), (root.join("site"), false));
        assert!(found.refused.is_some());
    }

    #[test]
    fn only_clean_names_have_uris() {
        let root_dir = liminal_scratch::ScratchDir::new("lsp-state-uri").expect("root");
        let folder = Folder::new(root_dir.as_std_path().to_owned(), registry(), false);
        assert!(folder.uri_of("a/b.md").is_some());
        for name in ["../a.md", "a/../b.md", "a\\b.md", "./a.md", "", "a//b.md"] {
            assert!(folder.uri_of(name).is_none(), "{name:?}");
        }
    }
}
