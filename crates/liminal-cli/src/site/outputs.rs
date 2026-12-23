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
    /// The page made from this source, rendered only when it is written,
    /// so that the site is never held in memory whole.
    Page(String),
    /// The index the site writes for a directory (`""` for the root),
    /// rendered when it is written.
    Index(String),
    /// The page for a missing page, rendered when it is written.
    NotFound,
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
    /// Add the file at `path`, holding `content`, from the source `from`.
    /// Returns whether it is written: not if a source added before writes
    /// that path, which is then a collision.
    pub(super) fn add(&mut self, path: String, content: Option<Content>, from: &str) -> bool {
        if let Some((_, first)) = self.files.get(&path) {
            let first = first.clone();
            self.collisions
                .entry(path)
                .or_insert_with(|| vec![first])
                .push(from.to_owned());
            return false;
        }
        self.files.insert(path, (content, from.to_owned()));
        true
    }

    /// A problem for every file two or more sources would write. The
    /// file is written from the source added first, which the problem
    /// names; the others are left out.
    pub(super) fn collisions(&self) -> Vec<Problem> {
        let mut problems = Vec::new();
        for (path, sources) in &self.collisions {
            let mut sources = sources.clone();
            sources.sort();
            let Some((last, rest)) = sources.split_last() else {
                continue;
            };
            let both = if rest.len() == 1 { "both" } else { "all" };
            let kept = self.files.get(path).map_or("", |(_, from)| from.as_str());
            let says = format!(
                "{} and {last} would {both} be written to {path}; the build writes the one \
                 from {kept}",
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
    /// page is rendered by `render` as it comes, and dropped once written.
    /// A file is replaced, never written through: a symbolic link in its
    /// place is removed. `written` is updated. Returns how many files were
    /// written.
    pub(super) fn update(
        &self,
        out: &Utf8Path,
        written: &mut Written,
        render: &mut dyn FnMut(&Content) -> Vec<u8>,
    ) -> Result<usize> {
        if !is_plain_file(&out.join(MARKER)) {
            write_new(out, MARKER, MARKER_TEXT.as_bytes())?;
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
            let rendered;
            let bytes = match content {
                Content::Bytes(bytes) => Some(bytes),
                Content::Page(_) | Content::Index(_) | Content::NotFound => {
                    rendered = render(content);
                    Some(&rendered)
                }
                Content::Copy(_) => None,
            };
            if let Some(bytes) = bytes {
                let hash = ContentHash::of(bytes);
                if written.get(path) == Some(&Some(hash)) && is_plain_file(&target) {
                    continue;
                }
                write_new(out, path, bytes)?;
                written.insert(path.clone(), Some(hash));
            }
            if let Content::Copy(from) = content {
                clear_place(out, path)?;
                copy_plain(from, &target).with_context(|| format!("copy {from} to {target}"))?;
                written.insert(path.clone(), None);
            }
            count += 1;
        }
        Ok(count)
    }
}

/// Whether `path` is a regular file, not a symbolic link to one.
fn is_plain_file(path: &Utf8Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_file())
}

/// Remove the entry at `path`: a directory with all it holds, or else the
/// file or symbolic link itself, which is never followed.
fn remove_entry(path: &Utf8Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_dir() => {
            fs::remove_dir_all(path).with_context(|| format!("remove {path}"))
        }
        Ok(_) => fs::remove_file(path).with_context(|| format!("remove {path}")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("read {path}")),
    }
}

/// Make room in `out` for the file `path`: each directory on the way is a
/// real directory below `out` (a symbolic link or a file in its place is
/// removed, never followed, since `out` is the site's to replace), and
/// nothing is where the file goes.
fn clear_place(out: &Utf8Path, path: &str) -> Result<()> {
    let mut at = out.to_owned();
    let parts: Vec<&str> = path.split('/').collect();
    let (file, dirs) = parts.split_last().context("an empty output path")?;
    for dir in dirs {
        at.push(dir);
        match fs::symlink_metadata(&at) {
            Ok(meta) if meta.file_type().is_dir() => continue,
            Ok(_) => fs::remove_file(&at).with_context(|| format!("remove {at}"))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).with_context(|| format!("read {at}")),
        }
        fs::create_dir(&at).with_context(|| format!("create {at}"))?;
    }
    remove_entry(&at.join(file))
}

/// Write `bytes` to a new file `path` of `out` (see [`clear_place`]). The
/// file is created new, so one put in its place meanwhile makes the write
/// fail rather than be written through.
fn write_new(out: &Utf8Path, path: &str, bytes: &[u8]) -> Result<()> {
    use std::io::Write as _;
    clear_place(out, path)?;
    let target = out.join(path);
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .and_then(|mut file| file.write_all(bytes))
        .with_context(|| format!("write {target}"))
}

/// Remove the file `path` of `out`, and the directories it leaves empty.
/// A directory on the way that is a symbolic link or a file is removed
/// itself, never followed.
fn remove_output(out: &Utf8Path, path: &str) -> Result<()> {
    let mut at = out.to_owned();
    let parts: Vec<&str> = path.split('/').collect();
    let Some((file, dirs)) = parts.split_last() else {
        return Ok(());
    };
    for dir in dirs {
        at.push(dir);
        match fs::symlink_metadata(&at) {
            Ok(meta) if meta.file_type().is_dir() => {}
            Ok(_) => return fs::remove_file(&at).with_context(|| format!("remove {at}")),
            Err(_) => return Ok(()),
        }
    }
    remove_entry(&at.join(file))?;
    while at != out && at.starts_with(out) {
        if fs::remove_dir(&at).is_err() {
            break;
        }
        at.pop();
    }
    Ok(())
}

