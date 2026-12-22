//! Running a program under limits, as `lim run` and `lim make` do: by a
//! deadline, keeping at most so many bytes of each of its standard output
//! and standard error, and stopping everything it started when it ends.
//!
//! The program's standard input is empty. Its output is read as it comes,
//! and what is past the cap is read and dropped, so a program that prints
//! much neither fills `lim`'s memory nor stalls on a full pipe. On Unix the
//! program starts in a process group of its own (`effects::Group`),
//! and the whole group is killed once the program exits or the deadline
//! passes, so nothing it left running in the background outlives it, or
//! holds its pipes open. Elsewhere only the program itself is killed, and
//! output not read a short while after it exits is given up.

use std::io::Read;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use camino::{Utf8Path, Utf8PathBuf};

/// The environment variables a block of `lim run`, its compiler, and a
/// tool asked its version see, if `lim` has them, besides those whose
/// names start `LC_` and those given with `lim run --env`: what a program needs to find its tools, its home and its
/// language, and where rustup and elan keep the toolchains. Every other
/// variable, such as a token for a cloud service, is left out.
pub const PASSED: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "LANGUAGE",
    "TZ",
    "TMPDIR",
    "RUSTUP_HOME",
    "RUSTUP_TOOLCHAIN",
    "CARGO_HOME",
    "ELAN_HOME",
    "SDKROOT",
];

/// What Windows programs and compilers need, passed on there besides
/// [`PASSED`].
#[cfg(windows)]
pub const PASSED_ON_WINDOWS: &[&str] = &[
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "PATHEXT",
    "COMSPEC",
    "APPDATA",
    "LOCALAPPDATA",
    "INCLUDE",
    "LIB",
    "LIBPATH",
];

