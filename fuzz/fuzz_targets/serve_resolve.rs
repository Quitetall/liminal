//! The request paths of `lim serve`: any target resolves to a file inside
//! the site, a redirect to a plain path of it, or nothing, and never
//! panics. The site has a symbolic link out of it, to a file and to a
//! directory, which must never be served.
//!
//! Checks: a file served is in the site, with symbolic links resolved, and
//! is a file; a redirect's location is a path of printable ASCII that
//! starts with one `/` and ends with one, so it cannot leave the site or
//! carry a header.

#![no_main]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use liminal_cli::serve::{Resolved, resolve};

/// The site, and where it really is, made once.
fn site() -> &'static (PathBuf, PathBuf) {
    static SITE: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();
    SITE.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("liminal-fuzz-serve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let site = dir.join("site");
        for name in [
            "index.html",
            "a.html",
            "sub/index.html",
            "sub/b.css",
            "café menu/index.html",
            "nested/deep/index.html",
            "no-index/x.txt",
        ] {
            let path = site.join(name);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
            std::fs::write(path, name).expect("write");
        }
        std::fs::create_dir_all(dir.join("outside")).expect("dirs");
        std::fs::write(dir.join("outside/secret.html"), "secret").expect("write");
        std::fs::write(dir.join("outside/index.html"), "secret").expect("write");
        #[cfg(unix)]
        {
            let link = std::os::unix::fs::symlink;
            link(dir.join("outside/secret.html"), site.join("out.html")).expect("link");
            link(dir.join("outside"), site.join("out")).expect("link");
        }
        let real = std::fs::canonicalize(&site).expect("the site");
        (site, real)
    })
}

fn inside(path: &Path, real: &Path) -> bool {
    std::fs::canonicalize(path).is_ok_and(|path| path.starts_with(real))
}

fuzz_target!(|data: &[u8]| {
    let target = String::from_utf8_lossy(data);
    let (site, real) = site();
    match resolve(site, &target) {
        Resolved::File(path) => {
            assert!(
                inside(&path, real),
                "{target:?} served {path:?}, outside the site"
            );
            assert!(path.is_file(), "{target:?} served {path:?}, not a file");
        }
        Resolved::Redirect(location) => {
            assert!(
                location.starts_with('/') && !location.starts_with("//") && location.ends_with('/'),
                "{target:?} redirected to {location:?}"
            );
            assert!(
                location.bytes().all(|byte| byte.is_ascii_graphic()),
                "{target:?} redirected to {location:?}, not printable ASCII"
            );
        }
        Resolved::NotFound | Resolved::Refused => {}
    }
});
