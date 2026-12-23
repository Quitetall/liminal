//! Plumb, the toy language of `examples/languages/plumb.grammar`: it
//! loads, reads its sample without problems, says what is wrong in its
//! own words, and refuses what nests too deep. Its sample, compiled by
//! each backend and linked with a C `main`, runs as the C program says,
//! and so does its runtime: `print`, `mod` and `^`, and how they stop.
//!
//! The programs need a Unix `cc`, and the LLVM backend `clang`; a test
//! without its tools says so and passes.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use liminal_codegen::Target;
use liminal_dialect::HirValue;
use liminal_grammar::{Grammar, ItemKind};

const PLUMB: &str = include_str!("../../../examples/languages/plumb.grammar");
const SAMPLE: &str = include_str!("../../../examples/languages/plumb/geometry.plumb");

fn plumb() -> Grammar {
    match Grammar::load(PLUMB) {
        Ok(grammar) => grammar,
        Err(problems) => {
            let shown: Vec<String> = problems
                .iter()
                .map(|p| {
                    let line = 1 + PLUMB[..p.span.start.min(PLUMB.len())].matches('\n').count();
                    format!("line {line}: {}", p.message)
                })
                .collect();
            panic!("plumb.grammar does not load:\n{}", shown.join("\n"));
        }
    }
}

/// Run `f` on a thread with a small stack, as a caller might have.
fn small_stack<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn_scoped(scope, f)
            .expect("spawn")
            .join()
            .expect("no stack overflow")
    })
}

fn messages(source: &str) -> Vec<String> {
    plumb()
        .read(source)
        .diagnostics
        .into_iter()
        .map(|d| d.message)
        .collect()
}

/// The names of the functions a reading's items define, in order.
fn item_names(source: &str) -> Vec<String> {
    plumb()
        .read(source)
        .items
        .iter()
        .filter(|item| matches!(item.kind, ItemKind::Rule(_)))
        .filter_map(|item| {
            item.attributes.iter().find_map(|(n, v)| match v {
                HirValue::String(s) if n == "name" => Some(s.clone()),
                _ => None,
            })
        })
        .collect()
}

#[test]
fn the_grammar_loads() {
    let grammar = plumb();
    assert_eq!(grammar.id(), "plumb@1");
    assert_eq!(grammar.extensions(), ["plumb"]);
    for word in ["function", "elif", "mod", "check"] {
        assert!(grammar.keywords().contains(&word), "{word}");
    }
}

#[test]
fn the_sample_reads_without_problems() {
    let reading = plumb().read(SAMPLE);
    assert_eq!(reading.diagnostics, Vec::new());
    assert_eq!(reading.checked.problems, Vec::new());
    assert_eq!(
        item_names(SAMPLE),
        [
            "c_scale",
            "sq",
            "root",
            "hypotenuse",
            "basel",
            "clamp",
            "digits",
            "scaled_sum"
        ]
    );
    let exports: Vec<&str> = reading.checked.exports().map(|f| f.name.as_str()).collect();
    assert_eq!(
        exports,
        [
            "root",
            "hypotenuse",
            "basel",
            "clamp",
            "digits",
            "scaled_sum"
        ]
    );
}

#[test]
fn the_items_hold_all_the_text() {
    let grammar = plumb();
    for source in [
        SAMPLE,
        "",
        "function",
        "function f(x) is\n  var y := (\n",
        "\u{feff}function f() = 1;",
        "x\r\nfunction g() = 2;\r\n",
        "{ only a comment }",
        "{ a comment\n  over lines }\nfunction f() = 1;\n",
        "{ never closed\nfunction f() = 1;\n",
    ] {
        let reading = grammar.read(source);
        let mut at = liminal_dialect::text_start(source);
        for item in &reading.items {
            assert_eq!(item.span.start, at, "{source:?}: {:?}", reading.items);
            at = item.span.end;
        }
        assert_eq!(at, source.len(), "{source:?}: {:?}", reading.items);
    }
}

