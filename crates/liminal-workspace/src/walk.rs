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
}

/// Dot-files a site serves, which are read although other names that start
/// with `.` are not: `.nojekyll` tells GitHub Pages to serve the site as it
/// is, and `.well-known` holds files such as `security.txt`.
pub const SERVED_DOT_NAMES: [&str; 2] = [".nojekyll", ".well-known"];

/// Whether a file or directory named `file_name` is left out of a site:
/// a dot-file or dot-directory, but for [`SERVED_DOT_NAMES`].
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

/// Whether the file `name`, a path from the root, is one of [`SITE_FILES`].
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

/// Every file under `root`, sorted by relative name in byte order, but for
/// the root's `Liminal.toml`.
///
/// A file or directory an `exclude` pattern matches is left out, and the
/// patterns that matched are marked in `used`. Each name left out that a
/// link could name (excluded, a directory named `target`, the output
/// directory `skip` or one with a [`MARKER`]) is pushed to `left_out`.
///
/// # Errors
///
/// Fails if a directory cannot be read.
pub fn walk(
    root: &Utf8Path,
    skip: Option<&str>,
    exclude: &[Glob],
    used: &mut [bool],
    left_out: &mut Vec<String>,
    diagnostics: &mut Vec<Problem>,
) -> Result<Vec<Walked>> {
    let mut files = Vec::new();
    let mut stack = vec![String::new()];
    while let Some(dir) = stack.pop() {
        let path = if dir.is_empty() {
            root.to_owned()
        } else {
            under(root, &dir)
        };
        let entries = fs::read_dir(&path).with_context(|| format!("read {path}"))?;
        for entry in entries {
            let entry = entry.with_context(|| format!("read {path}"))?;
            let Ok(file_name) = entry.file_name().into_string() else {
                let name = entry.file_name();
                let says = format!(
                    "skipped a file whose name is not UTF-8: {}",
                    name.to_string_lossy()
                );
                diagnostics.push(Problem::new(Code::NameNotUtf8, says).in_file(&path));
                continue;
            };
            if hidden(&file_name) || (dir.is_empty() && file_name == FILE) {
                continue;
            }
            let name = if dir.is_empty() {
                file_name.clone()
            } else {
                format!("{dir}/{file_name}")
            };
            let mut excluded = false;
            for (glob, used) in exclude.iter().zip(used.iter_mut()) {
                if glob.matches(&name) {
                    *used = true;
                    excluded = true;
                }
            }
            if excluded {
                left_out.push(name);
                continue;
            }
            let kind = entry
                .file_type()
                .with_context(|| format!("read {path}/{file_name}"))?;
            if kind.is_dir() {
                if file_name != "target"
                    && Some(name.as_str()) != skip
                    && !root.join(&name).join(MARKER).is_file()
                {
                    stack.push(name);
                } else {
                    left_out.push(name);
                }
            } else if kind.is_file() {
                let meta = entry
                    .metadata()
                    .with_context(|| format!("read {path}/{file_name}"))?;
                files.push(Walked {
                    path: under(root, &name),
                    name,
                    len: meta.len(),
                });
            }
        }
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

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
