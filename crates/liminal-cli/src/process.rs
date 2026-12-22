//! Running a program under limits, as `lim run` and `lim make` do: by a
//! deadline, keeping at most so many bytes of each of its standard output
//! and standard error, and stopping everything it started when it ends.
//!
//! The program's standard input is empty. Its output is read as it comes,
//! and what is past the cap is read and dropped, so a program that prints
//! much neither fills `lim`'s memory nor stalls on a full pipe. On Unix the
//! program starts in a process group of its own ([`crate::effects::Group`]),
//! and the whole group is killed once the program exits or the deadline
//! passes, so nothing it left running in the background outlives it, or
//! holds its pipes open. Elsewhere only the program itself is killed, and
//! output not read a short while after it exits is given up.

use std::io::Read;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use camino::{Utf8Path, Utf8PathBuf};
use liminal_id::ContentHash;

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

/// A scratch directory, removed when dropped.
#[derive(Debug)]
pub struct Scratch(Utf8PathBuf);

impl Scratch {
    /// A new directory under the system's temporary directory, its name
    /// starting `prefix`, made by this call and by no one else: its name is
    /// unpredictable, and making it fails if anything is already there, so
    /// no one can have put a directory or a link in its place. On Unix only
    /// its owner may use it.
    ///
    /// # Errors
    ///
    /// Says why it could not be made.
    pub fn named(prefix: &str) -> Result<Self, String> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let base = Utf8PathBuf::from_path_buf(std::env::temp_dir())
            .map_err(|_| "the temporary directory's path is not UTF-8".to_owned())?;
        let mut last = None;
        for _ in 0..16 {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let seed = format!(
                "{}-{}-{nanos}-{:p}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
                &base
            );
            let name = ContentHash::of(seed.as_bytes()).to_hex();
            let dir = base.join(format!("{prefix}-{}", &name[..24]));
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            match builder.create(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = Some(e),
                Err(e) => return Err(format!("create {dir}: {e}")),
            }
        }
        Err(format!(
            "could not make a new directory under {base}: {}",
            last.map_or_else(String::new, |e| e.to_string())
        ))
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
#[must_use]
pub fn probe(program: &str) -> Option<String> {
    let mut command = Command::new(program);
    command.arg("--version");
    let ran = run(&mut command, Instant::now() + VERSION_TIMEOUT, 4096).ok()?;
    ran.success().then(|| {
        String::from_utf8_lossy(&ran.stdout)
            .lines()
            .next()
            .unwrap_or("")
            .to_owned()
    })
}

/// `lean`: `$LEAN`, or `lean` on PATH, or elan's.
#[must_use]
pub fn lean_program() -> String {
    if let Ok(lean) = std::env::var("LEAN")
        && !lean.trim().is_empty()
    {
        return lean;
    }
    if probe("lean").is_none()
        && let Some(home) = std::env::var_os("HOME")
    {
        let elan = std::path::Path::new(&home).join(".elan/bin/lean");
        if elan.is_file() {
            return elan.to_string_lossy().into_owned();
        }
    }
    "lean".to_owned()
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
