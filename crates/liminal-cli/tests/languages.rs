//! Languages a project defines in grammar files, named by `[languages]` in
//! its `Liminal.toml`: `lim` reads their files without being built again.

use std::process::{Command, Output};

use camino::Utf8PathBuf;

const TOY: &str = r#"language toy 1
summary "A toy language: a function that is a number"
extensions toy
token space /[ \t\r\n]+/ skip
token number /[0-9]+/ number "a number"
items item
item = "fn" ~ body:e => (func main entry () i64 $body)
e = n:number => $n
"#;

struct Project(Utf8PathBuf);

impl Project {
    fn new(name: &str, grammar: &str, toy: &str) -> Self {
        let dir = Utf8PathBuf::from_path_buf(std::env::temp_dir())
            .unwrap()
            .join(format!("lim-languages-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let project = Self(dir);
        project.write(
            "Liminal.toml",
            "[languages]\ngrammars = [\"toy.grammar\"]\n",
        );
        project.write("toy.grammar", grammar);
        project.write("a.toy", toy);
        project
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.0.join(file), text).unwrap();
    }

    fn lim(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_lim"))
            .args(args)
            .current_dir(&self.0)
            .env("NO_COLOR", "1")
            .output()
            .unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn said(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn a_project_language_is_a_dialect_its_files_are_read_with() {
    let project = Project::new("dialect", TOY, "fn 1\n");
    let listed = project.lim(&["dialects"]);
    assert!(listed.status.success(), "{}", said(&listed));
    assert!(said(&listed).contains("toy@1"), "{}", said(&listed));

    let compiled = project.lim(&["compile", "a.toy"]);
    assert!(compiled.status.success(), "{}", said(&compiled));
    assert!(
        said(&compiled).contains("language-toy"),
        "{}",
        said(&compiled)
    );

    let checked = project.lim(&["check", "."]);
    assert!(checked.status.success(), "{}", said(&checked));
}

#[test]
fn a_file_of_a_project_language_has_its_problems() {
    let project = Project::new("problems", TOY, "fn x\n");
    let checked = project.lim(&["check", "."]);
    assert_eq!(checked.status.code(), Some(4), "{}", said(&checked));
    assert!(
        said(&checked).contains("a.toy:1:4: error[L0140]"),
        "{}",
        said(&checked)
    );
}

#[test]
fn a_grammar_with_problems_is_said_at_the_key_and_in_the_grammar() {
    let project = Project::new("grammar", &TOY.replace("n:number", "n:digits"), "fn 1\n");
    let checked = project.lim(&["check", "."]);
    let said = said(&checked);
    assert_eq!(checked.status.code(), Some(4), "{said}");
    assert!(said.contains("Liminal.toml:2:1:"), "{said}");
    assert!(said.contains("toy.grammar has 1 problem"), "{said}");
    assert!(said.contains("toy.grammar:8:7: error[L0142]"), "{said}");
}

#[cfg(unix)]
#[test]
fn a_grammar_reached_through_a_link_out_of_the_project_is_not_read() {
    let project = Project::new("link", TOY, "fn 1\n");
    let outside = Project::new("link-outside", TOY, "fn 1\n");
    std::os::unix::fs::symlink(&outside.0, project.0.join("languages")).unwrap();
    project.write(
        "Liminal.toml",
        "[languages]\ngrammars = [\"languages/toy.grammar\"]\n",
    );
    let checked = project.lim(&["check", "."]);
    let said = said(&checked);
    assert!(said.contains("it leads out of the project"), "{said}");
}

#[test]
fn a_summary_with_control_characters_is_shown_escaped() {
    let grammar = TOY.replace(
        "summary \"A toy language: a function that is a number\"",
        "summary \"A toy \u{1b}[31mlanguage\"",
    );
    let project = Project::new("escape", &grammar, "fn 1\n");
    let listed = project.lim(&["dialects"]);
    let said = said(&listed);
    assert!(!said.contains('\u{1b}'), "{said:?}");
}
