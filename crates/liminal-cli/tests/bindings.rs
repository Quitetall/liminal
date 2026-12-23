//! `lim bindings`: declarations, for C, Rust and Lean, of the functions
//! code Liminal compiles defines, and that interface files describe.

use std::process::{Command, Output};

use camino::Utf8PathBuf;

/// A directory of its own for test `name`, holding `files`.
fn scratch(name: &str, files: &[(&str, &str)]) -> Utf8PathBuf {
    let dir = Utf8PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("bindings")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (file, text) in files {
        std::fs::write(dir.join(file), text).unwrap();
    }
    dir
}

/// `lim ARGS`, run in `dir`.
fn lim(dir: &Utf8PathBuf, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lim"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

fn out(output: &Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn tool(name: &str) -> bool {
    Command::new(name)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

const FILES: &[(&str, &str)] = &[
    (
        "sum.tessel",
        "export fn sum(a, b) = a + b\nfn hidden(x) = x\n",
    ),
    (
        "lib.iface",
        "# A C library.\nfn scale(x: f64, by: f32) -> f64\nfn flag(on: bool, at: ptr) -> u8\n\
         fn stop(code: i32) -> never\nfn tick()\nfn match(type: i64, int: u16) -> i64\n",
    ),
];

#[test]
fn a_c_header_declares_what_the_files_define_and_compiles() {
    let dir = scratch("c", FILES);
    let header = out(&lim(&dir, &["bindings", "sum.tessel", "lib.iface"]));
    assert_eq!(
        header,
        "/* The functions sum.tessel and lib.iface define,\n \
         * declared for C by `lim bindings`: write it again rather than edit it. */\n\n\
         #pragma once\n\n#include <stdbool.h>\n#include <stdint.h>\n\n\
         /* sum.tessel */\nint64_t sum(int64_t a, int64_t b);\n\n\
         /* lib.iface */\n\
         double scale(double x, float by);\n\
         uint8_t flag(bool on, void *at);\n\
         _Noreturn void stop(int32_t code);\n\
         void tick(void);\n\
         int64_t match(int64_t type, uint16_t);\n"
    );
    if !tool("cc") {
        eprintln!("note: no cc; the header is not compiled");
        return;
    }
    let made = lim(
        &dir,
        &["bindings", "sum.tessel", "lib.iface", "-o", "parts.h"],
    );
    assert!(made.status.success());
    assert!(String::from_utf8_lossy(&made.stderr).contains("declared for C in parts.h"));
    std::fs::write(
        dir.join("use.c"),
        "#include \"parts.h\"\nint main(void) { return (int)sum(1, 2); }\n",
    )
    .unwrap();
    let compiled = Command::new("cc")
        .args(["-std=c11", "-Wall", "-Werror", "-fsyntax-only", "use.c"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
}

#[test]
fn a_rust_block_declares_what_the_files_define_and_compiles() {
    let dir = scratch("rust", FILES);
    let block = out(&lim(
        &dir,
        &["bindings", "sum.tessel", "lib.iface", "--for", "rust"],
    ));
    assert_eq!(
        block,
        "// The functions sum.tessel and lib.iface define,\n\
         // declared for Rust by `lim bindings`: write it again rather than edit it.\n\n\
         unsafe extern \"C\" {\n    // sum.tessel\n    pub fn sum(a: i64, b: i64) -> i64;\n\n    \
         // lib.iface\n    pub fn scale(x: f64, by: f32) -> f64;\n    \
         pub fn flag(on: bool, at: *mut core::ffi::c_void) -> u8;\n    \
         pub fn stop(code: i32) -> !;\n    pub fn tick();\n    \
         pub fn r#match(r#type: i64, int: u16) -> i64;\n}\n"
    );
    if !tool("rustc") {
        eprintln!("note: no rustc; the block is not compiled");
        return;
    }
    std::fs::write(
        dir.join("lib.rs"),
        format!("#![deny(warnings)]\n#![allow(dead_code)]\n{block}"),
    )
    .unwrap();
    let compiled = Command::new("rustc")
        .args([
            "--edition",
            "2024",
            "--crate-type",
            "lib",
            "--emit",
            "metadata",
            "lib.rs",
        ])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
}

#[test]
fn lean_declarations_say_what_lean_cannot_declare() {
    let dir = scratch("lean", FILES);
    let declared = out(&lim(
        &dir,
        &["bindings", "sum.tessel", "lib.iface", "--for", "lean"],
    ));
    assert_eq!(
        declared,
        "-- The functions sum.tessel and lib.iface define,\n\
         -- declared for Lean by `lim bindings`: write it again rather than edit it.\n\n\
         -- sum.tessel\n@[extern \"sum\"] opaque sum : Int64 → Int64 → Int64\n\n\
         -- lib.iface\n\
         @[extern \"scale\"] opaque scale : Float → Float32 → Float\n\
         @[extern \"flag\"] opaque flag : Bool → USize → UInt8\n\
         -- `stop` gives no value, which an `@[extern]` declaration cannot say: call it from C\n\
         -- `tick` gives no value, which an `@[extern]` declaration cannot say: call it from C\n\
         @[extern \"match\"] opaque «match» : Int64 → UInt16 → Int64\n"
    );
}

#[test]
fn a_language_of_a_project_is_declared_too() {
    let dir = scratch(
        "project",
        &[
            (
                "Liminal.toml",
                "[languages]\ngrammars = [\"scale.grammar\"]\n",
            ),
            (
                "scale.grammar",
                "language scale 1\nextensions scale\ntoken space /[ \\t\\r\\n]+/ skip\n\
                 token name /[a-z]+/ name \"a name\"\ntoken number /[0-9]+/ number \"a number\"\n\
                 items item\n\
                 item = \"scale\" ~ f:name \"by\" factor:number => (func $f export ((x i64)) i64 (mul x $factor))\n",
            ),
            ("triple.scale", "scale triple by 3\n"),
        ],
    );
    assert!(
        out(&lim(&dir, &["bindings", "triple.scale"]))
            .ends_with("/* triple.scale */\nint64_t triple(int64_t x);\n")
    );
}

#[test]
fn a_file_with_problems_or_of_another_dialect_is_refused() {
    let dir = scratch(
        "refused",
        &[("bad.iface", "fn f(x: int)\n"), ("page.md", "# A page\n")],
    );
    let bad = lim(&dir, &["bindings", "bad.iface"]);
    assert_eq!(bad.status.code(), Some(4));
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains(
            "bad.iface:1:9: error[L0140]: expected the type of `x`, such as `i64`, found `int`"
        ),
        "{}",
        String::from_utf8_lossy(&bad.stderr)
    );
    let page = lim(&dir, &["bindings", "page.md"]);
    assert_eq!(page.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&page.stderr).contains("page.md is read as gfm"),
        "{}",
        String::from_utf8_lossy(&page.stderr)
    );
}
