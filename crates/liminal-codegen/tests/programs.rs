//! Every program in `tests/programs`, compiled by each backend, linked with
//! the system's C compiler and run: each must print what it says and exit
//! as it says, the same with both backends. Each program has a test for
//! each way it is built (`cranelift::NAME`, `llvm::NAME`, and
//! `llvm_o0::NAME` for clang at `-O0`), and `llvm_targets::NAME` compiles
//! it for every target Liminal supports, without running it.
//!
//! A program's first comment lines say what it must do:
//!
//! ```text
//! ; status: 0         the exit status, or `trap` for a program a trap stops
//! ; stdout: hello     each line it prints, in order
//! ; rename: f g       rename function `f` to `g` after checking, to make a
//!                     module the text form cannot say
//! ```
//!
//! `support.c` (printing) is linked into every program, and `NAME.c` into
//! `NAME.lir`'s, if there is one, with the C math library. Needs a Unix
//! `cc`; the LLVM backend also needs `clang`. A test without its tools says
//! so and passes.

use std::path::{Path, PathBuf};
use std::process::Command;

use liminal_codegen::Target;

fn programs_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs")
}

fn has(tool: &str) -> bool {
    Command::new(tool)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// What a program must do.
struct Expected {
    /// The exit status, or `None` for a trap.
    status: Option<i32>,
    stdout: String,
}

fn expected(text: &str) -> Expected {
    let mut status = Some(0);
    let mut stdout = String::new();
    for line in text.lines().take_while(|l| l.starts_with(';')) {
        if let Some(value) = line.strip_prefix("; status: ") {
            status = if value.trim() == "trap" {
                None
            } else {
                Some(value.trim().parse().expect("a status"))
            };
        } else if let Some(out) = line.strip_prefix("; stdout: ") {
            stdout.push_str(out);
            stdout.push('\n');
        }
    }
    Expected { status, stdout }
}

/// A scratch directory, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("lim-codegen-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(command: &mut Command) -> std::process::Output {
    let output = command.output().expect("run");
    assert!(
        output.status.success(),
        "{command:?} failed:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

/// How a program is compiled.
#[derive(Debug, Clone, Copy)]
enum Build {
    Cranelift,
    /// LLVM IR through clang, optimised unless `debug`.
    Llvm {
        debug: bool,
    },
}

impl std::fmt::Display for Build {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Cranelift => "cranelift",
            Self::Llvm { debug: false } => "llvm",
            Self::Llvm { debug: true } => "llvm-O0",
        })
    }
}

/// `name.lir`, checked, with the renames its header asks for.
fn checked(name: &str) -> liminal_ir::checked::Module {
    let text = std::fs::read_to_string(programs_dir().join(format!("{name}.lir"))).unwrap();
    let checked = liminal_ir::check_text(&text, name);
    assert!(
        checked.problems.is_empty(),
        "{name}: {:#?}",
        checked.problems
    );
    let mut module = checked.module;
    for line in text.lines().take_while(|l| l.starts_with(';')) {
        if let Some(rename) = line.strip_prefix("; rename: ") {
            let (from, to) = rename.trim().split_once(' ').expect("`; rename: FROM TO`");
            let f = module
                .functions
                .iter_mut()
                .find(|f| f.name == from)
                .unwrap_or_else(|| panic!("{name}: no function `{from}` to rename"));
            to.clone_into(&mut f.name);
        }
    }
    module
}

