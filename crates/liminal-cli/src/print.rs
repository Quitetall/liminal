//! Printing that outlives its reader. `println!` and `eprintln!` panic when
//! the stream cannot be written, so `lim dialects | head -1` would crash.

use std::fmt::Display;
use std::io::{BufWriter, ErrorKind, Write};
use std::process::ExitCode;

/// Prints a line on standard error. If nobody can read it, it is dropped and
/// the command carries on: its exit status says how it went.
pub(crate) fn note(line: impl Display) {
    let _ = writeln!(std::io::stderr().lock(), "{line}");
}

/// Says on standard error why standard output could not be written,
/// including that its reader closed it early, as `head` does: a script
/// that sees exit 1 needs to know that was the reason.
pub(crate) fn unwritten(error: &std::io::Error) {
    if error.kind() == ErrorKind::BrokenPipe {
        note("cannot write the output: standard output was closed before all of it was written");
    } else {
        note(format_args!("cannot write the output: {error}"));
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
