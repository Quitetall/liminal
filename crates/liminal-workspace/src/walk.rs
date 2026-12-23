//! Walking the directory: every file `lim build` reads, and the names it
//! leaves out.

use std::fs;
use std::path::Component;

use anyhow::{Context, Result};
use camino::{Utf8Path, Utf8PathBuf};
use liminal_dialect::{Code, Problem};

use crate::Problems;
use crate::config::{FILE, under};
use crate::glob::Glob;

/// The file that marks a directory as one `lim build` wrote, and so one it
/// may clear. `lim build` and the watcher do not read a directory that has
/// it, and `lim serve` serves only one that has it.
pub const MARKER: &str = ".liminal-site";

/// A file of the root, by relative name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Walked {
    /// Its name relative to the root, `/`-separated.
    pub name: String,
    /// Its path, as the root is written.
    pub path: Utf8PathBuf,
    /// Its length in bytes, when it was found.
    pub len: u64,
    /// Which file it was when it was found, on Unix: its device and inode,
    /// so that a reader can refuse another file put in its place (or in
    /// the place of a directory on its way) after the walk.
    pub id: Option<(u64, u64)>,
}

/// The device and inode of a file, where the system says.
#[cfg_attr(unix, allow(clippy::unnecessary_wraps))] // none elsewhere
fn file_id(meta: &fs::Metadata) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        Some((meta.dev(), meta.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        None
    }
}

/// Dot-files a site serves, which are read although other names that start
/// with `.` are not: `.nojekyll` tells GitHub Pages to serve the site as it
/// is, and `.well-known` holds files such as `security.txt`.
pub const SERVED_DOT_NAMES: [&str; 2] = [".nojekyll", ".well-known"];

/// Whether a file or directory named `file_name` is left out of a site:
/// a dot-file or dot-directory, but for `SERVED_DOT_NAMES`.
#[must_use]
pub fn hidden(file_name: &str) -> bool {
    file_name.starts_with('.') && !SERVED_DOT_NAMES.contains(&file_name)
}

/// Names of files a web host reads from the site as they are. Each is
/// copied, never made a page, wherever it is, though a dialect claims
/// `.txt`.
pub const SITE_FILES: [&str; 9] = [
    "robots.txt",
    "humans.txt",
    "security.txt",
    "ads.txt",
    ".nojekyll",
    "_headers",
    "_redirects",
    "CNAME",
    "favicon.ico",
];

/// Whether the file `name`, a path from the root, is one of `SITE_FILES`.
#[must_use]
pub fn is_site_file(name: &str) -> bool {
    let base = name.rsplit_once('/').map_or(name, |(_, base)| base);
    SITE_FILES.contains(&base)
}

/// `path` made absolute against the current directory and folded
/// lexically: `.` dropped and `name/..` removed. Symbolic links are not
/// resolved.
///
/// # Errors
///
/// Fails if the current directory cannot be read.
pub fn lexical(path: &Utf8Path) -> Result<Vec<String>> {
    let absolute =
        std::path::absolute(path).with_context(|| format!("cannot make {path} absolute"))?;
    let mut parts: Vec<String> = Vec::new();
    for component in absolute.components() {
        match component {
            Component::Prefix(prefix) => {
                parts.push(prefix.as_os_str().to_string_lossy().into_owned());
            }
            Component::RootDir => parts.push("/".to_owned()),
            Component::CurDir => {}
            Component::ParentDir => {
                if parts
                    .last()
                    .is_some_and(|last| last != "/" && !last.ends_with(':'))
                {
                    parts.pop();
                }
            }
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
        }
    }
    Ok(parts)
}

/// The output directory's name relative to the root, when it is inside
/// it, as spelled or with symbolic links resolved. Fails when the two are
/// the same directory, or the root is inside the output directory, because
/// clearing the output would delete sources.
///
/// # Errors
///
/// Fails, with a [`Problems`], when the output directory holds the root.
pub fn out_within_root(root: &Utf8Path, out: &Utf8Path) -> Result<Option<String>> {
    let canonical = fs::canonicalize(root).ok().zip(fs::canonicalize(out).ok());
    let root_parts = lexical(root)?;
    let out_parts = lexical(out)?;
    if root_parts.starts_with(&out_parts)
        || canonical
            .as_ref()
            .is_some_and(|(root, out)| root.starts_with(out))
    {
        let problem = Problem::new(
            Code::OutputHoldsRoot,
            format!("the output directory holds {root}, the directory being built"),
        )
        .in_file(out);
        return Err(Problems::from(problem).into());
    }
    if out_parts.starts_with(&root_parts) {
        return Ok(Some(out_parts[root_parts.len()..].join("/")));
    }
    if let Some((root, out)) = &canonical
        && let Ok(inside) = out.strip_prefix(root)
    {
        let parts: Option<Vec<&str>> = inside
            .components()
            .map(|c| c.as_os_str().to_str())
            .collect();
        return Ok(parts.map(|parts| parts.join("/")));
    }
    Ok(None)
}

