//! Reading the directory: which files are pages and which are assets, and
//! which page each source writes.

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::Component;

use anyhow::{Context, Result};
use camino::{Utf8Path, Utf8PathBuf};
use liminal_dialect::line_index::LineIndex;
use liminal_dialect::{Code, Dialect, Problem};

use super::outputs::MARKER;
use crate::config::{FILE, under};
use crate::glob::Glob;
use crate::report::Problems;

/// One UTF-8 source of the site.
pub(super) struct Source {
    /// Path relative to the root, `/`-separated.
    pub(super) name: String,
    pub(super) text: String,
    pub(super) dialect: &'static dyn Dialect,
    /// Output path of its page, relative to the site root.
    pub(super) page: String,
    /// Whether it is a document: read by a dialect that claims it, whose
    /// primary schema is `prose@1`. Of sources that would share a page, a
    /// document keeps it.
    pub(super) document: bool,
    /// The lines of `text`, indexed the first time they are needed.
    pub(super) lines: OnceCell<LineIndex>,
}

impl Source {
    /// The lines of the source's text.
    pub(super) fn lines(&self) -> &LineIndex {
        self.lines.get_or_init(|| LineIndex::new(&self.text))
    }

    /// A problem of kind `code` at byte range `range` of the source, read
    /// from `root`.
    pub(super) fn problem(
        &self,
        root: &Utf8Path,
        range: std::ops::Range<usize>,
        code: Code,
        message: String,
    ) -> Problem {
        Problem::new(code, message)
            .in_file(under(root, &self.name))
            .at(range, self.lines())
    }
}

/// Give each page to one source. Of the sources that would write the
/// same page, a document keeps it, the first by name if there are several,
/// or the first by name if none is a document; the others keep their
/// extension (`report.json` writes `report.json.html`). Returns the pages
/// moved, by source name.
pub(super) fn share_pages(sources: &mut [Source]) -> BTreeMap<String, String> {
    let mut by_page: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (at, source) in sources.iter().enumerate() {
        by_page.entry(source.page.clone()).or_default().push(at);
    }
    let mut renamed = BTreeMap::new();
    for sharing in by_page.into_values().filter(|sharing| sharing.len() > 1) {
        let keeps = sharing
            .iter()
            .copied()
            .min_by(|&a, &b| {
                sources[b]
                    .document
                    .cmp(&sources[a].document)
                    .then_with(|| sources[a].name.cmp(&sources[b].name))
            })
            .unwrap_or(sharing[0]);
        for at in sharing.into_iter().filter(|&at| at != keeps) {
            let page = format!("{}.html", sources[at].name);
            renamed.insert(sources[at].name.clone(), page.clone());
            sources[at].page = page;
        }
    }
    renamed
}

/// A file of the root, by relative name.
pub(super) struct Walked {
    pub(super) name: String,
    pub(super) path: Utf8PathBuf,
    /// Its length in bytes, when it was found.
    pub(super) len: u64,
}

/// Dot-files a site serves, which are read although other names that start
/// with `.` are not: `.nojekyll` tells GitHub Pages to serve the site as it
/// is, and `.well-known` holds files such as `security.txt`.
const SERVED_DOT_NAMES: [&str; 2] = [".nojekyll", ".well-known"];

/// Whether a file or directory named `file_name` is left out of a site:
/// a dot-file or dot-directory, but for [`SERVED_DOT_NAMES`].
pub(crate) fn hidden(file_name: &str) -> bool {
    file_name.starts_with('.') && !SERVED_DOT_NAMES.contains(&file_name)
}

/// Names of files a web host reads from the site as they are. Each is
/// copied, never made a page, wherever it is, though a dialect claims
/// `.txt`.
const SITE_FILES: [&str; 9] = [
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
pub(super) fn is_site_file(name: &str) -> bool {
    let base = name.rsplit_once('/').map_or(name, |(_, base)| base);
    SITE_FILES.contains(&base)
}

/// `path` made absolute against the current directory and folded
/// lexically: `.` dropped and `name/..` removed. Symbolic links are not
/// resolved.
pub(super) fn lexical(path: &Utf8Path) -> Result<Vec<String>> {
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
pub(super) fn out_within_root(root: &Utf8Path, out: &Utf8Path) -> Result<Option<String>> {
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
/// patterns that matched are marked in `used`.
pub(super) fn walk(
    root: &Utf8Path,
    skip: Option<&str>,
    exclude: &[Glob],
    used: &mut [bool],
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
