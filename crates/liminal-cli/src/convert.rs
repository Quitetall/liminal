//! `lim convert`: one file through its dialect to the graph, and from the
//! graph to text in another dialect, with a report of what the text does
//! not carry.
//!
//! Not built yet: [`convert_file`] refuses every file.

use anyhow::{Result, bail};
use camino::Utf8Path;

/// The result of converting one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    /// The text in the target dialect.
    pub output: Vec<u8>,
    /// What the text does not carry, one line each, as
    /// `path:line:col: <kind>[.<attr>] is not carried by <dialect>`.
    pub losses: Vec<String>,
    /// Problems the source dialect found, as `path:line:column: message`.
    pub diagnostics: Vec<String>,
    /// Whether the conversion was refused because something would be lost
    /// and loss was not accepted.
    pub refused: bool,
}

/// Convert the file at `path` to the dialect `to`. The source dialect is
/// `from`, or else the one that claims the file's extension. Unless
/// `accept_loss` is set, a conversion that loses anything is refused.
///
/// # Errors
///
/// Always, for now: `lim convert` is not built yet.
pub fn convert_file(
    path: &Utf8Path,
    to: &str,
    from: Option<&str>,
    accept_loss: bool,
) -> Result<Converted> {
    let _ = (path, to, from, accept_loss);
    bail!("lim convert is not built yet")
}