/// How [`walk`] walks a root.
#[derive(Debug, Clone, Copy, Default)]
pub struct WalkOptions<'a> {
    /// The output directory's name in the root, left out.
    pub skip: Option<&'a str>,
    /// Patterns of files and directories to leave out.
    pub exclude: &'a [Glob],
    /// Read only the root's own files: each of its directories is left
    /// out.
    pub shallow: bool,
    /// The most files to find; the walk stops there.
    pub max_files: Option<usize>,
    /// The most entries to look at, of every kind: files, directories and
    /// names left out, so that a tree of many directories or hidden files
    /// is not walked without end either. The walk stops there.
    pub max_entries: Option<usize>,
    /// Leave out a directory that cannot be read, saying why in
    /// [`Found::unreadable`], instead of failing.
    pub keep_going: bool,
}

/// What [`walk`] found.
#[derive(Debug, Default)]
pub struct Found {
    /// Every file, sorted by relative name in byte order.
    pub files: Vec<Walked>,
    /// For each pattern of [`WalkOptions::exclude`], whether it matched.
    pub used: Vec<bool>,
    /// Each name left out that a link could name: excluded, a directory
    /// named `target`, the output directory, one with a [`MARKER`], and a
    /// directory of a shallow walk.
    pub left_out: Vec<String>,
    /// Problems of the walk: names that are not UTF-8.
    pub problems: Vec<Problem>,
    /// Whether the walk stopped at [`WalkOptions::max_files`] or
    /// [`WalkOptions::max_entries`].
    pub truncated: bool,
    /// The directories that could not be read, with why, when
    /// [`WalkOptions::keep_going`].
    pub unreadable: Vec<String>,
}

/// Every file under `root`, sorted by relative name in byte order, but for
/// the root's `Liminal.toml`. A symbolic link is neither followed nor
/// found.
///
/// # Errors
///
/// Fails if a directory cannot be read, unless
/// [`WalkOptions::keep_going`].
pub fn walk(root: &Utf8Path, options: &WalkOptions<'_>) -> Result<Found> {
    let mut found = Found {
        used: vec![false; options.exclude.len()],
        ..Found::default()
    };
    // Breadth first, so that a walk that stops at its limit has read the
    // files nearest the root (a project's own) before a deep tree in it.
    let mut queue = std::collections::VecDeque::from([String::new()]);
    // What is left to look at. Each name kept (queued, left out, a
    // problem or a directory passed over) is an entry looked at, so this
    // bounds them all.
    let mut budget = options.max_entries;
    'walk: while let Some(dir) = queue.pop_front() {
        let path = if dir.is_empty() {
            root.to_owned()
        } else {
            under(root, &dir)
        };
        let (mut entries, spent) = match entries(&path, &mut budget) {
            Ok(entries) => entries,
            // A directory other than the root may be passed over.
            Err(error) if options.keep_going && !dir.is_empty() => {
                found.unreadable.push(format!("{error:#}"));
                continue;
            }
            Err(error) => return Err(error),
        };
        // In name order, so a walk that stops finds the same files each time.
        entries.sort_by_key(|(entry, _)| entry.file_name());
        for (entry, kind) in entries {
            let Ok(file_name) = entry.file_name().into_string() else {
                let name = entry.file_name();
                let says = format!(
                    "skipped a file whose name is not UTF-8: {}",
                    name.to_string_lossy()
                );
                found
                    .problems
                    .push(Problem::new(Code::NameNotUtf8, says).in_file(&path));
                continue;
            };
            let name = if dir.is_empty() {
                file_name.clone()
            } else {
                format!("{dir}/{file_name}")
            };
            if hidden(&file_name) || (dir.is_empty() && file_name == FILE) {
                // Left out anyway; a pattern that names it, such as
                // `--exclude .git`, still matched something.
                for (glob, used) in options.exclude.iter().zip(found.used.iter_mut()) {
                    *used |= glob.matches(&name);
                }
                continue;
            }
            let mut excluded = false;
            for (glob, used) in options.exclude.iter().zip(found.used.iter_mut()) {
                if glob.matches(&name) {
                    *used = true;
                    excluded = true;
                }
            }
            if excluded {
                found.left_out.push(name);
            } else if kind.is_dir() {
                if !options.shallow
                    && file_name != "target"
                    && Some(name.as_str()) != options.skip
                    && !root.join(&name).join(MARKER).is_file()
                {
                    queue.push_back(name);
                } else {
                    found.left_out.push(name);
                }
            } else if kind.is_file() {
                if options
                    .max_files
                    .is_some_and(|most| found.files.len() >= most)
                {
                    found.truncated = true;
                    break 'walk;
                }
                // Of the file itself: a directory entry's metadata does not
                // follow a symbolic link.
                match entry.metadata() {
                    Ok(meta) => found.files.push(Walked {
                        path: under(root, &name),
                        name,
                        len: meta.len(),
                        id: file_id(&meta),
                    }),
                    // Gone since the directory was read.
                    Err(_) if options.keep_going => {}
                    Err(error) => {
                        return Err(error).with_context(|| format!("read {path}/{file_name}"));
                    }
                }
            }
        }
        if spent {
            found.truncated = true;
            break;
        }
    }
    found.files.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

