//! The library behind `lim`: compiling, converting, building sites,
//! serving, programs and effects.

mod compile;
pub use liminal_workspace::config;
pub mod bindings;
mod convert;
mod effects;
mod init;
mod interop;
pub mod native;
pub mod process;
mod program;
pub mod report;
pub mod runs;
pub mod serve;
mod site;
mod source;
mod stream;
pub mod watch;

pub use compile::{
    CompileTarget, Compiled, NoCanonicalForm, Output, Streamed, compile_file, compile_file_with,
    compile_in, compile_streamed, dialects, dialects_near,
};
pub use config::Config;
pub use convert::{
    ConvertOptions, Converted, convert_file, convert_in, convert_with, lossy_convert_command,
};
pub use effects::{requests_for, run_directly};
pub use init::init;
pub use program::{
    PROGRAM_BUILD, interop_check, make_refuses, project_requests, this_machine, with_backend,
    with_target,
};
pub use site::{BuildOptions, Built, Markdown, SiteBuilder, build_site, check_site, read_site};
pub use stream::{
    HOLD, StreamDone, StreamFailed, StreamOptions, compile_stream, convert_stream,
    take_largest_held,
};
