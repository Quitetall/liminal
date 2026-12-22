//! The site's files before they are written, and the directory they are
//! written to.

use std::collections::BTreeMap;
use std::fs;

use anyhow::{Context, Result};
use camino::{Utf8Path, Utf8PathBuf};
use liminal_dialect::{Code, Problem};

use liminal_id::ContentHash;

use crate::report::Problems;

pub(crate) use liminal_workspace::walk::MARKER;

const MARKER_TEXT: &str = "This directory was written by lim build. \
Every build replaces its contents.\n";

/// Where `--graph` writes the merged graph in the site.
pub(super) const GRAPH_JSON: &str = "graph.json";

/// The source [`Outputs`] names for the merged graph.
pub(super) const MERGED_GRAPH: &str = "the merged graph";

/// What a file of the site holds.
pub(super) enum Content {
    /// These bytes.
    Bytes(Vec<u8>),
    /// A copy of this file, which is not read until it is written.
    Copy(Utf8PathBuf),
}

impl From<Vec<u8>> for Content {
    fn from(bytes: Vec<u8>) -> Self {
        Content::Bytes(bytes)
    }
}

/// What the last build wrote to each file of the site, by output path:
/// the hash of the bytes, or `None` for a copy.
pub(super) type Written = BTreeMap<String, Option<ContentHash>>;

/// The site's files, by output path: what each holds, or `None` if it holds
/// what the last build wrote, and the source it came from, to name every
/// source when two or more write the same file.
#[derive(Default)]
pub(super) struct Outputs {
    files: BTreeMap<String, (Option<Content>, String)>,
    /// Output paths more than one source would write, with every source.
    collisions: BTreeMap<String, Vec<String>>,
}

impl Outputs {
    pub(super) fn add(&mut self, path: String, content: Option<Content>, from: &str) {
        if let Some((_, first)) = self.files.get(&path) {
            let first = first.clone();
            self.collisions
                .entry(path)
                .or_insert_with(|| vec![first])
                .push(from.to_owned());
            return;
        }
        self.files.insert(path, (content, from.to_owned()));
    }

    /// Fail, with a problem for every collision, if two sources write one
    /// file.
    pub(super) fn check(&self) -> Result<()> {
        let problems = self.collisions();
        if problems.is_empty() {
            return Ok(());
        }
        Err(Problems(problems).into())
    }

    /// A problem for every file two or more sources would write.
    pub(super) fn collisions(&self) -> Vec<Problem> {
        let mut problems = Vec::new();
        for (path, sources) in &self.collisions {
            let mut sources = sources.clone();
            sources.sort();
            let Some((last, rest)) = sources.split_last() else {
                continue;
            };
            let both = if rest.len() == 1 { "both" } else { "all" };
            let says = format!(
                "{} and {last} would {both} be written to {path}",
                rest.join(", ")
            );
            let mut problem = Problem::new(Code::ConflictingOutputs, says);
            if sources.iter().any(|from| from == MERGED_GRAPH) {
                problem = problem.with_help(format!(
                    "--graph writes the merged graph to {GRAPH_JSON}; leave out --graph, or \
                     rename or move the input file {GRAPH_JSON}"
                ));
            }
            problems.push(problem);
        }
        problems
    }

    /// Bring `out` up to date, after the [`MARKER`]: remove the files the
    /// last build wrote (as `written` says) that this one does not, and
    /// write each file whose content is new and not what was written. A
    /// file is replaced, never written through: a symbolic link in its
    /// place is removed. `written` is updated. Returns how many files were
    /// written.
    pub(super) fn update(&self, out: &Utf8Path, written: &mut Written) -> Result<usize> {
        let marker = out.join(MARKER);
        if !marker.is_file() {
            fs::write(&marker, MARKER_TEXT).with_context(|| format!("write {marker}"))?;
        }
        let gone: Vec<String> = written
            .keys()
            .filter(|path| !self.files.contains_key(*path))
            .cloned()
            .collect();
        for path in gone {
            written.remove(&path);
            remove_output(out, &path)?;
        }
        let mut count = 0;
        for (path, (content, _)) in &self.files {
            let Some(content) = content else {
                continue;
            };
            let target = out.join(path);
            match content {
                Content::Bytes(bytes) => {
                    let hash = ContentHash::of(bytes);
                    if written.get(path) == Some(&Some(hash)) && target.is_file() {
                        continue;
                    }
                    clear_place(out, path)?;
                    fs::write(&target, bytes).with_context(|| format!("write {target}"))?;
                    written.insert(path.clone(), Some(hash));
                }
                Content::Copy(from) => {
                    clear_place(out, path)?;
                    copy_plain(from, &target)
                        .with_context(|| format!("copy {from} to {target}"))?;
                    written.insert(path.clone(), None);
                }
            }
            count += 1;
        }
        Ok(count)
    }
}

