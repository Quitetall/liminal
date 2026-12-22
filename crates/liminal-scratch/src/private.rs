//! A fresh directory no one else can have made first: for the site
//! `lim serve` writes, and the one the language server's preview writes.
//!
//! A directory in the shared temporary directory whose name can be guessed
//! can be made beforehand by another user, who then owns what is written
//! into it. [`private_dir`] gives each directory a random name, creates it
//! itself (an existing directory is never taken for it) and, on Unix, lets
//! only its owner in.

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// How many names are tried before giving up.
const TRIES: usize = 64;

/// 20 hexadecimal digits that cannot be guessed: a hash of the operating
/// system's randomness (through [`RandomState`]), the process, the time and
/// a counter.
fn random_suffix() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut hasher = blake3::Hasher::new();
    hasher.update(&RandomState::new().hash_one(0u8).to_le_bytes());
    hasher.update(&std::process::id().to_le_bytes());
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    hasher.update(&now.as_nanos().to_le_bytes());
    hasher.update(&COUNTER.fetch_add(1, Ordering::Relaxed).to_le_bytes());
    hasher.update(format!("{:?}", std::thread::current().id()).as_bytes());
    hasher.finalize().to_hex()[..20].to_owned()
}

/// Makes a new directory in `base` named `prefix` and a random suffix, and
/// returns its path. It is created exclusively: if the name is taken, by a
/// directory or anything else, another is tried, and an existing directory
/// is never returned. On Unix its mode is `0o700`. `base` must exist. The
/// caller removes the directory.
///
/// # Errors
///
/// If the directory cannot be created, such as when `base` does not exist
/// or cannot be written.
pub fn private_dir(base: &Path, prefix: &str) -> io::Result<PathBuf> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(false);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    for _ in 0..TRIES {
        let path = base.join(format!("{prefix}{}", random_suffix()));
        match builder.create(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!("no free directory name in {}", base.display()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_directory_is_new_and_private() {
        let base = crate::ScratchDir::new("private-dir").expect("base");
        let a = private_dir(base.as_ref(), "x-").expect("a");
        let b = private_dir(base.as_ref(), "x-").expect("b");
        assert_ne!(a, b);
        for dir in [&a, &b] {
            assert!(dir.is_dir());
            assert_eq!(std::fs::read_dir(dir).expect("read").count(), 0);
            let name = dir.file_name().and_then(|n| n.to_str()).expect("name");
            assert!(name.starts_with("x-") && name.len() == 22, "{name}");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(dir).expect("meta").permissions().mode();
                assert_eq!(mode & 0o777, 0o700);
            }
        }
    }

    #[test]
    fn the_base_must_exist() {
        let base = crate::ScratchDir::new("private-dir-base").expect("base");
        let missing = Path::new(base.as_ref() as &Path).join("missing");
        assert!(private_dir(&missing, "x-").is_err());
        assert!(!missing.exists(), "the base was made");
    }

    #[test]
    fn suffixes_differ() {
        let suffixes: std::collections::BTreeSet<String> =
            (0..100).map(|_| random_suffix()).collect();
        assert_eq!(suffixes.len(), 100);
    }
}