/// The entries of the directory `path`, each with what it is, a symbolic
/// link not followed: as many as `budget` allows, which each spends, and
/// whether it ran out.
fn entries(
    path: &Utf8Path,
    budget: &mut Option<usize>,
) -> Result<(Vec<(fs::DirEntry, fs::FileType)>, bool)> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(path).with_context(|| format!("read {path}"))? {
        match budget {
            Some(0) => return Ok((entries, true)),
            Some(left) => *left -= 1,
            None => {}
        }
        let entry = entry.with_context(|| format!("read {path}"))?;
        let kind = entry
            .file_type()
            .with_context(|| format!("read {}", entry.path().display()))?;
        entries.push((entry, kind));
    }
    Ok((entries, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_counts_against_the_walk_budget() {
        let dir = liminal_scratch::ScratchDir::new("walk-budget").expect("scratch");
        let root = dir.path();
        for index in 0..40 {
            fs::create_dir_all(root.join(format!("d{index}/e"))).expect("dirs");
            fs::write(root.join(format!(".hidden{index}")), "").expect("write");
        }
        let exclude = [Glob::new("e")];
        let options = WalkOptions {
            exclude: &exclude,
            max_entries: Some(25),
            ..WalkOptions::default()
        };
        let found = walk(root, &options).expect("walk");
        assert!(found.truncated);
        assert_eq!(found.files, Vec::<Walked>::new());
        assert!(found.left_out.len() <= 25, "{}", found.left_out.len());
        let unbounded = walk(
            root,
            &WalkOptions {
                exclude: &exclude,
                ..WalkOptions::default()
            },
        )
        .expect("walk");
        assert!(!unbounded.truncated);
        assert_eq!(unbounded.left_out.len(), 40);
    }

    #[test]
    fn served_dot_names_and_site_files() {
        assert!(hidden(".git"));
        assert!(hidden(".DS_Store"));
        assert!(!hidden(".nojekyll"));
        assert!(!hidden(".well-known"));
        assert!(!hidden("a.md"));
        assert!(is_site_file("robots.txt"));
        assert!(is_site_file(".well-known/security.txt"));
        assert!(is_site_file("CNAME"));
        assert!(!is_site_file("notes.txt"));
        assert!(!is_site_file("cname"));
    }

    #[test]
    fn the_output_may_not_hold_the_root() {
        let root = Utf8Path::new("/w/site");
        assert!(out_within_root(root, Utf8Path::new("/w/site")).is_err());
        assert!(out_within_root(root, Utf8Path::new("/w")).is_err());
        assert_eq!(
            out_within_root(root, Utf8Path::new("/w/site/./out/x/..")).unwrap(),
            Some("out".to_owned())
        );
        assert_eq!(
            out_within_root(root, Utf8Path::new("/w/other")).unwrap(),
            None
        );
    }
}
