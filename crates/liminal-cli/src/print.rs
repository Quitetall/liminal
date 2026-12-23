//! Printing that outlives its reader. `println!` and `eprintln!` panic when
//! the stream cannot be written, so `lim dialects | head -1` would crash.
//!
//! Lines for standard error are written in the format `--message-format`
//! chose (see [`liminal_cli::report`]), set once with [`set_format`].

use std::fmt::Display;
use std::io::{BufWriter, ErrorKind, Write};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};

use liminal_cli::report::{self, Message, MessageFormat};
use liminal_dialect::Problem;

/// Whether lines for standard error are written as JSON.
static JSON: AtomicBool = AtomicBool::new(false);

/// Write the lines for standard error in `format` from now on.
pub(crate) fn set_format(format: MessageFormat) {
    JSON.store(format == MessageFormat::Json, Ordering::Relaxed);
}

fn format() -> MessageFormat {
    if JSON.load(Ordering::Relaxed) {
        MessageFormat::Json
    } else {
        MessageFormat::Human
    }
}

/// Writes a line on standard error. If nobody can read it, it is dropped
/// and the command carries on: its exit status says how it went.
fn line(line: &str) {
    let _ = writeln!(std::io::stderr().lock(), "{line}");
}

/// Prints a line that is not a problem on standard error, such as a count
/// or what the command is doing.
pub(crate) fn note(text: impl Display) {
    line(&report::note(&text.to_string(), format()));
}

/// Prints why a command stopped on standard error.
pub(crate) fn fail(text: impl Display) {
    line(&report::failure(&text.to_string(), format()));
}

/// Prints a problem on standard error.
pub(crate) fn problem(problem: &Problem) {
    line(&report::render(problem, format()));
}

/// Prints a problem or another line on standard error.
pub(crate) fn message(message: &Message) {
    line(&message.render(format()));
}

/// Prints why a command failed: each problem of a
/// [`liminal_cli::report::Problems`] or a
/// [`liminal_cli::NoCanonicalForm`], or else the error and its causes.
pub(crate) fn error(error: &anyhow::Error) {
    if let Some(problems) = error.downcast_ref::<report::Problems>() {
        problems.0.iter().for_each(problem);
    } else if let Some(refused) = error.downcast_ref::<liminal_cli::NoCanonicalForm>() {
        refused.problems.iter().for_each(problem);
    } else {
        fail(format_args!("{error:#}"));
    }
}

/// Says on standard error why standard output could not be written,
/// including that its reader closed it early, as `head` does: a script
/// that sees exit 1 needs to know that was the reason.
pub(crate) fn unwritten(error: &std::io::Error) {
    if error.kind() == ErrorKind::BrokenPipe {
        fail("cannot write the output: standard output was closed before all of it was written");
    } else {
        fail(format_args!("cannot write the output: {error}"));
    }
}

/// Writes a command's result to standard output. Exit 1 if not all of it was
/// written, with the reason on standard error ([`unwritten`]).
pub(crate) fn result(
    write: impl FnOnce(&mut BufWriter<std::io::StdoutLock<'static>>) -> std::io::Result<()>,
) -> ExitCode {
    let mut out = BufWriter::new(std::io::stdout().lock());
    match write(&mut out).and_then(|()| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            unwritten(&error);
            ExitCode::from(1)
        }
    }
}
