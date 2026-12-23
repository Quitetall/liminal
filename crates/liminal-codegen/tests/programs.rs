//! Every program in `tests/programs`, compiled by each backend, linked with
//! the system's C compiler and run: each must print what it says and exit
//! as it says, the same with both backends.
//!
//! A program's first comment lines say what it must do:
//!
//! ```text
//! ; status: 0         the exit status, or `trap` for a program a trap stops
//! ; stdout: hello     each line it prints, in order
//! ```
//!
//! `support.c` (printing) is linked into every program, and `NAME.c` into
//! `NAME.lir`'s, if there is one, with the C math library. Needs a Unix
//! `cc`; the LLVM backend also needs `clang`. A test without its tools says
//! so and passes.

use std::path::{Path, PathBuf};
use std::process::Command;

use liminal_codegen::{Backend, Target, cranelift, llvm};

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

/// Compile `name.lir` with `backend`, link it and run it; give its exit
/// status (`None` if a signal stopped it) and what it printed.
fn build_and_run(name: &str, backend: Backend) -> (Option<i32>, String) {
    let dir = programs_dir();
    let text = std::fs::read_to_string(dir.join(format!("{name}.lir"))).unwrap();
    let checked = liminal_ir::check_text(&text, name);
    assert!(
        checked.problems.is_empty(),
        "{name}: {:#?}",
        checked.problems
    );
    let scratch = Scratch::new(&format!("{name}-{backend}"));
    let target = Target::host();
    let object = scratch.0.join(format!("{name}.o"));
    match backend {
        Backend::Cranelift => {
            let bytes = cranelift::object(&checked.module, &target)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            std::fs::write(&object, bytes).unwrap();
        }
        Backend::Llvm => {
            let ll = llvm::text(&checked.module, &target).unwrap_or_else(|e| panic!("{name}: {e}"));
            let input = scratch.0.join(format!("{name}.ll"));
            std::fs::write(&input, &ll).unwrap();
            let args = llvm::clang_args(
                &target,
                false,
                input.to_str().unwrap(),
                object.to_str().unwrap(),
            );
            let output = Command::new("clang").args(&args).output().unwrap();
            assert!(
                output.status.success(),
                "{name}: clang refused the LLVM IR:\n{}\n--- the IR ---\n{ll}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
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
    run(&mut link);
    let output = Command::new(&program).output().unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
    )
}

fn backends() -> Vec<Backend> {
    let mut backends = vec![Backend::Cranelift];
    if has("clang") {
        backends.push(Backend::Llvm);
    } else {
        eprintln!("skipped the LLVM backend: needs `clang`");
    }
    backends
}

fn check_program(name: &str) {
    if !(cfg!(unix) && has("cc")) {
        eprintln!("skipped {name}: needs a Unix `cc`");
        return;
    }
    let text = std::fs::read_to_string(programs_dir().join(format!("{name}.lir"))).unwrap();
    let expected = expected(&text);
    for backend in backends() {
        let (status, stdout) = build_and_run(name, backend);
        assert_eq!(
            stdout, expected.stdout,
            "{name} with {backend}: what it printed"
        );
        match expected.status {
            Some(code) => assert_eq!(status, Some(code), "{name} with {backend}: its status"),
            None => assert!(
                status.is_none_or(|c| c != 0),
                "{name} with {backend}: a trap must stop it, and it exited {status:?}"
            ),
        }
    }
}

macro_rules! programs {
    ($($name:ident),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                check_program(stringify!($name));
            }
        )*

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
    values,
    loops,
    globals,
    casts,
    shifts,
    divide,
    noreturn,
    names,
    trap_rem_overflow,
    trap_div_narrow,
    trap_rem_zero,
    big_stack,
);
