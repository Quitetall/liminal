//! Writing a file that `-o` names, or that `lim fmt` rewrites: the text
//! goes to a temporary file beside it, which is given the file's
//! permissions and renamed onto it, so a reader never sees half of it.

use camino::{Utf8Path, Utf8PathBuf};

/// Where `lim convert -o PATH` and `lim compile -o PATH` write, and what
/// `lim fmt` rewrites: the file `PATH` names, through any symbolic links,
/// so a link is kept and the file it names is replaced.
pub(crate) struct Output {
    /// The path as given, for messages.
    pub(crate) given: Utf8PathBuf,
    /// The file it names, links followed.
    pub(crate) file: std::path::PathBuf,
    /// The permissions of the file, if it exists.
    pub(crate) permissions: Option<std::fs::Permissions>,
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
                if let Err(error) = std::fs::OpenOptions::new().write(true).open(&file) {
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

    /// The temporary file the text is written to before it is renamed.
    pub(crate) fn temporary(&self) -> std::path::PathBuf {
        let mut name = self.file.file_name().unwrap_or_default().to_os_string();
        name.push(".lim-tmp");
        self.file.with_file_name(name)
    }

    /// Replace the file with `bytes`.
    pub(crate) fn write(&self, bytes: &[u8]) -> Result<(), String> {
        let temporary = self.temporary();
        let written = std::fs::write(&temporary, bytes)
            .and_then(|()| match &self.permissions {
                Some(permissions) => std::fs::set_permissions(&temporary, permissions.clone()),
                None => Ok(()),
            })
            .and_then(|()| std::fs::rename(&temporary, &self.file));
        if written.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        written.map_err(|error| format!("{}: {error}", self.given))
    }
}

/// `path` with symbolic links followed until it names something that is not
/// a link, or does not exist. A relative link is relative to its directory.
fn follow_links(path: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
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
fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

/// Whether `a` and `b` are the same file, by their canonical paths.
#[cfg(not(unix))]
fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}