/// What the checker finds, in the words the grammar gives it.
const CHECKER_MISTAKES: &[(&str, &str)] = &[
    (
        "function f(x) = g(x);",
        "no function `g`; one written in another language needs `extern function g(…);`",
    ),
    (
        "function f(x) = y;",
        "`y` is not a variable here; make one with `var y := …;`",
    ),
    (
        "function f() is y := 1; return y; end;",
        "`y` is not a variable here",
    ),
    (
        "function f(x) = abs;",
        "`abs` is a function, not a variable; call it with `abs(…)`",
    ),
    ("function f(x) = f();", "`f` takes 1 value, and is given 0"),
    (
        "function f(x) is var a := 1; var a := 2; return a; end;",
        "`a` is already a variable of this block",
    ),
    (
        "function f(x) is if x > 0 then return 1; end; end;",
        "a function gives a number on every path",
    ),
    (
        "function f(x) is print x; end;",
        "a function gives a number on every path",
    ),
    (
        "function f(x) = x;\nfunction f(y) = y;",
        "`f` is defined twice",
    ),
    ("function abs(x) = x;", "`abs` is built into Plumb"),
    ("export function int(x) = x;", "a word C reserves"),
    (
        "function f(x) = 1e999;",
        "`1e999` is not a number Plumb has",
    ),
];

/// What does not read, and what the grammar says of it.
const READING_MISTAKES: &[(&str, &str)] = &[
    ("function f(x) = 2x;", "`2x` is not a number Plumb reads"),
    ("function f(x) = 1.;", "`1.` is not a number Plumb reads"),
    ("function f(x) = x $ 1;", "`$` has no meaning in Plumb"),
    (
        "function f(x) = x; { never closed",
        "this comment has no `}` to close it",
    ),
    (
        "let x = 1;",
        "expected `function`, `export function` or `extern function`, found `let`",
    ),
    ("export extern function f(x);", "Plumb cannot export it"),
    (
        "extern f(x);",
        "expected `function` after `extern`, found `f`",
    ),
    (
        "function (x) = x;",
        "expected the name of the function, found `(`",
    ),
    (
        "function f(x,) = x;",
        "expected the name of a parameter after `,`, found `)`",
    ),
    (
        "function f(x) { return x; }",
        "expected `=` or `is` after the parameters of `f`",
    ),
    (
        "function f(x) = x",
        "expected `;` to end the statement, found the end of the text",
    ),
    (
        "function f(x) is return x end;",
        "expected `;` to end the statement, found `end`",
    ),
    (
        "function f(x) is return x;\nfunction g() = 1;",
        "expected `end;` before the next function, found `function`",
    ),
    (
        "function f(x) is return x; end",
        "expected `;` after the `end` of `f`",
    ),
    (
        "function f(x) is x = 1; return x; end;",
        "Plumb gives a variable a value with `:=`",
    ),
    (
        "function f(x) is x + 1; return x; end;",
        "expected `:=` to give it a value, or `(` to call it, found `+`",
    ),
    (
        "function f(x) is var y = 1; return y; end;",
        "expected `:=` and the first value of `y`, found `=`",
    ),
    (
        "function f(x) is 1; end;",
        "expected a statement, such as `var x := 1;` or `return x;`, found `1`",
    ),
    (
        "function f(x) = x < 1;",
        "a comparison is not a value in Plumb",
    ),
    (
        "function f(x) = abs(x > 1);",
        "a comparison is not a value in Plumb",
    ),
    (
        "function f(x) = (x = 1);",
        "a comparison is not a value in Plumb",
    ),
    (
        "function f(x) is if x then return 1; end; return 0; end;",
        "expected a comparison, such as `x > 0`, found `then`",
    ),
    (
        "function f(x) is if x == 1 then return 1; end; return 0; end;",
        "Plumb compares with one `=`",
    ),
    (
        "function f(x) is while x != 1 do x := x - 1; end; return x; end;",
        "Plumb writes not-equal as `<>`",
    ),
    (
        "function f(x) is if 0 < x < 2 then return 1; end; return 0; end;",
        "comparisons do not chain",
    ),
    (
        "function f(x) is if x > 0 return 1; end; return 0; end;",
        "expected `then` after the condition, found `return`",
    ),
    (
        "function f(x) is while x > 0 do x := x - 1; else return x; end;",
        "expected `end;` to close the `while`, found `else`",
    ),
    (
        "function f(x) is if x > 0 then return 1; else return 2; else return 3; end; end;",
        "expected `end;` to close the `if`, found `else`",
    ),
    (
        "function f(x) is for i in 1 to 3 do end; return x; end;",
        "expected `from` and the first value of `i`, found `in`",
    ),
    (
        "function f(x) is for i from 1 do end; return x; end;",
        "expected `to` and the last value of `i`, found `do`",
    ),
    (
        "function f(x) = x ^ -1;",
        "a negative power goes in brackets, as in `x ^ (-1)`",
    ),
    ("function f(x) = (x + 1;", "expected `)`, found `;`"),
    (
        "function f(x) = f(x;",
        "expected `,` or `)` after a value, found `;`",
    ),
    ("function f(x) = x * ;", "expected a value, found `;`"),
];

