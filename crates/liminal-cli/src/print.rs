//! Printing that outlives its reader. `println!` and `eprintln!` panic when
//! the stream cannot be written, so `lim dialects | head -1` would crash.
//!
//! Lines for standard error are written in the format `--message-format`
//! chose (see [`liminal_cli::report`]), in colour or not as `--color` and
//! the terminal say, and without the lines `--quiet` drops. All of that is
//! set once, by [`set_up`], before a command runs.

use std::fmt::Display;
use std::io::{BufWriter, ErrorKind, IsTerminal as _, Write};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use liminal_cli::report::{self, Message, MessageFormat};
use liminal_dialect::Problem;

/// Whether lines for standard error are written as JSON.
static JSON: AtomicBool = AtomicBool::new(false);
/// Whether problems are written in colour.
static COLOUR: AtomicBool = AtomicBool::new(false);
/// Whether a command's own output, on standard output, is in colour.
static OUT_COLOUR: AtomicBool = AtomicBool::new(false);
/// Whether notes and success lines are left out (`--quiet`).
static QUIET: AtomicBool = AtomicBool::new(false);
/// Whether more is said (`--verbose`).
static VERBOSE: AtomicBool = AtomicBool::new(false);

/// When to write in colour (`--color`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Colour {
    // Plain comments: clap would show doc comments as help.
    // When standard error is a terminal, unless `NO_COLOR` is set; or when
    // `CLICOLOR_FORCE` is set.
    #[default]
    Auto,
    Always,
    Never,
}

/// How lines for standard error are written, from the command line.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Style {
    pub(crate) format: MessageFormat,
    pub(crate) colour: Colour,
    pub(crate) quiet: bool,
    pub(crate) verbose: bool,
}

/// Write the lines for standard error in `style` from now on.
pub(crate) fn set_up(style: Style) {
    JSON.store(style.format == MessageFormat::Json, Ordering::Relaxed);
    let colour = style.format == MessageFormat::Human
        && colour_wanted(
            style.colour,
            |name| std::env::var_os(name).filter(|value| !value.is_empty()),
            std::io::stderr().is_terminal(),
        );
    COLOUR.store(colour, Ordering::Relaxed);
    let out_colour = colour_wanted(
        style.colour,
        |name| std::env::var_os(name).filter(|value| !value.is_empty()),
        std::io::stdout().is_terminal(),
    );
    OUT_COLOUR.store(out_colour, Ordering::Relaxed);
    QUIET.store(style.quiet, Ordering::Relaxed);
    VERBOSE.store(style.verbose, Ordering::Relaxed);
}

/// Whether to write in colour, as `choice` says, and for `auto` as the
/// environment (`var`, which gives only values that are not empty) and
/// the terminal say: `NO_COLOR` turns it off, then `CLICOLOR_FORCE` (but
/// for `0`) turns it on, then it is on for a terminal unless `TERM` is
/// `dumb`.
pub(crate) fn colour_wanted(
    choice: Colour,
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
    terminal: bool,
) -> bool {
    match choice {
        Colour::Always => true,
        Colour::Never => false,
        Colour::Auto => {
            if var("NO_COLOR").is_some() {
                false
            } else if var("CLICOLOR_FORCE").is_some_and(|value| value != "0") {
                true
            } else {
                terminal && var("TERM").is_none_or(|term| term != "dumb")
            }
        }
    }
}

fn format() -> MessageFormat {
    if JSON.load(Ordering::Relaxed) {
        MessageFormat::Json
    } else {
        MessageFormat::Human
    }
}

/// Whether lines for standard error are written for people, not as JSON.
pub(crate) fn human() -> bool {
    format() == MessageFormat::Human
}

/// Whether a command's own output, such as the table of `lim query`, is
/// written in colour: as `--color` says, and for `auto` as the environment
/// and standard output say (see [`colour_wanted`]).
pub(crate) fn stdout_colour() -> bool {
    OUT_COLOUR.load(Ordering::Relaxed)
}

/// Whether `--verbose` was given.
pub(crate) fn verbose() -> bool {
    VERBOSE.load(Ordering::Relaxed)
}

/// Whether `--quiet` was given.
pub(crate) fn quiet() -> bool {
    QUIET.load(Ordering::Relaxed)
}

/// Writes a line on standard error. If nobody can read it, it is dropped
/// and the command carries on: its exit status says how it went.
fn line(line: &str) {
    let _ = writeln!(std::io::stderr().lock(), "{line}");
}

/// Prints a line that is not a problem on standard error, such as a count
/// or what the command is doing. `--quiet` drops it.
pub(crate) fn note(text: impl Display) {
    if !quiet() {
        say(text);
    }
}

/// Prints a line that is not a problem on standard error, even under
/// `--quiet`: what a command cannot do without saying, such as the address
/// `lim serve` serves at.
pub(crate) fn say(text: impl Display) {
    line(&report::note(&text.to_string(), format()));
}

/// Prints why a command stopped on standard error.
pub(crate) fn fail(text: impl Display) {
    line(&report::failure(&text.to_string(), format()));
}

/// Prints a problem on standard error.
pub(crate) fn problem(problem: &Problem) {
    line(&match format() {
        MessageFormat::Human => report::coloured(problem, COLOUR.load(Ordering::Relaxed)),
        MessageFormat::Json => report::json(problem),
    });
}

/// Prints a problem or another line on standard error. A line that is not
/// a problem is a note, which `--quiet` drops.
pub(crate) fn message(message: &Message) {
    match message {
        Message::Problem(found) => problem(found),
        Message::Note(text) => note(text),
    }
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

/// `elapsed` as success lines give it: seconds, to two places (`0.41 s`).
pub(crate) fn seconds(elapsed: Duration) -> String {
    format!("{:.2} s", elapsed.as_secs_f64())
}

/// `count` and `noun`, made plural unless the count is one: `1 file`,
/// `3 files`.
pub(crate) fn counted(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<std::ffi::OsString> {
        |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).into())
        }
    }

    #[test]
    fn colour_follows_the_flag_then_the_environment_then_the_terminal() {
        assert!(colour_wanted(
            Colour::Always,
            env(&[("NO_COLOR", "1")]),
            false
        ));
        assert!(!colour_wanted(
            Colour::Never,
            env(&[("CLICOLOR_FORCE", "1")]),
            true
        ));
        assert!(colour_wanted(Colour::Auto, env(&[]), true));
        assert!(!colour_wanted(Colour::Auto, env(&[]), false));
        assert!(!colour_wanted(
            Colour::Auto,
            env(&[("NO_COLOR", "1")]),
            true
        ));
        assert!(!colour_wanted(
            Colour::Auto,
            env(&[("NO_COLOR", "1"), ("CLICOLOR_FORCE", "1")]),
            true
        ));
        assert!(colour_wanted(
            Colour::Auto,
            env(&[("CLICOLOR_FORCE", "1")]),
            false
        ));
        assert!(!colour_wanted(
            Colour::Auto,
            env(&[("CLICOLOR_FORCE", "0")]),
            false
        ));
        assert!(!colour_wanted(Colour::Auto, env(&[("TERM", "dumb")]), true));
    }

    #[test]
    fn counts_and_seconds_read_as_words() {
        assert_eq!(counted(1, "page"), "1 page");
        assert_eq!(counted(0, "page"), "0 pages");
        assert_eq!(counted(214, "page"), "214 pages");
        assert_eq!(seconds(Duration::from_millis(410)), "0.41 s");
        assert_eq!(seconds(Duration::from_millis(12_345)), "12.35 s");
    }
}
