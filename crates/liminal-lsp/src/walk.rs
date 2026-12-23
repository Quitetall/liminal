//! Which files under a root the server reads.
//!
//! This is the server's own walker, to be replaced by the site builder's
//! once that is shared (`lim build` walks in `liminal-cli`'s `site::walk`):
//! the two should agree on which files make up a workspace.
//!
//! - Hidden files and directories (a name starting with `.`), and the
//!   directories `target`, `node_modules` and `_site`, are left out, and so
//!   is any directory that holds the marker `lim build` writes in its
//!   output (`.liminal-site`).
//! - A file whose extension a dialect claims is a page, unless it is a web
//!   asset (`.svg`, `.css`, `.js`, `.mjs`) or larger than [`MAX_PAGE`].
//!   Any other file is an asset: its name is known, its text is not read.
//! - A page that is not UTF-8 is an asset with a problem.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use liminal_dialect::{Code, Problem, Registry};

/// The largest page read, in bytes. A larger file is an asset.
pub(crate) const MAX_PAGE: u64 = 16 << 20;

/// The most files a root is walked for. A root with more, such as a home
/// directory opened by mistake, is read only in part.
pub(crate) const MAX_FILES: usize = 50_000;

/// The file `lim build` writes in its output directory.
const SITE_MARKER: &str = ".liminal-site";

/// Whether a directory named `name` is left out.
pub(crate) fn skip_dir(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "target" | "node_modules" | "_site")
}

/// Whether the file `name` (relative to the root, `/`-separated) is in a
/// place the walker leaves out.
pub(crate) fn ignored(name: &str) -> bool {
    let mut parts = name.split('/').peekable();
    while let Some(part) = parts.next() {
        let last = parts.peek().is_none();
        if part.starts_with('.') || (!last && skip_dir(part)) {
            return true;
        }
    }
    false
}

/// Whether `name` is a clean name relative to a root: `/`-separated
/// components, none empty, `.` or `..`, and no backslash (nor, on Windows,
/// a `:` that could name a drive). Only such names are read from disk or
/// made into URIs.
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

/// Whether the file `name` is read as a page, by its name.
pub(crate) fn is_page(registry: &Registry, name: &str) -> bool {
    registry.for_file_name(name).is_some() && !is_web_asset(name)
}

fn is_web_asset(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, extension)| {
        ["svg", "css", "js", "mjs"]
            .iter()
            .any(|asset| extension.eq_ignore_ascii_case(asset))
    })
}

/// A file found by [`walk`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Found {
    /// A file to read as a page.
    Page(String),
    /// Any other file.
    Asset(String),
}

/// What [`walk`] found under a root.
#[derive(Debug, Default)]
pub(crate) struct Walked {
    /// Every file, in sorted order.
    pub(crate) files: Vec<Found>,
    /// The directories left out that a link could name, such as `target`.
    pub(crate) skipped: Vec<String>,
    /// Whether the walk stopped at [`MAX_FILES`].
    pub(crate) truncated: bool,
}

/// The files under `root`. With `shallow`, only the files of `root`
/// itself: its directories are left out.
pub(crate) fn walk(root: &Path, registry: &Registry, shallow: bool) -> Walked {
    let mut walked = Walked::default();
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
            let Ok(file_name) = entry.file_name().into_string() else {
                continue;
            };
            if file_name.starts_with('.') {
                continue;
            }
            let name = if dir.is_empty() {
                file_name.clone()
            } else {
                format!("{dir}/{file_name}")
            };
            if !is_clean_name(&name) {
                continue;
            }
            // Not followed: a symbolic link is neither a file nor a
            // directory here.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if shallow
                    || skip_dir(&file_name)
                    || path.join(&file_name).join(SITE_MARKER).is_file()
                {
                    walked.skipped.push(name);
                } else {
                    stack.push(name);
                }
            } else if kind.is_file() {
                if walked.files.len() >= MAX_FILES {
                    walked.truncated = true;
                    break;
                }
                let small = entry.metadata().is_ok_and(|meta| meta.len() <= MAX_PAGE);
                walked.files.push(if small && is_page(registry, &name) {
                    Found::Page(name)
                } else {
                    Found::Asset(name)
                });
            }
        }
        if walked.truncated {
            break;
        }
    }
    walked
        .files
        .sort_by(|a, b| found_name(a).cmp(found_name(b)));
    walked.skipped.sort();
    walked
}

fn found_name(found: &Found) -> &str {
    match found {
        Found::Page(name) | Found::Asset(name) => name,
    }
}

/// What reading a page from disk gave.
#[derive(Debug)]
pub(crate) enum Read {
    /// Its text.
    Text(Arc<str>),
    /// It is not UTF-8: an asset, with this problem.
    NotUtf8(Problem),
    /// It could not be read (it is gone, or not a file).
    Gone,
}

/// Read the page `name` at `path`. A symbolic link is not followed: it is
/// [`Read::Gone`], as the walker never finds one.
pub(crate) fn read_page(path: &Path, name: &str) -> Read {
    if !fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file()) {
        return Read::Gone;
    }
    match fs::read(path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => Read::Text(Arc::from(text)),
            Err(_) => Read::NotUtf8(not_utf8(name)),
        },
        Err(_) => Read::Gone,
    }
}

/// The problem of a page that is not UTF-8.
pub(crate) fn not_utf8(name: &str) -> Problem {
    Problem::new(
        Code::NotUtf8,
        "not UTF-8: read as an asset, so its links and headings are not known",
    )
    .in_file(name)
}

/// Problems by file name.
pub(crate) type Unread = BTreeMap<String, Problem>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_names() {
        for clean in ["a.md", "notes/a b.md", "x/y/z.org", "...md"] {
            assert!(is_clean_name(clean), "{clean}");
        }
        for unclean in [
            "",
            "/a.md",
            "a//b.md",
            "./a.md",
            "a/./b.md",
            "../a.md",
            "a/../b.md",
            "a\\b.md",
            "a/",
            "a\0b",
        ] {
            assert!(!is_clean_name(unclean), "{unclean:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_links_are_not_read() {
        let dir = liminal_scratch::ScratchDir::new("lsp-walk-link").expect("dir");
        let root: &Path = dir.as_ref();
        fs::write(root.join("real.md"), "# Real\n").expect("write");
        std::os::unix::fs::symlink(root.join("real.md"), root.join("link.md")).expect("link");
        assert!(matches!(
            read_page(&root.join("real.md"), "real.md"),
            Read::Text(_)
        ));
        assert!(matches!(
            read_page(&root.join("link.md"), "link.md"),
            Read::Gone
        ));
    }

    #[test]
    fn hidden_and_build_directories_are_ignored() {
        assert!(ignored(".git/config"));
        assert!(ignored("target/doc/a.md"));
        assert!(ignored("docs/node_modules/x/README.md"));
        assert!(ignored("_site/a.html"));
        assert!(ignored("notes/.draft.md"));
        assert!(!ignored("notes/target.md"));
        assert!(!ignored("docs/a.md"));
    }
}
