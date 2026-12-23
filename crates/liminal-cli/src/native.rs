//! Code in a language a grammar defines, compiled to an object file by one
//! of Liminal's backends: read and checked into IR, then Cranelift (in
//! `lim`) or LLVM (through `clang`).

use std::fmt::Write as _;
use std::path::Path;

use liminal_codegen::{Backend, Target};
use liminal_dialect::Diagnostic;
use liminal_grammar::Grammar;

/// Why code was not compiled.
#[derive(Debug)]
pub enum Refused {
    /// The code has problems, at byte ranges of it.
    Problems(Vec<Diagnostic>),
    /// The backend could not compile it.
    Backend(String),
}

impl Refused {
    /// What to say: each problem on a line, after the place `place` gives
    /// its byte offset in the code.
    pub fn describe(&self, place: &dyn Fn(usize) -> String) -> String {
        match self {
            Self::Problems(diagnostics) => {
                let mut said = String::new();
                for d in diagnostics.iter().take(20) {
                    let _ = writeln!(said, "{}: {}", place(d.range.start), d.message);
                }
                said
            }
            Self::Backend(message) => format!("{message}\n"),
        }
    }
}

/// `source`, in `grammar`'s language, as an object file for `target`.
/// `line_of` gives the line a byte offset of `source` is reported as, by
/// a failed `assert` and the like; `scratch` holds what the LLVM backend
/// writes on the way.
///
/// # Errors
///
/// The code's problems, or why the backend could not compile it.
pub fn object(
    grammar: &Grammar,
    source: &str,
    line_of: &(dyn Fn(usize) -> u64 + Sync),
    target: &Target,
    backend: Backend,
    scratch: &Path,
) -> Result<Vec<u8>, Refused> {
    let reading = grammar.read_with_lines(source, line_of);
    if !reading.diagnostics.is_empty() {
        return Err(Refused::Problems(reading.diagnostics));
    }
    compile(&reading.checked.module, target, backend, scratch)
}

/// The checked `module` as an object file for `target`, compiled by
/// `backend`; `scratch` holds what the LLVM backend writes on the way.
///
/// # Errors
///
/// Why the backend could not compile it.
pub fn compile(
    module: &liminal_ir::checked::Module,
    target: &Target,
    backend: Backend,
    scratch: &Path,
) -> Result<Vec<u8>, Refused> {
    match backend {
        Backend::Cranelift => liminal_codegen::cranelift::object(module, target)
            .map_err(|e| Refused::Backend(e.to_string())),
        Backend::Llvm => {
            let text = liminal_codegen::llvm::text(module, target)
                .map_err(|e| Refused::Backend(e.to_string()))?;
            let input = scratch.join("module.ll");
            let output = scratch.join(format!("module.{}", target.object_extension()));
            std::fs::write(&input, text)
                .map_err(|e| Refused::Backend(format!("write {}: {e}", input.display())))?;
            let clang = crate::process::tool("CLANG", "clang");
            let args = liminal_codegen::llvm::clang_args(
                target,
                false,
                &input.to_string_lossy(),
                &output.to_string_lossy(),
            );
            let ran = std::process::Command::new(&clang)
                .args(&args)
                .current_dir(scratch)
                .output()
                .map_err(|e| {
                    Refused::Backend(if e.kind() == std::io::ErrorKind::NotFound {
                        format!("the LLVM backend needs `{clang}`, which was not found; is it installed and on PATH?")
                    } else {
                        format!("could not start `{clang}`: {e}")
                    })
                })?;
            if !ran.status.success() {
                return Err(Refused::Backend(format!(
                    "`{clang}` could not compile the module:\n{}",
                    String::from_utf8_lossy(&ran.stderr)
                )));
            }
            std::fs::read(&output)
                .map_err(|e| Refused::Backend(format!("read {}: {e}", output.display())))
        }
    }
}