#[track_caller]
fn assert_said(cases: &[(&str, &str)]) {
    for (source, expected) in cases {
        let found = messages(source);
        assert!(
            found.iter().any(|m| m.contains(expected)),
            "{source:?}: {found:?}"
        );
    }
}

#[test]
fn the_checker_speaks_in_plumbs_words() {
    assert_said(CHECKER_MISTAKES);
}

#[test]
fn what_does_not_read_is_said_and_what_to_do() {
    assert_said(READING_MISTAKES);
}

/// Each mistake is said once. A token that is a mistake, such as an
/// unclosed comment that runs to the end of the text, is not also a token
/// the rules did not expect; a block that ends without a value is not
/// also a `do` without one.
#[test]
fn each_mistake_is_said_once() {
    for source in [
        "function f(x) = x; { never closed\nfunction g() = 1;\n",
        "function f(x) = 2x;\n",
        "function f(x) is while x > 0 do x := x - 1; end; end;\n",
        "function f() is end;\n",
    ] {
        let found = messages(source);
        assert_eq!(found.len(), 1, "{source:?}: {found:?}");
    }
}

#[test]
fn one_mistake_does_not_hide_the_next_function() {
    let source = "export function f(x) is\n  var y := ;\n  return y;\nend;\n\nfunction g(x) = x +;\n\nfunction h(x) = x;\n";
    let reading = plumb().read(source);
    assert_eq!(reading.diagnostics.len(), 2, "{:?}", reading.diagnostics);
    assert_eq!(item_names(source), ["h"]);
    let source = "function broken( = 1;\nfunction fine() = 2;\n";
    assert_eq!(messages(source).len(), 1, "{:?}", messages(source));
    assert_eq!(item_names(source), ["fine"]);
}

fn assert_refused(grammar: &Grammar, source: &str) {
    let found = small_stack(|| grammar.read(source).diagnostics);
    assert!(
        found.iter().any(|d| d.message.contains("nesting")),
        "{}: {found:?}",
        &source[..40]
    );
}

#[test]
fn deep_nesting_is_refused_not_a_stack_overflow() {
    let grammar = plumb();
    let deep = 100_000;
    for source in [
        format!(
            "function f() = {}1{};\n",
            "(".repeat(deep),
            ")".repeat(deep)
        ),
        format!(
            "function f() is if {}1 < 2{} then return 1; end; return 0; end;\n",
            "(".repeat(deep),
            ")".repeat(deep)
        ),
        // A bracket is read as a condition first, then as a value.
        format!(
            "function f() is if {}1{} < 2 then return 1; end; return 0; end;\n",
            "(".repeat(deep),
            ")".repeat(deep)
        ),
        format!(
            "function f() is check {}1 < 2; return 0; end;\n",
            "not ".repeat(deep)
        ),
        format!(
            "function f() is if 1 < 2 then {}end; return 0; end;\n",
            "elif 1 < 2 then ".repeat(deep)
        ),
        format!("function f() = {}1;\n", "- ".repeat(deep)),
        format!("function f(x) = x{};\n", " + 1".repeat(2 * deep)),
        format!("function f(x) = x{};\n", " ^ 1".repeat(2 * deep)),
        format!(
            "function f() is check 1 < 2{}; return 0; end;\n",
            " and 1 < 2".repeat(2 * deep)
        ),
    ] {
        assert_refused(&grammar, &source);
    }
}

