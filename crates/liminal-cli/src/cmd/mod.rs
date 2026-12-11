//! Subcommand implementations. Every command that prints must respect the
//! silence law: sound state → zero bytes (Law 3E).

pub(crate) mod check;
pub(crate) mod jurisdiction;
pub(crate) mod overlays;
pub(crate) mod repair_undo;
pub(crate) mod repairs;

use std::process::ExitCode;

use camino::Utf8Path;

/// Whether `workspace` is a Liminal workspace: one whose store, `state/`,
/// exists. Opening a workspace creates the store, so the commands that only
/// look at one check this first; if it is missing they say so on standard
/// error and do nothing (exit 2), instead of leaving a `state/` directory
/// behind in an ordinary directory.
pub(crate) fn require_workspace(workspace: &Utf8Path) -> Result<(), ExitCode> {
    if workspace.join("state").is_dir() {
        return Ok(());
    }
    crate::print::note(format_args!(
        "{workspace}: there is no Liminal workspace here (no state/ directory); nothing was done"
    ));
    Err(ExitCode::from(2))
}