/// Give `command` a clean environment: only the variables of [`PASSED`]
/// (and on Windows `PASSED_ON_WINDOWS`), those whose names start `LC_`,
/// and those named in `more`, as `lim` has them.
pub fn clean_environment(command: &mut Command, more: &[String]) {
    command.env_clear();
    #[cfg(windows)]
    let windows = PASSED_ON_WINDOWS.iter().copied();
    #[cfg(not(windows))]
    let windows = std::iter::empty::<&str>();
    let named = PASSED
        .iter()
        .copied()
        .chain(windows)
        .chain(more.iter().map(String::as_str));
    for name in named {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    for (name, value) in std::env::vars_os() {
        if name.to_str().is_some_and(|name| name.starts_with("LC_")) {
            command.env(name, value);
        }
    }
}

/// How long, after the program exits, its output may take to be read.
const DRAIN: Duration = Duration::from_secs(2);

/// What a program printed and how it ended.
#[derive(Debug, Default)]
pub struct Ran {
    /// The first bytes of its standard output.
    pub stdout: Vec<u8>,
    /// The first bytes of its standard error.
    pub stderr: Vec<u8>,
    /// Whether it printed more to standard output than was kept.
    pub stdout_cut: bool,
    /// Whether it printed more to standard error than was kept.
    pub stderr_cut: bool,
    /// How it ended; `None` if it was stopped at the deadline.
    pub status: Option<ExitStatus>,
}

impl Ran {
    /// Whether it was stopped at the deadline.
    #[must_use]
    pub fn timed_out(&self) -> bool {
        self.status.is_none()
    }

    /// Whether it ended by itself with status 0.
    #[must_use]
    pub fn success(&self) -> bool {
        self.status.is_some_and(|status| status.success())
    }
}

/// Read `pipe` to its end, keeping the first `cap` bytes: the bytes and
/// whether there were more.
fn drain(mut pipe: impl Read, cap: usize) -> (Vec<u8>, bool) {
    let mut kept = Vec::new();
    let mut cut = false;
    let mut buffer = [0_u8; 8192];
    loop {
        match pipe.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                let room = cap.saturating_sub(kept.len());
                kept.extend_from_slice(&buffer[..read.min(room)]);
                cut |= read > room;
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    (kept, cut)
}

/// Start reading `child`'s output on threads of their own, each sending
/// what it read, with which stream it was (0 for standard output), to
/// what is returned.
fn readers(child: &mut Child, cap: usize) -> mpsc::Receiver<(usize, Vec<u8>, bool)> {
    let (sender, receiver) = mpsc::channel();
    let pipes: [Option<Box<dyn Read + Send>>; 2] = [
        child
            .stdout
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
    ];
    for (which, pipe) in pipes.into_iter().enumerate() {
        let reader = sender.clone();
        let read = move || {
            let (kept, cut) = pipe.map_or_else(|| (Vec::new(), false), |pipe| drain(pipe, cap));
            let _ = reader.send((which, kept, cut));
        };
        if std::thread::Builder::new()
            .name("lim-output".to_owned())
            .spawn(read)
            .is_err()
        {
            let _ = sender.send((which, Vec::new(), false));
        }
    }
    receiver
}

/// Run `command` until it exits or `deadline` passes, keeping at most `cap`
/// bytes of each of its standard output and standard error. The caller
/// sets its program, arguments, directory and environment; its standard
/// streams are set here.
///
/// # Errors
///
/// Fails if the program cannot be started, as when it is not installed, or
/// waiting for it fails.
pub fn run(command: &mut Command, deadline: Instant, cap: usize) -> std::io::Result<Ran> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    let group = crate::effects::Group::start().ok();
    #[cfg(unix)]
    if let Some(group) = &group {
        group.admit(command);
    }
    let mut child = command.spawn()?;
    let output = readers(&mut child, cap);
    let mut pause = Duration::from_millis(1);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() >= deadline => break None,
            Ok(None) => {
                std::thread::sleep(pause.min(deadline.saturating_duration_since(Instant::now())));
                pause = (pause * 2).min(Duration::from_millis(20));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
    };
    // Whatever the program started goes with it.
    #[cfg(unix)]
    drop(group);
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let mut ran = Ran {
        status,
        ..Ran::default()
    };
    let until = Instant::now() + DRAIN;
    for _ in 0..2 {
        let Ok((which, kept, cut)) =
            output.recv_timeout(until.saturating_duration_since(Instant::now()))
        else {
            break;
        };
        if which == 0 {
            (ran.stdout, ran.stdout_cut) = (kept, cut);
        } else {
            (ran.stderr, ran.stderr_cut) = (kept, cut);
        }
    }
    Ok(ran)
}

/// The directories the scratch directories of `lim run`, `lim make` and
/// [`probe`] may be made in, the first choice first: [`Scratch::named`]
/// uses the first one that passes its checks. Compilers run in them, and
/// rustup and elan look for a toolchain file in every directory above the
/// one they run in, so none of those may be one other users can write to.
///
/// `$TMPDIR`, if it is set: the user chose it. Then, on Unix, a directory
/// of the user's alone: `$XDG_RUNTIME_DIR` (on Linux and others but
/// macOS) if it is the user's and private, and `$XDG_CACHE_HOME/liminal/
/// scratch` or `~/.cache/liminal/scratch`, made private; not `/tmp`, which
/// everyone can write to. So a `TMPDIR` of `/tmp` is passed over, not
/// refused. Elsewhere, the system's temporary directory, which on Windows
/// is the user's own.
#[must_use]
pub fn scratch_bases() -> Vec<std::path::PathBuf> {
    let mut bases: Vec<std::path::PathBuf> = std::env::var_os("TMPDIR")
        .filter(|dir| !dir.is_empty())
        .map(Into::into)
        .into_iter()
        .collect();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        use std::path::PathBuf;
        let absolute = |name: &str| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|dir| dir.is_absolute())
        };
        #[cfg(not(target_vendor = "apple"))]
        if let Some(dir) = absolute("XDG_RUNTIME_DIR") {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            let me = std::fs::metadata("/proc/self").ok().map(|meta| meta.uid());
            // Private: no permission bits for its group or others.
            #[allow(clippy::verbose_bit_mask)]
            let private = |mode: u32| mode & 0o077 == 0;
            let mine = std::fs::metadata(&dir).is_ok_and(|meta| {
                meta.is_dir()
                    && private(meta.permissions().mode())
                    && me.is_none_or(|me| meta.uid() == me)
            });
            if mine {
                bases.push(dir);
            }
        }
        let cache =
            absolute("XDG_CACHE_HOME").or_else(|| absolute("HOME").map(|home| home.join(".cache")));
        if let Some(cache) = cache {
            let dir = cache.join("liminal").join("scratch");
            // Made if it can be; Scratch::named says why if it cannot.
            let _ = std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&dir);
            bases.push(dir);
        }
    }
    #[cfg(not(unix))]
    bases.push(std::env::temp_dir());
    bases
}