/// Whether `out` holds what the last build wrote there, as `written` says,
/// and nothing that could lead a write elsewhere: its [`MARKER`] and every
/// file written are regular files, and nothing below it is a symbolic
/// link. When it does not, the next build clears it and writes it all.
pub(super) fn intact(out: &Utf8Path, written: &Written) -> bool {
    if !is_plain_file(&out.join(MARKER)) {
        return false;
    }
    let mut stack = vec![out.to_owned()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            return false;
        };
        for entry in entries {
            let Ok(entry) = entry else { return false };
            let Ok(kind) = entry.file_type() else {
                return false;
            };
            let Ok(name) = entry.file_name().into_string() else {
                return false;
            };
            if kind.is_symlink() {
                return false;
            }
            if kind.is_dir() {
                stack.push(dir.join(name));
            }
        }
    }
    written.keys().all(|path| is_plain_file(&out.join(path)))
}

/// Check, before each build, that the output directory may be written:
/// it is not a symbolic link.
///
/// # Errors
///
/// Fails, with a problem, if it is one.
pub(super) fn check_out_dir(out: &Utf8Path) -> Result<()> {
    if fs::symlink_metadata(out).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(unsafe_output(
            out,
            "the output directory is a symbolic link",
            "give --out the real directory",
        ));
    }
    Ok(())
}

/// Copy the bytes of `from` to a new file `to`, which must not exist (see
/// [`clear_place`]). On Unix it gets the read
/// and write bits of `from`, less the umask, and never its execute or
/// special bits: a copied asset is never executable, and never readable by
/// more users than its source was. (`fs::copy` keeps the whole mode.)
fn copy_plain(from: &Utf8Path, to: &Utf8Path) -> std::io::Result<()> {
    let mut source = fs::File::open(from)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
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

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    fn dir(name: &str) -> Utf8PathBuf {
        let dir = Utf8PathBuf::from(std::env::temp_dir().to_string_lossy().into_owned())
            .join(format!("liminal-outputs-{}-{name}", std::process::id()));
        if dir.exists() {
            fs::remove_dir_all(&dir).unwrap();
        }
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn outputs(files: &[(&str, &str)]) -> Outputs {
        let mut outputs = Outputs::default();
        for (path, text) in files {
            let content = Content::Bytes(text.as_bytes().to_vec());
            outputs.add((*path).to_owned(), Some(content), path);
        }
        outputs
    }

    /// Writing, copying and removing files of the site replace a symbolic
    /// link in the way, at the file or at a directory above it, and never
    /// follow it.
    #[test]
    fn updates_never_follow_a_symbolic_link() {
        let out = dir("out");
        let outside = dir("outside");
        fs::create_dir_all(outside.join("d")).unwrap();
        fs::write(outside.join("page.html"), "outside").unwrap();
        fs::write(outside.join("d/page.html"), "outside").unwrap();
        fs::write(outside.join("d/gone.html"), "outside").unwrap();
        let source = outside.join("asset.png");
        fs::write(&source, "asset").unwrap();

        let mut written = Written::new();
        outputs(&[
            ("page.html", "1"),
            ("d/page.html", "1"),
            ("d/gone.html", "1"),
        ])
        .update(&out, &mut written, &mut |_| Vec::new())
        .unwrap();
        fs::remove_file(out.join("page.html")).unwrap();
        symlink(outside.join("page.html"), out.join("page.html")).unwrap();
        fs::remove_dir_all(out.join("d")).unwrap();
        symlink(outside.join("d"), out.join("d")).unwrap();
        symlink(outside.join("page.html"), out.join("copy.png")).unwrap();

        let mut next = outputs(&[("page.html", "2"), ("d/page.html", "2")]);
        next.add("copy.png".to_owned(), Some(Content::Copy(source)), "asset");
        next.update(&out, &mut written, &mut |_| Vec::new())
            .unwrap();

        for (path, text) in [
            ("page.html", "outside"),
            ("d/page.html", "outside"),
            ("d/gone.html", "outside"),
        ] {
            assert_eq!(
                fs::read_to_string(outside.join(path)).unwrap(),
                text,
                "{path}"
            );
        }
        for (path, text) in [
            ("page.html", "2"),
            ("d/page.html", "2"),
            ("copy.png", "asset"),
        ] {
            let kind = fs::symlink_metadata(out.join(path)).unwrap().file_type();
            assert!(kind.is_file(), "{path} is not a plain file");
            assert_eq!(fs::read_to_string(out.join(path)).unwrap(), text, "{path}");
        }
        assert!(
            !fs::symlink_metadata(out.join("d"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(!out.join("d/gone.html").exists());

        // A link left where an old file was is removed as a link.
        symlink(outside.join("d"), out.join("d/gone.html")).unwrap();
        written.insert("d/gone.html".to_owned(), None);
        outputs(&[("page.html", "2")])
            .update(&out, &mut written, &mut |_| Vec::new())
            .unwrap();
        assert!(fs::symlink_metadata(out.join("d/gone.html")).is_err());
        assert!(outside.join("d/page.html").exists());

        fs::remove_dir_all(&out).unwrap();
        fs::remove_dir_all(&outside).unwrap();
    }
}
