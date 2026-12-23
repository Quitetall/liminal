//! Self-deleting temporary directories (M17.5 F-12).
//!
//! Every test, harness and throwaway store in this workspace used to build its
//! own scratch path with `std::env::temp_dir().join(format!(...))` and never
//! remove it — 27 such sites across 21 files, producing about 90 distinct
//! directory prefixes. One `cargo test --workspace --all-targets` leaked **250
//! directories, roughly 400 MB**, and nothing ever cleaned them up.
//!
//! That is not untidiness. Three consequences made it load-bearing:
//!
//! 1. **It blocked the mutation campaign.** `cargo mutants --workspace` reports
//!    2915 mutants and runs the suite once per mutant: 2915 × 400 MB ≈ 1.1 TB of
//!    scratch. The campaign exhausts any filesystem long before it finishes, and
//!    the HAQP-1 kill-rate measurement cannot be taken without it.
//! 2. **It took `just ci` down twice**, with `No space left on device` on tests
//!    that pass in isolation. A suite whose result depends on how many times it
//!    has been run before is the same defect class as F-11.
//! 3. `/tmp` is tmpfs here, so the leak is resident in RAM.
//!
//! # Retention policy
//!
//! Deleting scratch unconditionally would throw away exactly the evidence a
//! failed replay needs, which is presumably why nothing deleted it. So:
//!
//! - **the test failed** — retained. [`ScratchDir::drop`] checks
//!   [`std::thread::panicking`], so a panicking test keeps its whole file world
//!   for post-mortem. This is the common case for debugging and needs no flag,
//!   no foresight, and no rerun.
//! - **`LIMINAL_KEEP_SCRATCH` is set** — retained, for watching a *passing* run.
//! - **otherwise** — deleted.
//!
//! Nothing that could be wanted from a failure is discarded, and success does
//! not accumulate. Directory paths are always printed when retained, so a
//! failing run says where its evidence went.
//!
//! One kind of directory is exempt. [`ScratchDir::new_unretained`] makes one
//! whose contents must not outlive their use, such as a replay workspace
//! holding a locked corpus's trace (ADR-0028). It is deleted on drop whatever
//! happened, a panic and `LIMINAL_KEEP_SCRATCH` included, and nothing printed
//! names it.
//!
//! # Known limit
//!
//! `Drop` does not run when a process is killed or aborts. The crash-injection
//! suite deliberately raises `SIGABRT`, so those few directories still leak by
//! design — a handful per run, against the 250 this removes. Cleaning them would
//! require the parent to own the path, which is a larger change than F-12 needs.

mod private;

use std::sync::atomic::{AtomicUsize, Ordering};

use camino::{Utf8Path, Utf8PathBuf};

pub use private::private_dir;

/// Set to any non-empty value to keep scratch directories from passing runs.
pub const KEEP_ENV: &str = "LIMINAL_KEEP_SCRATCH";

/// Distinguishes directories created within one process in the same
/// millisecond; the pid and timestamp separate processes from each other.
static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A temporary directory that removes itself unless the test failed.
///
/// Derefs to [`Utf8Path`], so it can be passed anywhere a path is expected.
/// Keep the value alive for as long as the directory is needed: dropping it is
/// what deletes the directory.
#[derive(Debug)]
pub struct ScratchDir {
    path: Utf8PathBuf,
    keep: bool,
    /// False for [`ScratchDir::new_unretained`]: deleted on drop whatever
    /// happened.
    retainable: bool,
}

impl ScratchDir {
    /// Create a fresh scratch directory tagged with `label`.
    ///
    /// # Errors
    /// If the directory cannot be created.
    pub fn new(label: &str) -> std::io::Result<Self> {
        Self::create(label, true)
    }

    /// Create a fresh scratch directory tagged with `label` that is never
    /// retained. Dropping it deletes it even while the thread is panicking
    /// and even with [`KEEP_ENV`] set, [`ScratchDir::keep`] has no effect on
    /// it, and nothing this crate prints names it. It is for contents that
    /// must not outlive their use, such as a replay workspace holding a
    /// locked corpus's trace (ADR-0028). Anyone who lists the temp dir sees
    /// its name while it exists, so `label` should name nothing in it. Like
    /// any scratch dir, it is left behind by a process that is killed or
    /// aborts (see the known limit above).
    ///
    /// # Errors
    /// If the directory cannot be created.
    pub fn new_unretained(label: &str) -> std::io::Result<Self> {
        Self::create(label, false)
    }