/// The first directory, from the top, of `base`, a canonical path, and
/// those that hold it, that a user other than `me` can make a file in: one
/// that is not a directory, that is owned by a user other than root and
/// `me`, or that its group or everyone may write to. The sticky bit does
/// not help: it keeps others from removing files, not from making new
/// ones.
///
/// # Errors
///
/// If a directory cannot be looked at: it is then not known to be safe.
#[cfg(unix)]
pub fn others_can_write(
    base: &std::path::Path,
    me: u32,
) -> std::io::Result<Option<std::path::PathBuf>> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let mut above: Vec<&std::path::Path> = base.ancestors().collect();
    above.reverse();
    for place in above {
        let meta = std::fs::symlink_metadata(place)?;
        let owner = meta.uid();
        let shared =
            !meta.is_dir() || (owner != 0 && owner != me) || meta.permissions().mode() & 0o022 != 0;
        if shared {
            return Ok(Some(place.to_owned()));
        }
    }
    Ok(None)
}

/// Whether `dir`, a directory just made in `base`, a canonical path, is
/// this process's user's, in a place no other user can write to: `Some`
/// directory another user can make a file in, if there is one.
///
/// This user is the owner of a file made new in `dir`, as its open file
/// says, whatever has happened to the path since. Someone who can write
/// to `base` could still swap `dir` under it, which is why such a base is
/// refused.
#[cfg(unix)]
fn trusted(
    base: &std::path::Path,
    dir: &std::path::Path,
) -> std::io::Result<Option<std::path::PathBuf>> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let probe = dir.join(".lim-uid");
    let made = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&probe);
    let me = made.and_then(|file| file.metadata()).map(|meta| meta.uid());
    let _ = std::fs::remove_file(&probe);
    let me = me?;
    if let Some(shared) = others_can_write(base, me)? {
        return Ok(Some(shared));
    }
    if std::fs::symlink_metadata(dir)?.uid() != me {
        return Ok(Some(dir.to_owned()));
    }
    Ok(None)
}

/// A scratch directory, removed when dropped.
#[derive(Debug)]
pub struct Scratch(Utf8PathBuf);

impl Scratch {
    /// A new directory in the first of [`scratch_bases`] that passes these
    /// checks, its name starting `prefix`,
    /// made by this call and by no one else: its name is unpredictable, and
    /// making it fails if anything is already there, so no one can have put
    /// a directory or a link in its place. The base is made canonical
    /// first, and the directory is made there. On Unix this process's user
    /// is then learned from a file it makes in it, and the directory is
    /// removed and refused if it is not that user's, or if another user can
    /// write to the base or to a directory above it (see
    /// [`others_can_write`]), or if that cannot be told. Nothing runs in it
    /// before that. Only its owner may use it.
    ///
    /// # Errors
    ///
    /// Says why it could not be made, or why it is refused, in the first
    /// of the [`scratch_bases`], when none of them will do.
    pub fn named(prefix: &str) -> Result<Self, String> {
        let mut refused = None;
        for base in scratch_bases() {
            match Self::made_in(&base, prefix) {
                Ok(scratch) => return Ok(scratch),
                Err(why) => {
                    refused.get_or_insert(why);
                }
            }
        }
        Err(refused.unwrap_or_else(|| {
            "no directory for scratch files: set TMPDIR to a private directory".to_owned()
        }))
    }

    /// [`Scratch::named`] in `chosen` alone.
    fn made_in(chosen: &std::path::Path, prefix: &str) -> Result<Self, String> {
        const PRIVATE: &str = "set TMPDIR to a private directory, such as one in $XDG_RUNTIME_DIR";
        let base = std::fs::canonicalize(chosen).map(plain).map_err(|error| {
            format!(
                "cannot make scratch directories in {}: {error}; {PRIVATE}",
                chosen.display()
            )
        })?;
        let dir = liminal_scratch::private_dir(&base, &format!("{prefix}-")).map_err(|e| {
            format!(
                "could not make a new directory under {}: {e}; {PRIVATE}",
                base.display()
            )
        })?;
        #[cfg(unix)]
        {
            let refused = match trusted(&base, &dir) {
                Ok(None) => None,
                Ok(Some(shared)) => Some(format!(
                    "{} can be written by other users, so a lean-toolchain or \
                     rust-toolchain.toml put there could choose the compiler lim runs; \
                     {PRIVATE}",
                    shared.display()
                )),
                Err(error) => Some(format!(
                    "cannot tell whether other users can write to {}: {error}; {PRIVATE}",
                    base.display()
                )),
            };
            if let Some(why) = refused {
                let _ = std::fs::remove_dir(&dir);
                return Err(why);
            }
        }
        match Utf8PathBuf::from_path_buf(dir) {
            Ok(dir) => Ok(Self(dir)),
            Err(dir) => {
                let _ = std::fs::remove_dir(&dir);
                Err("the temporary directory's path is not UTF-8".to_owned())
            }
        }
    }

