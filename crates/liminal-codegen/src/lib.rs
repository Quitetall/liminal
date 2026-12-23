//! Liminal's backends: from a checked IR module ([`liminal_ir::checked`])
//! to machine code.
//!
//! - [`cranelift`] compiles a module to an object file in memory, with
//!   nothing outside `lim`. It is fast, and the default.
//! - [`llvm`] writes a module as LLVM IR text, which `clang` compiles to an
//!   optimised object file: [`llvm::clang_args`] says how. No LLVM library
//!   is linked into `lim`.
//!
//! Both give the same program: the IR's meaning ([`liminal_ir::checked`])
//! leaves nothing to the backend. A module with an entry function also
//! gets a C `main` that calls it.
//!
//! Neither runs a program: the caller writes the object, links it with
//! the system's C compiler and runs what it likes. This crate only
//! translates.

pub mod cranelift;
pub mod llvm;

use std::fmt;

/// A backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Backend {
    /// Cranelift, inside `lim`: fast to compile, good code.
    #[default]
    Cranelift,
    /// LLVM through `clang`: slower to compile, optimised code.
    Llvm,
}

impl Backend {
    /// The backend's name, as `--backend` takes it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Cranelift => "cranelift",
            Self::Llvm => "llvm",
        }
    }

    /// The backend a name means.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "cranelift" => Some(Self::Cranelift),
            "llvm" => Some(Self::Llvm),
            _ => None,
        }
    }
}

impl fmt::Display for Backend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A processor family Liminal compiles for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Arch {
    /// x86-64.
    X86_64,
    /// 64-bit ARM.
    Aarch64,
    /// 64-bit RISC-V.
    Riscv64,
}

/// An operating system Liminal compiles for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Os {
    /// Linux, and other systems with ELF objects and the System V ABI.
    Linux,
    /// macOS: Mach-O objects, symbols with a leading `_`.
    Macos,
    /// Windows: COFF objects and the Windows x64 ABI.
    Windows,
}

/// The machine a program is compiled for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Target {
    /// The processor family.
    pub arch: Arch,
    /// The operating system.
    pub os: Os,
    /// The target triple, such as `x86_64-unknown-linux-gnu`, as clang and
    /// Cranelift take it.
    pub triple: String,
}

/// Why a module could not be compiled.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A target this crate does not compile for.
    #[error(
        "Liminal does not compile for `{0}`: it compiles for x86-64, ARM64 and RISC-V 64 on Linux, and x86-64 and ARM64 on macOS and Windows"
    )]
    UnsupportedTarget(String),
    /// Something in the module the backend cannot compile.
    #[error("{0}")]
    Unsupported(String),
    /// The backend failed.
    #[error("{backend} could not compile `{module}`: {message}")]
    Backend {
        /// Which backend.
        backend: Backend,
        /// The module's name.
        module: String,
        /// What it said.
        message: String,
    },
}

impl Target {
    /// The machine `lim` runs on.
    #[must_use]
    pub fn host() -> Self {
        let arch = if cfg!(target_arch = "aarch64") {
            Arch::Aarch64
        } else if cfg!(target_arch = "riscv64") {
            Arch::Riscv64
        } else {
            Arch::X86_64
        };
        let os = if cfg!(target_os = "macos") {
            Os::Macos
        } else if cfg!(target_os = "windows") {
            Os::Windows
        } else {
            Os::Linux
        };
        let triple = match (arch, os) {
            (Arch::X86_64, Os::Linux) => "x86_64-unknown-linux-gnu",
            (Arch::Aarch64, Os::Linux) => "aarch64-unknown-linux-gnu",
            (Arch::Riscv64, _) => "riscv64gc-unknown-linux-gnu",
            (Arch::X86_64, Os::Macos) => "x86_64-apple-darwin",
            (Arch::Aarch64, Os::Macos) => "aarch64-apple-darwin",
            (Arch::X86_64, Os::Windows) => "x86_64-pc-windows-msvc",
            (Arch::Aarch64, Os::Windows) => "aarch64-pc-windows-msvc",
        };
        Self {
            arch,
            os,
            triple: triple.to_owned(),
        }
    }

    /// The target a triple names.
    ///
    /// # Errors
    ///
    /// [`Error::UnsupportedTarget`] for a processor or system Liminal does
    /// not compile for.
    pub fn parse(triple: &str) -> Result<Self, Error> {
        let unsupported = || Error::UnsupportedTarget(triple.to_owned());
        let first = triple.split('-').next().unwrap_or_default();
        let arch = match first {
            "x86_64" | "amd64" => Arch::X86_64,
            "aarch64" | "arm64" => Arch::Aarch64,
            "riscv64" | "riscv64gc" => Arch::Riscv64,
            _ => return Err(unsupported()),
        };
        let os = if triple.contains("linux") {
            Os::Linux
        } else if triple.contains("apple") || triple.contains("darwin") || triple.contains("macos")
        {
            Os::Macos
        } else if triple.contains("windows") {
            Os::Windows
        } else {
            return Err(unsupported());
        };
        if arch == Arch::Riscv64 && os != Os::Linux {
            return Err(unsupported());
        }
        Ok(Self {
            arch,
            os,
            triple: triple.to_owned(),
        })
    }

    /// The extension of an object file: `o`, or `obj` on Windows.
    #[must_use]
    pub fn object_extension(&self) -> &'static str {
        if self.os == Os::Windows { "obj" } else { "o" }
    }

    /// The extension of a program: none, or `exe` on Windows.
    #[must_use]
    pub fn exe_suffix(&self) -> &'static str {
        if self.os == Os::Windows { ".exe" } else { "" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triples() {
        let t = Target::parse("aarch64-unknown-linux-gnu").unwrap();
        assert_eq!((t.arch, t.os), (Arch::Aarch64, Os::Linux));
        let t = Target::parse("x86_64-apple-darwin").unwrap();
        assert_eq!((t.arch, t.os), (Arch::X86_64, Os::Macos));
        assert!(Target::parse("wasm32-unknown-unknown").is_err());
        assert!(Target::parse("riscv64gc-apple-darwin").is_err());
        assert_eq!(
            Target::parse(&Target::host().triple).unwrap(),
            Target::host()
        );
    }

    #[test]
    fn backend_names() {
        for b in [Backend::Cranelift, Backend::Llvm] {
            assert_eq!(Backend::from_name(b.name()), Some(b));
        }
    }
}
