//! The Liminal language server, `lim lsp`: a directory of Markdown, Org and
//! other documents as a linked graph, live in an editor.
//!
//! The server speaks the Language Server Protocol over standard input and
//! output ([`run_stdio`]), or over any [`lsp_server::Connection`] ([`run`]),
//! and answers from a [`liminal_workspace::Workspace`] for each workspace
//! folder:
//!
//! - **Problems** of every file (broken links, `#fragments` that match
//!   nothing, ids given twice, what a dialect could not read), published as
//!   the files change, each with its code and a link to its entry in the
//!   problem guide.
//! - **Navigation**: the heading outline (document symbols), headings and
//!   files across the workspace (workspace symbols), go to definition (a
//!   link's file and anchor, a reference link's definition, a footnote's
//!   text), references (backlinks to a file or a heading), hover (the title
//!   and first paragraph of a link's target, a footnote's text), document
//!   links, folding ranges and selection ranges.
//! - **Editing**: completion of paths, `#fragments` and footnote labels;
//!   rename of a heading (with every `#fragment` that names it), of an id
//!   written as `{#id}`, and of a file through a link to it (with every
//!   link to it, also when the editor renames the file); and quick fixes for
//!   broken links and footnotes without a definition.
//! - **Commands**: `liminal.preview` starts `lim serve` for the workspace
//!   and returns its address.
//!
//! The root of a folder is the nearest directory at or above it that holds
//! a `Liminal.toml`, or else the folder itself. Every document under it is
//! read as `lim build` reads it, with the settings of its `Liminal.toml`
//! (what is excluded, copied or read as pages, which Markdown, the size cap
//! and the output directory), on a background thread when the server
//! starts; requests made meanwhile are answered from what has been read.
//! Open buffers stand in for the files on disk. A large buffer is analysed
//! on a thread of its own after each edit, and requests are answered from
//! its last analysis meanwhile.
//!
//! Positions are counted in UTF-8 when the client can, and else in UTF-16.

mod actions;
mod completion;
mod convert;
mod diagnostics;
mod fuzzy;
mod navigation;
mod preview;
mod rename;
mod run;
mod server;
mod state;
mod transport;

use std::fmt;
use std::path::PathBuf;
use std::process::ExitCode;

use liminal_dialect::Registry;

/// How the server is set up.
#[derive(Debug, Clone)]
pub struct Config {
    /// Makes the registry of dialects files are read with: made once, and
    /// shared by every workspace folder.
    pub dialects: fn() -> Registry,
    /// The `lim` executable that `liminal.preview` runs as `lim serve`.
    pub lim: PathBuf,
}

impl Config {
    /// A configuration whose `lim` is the running executable, as `lim lsp`
    /// is.
    #[must_use]
    pub fn new(dialects: fn() -> Registry) -> Self {
        Self {
            dialects,
            lim: std::env::current_exe().unwrap_or_else(|_| PathBuf::from("lim")),
        }
    }
}

/// Why the server stopped other than by the client's `shutdown` and `exit`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// Runs the server over standard input and output until the client asks
/// it to exit: `lim lsp`. Exits 0 after a `shutdown` request and an `exit`
/// notification, and 1 otherwise (the client went away, or asked to exit
/// without shutting the server down first), as the protocol asks.
pub fn run_stdio(dialects: fn() -> Registry) -> ExitCode {
    let (server, client) = lsp_server::Connection::memory();
    let writer = transport::stdio(client);
    let result = run(server, &Config::new(dialects));
    // Every message is written before the process exits.
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            transport::log(format_args!("lim lsp: {error}"));
            ExitCode::from(1)
        }
    }
}

/// Runs the server over `connection` until the client asks it to exit.
///
/// # Errors
///
/// When the connection closes before the client says `exit`, or the
/// client says `exit` without a `shutdown` request first.
pub fn run(connection: lsp_server::Connection, config: &Config) -> Result<(), Error> {
    server::run(connection, config)
}
