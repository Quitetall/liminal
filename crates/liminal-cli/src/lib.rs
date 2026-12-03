//! Shared Phase 1 source pipeline used by `lim` and conformance tests.

mod compile;
mod effects;
mod format;

pub use compile::{CompileTarget, Compiled, compile_file, compile_file_with, dialects};
pub use effects::{requests_for, run_directly};

pub use format::{
    FormatOutcome, check_workspace, expand_workspace, format_workspace,
    format_workspace_with_failure_after, has_markdown_files,
};