/// Compile `module` to LLVM IR and with clang to `object`.
fn compile_llvm(
    name: &str,
    module: &liminal_ir::checked::Module,
    target: &Target,
    debug: bool,
    scratch: &Scratch,
    object: &Path,
) {
    let ll = liminal_codegen::llvm::text(module, target).unwrap_or_else(|e| panic!("{name}: {e}"));
    let input = scratch.0.join(format!("{name}.ll"));
    std::fs::write(&input, &ll).unwrap();
    let args = liminal_codegen::llvm::clang_args(
        target,
        debug,
        input.to_str().unwrap(),
        object.to_str().unwrap(),
    );
    let output = Command::new("clang").args(&args).output().unwrap();
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{name} for {}: clang refused the LLVM IR, or warned:\n{}\n--- the IR ---\n{ll}",
        target.triple,
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Compile `name.lir` as `build` says, link it and run it; give its exit
/// status (`None` if a signal stopped it) and what it printed.
fn build_and_run(name: &str, build: Build) -> (Option<i32>, String) {
    let dir = programs_dir();
    let module = checked(name);
    let scratch = Scratch::new(&format!("{name}-{build}"));
    let target = Target::host();
    let object = scratch.0.join(format!("{name}.o"));
    match build {
        Build::Cranelift => {
            let bytes = liminal_codegen::cranelift::object(&module, &target)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            std::fs::write(&object, bytes).unwrap();
        }
        Build::Llvm { debug } => compile_llvm(name, &module, &target, debug, &scratch, &object),
    }
    let program = scratch.0.join(name);
    let mut link = Command::new("cc");
    link.arg("-o")
        .arg(&program)
        .arg(&object)
        .arg(dir.join("support.c"));
    let helper = dir.join(format!("{name}.c"));
    if helper.exists() {
        link.arg(&helper);
    }
    // A float `rem` is C's `fmod`, which on Linux is in libm.
    link.arg("-lm");
    if cfg!(target_os = "linux") {
        // An object that needs its code or read-only data patched at load
        // time is refused, as lld refuses it.
        link.args(["-Wl,-z,text", "-Wl,--fatal-warnings"]);
    }
    let output = run(&mut link);
    assert!(
        output.stderr.is_empty(),
        "linking {name} warns:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = Command::new(&program).output().unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
    )
}

fn check_program(name: &str, build: Build) {
    if !(cfg!(unix) && has("cc")) {
        eprintln!("skipped {name}: needs a Unix `cc`");
        return;
    }
    if matches!(build, Build::Llvm { .. }) && !has("clang") {
        eprintln!("skipped {name} with {build}: needs `clang`");
        return;
    }
    let text = std::fs::read_to_string(programs_dir().join(format!("{name}.lir"))).unwrap();
    let expected = expected(&text);
    let (status, stdout) = build_and_run(name, build);
    assert_eq!(
        stdout, expected.stdout,
        "{name} with {build}: what it printed"
    );
    match expected.status {
        Some(code) => assert_eq!(status, Some(code), "{name} with {build}: its status"),
        None => assert!(
            status.is_none_or(|c| c != 0),
            "{name} with {build}: a trap must stop it, and it exited {status:?}"
        ),
    }
}

/// Every target Liminal compiles for.
const TARGETS: [&str; 7] = [
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "riscv64gc-unknown-linux-gnu",
    "x86_64-apple-darwin",
    "aarch64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "aarch64-pc-windows-msvc",
];

/// Compile `name.lir` to an object for every target, with clang's
/// optimiser and without: clang must take the IR for each target's ABI.
fn check_targets(name: &str) {
    let has_targets = Command::new("clang")
        .arg("-print-targets")
        .output()
        .is_ok_and(|o| {
            let list = String::from_utf8_lossy(&o.stdout);
            o.status.success()
                && ["x86-64", "aarch64", "riscv64"]
                    .iter()
                    .all(|t| list.contains(t))
        });
    if !has_targets {
        eprintln!("skipped {name} for every target: needs a `clang` for x86-64, ARM64 and RISC-V");
        return;
    }
    let module = checked(name);
    let scratch = Scratch::new(&format!("{name}-targets"));
    for triple in TARGETS {
        let target = Target::parse(triple).unwrap();
        for debug in [false, true] {
            let object = scratch.0.join(format!("{name}-{triple}-{debug}.o"));
            compile_llvm(name, &module, &target, debug, &scratch, &object);
        }
    }
}

macro_rules! programs {
    ($($name:ident),* $(,)?) => {
        /// Each program compiled by Cranelift.
        mod cranelift {
            $(
                #[test]
                fn $name() {
                    super::check_program(stringify!($name), super::Build::Cranelift);
                }
            )*
        }

        /// Each program compiled by LLVM, optimised.
        mod llvm {
            $(
                #[test]
                fn $name() {
                    super::check_program(stringify!($name), super::Build::Llvm { debug: false });
                }
            )*
        }

        /// Each program compiled by LLVM at `-O0`, where no optimisation
        /// hides IR that is wrong.
        mod llvm_o0 {
            $(
                #[test]
                fn $name() {
                    super::check_program(stringify!($name), super::Build::Llvm { debug: true });
                }
            )*
        }

        /// Each program compiled by LLVM for every target.
        mod llvm_targets {
            $(
                #[test]
                fn $name() {
                    super::check_targets(stringify!($name));
                }
            )*
        }

        #[test]
        fn every_program_has_a_test() {
            let named = [$(stringify!($name)),*];
            for entry in std::fs::read_dir(programs_dir()).unwrap() {
                let path = entry.unwrap().path();
                if path.extension().is_some_and(|e| e == "lir") {
                    let stem = path.file_stem().unwrap().to_str().unwrap().to_owned();
                    assert!(named.contains(&stem.as_str()), "{stem}.lir has no test");
                }
            }
        }
    };
}

programs!(
    hello,
    exit_status,
    entry_void,
    arith,
    control,
    memory,
    calls,
    trap,
    trap_overflow,
    params,
    if_values,
    loops,
    globals,
    casts,
    int_ops,
    trap_i8_overflow,
    trap_rem_zero,
    trap_rem_overflow,
    trap_div_literal,
    bools,
    noreturn,
    entry_i8,
    names,
    shadow,
    values,
    loops_2,
    globals_2,
    casts_2,
    shifts,
    divide,
    noreturn_2,
    names_2,
    trap_rem_overflow_2,
    trap_div_narrow,
    trap_rem_zero_2,
    big_stack,
    params_2,
);