    fn create(label: &str, retainable: bool) -> std::io::Result<Self> {
        let base = Utf8PathBuf::from_path_buf(std::env::temp_dir()).map_err(|path| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("temp dir is not UTF-8: {}", path.display()),
            )
        })?;
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let path = base.join(format!(
            "liminal-{label}-{}-{unique}-{nanos:x}",
            std::process::id()
        ));
        // A previous run that aborted before `Drop` could have left this exact
        // path behind only if pid, counter and nanosecond all collided; clear it
        // anyway so a stale world can never be mistaken for a fresh one.
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path)?;
        Ok(Self {
            path,
            keep: false,
            retainable,
        })
    }

    /// The directory's path.
    #[must_use]
    pub fn path(&self) -> &Utf8Path {
        &self.path
    }

    /// Retain this directory even if the run succeeds. Has no effect on a
    /// directory from [`ScratchDir::new_unretained`].
    pub fn keep(&mut self) {
        self.keep = true;
    }

    // NOTE: there is deliberately no `into_path`/`leak` escape hatch. An earlier
    // draft had one "for the rare caller that must outlive the guard"; no such
    // caller exists, and a public method whose entire purpose is to reintroduce
    // F-12 is an attractive nuisance in a crate that exists to close it. Add one
    // only alongside the call site that genuinely needs it.
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        // An unretained directory's contents must not outlive their use, so
        // it goes whatever happened, and nothing names it.
        if !self.retainable {
            let _ = std::fs::remove_dir_all(&self.path);
            return;
        }
        // A panicking test keeps its evidence. This is the whole reason the
        // directories were never deleted in the first place, and it costs
        // nothing to preserve.
        if self.keep || std::thread::panicking() || std::env::var_os(KEEP_ENV).is_some() {
            eprintln!("scratch retained: {}", self.path);
            return;
        }
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

impl std::ops::Deref for ScratchDir {
    type Target = Utf8Path;
    fn deref(&self) -> &Self::Target {
        &self.path
    }
}

impl std::fmt::Display for ScratchDir {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.path)
    }
}

impl AsRef<Utf8Path> for ScratchDir {
    fn as_ref(&self) -> &Utf8Path {
        &self.path
    }
}

