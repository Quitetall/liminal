//! The LLVM backend: a checked module as LLVM IR text, for `clang`.
//!
//! Not written yet; see `docs/design/semantic-compiler.md`.

use liminal_ir::checked::Module;

use crate::{Backend, Error, Target};

/// `module` as LLVM IR text for `target`.
///
/// # Errors
///
/// [`Error`] if the module holds something this backend cannot write.
pub fn text(module: &Module, target: &Target) -> Result<String, Error> {
    let _ = target;
    Err(Error::Backend {
        backend: Backend::Llvm,
        module: module.name.clone(),
        message: "not written yet".to_owned(),
    })
}

/// The arguments with which `clang` compiles the LLVM IR file `input` for
/// `target` to the object file `output`, optimised unless `debug`.
#[must_use]
pub fn clang_args(target: &Target, debug: bool, input: &str, output: &str) -> Vec<String> {
    vec![
        format!("--target={}", target.triple),
        "-c".to_owned(),
        if debug { "-O0" } else { "-O2" }.to_owned(),
        "-x".to_owned(),
        "ir".to_owned(),
        input.to_owned(),
        "-o".to_owned(),
        output.to_owned(),
    ]
}
