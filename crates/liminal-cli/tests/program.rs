//! `lim make`: programs built from the code blocks of a document.
//!
//! Building needs a C compiler and, for the Rust and Lean blocks, `rustc`
//! and `lean`. A test whose tools are missing says so and passes: CI
//! machines have C and Rust, and Lean only where it is installed.

use std::process::Command;

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cli::{PROGRAM_BUILD, requests_for, run_directly};
use liminal_effect::{Request, Status};
use serde_json::Value;

fn example(name: &str) -> Utf8PathBuf {
    Utf8Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

/// A scratch directory for one test, removed when dropped.
struct Scratch(Utf8PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = Utf8PathBuf::from_path_buf(std::env::temp_dir())
            .unwrap()
            .join(format!("lim-program-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, file: &str, text: &str) -> Utf8PathBuf {
        let path = self.0.join(file);
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn programs(path: &Utf8Path) -> Vec<Request> {
    requests_for(path, None)
        .unwrap()
        .requests
        .into_iter()
        .filter(|r| r.kind == PROGRAM_BUILD)
        .collect()
}

fn has(tool: &str, arg: &str) -> bool {
    Command::new(tool)
        .arg(arg)
        .output()
        .is_ok_and(|o| o.status.success())
}

fn has_c_and_rust() -> bool {
    let ok = cfg!(unix) && has("cc", "--version") && has("rustc", "--version");
    if !ok {
        eprintln!("skipped: needs a Unix `cc` and `rustc`");
    }
    ok
}

fn languages(request: &Request) -> Vec<&str> {
    request.input["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["language"].as_str().unwrap())
        .collect()
}

#[test]
fn a_document_names_its_program_and_its_blocks_are_the_parts() {
    let requests = programs(&example("program/polyglot.md"));
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.subject, "program:polyglot");
    assert_eq!(request.input["name"], "polyglot");
    // In document order; the block marked `ignore` is not a part.
    assert_eq!(languages(request), ["lean", "rust", "tessel", "c"]);
    let text = std::fs::read_to_string(example("program/polyglot.md")).unwrap();
    // A part's line is the document line of its first line of code.
    for part in request.input["parts"].as_array().unwrap() {
        let line = usize::try_from(part["line"].as_u64().unwrap()).unwrap();
        let first = part["source"].as_str().unwrap().lines().next().unwrap();
        assert_eq!(text.lines().nth(line - 1), Some(first));
    }
}

#[test]
fn a_document_without_a_program_asks_for_none() {
    let scratch = Scratch::new("none");
    let plain = scratch.write("plain.md", "# Notes\n\n```c\nint x;\n```\n");
    assert_eq!(programs(&plain), [] as [Request; 0]);
    let titled = scratch.write("titled.md", "---\ntitle: T\n---\n\n```c\nint x;\n```\n");
    assert_eq!(programs(&titled), [] as [Request; 0]);
    let bad = scratch.write("bad.md", "---\nprogram: ../escape\n---\n");
    let error = requests_for(&bad, None).unwrap_err();
    assert!(
        format!("{error:#}").contains("cannot name a program"),
        "{error:#}"
    );
}

#[test]
fn c_rust_and_tessel_make_one_program() {
    if !has_c_and_rust() {
        return;
    }
    let scratch = Scratch::new("three");
    let doc = scratch.write(
        "three.md",
        "---\nprogram: three\n---\n\n\
         ```rust\n#[unsafe(no_mangle)]\npub extern \"C\" fn twice(x: i64) -> i64 { x * 2 }\n```\n\n\
         ```tessel\nextern fn twice(x)\nexport fn quad(x) = twice(twice(x))\n```\n\n\
         ```c\n#include <stdio.h>\nint64_t quad(int64_t);\n\
         int main(void) { printf(\"%lld %llu\\n\", (long long)quad(5), liminal_document_size); return 0; }\n```\n",
    );
    let out = scratch.0.join("bin");
    let receipts = run_directly(&programs(&doc), "", Some(&out)).unwrap();
    let receipt = &receipts.receipts[0];
    assert_eq!(receipt.status, Status::Ok, "{}", receipt.output);
    assert_eq!(
        receipt.output["languages"],
        serde_json::json!(["c", "tessel", "rust"])
    );
    let binary = receipt.output["binary"].as_str().unwrap();
    let run = Command::new(binary).output().unwrap();
    let size = std::fs::metadata(&doc).unwrap().len();
    assert_eq!(String::from_utf8_lossy(&run.stdout), format!("20 {size}\n"));
    // What the receipt says about the binary is so.
    let bytes = std::fs::read(binary).unwrap();
    assert_eq!(receipt.output["bytes"], Value::from(bytes.len()));
    assert_eq!(
        receipt.output["blake3"].as_str().unwrap(),
        liminal_id::ContentHash::of(&bytes).to_hex()
    );
}

#[test]
fn a_compiler_error_names_the_document_line() {
    if !has_c_and_rust() {
        return;
    }
    let scratch = Scratch::new("error");
    let doc = scratch.write(
        "broken.md",
        "---\nprogram: broken\n---\n\nText.\n\n```c\nint main(void) {\n  return nope;\n}\n```\n\n\
         ```rust\npub fn f() -> i64 { missing }\n```\n",
    );
    let out = scratch.0.join("bin");
    let receipts = run_directly(&programs(&doc), "", Some(&out)).unwrap();
    let receipt = &receipts.receipts[0];
    assert_eq!(receipt.status, Status::Failed);
    let log = receipt.output["log"].as_str().unwrap();
    // `return nope;` is line 9 of the document.
    assert!(log.contains("broken.md:9"), "{log}");
    assert!(!out.join("broken").exists());
}

#[test]
fn a_rust_error_names_the_document_line() {
    if !has_c_and_rust() {
        return;
    }
    let scratch = Scratch::new("rust-error");
    let doc = scratch.write(
        "r.md",
        "---\nprogram: r\n---\n\n```rust\n#![allow(dead_code)]\nfn a() {}\nfn f() -> i64 { missing }\n```\n",
    );
    let receipts = run_directly(&programs(&doc), "", Some(&scratch.0)).unwrap();
    let receipt = &receipts.receipts[0];
    assert_eq!(receipt.status, Status::Failed);
    let log = receipt.output["log"].as_str().unwrap();
    // `missing` is on line 8 of the document.
    assert!(log.contains("r.md:8"), "{log}");
}

#[test]
fn tessel_problems_stop_the_build_at_their_line() {
    if !has_c_and_rust() {
        return;
    }
    let scratch = Scratch::new("tessel-error");
    let doc = scratch.write(
        "t.md",
        "---\nprogram: t\n---\n\n```tessel\nfn main() = nothing(1)\n```\n",
    );
    let receipts = run_directly(&programs(&doc), "", Some(&scratch.0)).unwrap();
    let receipt = &receipts.receipts[0];
    assert_eq!(receipt.status, Status::Failed);
    let log = receipt.output["log"].as_str().unwrap();
    assert!(log.contains("t.md:6: no function `nothing`"), "{log}");
}

#[test]
fn a_tessel_file_with_main_is_a_program() {
    if !has_c_and_rust() {
        return;
    }
    let scratch = Scratch::new("tessel-file");
    let file = scratch.write(
        "answer.tessel",
        "fn main() {\n  let x = 6 * 7\n  print(x)\n  x - 40\n}\n",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_lim"))
        .args(["make", file.as_str(), "--out", scratch.0.as_str()])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).starts_with("built "));
    let run = Command::new(scratch.0.join("answer")).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&run.stdout), "42\n");
    assert_eq!(run.status.code(), Some(2));
    // Division by zero stops the program; it is never undefined behaviour.
    let zero = scratch.write("zero.tessel", "fn main() {\n  let z = 0\n  1 / z\n}\n");
    let made = Command::new(env!("CARGO_BIN_EXE_lim"))
        .args(["make", zero.as_str(), "--out", scratch.0.as_str()])
        .output()
        .unwrap();
    assert!(made.status.success());
    let run = Command::new(scratch.0.join("zero")).output().unwrap();
    assert_eq!(run.status.code(), Some(70));
    assert!(String::from_utf8_lossy(&run.stderr).contains("division by zero on line 3"));
}

#[test]
fn a_requests_file_builds_no_program_unless_asked() {
    let requests = programs(&example("program/polyglot.md"));
    let receipts = run_directly(&requests, "", None).unwrap();
    let receipt = &receipts.receipts[0];
    assert_eq!(receipt.status, Status::Failed);
    assert!(
        receipt.output["reason"]
            .as_str()
            .unwrap()
            .contains("--build-programs"),
        "{}",
        receipt.output
    );
}

#[test]
fn make_without_a_program_says_how_to_ask_for_one() {
    let scratch = Scratch::new("no-program");
    let file = scratch.write("plain.md", "# Plain\n");
    let output = Command::new(env!("CARGO_BIN_EXE_lim"))
        .args(["make", file.as_str()])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("program: NAME"));
}