    /// The directory.
    #[must_use]
    pub fn path(&self) -> &Utf8Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// How long a tool may take to say its version.
const VERSION_TIMEOUT: Duration = Duration::from_secs(20);

/// The first line `program --version` prints, if it runs and succeeds
/// within a short while.
///
/// It runs as a block of `lim run` does, with the clean environment of
/// [`clean_environment`], and in a new, empty scratch directory: a
/// toolchain manager such as elan or rustup then reads no
/// `lean-toolchain` or `rust-toolchain.toml` of the directory `lim` was
/// started in, which could name a toolchain to download and run.
#[must_use]
pub fn probe(program: &str) -> Option<String> {
    let scratch = Scratch::named("lim-probe").ok()?;
    let mut command = Command::new(program);
    command.arg("--version").current_dir(scratch.path());
    clean_environment(&mut command, &[]);
    let ran = run(&mut command, Instant::now() + VERSION_TIMEOUT, 4096).ok()?;
    ran.success().then(|| {
        String::from_utf8_lossy(&ran.stdout)
            .lines()
            .next()
            .unwrap_or("")
            .to_owned()
    })
}

/// The file named `name` that a program may be run from in the first
/// directory of `path`, a list of directories as `PATH` holds them, that
/// has one. Only absolute directories are looked in: a relative one, such
/// as `.`, would be the directory `lim` happens to be in.
fn on_path(path: &std::ffi::OsStr, name: &str) -> Option<std::path::PathBuf> {
    std::env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|candidate| runnable(candidate))
}

