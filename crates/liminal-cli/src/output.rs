//! Writing a file that `-o` names, or that `lim fmt` rewrites: the text
//! goes to a new temporary file beside it, which is given the file's
//! permissions and renamed onto it, so a reader never sees half of it.
//!
//! The temporary file has a name no one can guess
//! (`.NAME.PID.RANDOM.lim-tmp`) and is made with `create_new`, so `lim`
//! never writes through an entry someone else put there, such as a
//! symbolic link; on Unix it is made readable by its owner only until it
//! is given its final permissions. Only what `lim` made is removed.

use std::fs::{File, OpenOptions, Permissions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use camino::{Utf8Path, Utf8PathBuf};

/// Where `lim convert -o PATH` and `lim compile -o PATH` write, and what
/// `lim fmt` rewrites: the file `PATH` names, through any symbolic links
/// `PATH` is, so a link is kept and the file it names is replaced.
pub(crate) struct Output {
    /// The path as given, for messages.
    pub(crate) given: Utf8PathBuf,
    /// The file it names, links followed.
    file: PathBuf,
    /// The permissions of the file, if it exists.
    permissions: Option<Permissions>,
}

impl Output {
    /// The output `path` for the source `source`, refused with a message if
    /// it is the source file, however spelled or linked, if it exists and
    /// is not a regular file, or if it may not be written.
    pub(crate) fn check(source: &Utf8Path, path: &Utf8Path) -> Result<Self, String> {
        Self::open(Some(source), path)
    }

    /// The file at `path`, to be replaced, refused with a message if it
    /// exists and is not a regular file, or may not be written.
    pub(crate) fn at(path: &Utf8Path) -> Result<Self, String> {
        Self::open(None, path)
    }

    fn open(source: Option<&Utf8Path>, path: &Utf8Path) -> Result<Self, String> {
        let file = follow_links(path.as_std_path()).map_err(|error| format!("{path}: {error}"))?;
        let permissions = match std::fs::metadata(&file) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(format!("{path}: {error}")),
            Ok(metadata) => {
                if let Some(source) = source
                    && same_file(source.as_std_path(), &file)
                {
                    return Err(format!(
                        "{source}: -o names the input file; write the output elsewhere"
                    ));
                }
                if !metadata.is_file() {
                    return Err(format!(
                        "{path}: not a regular file; lim replaces only a regular file"
                    ));
                }
                // Opening for writing, without truncating, changes nothing.
                if let Err(error) = OpenOptions::new().write(true).open(&file) {
                    return Err(if error.kind() == std::io::ErrorKind::PermissionDenied {
                        format!("{path}: not writable; lim will not replace it")
                    } else {
                        format!("{path}: {error}")
                    });
                }
                Some(metadata.permissions())
            }
        };
        Ok(Self {
            given: path.to_owned(),
            file,
            permissions,
        })
    }

    /// A new temporary file beside the file, to write the text to and then
    /// [`Temporary::keep`] in its place.
    pub(crate) fn temporary(&self) -> std::io::Result<Temporary> {
        Temporary::beside(&self.file, self.permissions.clone(), names(&self.file))
    }

    /// Replace the file with `bytes`.
    pub(crate) fn write(&self, bytes: &[u8]) -> Result<(), String> {
        self.temporary()
            .and_then(|mut temporary| {
                temporary.write_all(bytes)?;
                temporary.keep()
            })
            .map_err(|error| format!("{}: {error}", self.given))
    }
}

/// How many names [`Temporary::beside`] tries before it gives up.
const TRIES: usize = 8;

/// Counts the temporary names made, so no two of this process are alike.
static MADE: AtomicU64 = AtomicU64::new(0);