#[test]
fn nesting_within_the_limit_reads() {
    let grammar = plumb();
    for source in [
        format!("function f() = {}1{};\n", "(".repeat(100), ")".repeat(100)),
        format!(
            "function f() is if {}1 < 2{} then return 1; end; return 0; end;\n",
            "(".repeat(100),
            ")".repeat(100)
        ),
        format!(
            "function f() is if {}1{} < 2 then return 1; end; return 0; end;\n",
            "(".repeat(100),
            ")".repeat(100)
        ),
        format!("function g(x) = x{};\n", " + 1".repeat(300)),
    ] {
        let found = small_stack(|| grammar.read(&source).diagnostics);
        assert_eq!(found, Vec::new());
    }
}

// ---- Compiled, linked with C and run ----

/// How the IR is compiled.
#[derive(Debug, Clone, Copy)]
enum Backend {
    Cranelift,
    /// LLVM IR through clang, optimised.
    Llvm,
    /// LLVM IR through clang at `-O0`, where no optimisation hides IR
    /// that is wrong.
    LlvmO0,
}

fn has(tool: &str) -> bool {
    Command::new(tool)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Whether this machine has what `backend` needs to build and run a
/// program; if not, say so.
fn can_build(backend: Backend, what: &str) -> bool {
    if !(cfg!(unix) && has("cc")) {
        eprintln!("skipped {what}: needs a Unix `cc`");
        return false;
    }
    if matches!(backend, Backend::Llvm | Backend::LlvmO0) && !has("clang") {
        eprintln!("skipped {what} with LLVM: needs `clang`");
        return false;
    }
    true
}

/// A scratch directory, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("lim-plumb-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("make the scratch directory");
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Run `command`, which must succeed without a word on standard error.
fn quietly(command: &mut Command) {
    let output = command.output().expect("run");
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{command:?}:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// `source`, in Plumb, compiled by `backend` and linked with the C file
/// `main_c`: the program, in `scratch`.
fn build(source: &str, main_c: &Path, backend: Backend, scratch: &Scratch) -> PathBuf {
    let reading = plumb().read(source);
    assert_eq!(reading.diagnostics, Vec::new());
    let module = &reading.checked.module;
    let target = Target::host();
    let object = scratch.0.join("plumb.o");
    match backend {
        Backend::Cranelift => {
            let bytes = liminal_codegen::cranelift::object(module, &target)
                .unwrap_or_else(|e| panic!("Cranelift: {e}"));
            std::fs::write(&object, bytes).expect("write the object");
        }
        Backend::Llvm | Backend::LlvmO0 => {
            let ll = liminal_codegen::llvm::text(module, &target)
                .unwrap_or_else(|e| panic!("LLVM: {e}"));
            let input = scratch.0.join("plumb.ll");
            std::fs::write(&input, &ll).expect("write the LLVM IR");
            let args = liminal_codegen::llvm::clang_args(
                &target,
                matches!(backend, Backend::LlvmO0),
                &input.to_string_lossy(),
                &object.to_string_lossy(),
            );
            quietly(Command::new("clang").args(&args));
        }
    }
    let program = scratch.0.join("program");
    let mut link = Command::new("cc");
    link.arg("-o").arg(&program).arg(&object).arg(main_c);
    if cfg!(target_os = "linux") {
        // An object that needs its code patched at load time is refused,
        // as lld refuses it.
        link.args(["-Wl,-z,text", "-Wl,--fatal-warnings"]);
    }
    quietly(&mut link);
    program
}

fn run(program: &Path, args: &[&str]) -> Output {
    Command::new(program).args(args).output().expect("run")
}

/// The line of `source` that holds `text`, from 1.
fn line_of(source: &str, text: &str) -> usize {
    let at = source.find(text).expect("the text is there");
    1 + source[..at].matches('\n').count()
}

fn sample_runs(backend: Backend) {
    if !can_build(backend, "the sample") {
        return;
    }
    let scratch = Scratch::new(&format!("sample-{backend:?}"));
    let main_c =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/languages/plumb/main.c");
    let program = build(SAMPLE, &main_c, backend, &scratch);
    let output = run(&program, &[]);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "root(2) = 1.414213562\n\
         hypotenuse(3, 4) = 5\n\
         basel(1000) = 1.643935\n\
         clamp(7, 0, 5) = 5\n\
         6\n9\n0\n4\n\
         digits(4096) = 4\n\
         scaled_sum(4) = 100\n",
        "{backend:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.status.code(), Some(0), "{backend:?}");
    // A failed `check` stops the program, with its text and line.
    let output = run(&program, &["-1"]);
    assert_eq!(output.status.code(), Some(70), "{backend:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!(
            "plumb: check failed: x >= 0 on line {}\n",
            line_of(SAMPLE, "check x >= 0")
        ),
        "{backend:?}"
    );
    assert!(output.stdout.is_empty(), "{backend:?}");
}

#[test]
fn the_sample_runs_compiled_by_cranelift() {
    sample_runs(Backend::Cranelift);
}

#[test]
fn the_sample_runs_compiled_by_llvm() {
    sample_runs(Backend::Llvm);
}

#[test]
fn the_sample_runs_compiled_by_llvm_at_o0() {
    sample_runs(Backend::LlvmO0);
}

/// What the runtime does: `print`, `mod` and `^`, and how they stop.
const RUNTIME: &str = "{ The runtime, from C. }
export function modulo(a, b) = a mod b;
export function power(x, n) =
  x ^ n;
export function show(x) is
  print x;
  return x;
end;
";

const RUNTIME_MAIN: &str = r#"#include <stdio.h>
#include <string.h>

double modulo(double a, double b);
double power(double x, double n);
double show(double x);

int main(int argc, char **argv) {
    if (argc > 1 && strcmp(argv[1], "mod") == 0) modulo(1, 0);
    if (argc > 1 && strcmp(argv[1], "pow") == 0) power(2, 0.5);
    double zero = 0;
    double values[] = {0, -0.125, 2.5, 1e20, 1.5e-7, 123456.789, 1e12,
                       999999.9999999, -42, 1 / zero, -1 / zero, zero / zero};
    for (size_t i = 0; i < sizeof values / sizeof values[0]; i++) show(values[i]);
    printf("%g %g %g %g %g\n", modulo(-7, 3), modulo(7, -3), modulo(7.5, 2),
           power(2, 10), power(2, -2));
    return 0;
}
"#;

fn runtime_runs(backend: Backend) {
    if !can_build(backend, "the runtime") {
        return;
    }
    let scratch = Scratch::new(&format!("runtime-{backend:?}"));
    let main_c = scratch.0.join("main.c");
    std::fs::write(&main_c, RUNTIME_MAIN).expect("write main.c");
    let program = build(RUNTIME, &main_c, backend, &scratch);
    let output = run(&program, &[]);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "0\n-0.125\n2.5\n1e20\n1.5e-7\n123456.789\n1e12\n1000000\n-42\ninf\n-inf\nnan\n\
         2 -2 1.5 1024 0.25\n",
        "{backend:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.status.code(), Some(0), "{backend:?}");
    for (arg, said, text) in [
        ("mod", "`mod` by zero", "a mod b"),
        ("pow", "`^` takes a whole number as its power", "x ^ n"),
    ] {
        let output = run(&program, &[arg]);
        assert_eq!(output.status.code(), Some(70), "{backend:?} {arg}");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            format!("plumb: {said} on line {}\n", line_of(RUNTIME, text)),
            "{backend:?} {arg}"
        );
    }
}

#[test]
fn the_runtime_runs_compiled_by_cranelift() {
    runtime_runs(Backend::Cranelift);
}

#[test]
fn the_runtime_runs_compiled_by_llvm() {
    runtime_runs(Backend::Llvm);
}

#[test]
fn the_runtime_runs_compiled_by_llvm_at_o0() {
    runtime_runs(Backend::LlvmO0);
}
