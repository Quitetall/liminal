//! The site's files before they are written, and the directory they are
//! written to.

use std::collections::BTreeMap;
use std::fs;

use anyhow::{Context, Result, bail};
use camino::Utf8Path;

/// The file that marks a directory as one `lim build` wrote, and so one it
/// may clear.
pub(super) const MARKER: &str = ".liminal-site";

pub(super) const MARKER_TEXT: &str = "This directory was written by lim build. \
Every build replaces its contents.\n";

/// Where `--graph` writes the merged graph in the site.
pub(super) const GRAPH_JSON: &str = "graph.json";

/// The source [`Outputs`] names for the merged graph.
pub(super) const MERGED_GRAPH: &str = "the merged graph";

/// The site's files, by output path: their bytes and the source each came
/// from, to name every source when two or more write the same file.
#[derive(Default)]
pub(super) struct Outputs {
    pub(super) files: BTreeMap<String, (Vec<u8>, String)>,
    /// Output paths more than one source would write, with every source.
    collisions: BTreeMap<String, Vec<String>>,
}

impl Outputs {
    pub(super) fn add(&mut self, path: String, bytes: Vec<u8>, from: &str) {
        if let Some((_, first)) = self.files.get(&path) {
            let first = first.clone();
            self.collisions
                .entry(path)
                .or_insert_with(|| vec![first])
                .push(from.to_owned());
            return;
        }
        self.files.insert(path, (bytes, from.to_owned()));
    }

    /// Fail, naming every collision, if two sources write one file.
    pub(super) fn check(&self) -> Result<()> {
        if self.collisions.is_empty() {
            return Ok(());
        }
        let mut lines = Vec::new();
        for (path, sources) in &self.collisions {
            let mut sources = sources.clone();
            sources.sort();
            let Some((last, rest)) = sources.split_last() else {
                continue;
            };
            let both = if rest.len() == 1 { "both" } else { "all" };
            lines.push(format!(
                "{} and {last} would {both} be written to {path}",
                rest.join(", ")
            ));
        }
        if self
            .collisions
            .values()
            .any(|sources| sources.iter().any(|from| from == MERGED_GRAPH))
        {
            lines.push(format!(
                "hint: --graph writes the merged graph to {GRAPH_JSON}; leave out --graph, \
                 or rename or move the input file {GRAPH_JSON}"
            ));
        }
        if self
            .collisions
            .values()
            .any(|sources| sources.iter().all(|from| from != MERGED_GRAPH))
        {
            lines.push(
                "hint: rename one of the files that collide, move it to another directory, \
                 or leave it out with --exclude, so that each writes a page of its own"
                    .to_owned(),
            );
        }
        bail!("{}", lines.join("\n"))
    }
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
            bail!("{out} is a symbolic link; give the real directory")
        }
        Ok(meta) if !meta.is_dir() => bail!("{out} exists and is not a directory"),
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
        bail!(
            "refusing to write into {out}: it is not empty and has no {MARKER} file from an earlier lim build"
        );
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
