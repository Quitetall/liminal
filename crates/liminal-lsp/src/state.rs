//! What the server holds: a [`Folder`] for each workspace root, with its
//! files as `lim build` reads them, and the open [`Document`]s.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use camino::{Utf8Path, Utf8PathBuf};
use liminal_dialect::{Problem, Registry};
use liminal_workspace::config::{self, Config, Settings};
use liminal_workspace::{LoadOptions, Loaded};
use lsp_types::{Diagnostic, Uri};

use crate::convert;

/// The most files a root is read for. A root with more, such as a home
/// directory opened by mistake, is read only in part.
pub(crate) const MAX_FILES: usize = 50_000;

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
    /// The analysis of this buffer being made on another thread, if one
    /// is: its ticket.
    pub(crate) analysing: Option<u64>,
}

/// A workspace root and what is known of the files under it.
pub(crate) struct Folder {
    /// The root, absolute, as the client spells it.
    pub(crate) root: PathBuf,
    /// The root with symbolic links resolved, if that differs.
    pub(crate) canonical: Option<PathBuf>,
    /// The root with symbolic links resolved.
    pub(crate) real_root: PathBuf,
    /// Every file under the root, read as `lim build` reads it, with the
    /// settings of its `Liminal.toml`.
    pub(crate) loaded: Loaded,
    /// Whether only the root's own files are read, not its directories': a
    /// folder made for a file opened outside every root.
    pub(crate) shallow: bool,
    /// Whether the files are still being read for the first time.
    pub(crate) loading: bool,
    /// Which load the folder waits for: a load that ends after another
    /// started is dropped.
    pub(crate) generation: u64,
    /// Files changed on disk while loading, to read again once loaded.
    pub(crate) dirty: BTreeSet<String>,
    /// The diagnostics last published for each file.
    pub(crate) published: HashMap<String, Vec<Diagnostic>>,
    /// The dialects files are read with: the server's, with the languages
    /// the settings' `[languages]` define.
    pub(crate) registry: Arc<Registry>,
    /// The names of those languages' grammar files, from the root: saving
    /// one reads the folder again with the language as it now is.
    pub(crate) languages: BTreeSet<String>,
    /// Why languages `[languages]` names are not read, a line each.
    pub(crate) language_problems: Vec<String>,
}

impl std::fmt::Debug for Folder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Folder")
            .field("root", &self.root)
            .field("loading", &self.loading)
            .finish_non_exhaustive()
    }
}