/// Make room in `out` for the file `path`: its directories exist, and
/// nothing is where it goes.
fn clear_place(out: &Utf8Path, path: &str) -> Result<()> {
    let target = out.join(path);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).with_context(|| format!("create {parent}"))?;
    }
    match fs::symlink_metadata(&target) {
        Ok(meta) if meta.is_dir() => {
            fs::remove_dir_all(&target).with_context(|| format!("remove {target}"))?;
        }
        Ok(_) => fs::remove_file(&target).with_context(|| format!("remove {target}"))?,
        Err(_) => {}
    }
    Ok(())
}

/// Remove the file `path` of `out`, and the directories it leaves empty.
fn remove_output(out: &Utf8Path, path: &str) -> Result<()> {
    let target = out.join(path);
    match fs::symlink_metadata(&target) {
        Ok(meta) if !meta.is_dir() => {
            fs::remove_file(&target).with_context(|| format!("remove {target}"))?;
        }
        _ => return Ok(()),
    }
    let mut dir = target.parent();
    while let Some(at) = dir {
        if at == out || !at.starts_with(out) || fs::remove_dir(at).is_err() {
            break;
        }
        dir = at.parent();
    }
    Ok(())
}

/// Copy the bytes of `from` to a new file `to`. On Unix it gets the read
/// and write bits of `from`, less the umask, and never its execute or
/// special bits: a copied asset is never executable, and never readable by
/// more users than its source was. (`fs::copy` keeps the whole mode.)
fn copy_plain(from: &Utf8Path, to: &Utf8Path) -> std::io::Result<()> {
    let mut source = fs::File::open(from)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
        options.mode(source.metadata()?.mode() & 0o666);
    }
    let mut target = options.open(to)?;
    std::io::copy(&mut source, &mut target)?;
    Ok(())
}

/// Empty `out`, or create it, after checking that it is safe to clear: it
/// is empty, or it carries the [`MARKER`] of an earlier build.
pub(super) fn prepare_out(out: &Utf8Path) -> Result<()> {
    match fs::symlink_metadata(out) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return fs::create_dir_all(out).with_context(|| format!("create {out}"));
        }
        Err(error) => return Err(error).with_context(|| format!("read {out}")),
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(unsafe_output(
                out,
                "the output directory is a symbolic link",
                "give --out the real directory",
            ));
        }
        Ok(meta) if !meta.is_dir() => {
            return Err(unsafe_output(
                out,
                "the output path exists and is not a directory",
                "give --out a directory, or a path that does not exist yet",
            ));
        }
        Ok(_) => {}
    }
    let mut entries: Vec<_> = fs::read_dir(out)
        .with_context(|| format!("read {out}"))?
        .collect::<std::io::Result<_>>()
        .with_context(|| format!("read {out}"))?;
    if entries.is_empty() {
        return Ok(());
    }
    if !out.join(MARKER).is_file() {
        return Err(unsafe_output(
            out,
            &format!(
                "refusing to write into the output directory: it is not empty and has no \
                 {MARKER} file from an earlier lim build"
            ),
            "give --out a new or empty directory; lim build clears only a directory it wrote",
        ));
    }
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        }
        .with_context(|| format!("remove {}", path.display()))?;
    }
    Ok(())
}

/// Why `lim build` will not write into the output directory `out`.
fn unsafe_output(out: &Utf8Path, says: &str, help: &str) -> anyhow::Error {
    let problem = Problem::new(Code::UnsafeOutput, says)
        .in_file(out)
        .with_help(help);
    Problems::from(problem).into()
}

/// Effect results to record, read from the receipts file.
pub(super) fn read_receipts(
    path: Option<&Utf8Path>,
) -> Result<Option<Vec<liminal_effect::Receipt>>> {
    let Some(path) = path else {
        return Ok(None);
    };
    let text = fs::read_to_string(path).with_context(|| format!("read {path}"))?;
    let receipts: liminal_effect::Receipts =
        serde_json::from_str(&text).with_context(|| format!("parse {path}"))?;
    Ok(Some(receipts.receipts))
}
