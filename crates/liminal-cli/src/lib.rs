//! Shared Phase 1 source pipeline used by `lim` and conformance tests.

mod build;
mod compile;
mod convert;
mod effects;
mod format;
mod glob;
mod program;
pub mod serve;
mod source;
mod stream;
pub mod watch;

pub use build::{BuildOptions, Built, Markdown, build_site};
pub use compile::{
    CompileTarget, Compiled, NoCanonicalForm, Output, Streamed, compile_file, compile_file_with,
    compile_in, compile_streamed, dialects,
};
pub use convert::{ConvertOptions, Converted, convert_file, convert_in, convert_with};
pub use effects::{requests_for, run_directly};
pub use program::PROGRAM_BUILD;
pub use stream::{
    HOLD, StreamDone, StreamFailed, StreamOptions, compile_stream, convert_stream,
    take_largest_held,
};

pub use format::{
    FormatOutcome, check_workspace, expand_workspace, format_workspace,
    format_workspace_with_failure_after, has_markdown_files,
};