impl AsRef<std::path::Path> for ScratchDir {
    fn as_ref(&self) -> &std::path::Path {
        self.path.as_std_path()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_successful_run_leaves_nothing_behind() {
        let path = {
            let dir = ScratchDir::new("selftest-clean").expect("create");
            std::fs::write(dir.join("world.txt"), b"content").expect("write");
            assert!(dir.path().is_dir());
            dir.path().to_owned()
        };
        assert!(
            !path.exists(),
            "scratch survived a passing run at {path}; the F-12 leak is back"
        );
    }

    /// The retention half. If this stopped holding, a failing test would delete
    /// the file world needed to diagnose it — which is why nothing deleted
    /// scratch before F-12, and the property that makes deletion safe.
    #[test]
    fn a_failing_run_keeps_its_evidence() {
        let captured = std::sync::Mutex::new(None);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let dir = ScratchDir::new("selftest-panic").expect("create");
            std::fs::write(dir.join("world.txt"), b"evidence").expect("write");
            *captured.lock().expect("lock") = Some(dir.path().to_owned());
            panic!("deliberate failure, so `Drop` runs while panicking");
        }));
        assert!(result.is_err(), "the closure must panic");

        let path = captured
            .lock()
            .expect("lock")
            .clone()
            .expect("the scratch path was recorded before the panic");
        assert!(
            path.is_dir(),
            "scratch at {path} was deleted while the thread was panicking, \
             discarding the evidence a failed replay exists to provide"
        );
        std::fs::remove_dir_all(&path).expect("clean up the selftest");
    }

    /// An unretained directory is deleted even by a failing run: its
    /// contents, such as a locked corpus's trace, must not outlive their use.
    #[test]
    fn an_unretained_dir_is_removed_even_while_panicking() {
        let captured = std::sync::Mutex::new(None);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let dir = ScratchDir::new_unretained("selftest-unretained-panic").expect("create");
            std::fs::write(dir.join("world.txt"), b"withheld").expect("write");
            *captured.lock().expect("lock") = Some(dir.path().to_owned());
            panic!("deliberate failure, so `Drop` runs while panicking");
        }));
        assert!(result.is_err(), "the closure must panic");

        let path = captured
            .lock()
            .expect("lock")
            .clone()
            .expect("the scratch path was recorded before the panic");
        let survived = path.exists();
        if survived {
            std::fs::remove_dir_all(&path).expect("clean up the selftest");
        }
        assert!(
            !survived,
            "unretained scratch at {path} survived a panicking run"
        );
    }

    /// Set in a child run of a keep-env test below. Edition 2024 makes
    /// `std::env::set_var` unsafe and the workspace forbids unsafe code, so
    /// a test cannot set [`KEEP_ENV`] for itself: it runs itself again in a
    /// child process with the variable set.
    const CHILD_ENV: &str = "LIMINAL_SCRATCH_SELFTEST_CHILD";

    /// Precedes the child's scratch path on its stdout.
    const CHILD_PATH: &str = "selftest scratch at: ";

    /// In a child run (`CHILD_ENV` set): creates a scratch dir with
    /// `create`, writes a file into it, prints its path, drops it and
    /// returns true. Otherwise returns false.
    fn ran_as_child(create: impl FnOnce() -> std::io::Result<ScratchDir>) -> bool {
        if std::env::var_os(CHILD_ENV).is_none() {
            return false;
        }
        let dir = create().expect("create");
        std::fs::write(dir.join("world.txt"), b"content").expect("write");
        println!("\n{CHILD_PATH}{dir}");
        true
    }

    /// Runs `test`, a test in this binary, again in a child process with
    /// [`KEEP_ENV`] set. Returns the path of the scratch dir the child
    /// dropped, and the child's stderr.
    fn rerun_with_keep_env(test: &str) -> (Utf8PathBuf, String) {
        let exe = std::env::current_exe().expect("this test binary");
        let output = std::process::Command::new(exe)
            .args([test, "--exact", "--nocapture", "--test-threads=1"])
            .env(KEEP_ENV, "1")
            .env(CHILD_ENV, "1")
            .output()
            .expect("run the child");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(
            output.status.success(),
            "the child run of {test} failed:\n{stdout}\n{stderr}"
        );
        let Some((_, path)) = stdout.lines().find_map(|line| line.split_once(CHILD_PATH)) else {
            panic!("the child run of {test} printed no scratch path:\n{stdout}");
        };
        (Utf8PathBuf::from(path.trim_end()), stderr)
    }

    /// With `LIMINAL_KEEP_SCRATCH` set an unretained directory is still
    /// deleted, and nothing printed names it.
    #[test]
    fn an_unretained_dir_is_removed_and_unnamed_with_the_keep_env_set() {
        if ran_as_child(|| ScratchDir::new_unretained("selftest-unretained-keep")) {
            return;
        }
        let (path, stderr) = rerun_with_keep_env(
            "tests::an_unretained_dir_is_removed_and_unnamed_with_the_keep_env_set",
        );
        let survived = path.exists();
        if survived {
            std::fs::remove_dir_all(&path).expect("clean up the selftest");
        }
        assert!(
            !survived,
            "unretained scratch at {path} survived with {KEEP_ENV} set"
        );
        assert!(
            !stderr.contains(path.as_str()),
            "the child's stderr names its unretained scratch:\n{stderr}"
        );
    }

    /// The default is unchanged: with `LIMINAL_KEEP_SCRATCH` set, a passing
    /// run keeps its scratch dir and prints where.
    #[test]
    fn a_dir_is_kept_and_named_with_the_keep_env_set() {
        if ran_as_child(|| ScratchDir::new("selftest-keep-env")) {
            return;
        }
        let (path, stderr) =
            rerun_with_keep_env("tests::a_dir_is_kept_and_named_with_the_keep_env_set");
        let kept = path.is_dir();
        if kept {
            std::fs::remove_dir_all(&path).expect("clean up the selftest");
        }
        assert!(kept, "scratch at {path} was deleted with {KEEP_ENV} set");
        assert!(
            stderr.contains(&format!("scratch retained: {path}")),
            "the child did not print where it kept its scratch:\n{stderr}"
        );
    }

    #[test]
    fn distinct_calls_get_distinct_directories() {
        let a = ScratchDir::new("selftest-unique").expect("a");
        let b = ScratchDir::new("selftest-unique").expect("b");
        assert_ne!(a.path(), b.path());
    }
}