/// Names for a temporary file beside `target`, in its directory:
/// `.NAME.PID.RANDOM.lim-tmp`, where RANDOM comes from the seeds of
/// [`std::hash::RandomState`], which differ from process to process, the
/// count of names made, and the time.
fn names(target: &Path) -> impl FnMut() -> PathBuf + '_ {
    use std::hash::{BuildHasher as _, Hasher as _};
    move || {
        let mut hasher = std::hash::RandomState::new().build_hasher();
        hasher.write_u64(MADE.fetch_add(1, Ordering::Relaxed));
        hasher.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_nanos()),
        );
        let mut name = std::ffi::OsString::from(".");
        name.push(target.file_name().unwrap_or_default());
        name.push(format!(
            ".{}.{:016x}.lim-tmp",
            std::process::id(),
            hasher.finish()
        ));
        target.with_file_name(name)
    }
}

/// A temporary file `lim` made, to be renamed onto its target once the
/// text is written through it ([`Temporary::keep`]). Dropped before that,
/// it is removed.
pub(crate) struct Temporary {
    path: PathBuf,
    file: File,
    target: PathBuf,
    /// The target's permissions, to give the file before the rename.
    permissions: Option<Permissions>,
    kept: bool,
}

impl Temporary {
    /// Make a new temporary file for `target`, at the first of `names`
    /// that is free: `create_new` never opens an entry that is there, so
    /// it never writes through a symbolic link. On Unix the file is made
    /// readable by its owner only when it will be given `permissions`,
    /// the target's; otherwise with the mode any new file gets (0666 less
    /// the umask), as the target will have.
    fn beside(
        target: &Path,
        permissions: Option<Permissions>,
        mut names: impl FnMut() -> PathBuf,
    ) -> std::io::Result<Self> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(if permissions.is_some() { 0o600 } else { 0o666 });
        }
        for _ in 0..TRIES {
            let path = names();
            match options.open(&path) {
                Ok(file) => {
                    return Ok(Self {
                        path,
                        file,
                        target: target.to_owned(),
                        permissions,
                        kept: false,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("cannot make a temporary file beside it: {TRIES} new names were all taken"),
        ))
    }

    /// Give the file the target's permissions, through its handle, and
    /// rename it onto the target. On an error it is removed.
    pub(crate) fn keep(mut self) -> std::io::Result<()> {
        self.file.flush()?;
        if let Some(permissions) = &self.permissions {
            self.file.set_permissions(permissions.clone())?;
        }
        std::fs::rename(&self.path, &self.target)?;
        self.kept = true;
        Ok(())
    }
}

impl Write for Temporary {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.file.write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

impl Drop for Temporary {
    /// Remove the file, unless it was kept, and only if its name still
    /// names the file made.
    fn drop(&mut self) {
        if !self.kept && still_ours(&self.file, &self.path) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Whether `path` names the file `file` is open on, itself, not a link.
#[cfg(unix)]
fn still_ours(file: &File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    match (file.metadata(), std::fs::symlink_metadata(path)) {
        (Ok(open), Ok(named)) => open.dev() == named.dev() && open.ino() == named.ino(),
        _ => false,
    }
}

/// Whether `path` names the file `file` is open on: it is a file, not a
/// link.
#[cfg(not(unix))]
fn still_ours(_file: &File, path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|named| named.is_file())
}

/// `path` with symbolic links followed until it names something that is not
/// a link, or does not exist. A relative link is relative to its directory.
fn follow_links(path: &Path) -> std::io::Result<PathBuf> {
    let mut path = path.to_path_buf();
    // As many links as Linux follows.
    for _ in 0..40 {
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                let target = std::fs::read_link(&path)?;
                path = match path.parent() {
                    Some(parent) if target.is_relative() => parent.join(target),
                    _ => target,
                };
            }
            _ => return Ok(path),
        }
    }
    Err(std::io::Error::other("too many levels of symbolic links"))
}

/// Whether `a` and `b` are the same file: the same device and inode, so a
/// hard link or a symbolic link to the file counts.
#[cfg(unix)]
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

/// Whether `a` and `b` are the same file, by their canonical paths.
#[cfg(not(unix))]
fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh, empty directory for one test.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lim-output-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The names in `dir`, sorted.
    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn names_are_hidden_beside_the_target_and_never_repeat() {
        let target = Path::new("docs/a.md");
        let mut next = names(target);
        let (first, second) = (next(), next());
        assert_ne!(first, second);
        for path in [&first, &second] {
            assert_eq!(path.parent(), Some(Path::new("docs")));
            let name = path.file_name().unwrap().to_str().unwrap();
            let pid = std::process::id().to_string();
            let parts: Vec<&str> = name.split('.').collect();
            assert_eq!(parts[..4], ["", "a", "md", pid.as_str()], "{name}");
            assert_eq!(parts[4].len(), 16, "{name}");
            assert_eq!(parts[5], "lim-tmp", "{name}");
        }
    }

    /// An entry at a name, even a symbolic link to a file the attacker
    /// wants written, is passed over for the next name, and the file it
    /// points to is never touched.
    #[cfg(unix)]
    #[test]
    fn a_planted_link_is_never_followed() {
        let dir = scratch("planted");
        let victim = dir.join("victim");
        std::fs::write(&victim, "keep me\n").unwrap();
        let target = dir.join("out.md");
        let planted = [
            dir.join(".out.md.planted.lim-tmp"),
            dir.join("out.md.lim-tmp"),
        ];
        for link in &planted {
            std::os::unix::fs::symlink(&victim, link).unwrap();
        }
        let mut offered = planted
            .iter()
            .cloned()
            .chain([dir.join(".out.md.free.lim-tmp")]);
        let mut temporary = Temporary::beside(&target, None, || offered.next().unwrap()).unwrap();
        temporary.write_all(b"new\n").unwrap();
        temporary.keep().unwrap();
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep me\n");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "new\n");
        for link in &planted {
            assert!(std::fs::symlink_metadata(link).unwrap().is_symlink());
        }

        // When every name is taken, it gives up, and makes nothing.
        let taken = dir.join(".out.md.taken.lim-tmp");
        std::os::unix::fs::symlink(&victim, &taken).unwrap();
        let error = Temporary::beside(&target, None, || taken.clone())
            .err()
            .unwrap();
        assert!(error.to_string().contains("were all taken"), "{error}");
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep me\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A temporary file that is dropped, or whose rename fails, is removed,
    /// and nothing else is.
    #[test]
    fn a_failed_write_leaves_no_temporary_file() {
        let dir = scratch("failed");
        let target = dir.join("out.md");
        let mut temporary = Temporary::beside(&target, None, names(&target)).unwrap();
        temporary.write_all(b"half").unwrap();
        drop(temporary);
        assert_eq!(names_in(&dir), Vec::<String>::new());

        // A directory, not empty, cannot be renamed over.
        let busy = dir.join("busy");
        std::fs::create_dir(&busy).unwrap();
        std::fs::write(busy.join("inside"), "x").unwrap();
        let mut temporary = Temporary::beside(&busy, None, names(&busy)).unwrap();
        temporary.write_all(b"text").unwrap();
        assert!(temporary.keep().is_err());
        assert_eq!(names_in(&dir), ["busy"]);
        assert_eq!(names_in(&busy), ["inside"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The output keeps the mode of the file it replaces, and a new one
    /// gets the mode any new file gets, as with `std::fs::write`.
    #[cfg(unix)]
    #[test]
    fn the_output_keeps_the_old_mode_or_gets_the_usual_one() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = scratch("modes");
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
        let old = Utf8PathBuf::from_path_buf(dir.join("old.md")).unwrap();
        std::fs::write(&old, "old\n").unwrap();
        std::fs::set_permissions(&old, Permissions::from_mode(0o640)).unwrap();
        Output::at(&old).unwrap().write(b"new\n").unwrap();
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "new\n");
        assert_eq!(mode(old.as_std_path()), 0o640);

        let usual = dir.join("usual.md");
        std::fs::write(&usual, "").unwrap();
        let new = Utf8PathBuf::from_path_buf(dir.join("new.md")).unwrap();
        Output::at(&new).unwrap().write(b"new\n").unwrap();
        assert_eq!(mode(new.as_std_path()), mode(&usual));
        assert_eq!(names_in(&dir), ["new.md", "old.md", "usual.md"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
