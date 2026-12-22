//! Watching a directory for `lim build --watch` and `lim serve`.
//!
//! No file-system notification is used: the tree is polled. Each poll
//! takes a fingerprint of it, the relative name, size and modification
//! time of every file `lim build` would read, and compares it with the one
//! the last build saw. Reading directory entries and their metadata is
//! cheap next to a build, even for a few thousand files.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use liminal_workspace::glob::Glob;
use liminal_workspace::walk::{MARKER, hidden};

use crate::BuildOptions;

/// How often the tree is polled unless [`Watcher::with_interval`] says
/// otherwise.
pub const POLL: Duration = Duration::from_millis(300);

/// How many polls a change may keep changing for before it is built anyway:
/// a file rewritten without pause would otherwise never be built.
const SETTLE_POLLS: usize = 10;

/// The files of a tree as `lim build` would read them: relative name to
/// size and modification time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fingerprint {
    files: BTreeMap<String, (u64, Option<SystemTime>)>,
}

impl Fingerprint {
    /// Takes the fingerprint of `options.root`, skipping what `lim build`
    /// skips: dot-files and dot-directories, directories named `target`,
    /// the output directory and any other directory with a
    /// `.liminal-site` marker, symbolic links, and what an `--exclude`
    /// pattern matches; but for the directories where `lim run` keeps
    /// output, whose own times are taken. A directory that cannot be read
    /// counts as empty.
    #[must_use]
    pub fn of(options: &BuildOptions) -> Self {
        let root = options.root.as_std_path();
        let out = Skip::new(root, options.out.as_std_path());
        let exclude: Vec<Glob> = options.excludes().map(Glob::new).collect();
        let mut files = BTreeMap::new();
        let mut stack = vec![String::new()];
        while let Some(dir) = stack.pop() {
            let path = if dir.is_empty() {
                root.to_owned()
            } else {
                root.join(&dir)
            };
            let Ok(entries) = fs::read_dir(&path) else {
                continue;
            };
            for entry in entries.flatten() {
                let file_name = entry.file_name();
                let file_name = file_name.to_string_lossy();
                if hidden(&file_name) {
                    continue;
                }
                let name = if dir.is_empty() {
                    file_name.to_string()
                } else {
                    format!("{dir}/{file_name}")
                };
                if exclude.iter().any(|glob| glob.matches(&name)) {
                    continue;
                }
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() {
                    let full = entry.path();
                    if file_name != "target"
                        && !out.is(&name, &full)
                        && !full.join(MARKER).is_file()
                    {
                        stack.push(name);
                    }
                } else if kind.is_file()
                    && let Ok(meta) = entry.metadata()
                {
                    files.insert(name, (meta.len(), meta.modified().ok()));
                }
            }
        }
        // The output `lim run` keeps: its directories change when it
        // writes, since it writes each file anew and renames it in place,
        // so they alone are looked at, however many receipts they hold.
        for dir in [
            liminal_workspace::run::RECEIPTS.to_owned(),
            format!(
                "{}/{}",
                liminal_workspace::run::RECEIPTS,
                liminal_workspace::run::LAST_RUNS
            ),
        ] {
            if let Ok(meta) = fs::symlink_metadata(root.join(&dir))
                && meta.is_dir()
            {
                files.insert(dir, (0, meta.modified().ok()));
            }
        }
        Self { files }
    }

    /// How many files the fingerprint covers.
    #[must_use]
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Whether the fingerprint covers no file.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The files added, removed or changed from `before` to this one, by
    /// relative name.
    #[must_use]
    pub fn changes(&self, before: &Fingerprint) -> BTreeSet<String> {
        let mut changed: BTreeSet<String> = self
            .files
            .iter()
            .filter(|(name, stamp)| before.files.get(*name) != Some(*stamp))
            .map(|(name, _)| name.clone())
            .collect();
        changed.extend(
            before
                .files
                .keys()
                .filter(|name| !self.files.contains_key(*name))
                .cloned(),
        );
        changed
    }
}

/// The output directory, to skip when it is inside the root: by its name
/// relative to the root as written, and by its real path.
struct Skip {
    relative: Option<String>,
    real: Option<PathBuf>,
}

impl Skip {
    fn new(root: &Path, out: &Path) -> Self {
        let relative = std::path::absolute(root)
            .ok()
            .zip(std::path::absolute(out).ok())
            .and_then(|(root, out)| {
                let inside = out.strip_prefix(&root).ok()?;
                let parts: Option<Vec<&str>> = inside
                    .components()
                    .map(|c| c.as_os_str().to_str())
                    .collect();
                parts.map(|parts| parts.join("/"))
            });
        Self {
            relative,
            real: fs::canonicalize(out).ok(),
        }
    }

    fn is(&self, name: &str, path: &Path) -> bool {
        self.relative.as_deref() == Some(name)
            || self
                .real
                .as_ref()
                .is_some_and(|real| fs::canonicalize(path).is_ok_and(|p| &p == real))
    }
}

/// Polls a directory for changes to the files `lim build` reads.
#[derive(Debug)]
pub struct Watcher {
    options: BuildOptions,
    seen: Fingerprint,
    interval: Duration,
}

impl Watcher {
    /// Starts watching `options.root`, taking its fingerprint now: take it
    /// before the build it stands for, so that a change made during the
    /// build is seen.
    #[must_use]
    pub fn new(options: &BuildOptions) -> Self {
        Self {
            options: options.clone(),
            seen: Fingerprint::of(options),
            interval: POLL,
        }
    }

    /// Polls every `interval` instead of every [`POLL`].
    #[must_use]
    pub fn with_interval(mut self, interval: Duration) -> Self {
        self.interval = interval;
        self
    }

    /// The fingerprint the next change is measured against.
    #[must_use]
    pub fn seen(&self) -> &Fingerprint {
        &self.seen
    }

    /// Waits until a file is added, removed or changed, then until the tree
    /// holds still for one poll (or ten polls have passed), so
    /// that an editor's save of several files builds once. Returns `true`
    /// for a change, or `false` when `timeout` passed without one.
    pub fn wait(&mut self, timeout: Option<Duration>) -> bool {
        self.wait_for_changes(timeout).is_some()
    }

    /// As [`Watcher::wait`], and say which files changed: those added,
    /// removed or changed since the last change, by name relative to the
    /// root. `None` when `timeout` passed without a change.
    pub fn wait_for_changes(&mut self, timeout: Option<Duration>) -> Option<BTreeSet<String>> {
        let start = Instant::now();
        loop {
            let now = Fingerprint::of(&self.options);
            if now != self.seen {
                let settled = self.settle(now);
                let changed = settled.changes(&self.seen);
                self.seen = settled;
                return Some(changed);
            }
            if timeout.is_some_and(|timeout| start.elapsed() >= timeout) {
                return None;
            }
            std::thread::sleep(self.interval);
        }
    }

    fn settle(&self, mut latest: Fingerprint) -> Fingerprint {
        for _ in 0..SETTLE_POLLS {
            std::thread::sleep(self.interval);
            let next = Fingerprint::of(&self.options);
            if next == latest {
                break;
            }
            latest = next;
        }
        latest
    }
}
