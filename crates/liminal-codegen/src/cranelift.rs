//! The Cranelift backend: a checked module to an object file, in memory.
//!
//! Not written yet; see `docs/design/semantic-compiler.md`.

use liminal_ir::checked::Module;

use crate::{Backend, Error, Target};

/// Compile `module` for `target` to the bytes of an object file: ELF on
/// Linux, Mach-O on macOS, COFF on Windows.
///
/// # Errors
///
/// [`Error`] if the target is not one Cranelift compiles for here, or the
/// module holds something this backend cannot compile.
pub fn object(module: &Module, target: &Target) -> Result<Vec<u8>, Error> {
    let _ = target;
    Err(Error::Backend {
        backend: Backend::Cranelift,
        module: module.name.clone(),
        message: "not written yet".to_owned(),
    })
}
