//! A module may hold an imported function and an internal one of the same
//! name, as when a language's runtime imports `write` and the program
//! defines a `write` of its own. The import keeps its symbol; the internal
//! function gets a local one, and each call reaches its own function.
//!
//! The text form gives every name in a module one meaning, so the module
//! is written with another name and renamed here. Linked with the system's
//! `cc` and run; without a Unix `cc` the test says so and passes.

use std::path::{Path, PathBuf};
use std::process::Command;

use liminal_codegen::{Target, cranelift};

#[test]
fn an_internal_function_and_an_import_share_a_name() {
    let has_cc = Command::new("cc")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !(cfg!(unix) && has_cc) {
        eprintln!("skipped: needs a Unix `cc`");
        return;
    }
    let text = r#"
        (import print_i64 ((x i64)) void)
        (import write ((fd i32) (bytes ptr) (count u64)) i64)
        (func mine ((x i64)) i64 (add x 1000))
        (func main entry () i32
          (call print_i64 (call write 1 "out\n" 4))
          (call print_i64 (call mine 5))
          0)
    "#;
    let mut checked = liminal_ir::check_text(text, "shared");
    assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
    let module = &mut checked.module;
    let mine = module.functions.iter().position(|f| f.name == "mine");
    module.functions[mine.unwrap()].name = "write".to_owned();
    let object = cranelift::object(module, &Target::host()).unwrap();

    let scratch = Scratch::new();
    let dir = &scratch.0;
    std::fs::write(dir.join("shared.o"), &object).unwrap();
    let support = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/support.c");
    let link = Command::new("cc")
        .arg("-o")
        .arg(dir.join("shared"))
        .arg(dir.join("shared.o"))
        .arg(support)
        .output()
        .unwrap();
    assert!(
        link.status.success(),
        "{}",
        String::from_utf8_lossy(&link.stderr)
    );
    let run = Command::new(dir.join("shared")).output().unwrap();
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "out\n4\n1005\n");
}

/// A scratch directory, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("lim-codegen-shared-{}", std::process::id()));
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