/// Whether `path` is a file that may be run.
fn runnable(path: &std::path::Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// `lean`: `$LEAN`, or else the `lean` found on `PATH`, or else elan's in
/// the home directory. Nothing is run to find it.
#[must_use]
pub fn lean_program() -> String {
    if let Ok(lean) = std::env::var("LEAN")
        && !lean.trim().is_empty()
    {
        return lean;
    }
    let name = if cfg!(windows) { "lean.exe" } else { "lean" };
    let found = std::env::var_os("PATH")
        .and_then(|path| on_path(&path, name))
        .or_else(|| {
            let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
            let elan = std::path::Path::new(&home)
                .join(".elan")
                .join("bin")
                .join(name);
            runnable(&elan).then_some(elan)
        });
    found.map_or_else(
        || "lean".to_owned(),
        |path| path.to_string_lossy().into_owned(),
    )
}

/// The program to run for a tool: the environment variable `var`, or else
/// `default`.
#[must_use]
pub fn tool(var: &str, default: &str) -> String {
    std::env::var(var)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| default.to_owned())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_place_that_cannot_be_looked_at_is_not_called_safe() {
        use std::os::unix::fs::MetadataExt;
        let base = Scratch::named("lim-missing").expect("scratch");
        let me = std::fs::metadata(base.path()).expect("made").uid();
        let missing = base.path().join("missing").into_std_path_buf();
        assert!(others_can_write(&missing, me).is_err());
        assert_eq!(
            others_can_write(base.path().as_std_path(), me).expect("safe"),
            None
        );
        let shared = base.path().join("shared");
        std::fs::create_dir(&shared).expect("dir");
        std::fs::set_permissions(
            &shared,
            std::os::unix::fs::PermissionsExt::from_mode(0o1777),
        )
        .expect("mode");
        assert_eq!(
            others_can_write(shared.as_std_path(), me).expect("looked at"),
            Some(shared.into_std_path_buf())
        );
    }

    #[test]
    fn a_place_another_user_owns_is_shared() {
        use std::os::unix::fs::MetadataExt;
        let base = Scratch::named("lim-owner").expect("scratch");
        let me = std::fs::metadata(base.path()).expect("made").uid();
        if me == 0 {
            // Root owns everything above, and root is always trusted.
            return;
        }
        // Checked for another user, the first directory this user owns,
        // at the latest the base itself, is not to be trusted.
        let other = if me == 4242 { 4243 } else { 4242 };
        let first_mine = base
            .path()
            .as_std_path()
            .ancestors()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .find(|place| std::fs::metadata(place).is_ok_and(|meta| meta.uid() == me))
            .expect("this user's")
            .to_owned();
        assert_eq!(
            others_can_write(base.path().as_std_path(), other).expect("looked at"),
            Some(first_mine)
        );
    }

    #[test]
    fn a_program_is_found_on_the_path_without_running_anything() {
        use std::os::unix::fs::PermissionsExt;
        let base = Scratch::named("lim-on-path").expect("scratch");
        let dir = |name: &str| {
            let dir = base.path().join(name);
            std::fs::create_dir(&dir).expect("dir");
            dir
        };
        let (plain, runs, later) = (dir("plain"), dir("runs"), dir("later"));
        std::fs::write(plain.join("lean"), "not a program").expect("plain");
        for at in [&runs, &later] {
            let file = at.join("lean");
            std::fs::write(&file, "#!/bin/sh\n").expect("file");
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).expect("mode");
        }
        let path = |dirs: &[&str]| std::env::join_paths(dirs).expect("path");
        // A file that cannot be run, and a relative directory, are passed
        // over; the first that holds a program wins.
        assert_eq!(
            on_path(
                &path(&[".", plain.as_str(), runs.as_str(), later.as_str()]),
                "lean"
            ),
            Some(runs.join("lean").into_std_path_buf())
        );
        assert_eq!(on_path(&path(&[plain.as_str()]), "lean"), None);
        assert_eq!(on_path(&path(&["runs"]), "lean"), None);
    }

    fn sh(script: &str, timeout: Duration, cap: usize) -> Ran {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        run(&mut command, Instant::now() + timeout, cap).expect("run")
    }

    #[test]
    fn output_is_kept_up_to_the_cap() {
        let ran = sh(
            "printf 'abcdef'; printf 'xy' >&2; exit 3",
            Duration::from_secs(10),
            4,
        );
        assert_eq!(ran.stdout, b"abcd");
        assert!(ran.stdout_cut);
        assert_eq!(ran.stderr, b"xy");
        assert!(!ran.stderr_cut);
        assert_eq!(ran.status.and_then(|status| status.code()), Some(3));
        assert!(!ran.success());
    }

    #[test]
    fn a_program_that_prints_much_is_drained_not_held() {
        // 8 MiB through a pipe, of which 1 KiB is kept.
        let ran = sh("head -c 8388608 /dev/zero", Duration::from_secs(30), 1024);
        assert!(ran.success());
        assert_eq!(ran.stdout.len(), 1024);
        assert!(ran.stdout_cut);
    }

    #[test]
    fn the_deadline_stops_the_program_and_what_it_started() {
        let started = Instant::now();
        let ran = sh(
            "sleep 30 & echo started; sleep 30",
            Duration::from_millis(300),
            1024,
        );
        assert!(ran.timed_out());
        assert_eq!(ran.stdout, b"started\n");
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_program_that_leaves_a_child_behind_does_not_hold_its_output_open() {
        // The background `sleep` holds the pipes; it is killed when the
        // shell exits, so reading ends.
        let started = Instant::now();
        let ran = sh("sleep 30 & echo done", Duration::from_secs(20), 1024);
        assert!(ran.success());
        assert_eq!(ran.stdout, b"done\n");
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_program_that_is_not_there_is_an_error() {
        let mut command = Command::new("/nonexistent/lim-test-program");
        assert!(run(&mut command, Instant::now() + Duration::from_secs(5), 10).is_err());
    }
}

/// `path` without the `\\?\` that `canonicalize` puts before a drive path
/// on Windows, which programs such as `sh` misread; the plain path names
/// the same file.
fn plain(path: std::path::PathBuf) -> std::path::PathBuf {
    if let Some(rest) = path.to_str().and_then(|path| path.strip_prefix(r"\\?\"))
        && rest.as_bytes().get(1) == Some(&b':')
    {
        return std::path::PathBuf::from(rest);
    }
    path
}

#[cfg(test)]
mod plain_paths {
    use std::path::PathBuf;

    #[test]
    fn a_verbatim_drive_path_is_made_plain() {
        let plain = |path: &str| super::plain(PathBuf::from(path));
        assert_eq!(plain(r"\\?\C:\Users\a"), PathBuf::from(r"C:\Users\a"));
        assert_eq!(
            plain(r"\\?\UNC\server\share"),
            PathBuf::from(r"\\?\UNC\server\share")
        );
        assert_eq!(plain("/tmp/a"), PathBuf::from("/tmp/a"));
    }
}
