//! `lim compile` and `lim convert` of a file read a piece at a time (see
//! `liminal_cli::compile_stream`): the same exit statuses, and the same
//! handling of standard output and of `-o`, as for a file read whole.

use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use camino::Utf8Path;
use liminal_cli::{CompileTarget, StreamDone, StreamFailed, StreamOptions};

use crate::output::Output;
use crate::print::{fail, note, unwritten};

/// `lim compile`, if it streams, to standard output or to `output`; `None`
/// if the file is read whole instead.
pub(crate) fn compile(
    workspace: &Utf8Path,
    file: &Utf8Path,
    target: CompileTarget,
    dialect: Option<&str>,
    receipts: Option<&Utf8Path>,
    output: Option<&Output>,
    strict: bool,
) -> Option<ExitCode> {
    if receipts.is_some() {
        return None;
    }
    let options = StreamOptions::default();
    let mut notes = |message: &liminal_cli::report::Message| crate::print::message(message);
    let Some(output) = output else {
        let mut out = Counted::stdout();
        let done = liminal_cli::compile_stream(
            workspace, file, target, dialect, options, &mut out, &mut notes,
        )?;
        return Some(out.exit(file, done, strict));
    };
    let mut temporary = Temporary::beside(output);
    let done = liminal_cli::compile_stream(
        workspace,
        file,
        target,
        dialect,
        options,
        &mut temporary,
        &mut notes,
    )?;
    Some(kept(done, temporary, output, strict))
}

/// `lim convert`, if it streams, to standard output or to `output`; `None`
/// if the file is read whole instead.
pub(crate) fn convert(
    workspace: &Utf8Path,
    file: &Utf8Path,
    to: &str,
    dialect: Option<&str>,
    accept_loss: bool,
    output: Option<&Output>,
    strict: bool,
) -> Option<ExitCode> {
    let registry = liminal_cli::dialects();
    let options = StreamOptions::default();
    let mut notes = |message: &liminal_cli::report::Message| crate::print::message(message);
    let Some(output) = output else {
        let mut out = Counted::stdout();
        let done = liminal_cli::convert_stream(
            &registry,
            workspace,
            file,
            to,
            dialect,
            accept_loss,
            options,
            &mut out,
            &mut notes,
        )?;
        return Some(out.exit(file, done, strict));
    };
    let mut temporary = Temporary::beside(output);
    let done = liminal_cli::convert_stream(
        &registry,
        workspace,
        file,
        to,
        dialect,
        accept_loss,
        options,
        &mut temporary,
        &mut notes,
    )?;
    Some(kept(done, temporary, output, strict))
}

/// The exit status of a streamed command that wrote to `temporary`, as
/// [`exit`], with the file renamed onto `output` if the command did its
/// work, and removed if not.
fn kept(
    done: Result<StreamDone, StreamFailed>,
    temporary: Temporary,
    output: &Output,
    strict: bool,
) -> ExitCode {
    let done = match done {
        Ok(done) if !done.refused => temporary.keep(output).map(|()| done),
        done => {
            temporary.remove();
            done
        }
    };
    exit(done, strict, |error| {
        fail(format_args!("{}: {error}", output.given));
    })
}

/// The exit status of a streamed command: 3 if it was refused, 1 if it
/// failed, after saying why (`output` says why the output could not be
/// written), and 4 under `strict` if it did its work but reported a
/// diagnostic.
fn exit(
    done: Result<StreamDone, StreamFailed>,
    strict: bool,
    output: impl FnOnce(std::io::Error),
) -> ExitCode {
    match done {
        Ok(done) if done.refused => ExitCode::from(crate::REFUSED),
        Ok(done) if strict && done.diagnostics > 0 => ExitCode::from(crate::PROBLEMS),
        Ok(_) => ExitCode::SUCCESS,
        Err(StreamFailed::Input(error)) => {
            fail(format_args!("{error:#}"));
            ExitCode::from(1)
        }
        Err(StreamFailed::Output(error)) => {
            output(error);
            ExitCode::from(1)
        }
    }
}

/// Standard output, noting whether anything was written to it.
struct Counted {
    out: BufWriter<std::io::StdoutLock<'static>>,
    wrote: bool,
}

impl Counted {
    fn stdout() -> Self {
        Self {
            out: BufWriter::new(std::io::stdout().lock()),
            wrote: false,
        }
    }

    /// The exit status of a command that wrote to standard output, as
    /// [`exit`]. A command refused or failed after some of its output was
    /// written (past [`liminal_cli::HOLD`]) says that the output is
    /// incomplete.
    fn exit(
        mut self,
        file: &Utf8Path,
        done: Result<StreamDone, StreamFailed>,
        strict: bool,
    ) -> ExitCode {
        let stopped = matches!(
            done,
            Ok(StreamDone { refused: true, .. }) | Err(StreamFailed::Input(_))
        );
        let code = exit(done, strict, |error| unwritten(&error));
        // Whatever was taken is on its way out: written now, or by the
        // drop of a writer that failed, which cannot be helped.
        let _ = self.out.flush();
        if stopped && self.wrote {
            note(format_args!(
                "{file}: the output written to standard output is incomplete: \
                 it stops where the command stopped"
            ));
        }
        code
    }
}

impl Write for Counted {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let written = self.out.write(bytes)?;
        self.wrote |= written > 0;
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.out.flush()
    }
}

/// The temporary file `-o` writes to, beside the file it names, made when
/// the first byte is written. Nothing is made for a conversion refused
/// before any of its text is written.
struct Temporary {
    path: PathBuf,
    file: Option<std::fs::File>,
}

impl Temporary {
    fn beside(output: &Output) -> Self {
        Self {
            path: output.temporary(),
            file: None,
        }
    }

    fn file(&mut self) -> std::io::Result<&mut std::fs::File> {
        let file = match self.file.take() {
            Some(file) => file,
            None => std::fs::File::create(&self.path)?,
        };
        Ok(self.file.insert(file))
    }

    /// Give the file `output`'s permissions and rename it onto `output`.
    fn keep(mut self, output: &Output) -> Result<(), StreamFailed> {
        let kept = self
            .file()
            .and_then(Write::flush)
            .and_then(|()| match &output.permissions {
                Some(permissions) => std::fs::set_permissions(&self.path, permissions.clone()),
                None => Ok(()),
            })
            .and_then(|()| std::fs::rename(&self.path, &output.file));
        if kept.is_err() {
            self.remove();
        }
        kept.map_err(StreamFailed::Output)
    }

    fn remove(self) {
        if self.file.is_some() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

impl Write for Temporary {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.file()?.write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match &mut self.file {
            Some(file) => file.flush(),
            None => Ok(()),
        }
    }
}
