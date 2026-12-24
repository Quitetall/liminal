//! Messages over standard input and output, and the server's log on
//! standard error.
//!
//! [`lsp_server::Connection::stdio`] stops reading at the first message that
//! is not JSON; this transport says so on standard error and reads on.

use std::fmt;
use std::io::{self, ErrorKind, Write};
use std::thread::JoinHandle;

use lsp_server::{Connection, Message};

/// Writes a line to the server's log, standard error, which editors show
/// in their language server log.
pub(crate) fn log(line: impl fmt::Display) {
    let _ = writeln!(io::stderr().lock(), "{line}");
}

/// Carries messages between standard input and output and `client`, the
/// client's end of an in-memory connection: what is read from standard
/// input is sent to the server, and what the server sends is written to
/// standard output. Returns the writer thread, which ends once the server's
/// end of the connection is dropped and every message is written.
pub(crate) fn stdio(client: Connection) -> Option<JoinHandle<()>> {
    let Connection { sender, receiver } = client;
    let reader = std::thread::Builder::new()
        .name("lim-lsp-read".to_owned())
        .spawn(move || {
            // Standard input is buffered already.
            let mut input = io::stdin().lock();
            loop {
                match Message::read(&mut input) {
                    Ok(Some(message)) => {
                        let exit =
                            matches!(&message, Message::Notification(n) if n.method == "exit");
                        if sender.send(message).is_err() || exit {
                            return;
                        }
                    }
                    Ok(None) => return,
                    // A message that is not JSON, or not a message, is
                    // skipped: the next one is read after it.
                    Err(error) if error.kind() == ErrorKind::InvalidData => {
                        log(format_args!("lim lsp: skipped a message: {error}"));
                    }
                    Err(error) => {
                        log(format_args!("lim lsp: cannot read standard input: {error}"));
                        return;
                    }
                }
            }
        });
    if let Err(error) = reader {
        log(format_args!("lim lsp: cannot start reading: {error}"));
    }
    let writer = std::thread::Builder::new()
        .name("lim-lsp-write".to_owned())
        .spawn(move || {
            let mut output = io::stdout().lock();
            for message in receiver {
                if let Err(error) = message.write(&mut output) {
                    log(format_args!(
                        "lim lsp: cannot write standard output: {error}"
                    ));
                    return;
                }
            }
        });
    match writer {
        Ok(writer) => Some(writer),
        Err(error) => {
            log(format_args!("lim lsp: cannot start writing: {error}"));
            None
        }
    }
}