/// Whether `name` is a clean name relative to a root: `/`-separated
/// components, none empty, `.` or `..`, and no backslash (nor, on Windows,
/// a `:` that could name a drive). Only such names are made into URIs or
/// paths to write.
pub(crate) fn is_clean_name(name: &str) -> bool {
    #[cfg(windows)]
    const UNCLEAN: &[char] = &['\\', '\0', ':'];
    #[cfg(not(windows))]
    const UNCLEAN: &[char] = &['\\', '\0'];
    !name.is_empty()
        && !name.contains(UNCLEAN)
        && name
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Where the root of a folder is, as [`discover`] finds it.
#[derive(Debug, Clone)]
pub(crate) struct Discovered {
    /// The root: the directory of a trusted `Liminal.toml`, or else the
    /// folder itself.
    pub(crate) root: PathBuf,
    /// The settings of the `Liminal.toml`; the defaults without one.
    pub(crate) config: Config,
    /// Why a `Liminal.toml` found was refused, to tell the user.
    pub(crate) refused: Option<String>,
}

impl Discovered {
    /// Whether a trusted `Liminal.toml` marks the root.
    pub(crate) fn marked(&self) -> bool {
        self.config.file.is_some()
    }
}

/// The root for the folder `dir`: the nearest directory at or above it
/// holding a `Liminal.toml`, looked for as `lim build` looks
/// ([`Settings::FindAbove`]): not in the user's home directory or above
/// it, nor across a file system boundary, and a symbolic link is none. The
/// file found must pass `lim build`'s checks of who may have written it,
/// which fail closed; a refused one marks nothing, and the root is the
/// folder itself.
pub(crate) fn discover(dir: &Path) -> Discovered {
    let unmarked = |refused: Option<String>| Discovered {
        root: dir.to_owned(),
        config: Config::default(),
        refused,
    };
    let Some(utf8) = Utf8Path::from_path(dir) else {
        return unmarked(None);
    };
    match config::find(Settings::FindAbove(utf8)) {
        Ok((root, config)) if config.file.is_some() => Discovered {
            root: root.into_std_path_buf(),
            config,
            refused: None,
        },
        Ok(_) => unmarked(None),
        Err(error) => unmarked(Some(format!(
            "A {} at or above {} is not used: {error:#}. Files are read from {} alone.",
            config::FILE,
            dir.display(),
            dir.display()
        ))),
    }
}

/// How the folder `root` with the settings `config` is read: as `lim
/// build` reads it, with the dialects `registry`, but going on past what
/// cannot be read, and with at most [`MAX_FILES`] files.
fn load_options(
    root: &Path,
    config: &Config,
    registry: &Arc<Registry>,
    shallow: bool,
) -> LoadOptions {
    // As `lim build` names it: the settings' output directory, from the
    // root.
    let out = match (Utf8Path::from_path(root), &config.build.out) {
        (Some(root), Some(out)) => config::normal(&config::under(root, out)),
        _ => Utf8PathBuf::new(),
    };
    LoadOptions {
        markdown: config.build.markdown.unwrap_or_default(),
        out,
        registry: Some(Arc::clone(registry)),
        shallow,
        max_files: Some(MAX_FILES),
        keep_going: true,
        ..LoadOptions::default()
    }
}

/// The dialects of the folder `root` with the settings `config`: `base`,
/// with the languages its `[languages]` defines; and the problems of those
/// that could not be added, a line each.
pub(crate) fn languages_of(
    root: &Path,
    config: &Config,
    base: &Arc<Registry>,
) -> (Arc<Registry>, Vec<String>) {
    let Some(root) = Utf8Path::from_path(root) else {
        return (Arc::clone(base), Vec::new());
    };
    if config.languages.grammars.is_empty() {
        return (Arc::clone(base), Vec::new());
    }
    let mut registry = (**base).clone();
    let problems = liminal_workspace::add_languages(&mut registry, root, config);
    (
        Arc::new(registry),
        problems.iter().map(ToString::to_string).collect(),
    )
}

/// An empty directory for the folder `root`, read by nothing yet; one
/// whose path is not UTF-8 is read as an empty directory.
pub(crate) fn unread(
    root: &Path,
    config: &Config,
    registry: &Arc<Registry>,
    shallow: bool,
) -> Loaded {
    let options = load_options(root, config, registry, shallow);
    let path = Utf8Path::from_path(root).unwrap_or(Utf8Path::new(""));
    Loaded::new(path, config, &options)
}

/// Read every file under `root`, saying how far it is with `progress`.
///
/// # Errors
///
/// Says why, if the root cannot be read, is not UTF-8, or if its output
/// directory holds it.
pub(crate) fn load(
    root: &Path,
    config: &Config,
    registry: &Arc<Registry>,
    shallow: bool,
    progress: &dyn Fn(Progress),
) -> Result<Loaded, String> {
    let options = load_options(root, config, registry, shallow);
    let Some(path) = Utf8Path::from_path(root) else {
        return Err(format!("{} is not a UTF-8 path", root.display()));
    };
    let progress = |done, total| progress(Progress { done, total });
    liminal_workspace::load_with(
        path,
        config,
        &options,
        liminal_workspace::Reading {
            progress: &progress,
            ..liminal_workspace::Reading::default()
        },
    )
    .map_err(|error| format!("{error:#}"))
}

impl Folder {
    /// A folder for `root` with the settings `config`, empty until loaded.
    pub(crate) fn new(
        root: PathBuf,
        config: &Config,
        registry: &Arc<Registry>,
        shallow: bool,
    ) -> Self {
        let real_root = fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
        let canonical = Some(real_root.clone()).filter(|c| *c != root);
        let (registry, language_problems) = languages_of(&root, config, registry);
        let languages = config
            .languages
            .grammars
            .iter()
            .map(|file| config::normal(Utf8Path::new(file)).into_string())
            .collect();
        Self {
            real_root,
            loaded: unread(&root, config, &registry, shallow),
            registry,
            languages,
            language_problems,
            root,
            canonical,
            shallow,
            loading: false,
            generation: 0,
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
    /// [`is_clean_name`]).
    pub(crate) fn uri_of(&self, name: &str) -> Option<Uri> {
        if !is_clean_name(name) {
            return None;
        }
        convert::path_to_uri(&self.path_of(name))
    }

    /// Whether the file `name` is under the root on disk: a clean name
    /// whose path, as far as it exists, resolves to the resolved root
    /// joined with the name. A symbolic link anywhere on the way, the file
    /// itself included, makes it not.
    pub(crate) fn inside(&self, name: &str) -> bool {
        if !is_clean_name(name) {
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

    /// Read the files and directories `names` again from disk, but for
    /// those `open` says a buffer stands in for: the root is walked again,
    /// as `lim build` walks it, and the files named read again. What
    /// changed is returned.
    ///
    /// # Errors
    ///
    /// Says why, if the root cannot be read.
    pub(crate) fn sync(
        &mut self,
        names: &BTreeSet<String>,
        open: &dyn Fn(&str) -> bool,
    ) -> Result<liminal_workspace::Changed, String> {
        let names: BTreeSet<String> = names
            .iter()
            .filter(|name| self.loaded.may_hold(name))
            .cloned()
            .collect();
        if names.is_empty() {
            return Ok(liminal_workspace::Changed::default());
        }
        self.loaded
            .refresh_with(
                &names,
                liminal_workspace::Reading {
                    held: open,
                    ..liminal_workspace::Reading::default()
                },
            )
            .map_err(|error| format!("{error:#}"))
    }
}

/// What a load read.
pub(crate) struct Finished {
    /// The folder's index.
    pub(crate) folder: usize,
    /// The folder's generation when the load started.
    pub(crate) generation: u64,
    /// Every file under the root, or why it could not be read.
    pub(crate) loaded: Result<Loaded, String>,
}

/// How far a load is.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Progress {
    /// Pages read.
    pub(crate) done: usize,
    /// Pages to read.
    pub(crate) total: usize,
}

/// The problems of file `name` of `folder`: the workspace's, or, for a
/// file that is not a page, the one that says why it is read as an asset.
/// A buffer open in its place is a page.
pub(crate) fn problems(folder: &Folder, name: &str) -> Vec<Problem> {
    let workspace = &folder.loaded.workspace;
    let mut problems = workspace.problems(name);
    if workspace.file(name).is_none()
        && let Some(problem) = folder.loaded.file_problem(name)
    {
        problems.push(problem.clone());
    }
    problems
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    fn registry() -> Arc<Registry> {
        let mut registry = Registry::new();
        registry.register(&liminal_commonmark::Gfm);
        Arc::new(registry)
    }

    fn names(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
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
        let mut folder = Folder::new(root.to_owned(), &Config::default(), &registry(), false);
        let closed = |_: &str| false;
        for name in ["real.md", "sub/page.md"] {
            let _ = folder.sync(&names(&[name]), &closed).expect("sync");
            assert!(folder.loaded.workspace.file(name).is_some(), "{name}");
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
            let _ = folder.sync(&names(&[name]), &closed).expect("sync");
            assert!(!folder.loaded.workspace.contains(name), "{name}");
            assert!(!folder.inside(name), "{name}");
        }
        // A name not yet on disk is inside when its nearest directory is.
        assert!(folder.inside("sub/new.md"));
        assert!(folder.inside("new/deeper.md"));
        assert!(!folder.inside("dir/new.md"));
        // A file that turns into a link is forgotten.
        fs::remove_file(root.join("real.md")).expect("remove");
        symlink(out.join("secret.md"), root.join("real.md")).expect("link");
        let _ = folder.sync(&names(&["real.md"]), &closed).expect("sync");
        assert!(!folder.loaded.workspace.contains("real.md"));
        // An open buffer stands in for a file that is gone.
        let _ = folder.loaded.workspace.update("sub/page.md", "# Open\n");
        fs::remove_file(root.join("sub/page.md")).expect("remove");
        let open = |name: &str| name == "sub/page.md";
        let _ = folder.sync(&names(&["sub/page.md"]), &open).expect("sync");
        assert!(folder.loaded.workspace.file("sub/page.md").is_some());
    }

    #[test]
    fn the_root_is_the_nearest_trusted_marked_directory() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = liminal_scratch::ScratchDir::new("lsp-state-marked").expect("root");
        let root = fs::canonicalize(dir.as_std_path()).expect("canonical");
        fs::create_dir_all(root.join("site/notes/deep")).expect("dirs");
        fs::write(root.join("site/Liminal.toml"), "").expect("write");
        let found = discover(&root.join("site/notes/deep"));
        assert_eq!(
            (found.root.clone(), found.marked()),
            (root.join("site"), true)
        );
        assert_eq!(discover(&root.join("site")).root, root.join("site"));
        // Opened through a symbolic link into the site: the root is the
        // site as checked, not the directory above the link.
        symlink(root.join("site/notes"), root.join("notes-link")).expect("link");
        let found = discover(&root.join("notes-link"));
        assert_eq!(
            (found.root.clone(), found.marked()),
            (root.join("site"), true)
        );
        // A Liminal.toml that is a symbolic link marks nothing.
        fs::create_dir(root.join("other")).expect("dir");
        symlink(
            root.join("site/Liminal.toml"),
            root.join("other/Liminal.toml"),
        )
        .expect("link");
        let found = discover(&root.join("other"));
        assert_eq!(
            (found.root.clone(), found.marked()),
            (root.join("other"), false)
        );
        // One that anyone may write is refused, and the folder is its own
        // root.
        let file = root.join("site/Liminal.toml");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o666)).expect("mode");
        let found = discover(&root.join("site/notes"));
        assert_eq!(
            (found.root.clone(), found.marked()),
            (root.join("site/notes"), false)
        );
        assert!(
            found
                .refused
                .is_some_and(|why| why.contains("Liminal.toml"))
        );
        let found = discover(&root.join("site"));
        assert_eq!(
            (found.root.clone(), found.marked()),
            (root.join("site"), false)
        );
        assert!(found.refused.is_some());
    }

    #[test]
    fn only_clean_names_have_uris() {
        let root_dir = liminal_scratch::ScratchDir::new("lsp-state-uri").expect("root");
        let folder = Folder::new(
            root_dir.as_std_path().to_owned(),
            &Config::default(),
            &registry(),
            false,
        );
        assert!(folder.uri_of("a/b.md").is_some());
        for name in ["../a.md", "a/../b.md", "a\\b.md", "./a.md", "", "a//b.md"] {
            assert!(folder.uri_of(name).is_none(), "{name:?}");
        }
    }
}