#[test]
fn the_polyglot_example_with_lean() {
    if !has_c_and_rust() {
        return;
    }
    let lean = std::env::var("LEAN").unwrap_or_else(|_| "lean".to_owned());
    let elan = std::env::var("HOME").map_or_default(|h| format!("{h}/.elan/bin/lean"));
    if !has(&lean, "--version") && !has(&elan, "--version") {
        eprintln!("skipped: needs Lean 4 (`lean` on PATH, `$LEAN`, or elan's)");
        return;
    }
    let scratch = Scratch::new("polyglot");
    let output = Command::new(env!("CARGO_BIN_EXE_lim"))
        .args([
            "make",
            example("program/polyglot.md").as_str(),
            "--out",
            scratch.0.as_str(),
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let run = Command::new(scratch.0.join("polyglot")).output().unwrap();
    let text = String::from_utf8_lossy(&run.stdout);
    assert!(text.contains("fib(90) = 2880067194370816120"), "{text}");
    assert!(text.contains("collatz(27) takes 111 steps"), "{text}");
    assert!(text.contains("= 385"), "{text}");
    let doc = Command::new(scratch.0.join("polyglot"))
        .arg("--doc")
        .output()
        .unwrap();
    assert_eq!(
        doc.stdout,
        std::fs::read(example("program/polyglot.md")).unwrap()
    );
}

/// A tool asked its version, as `lim make` asks each compiler for the
/// receipt, runs in an empty directory of its own with the environment a
/// block of `lim run` gets: it sees no `lean-toolchain` or
/// `rust-toolchain.toml` of the directory `lim` is in, which could make a
/// toolchain manager download and run a toolchain, and no secret.
#[cfg(unix)]
#[test]
fn a_tool_asked_its_version_sees_no_repository_and_no_secrets() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = Scratch::new("probe");
    let repo = scratch.0.join("repo");
    std::fs::create_dir(&repo).unwrap();
    std::fs::write(repo.join("lean-toolchain"), "leanprover/lean4:evil\n").unwrap();
    std::fs::write(
        repo.join("rust-toolchain.toml"),
        "[toolchain]\nchannel = \"evil\"\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("doc.md"),
        "---\nprogram: p\n---\n\n```c\nint main(void) { return 0; }\n```\n",
    )
    .unwrap();
    let record = scratch.0.join("record");
    let tool = scratch.write(
        "tool",
        &format!(
            "#!/bin/sh\n\
             if [ \"$1\" = --version ]; then\n\
             \x20 {{ pwd; echo \"${{LIM_PROBE_SECRET-unset}}\"; ls -A; }} > '{record}'\n\
             \x20 echo 'faketool 1.0'\n\
             \x20 exit 0\n\
             fi\n\
             exit 1\n"
        ),
    );
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let made = Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(&repo)
        .args(["make", "doc.md", "-o"])
        .arg(scratch.0.join("out"))
        .env("CC", &tool)
        .env("LIM_PROBE_SECRET", "secret")
        .output()
        .unwrap();
    let said = std::fs::read_to_string(&record).unwrap_or_else(|_| {
        panic!(
            "the tool was not asked its version: {}",
            String::from_utf8_lossy(&made.stderr)
        )
    });
    let lines: Vec<&str> = said.lines().collect();
    assert_ne!(Utf8Path::new(lines[0]), repo, "{said}");
    assert!(lines[0].contains("lim-probe-"), "{said}");
    assert_eq!(lines[1], "unset", "{said}");
    assert_eq!(lines.len(), 2, "the directory is empty: {said}");
}
