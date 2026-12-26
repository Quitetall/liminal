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

/// A document language: titles are prose headings, records hold their
/// text, and both have ids a page links to.
const NOTES: &str = r#"language toy 1
summary "Toy notes: titles and records"
extensions toy
schema prose
token space /[ \t\r\n]+/ skip
token word /[A-Za-z0-9]+/ "a word"
items _item
_item = title | record
title = "=" ~ text:word -> (heading :level 1 :id (@lower $text) $text)
record = "@" ~ key:word -> (record :id $key)
"#;

#[test]
fn the_ids_of_a_document_language_are_linked_to_once_each() {
    let project = Project::new("document-ids", NOTES, "= Plans\n@ knuth84\n");
    project.write(
        "page.md",
        "[k](a.toy#knuth84) [p](a.toy#plans) [m](a.toy#missing)\n",
    );
    let checked = project.lim(&["check", "."]);
    let said = said(&checked);
    assert_eq!(checked.status.code(), Some(4), "{said}");
    let problems: Vec<&str> = said.lines().filter(|l| l.contains("error[")).collect();
    assert_eq!(
        problems,
        ["page.md:1:37: error[L0302]: link fragment #missing matches nothing in a.toy"],
        "{said}"
    );
}

/// BibTeX and Fountain, the document languages `lim` carries: a page links
/// to an entry by its key and to a scene by its heading, a key a file does
/// not have is said with those it has, and a query finds entries by their
/// fields and scenes by their class.
#[test]
fn the_document_languages_lim_carries_are_linked_to_and_queried() {
    let project = Project::new("carried", TOY, "fn 1\n");
    project.write(
        "refs.bib",
        include_str!("../../../examples/paper/references.bib"),
    );
    project.write(
        "play.fountain",
        include_str!("../../../examples/screenplay/the-last-lamp.fountain"),
    );
    project.write(
        "page.md",
        "# Page\n\n[T](refs.bib#knuth84) [S](play.fountain#the-harbour-from-above) [N](refs.bib#nope)\n",
    );
    let checked = project.lim(&["check", "."]);
    let output = said(&checked);
    assert_eq!(checked.status.code(), Some(4), "{output}");
    let problems: Vec<&str> = output
        .lines()
        .filter(|l| l.contains("error[") || l.contains("help:"))
        .collect();
    assert_eq!(
        problems,
        [
            "page.md:3:65: error[L0302]: link fragment #nope matches nothing in refs.bib",
            "  help: link to an id refs.bib has: #knuth84, #shannon48 and #sicp",
        ],
        "{output}"
    );

    let found = project.lim(&[
        "query",
        "kind:record attr.year<1980",
        ".",
        "--format",
        "json",
    ]);
    assert!(found.status.success(), "{}", said(&found));
    let found: serde_json::Value = serde_json::from_slice(&found.stdout).unwrap();
    assert_eq!(found.as_array().map(Vec::len), Some(1), "{found}");
    assert_eq!(found[0]["file"], "refs.bib");
    assert_eq!(found[0]["line"], 12);
    assert_eq!(found[0]["kind"], "record");
    assert_eq!(found[0]["id"], "shannon48");
    assert_eq!(found[0]["classes"], serde_json::json!(["article"]));
    assert_eq!(found[0]["attributes"]["year"], "1948");

    let found = project.lim(&["query", "class:scene", "."]);
    let output = said(&found);
    assert!(found.status.success(), "{output}");
    assert_eq!(output.lines().next(), Some("play.fountain"), "{output}");
}

/// The lines of `lim check`'s problems and their help.
fn problem_lines(output: &str) -> Vec<&str> {
    output
        .lines()
        .filter(|l| l.contains("error[") || l.contains("help:"))
        .collect()
}

#[test]
fn citations_name_works_of_the_bibliographies() {
    let project = Project::new("cited", TOY, "fn 1\n");
    project.write(
        "Liminal.toml",
        "[languages]\ngrammars = [\"toy.grammar\"]\n\n[build]\nmarkdown = \"gfmx\"\n",
    );
    project.write(
        "page.md",
        "# Page\n\n[@knuth84] [see @shanon48, p. 3; @sicp]\n",
    );
    let checked = project.lim(&["check", "."]);
    let output = said(&checked);
    assert_eq!(checked.status.code(), Some(4), "{output}");
    let help = |key: &str| {
        format!(
            "  help: add a BibTeX file (.bib) with an entry @{key} to the workspace, or list a \
             CSL-JSON file with an item @{key} under `[cite] bibliography` in Liminal.toml; \
             or, if this is not a citation, write \\[ for its [ to keep it as text"
        )
    };
    assert_eq!(
        problem_lines(&output),
        [
            "page.md:3:2: error[L0305]: no bibliography of the workspace gives @knuth84",
            &help("knuth84"),
            "page.md:3:17: error[L0305]: no bibliography of the workspace gives @shanon48",
            &help("shanon48"),
            "page.md:3:34: error[L0305]: no bibliography of the workspace gives @sicp",
            &help("sicp"),
        ],
        "{output}"
    );

    project.write(
        "refs.bib",
        include_str!("../../../examples/paper/references.bib"),
    );
    let checked = project.lim(&["check", "."]);
    let output = said(&checked);
    assert_eq!(checked.status.code(), Some(4), "{output}");
    assert_eq!(
        problem_lines(&output),
        [
            "page.md:3:17: error[L0305]: no bibliography of the workspace gives @shanon48",
            "  help: did you mean @shannon48? A key must match exactly, case and all",
        ],
        "{output}"
    );

    project.write(
        "page.md",
        "# Page\n\n[@knuth84] [see @shannon48, p. 3; @nobody]\n",
    );
    let checked = project.lim(&["check", "."]);
    let output = said(&checked);
    assert_eq!(
        problem_lines(&output),
        [
            "page.md:3:35: error[L0305]: no bibliography of the workspace gives @nobody",
            "  help: add @nobody to refs.bib",
        ],
        "{output}"
    );
}

#[test]
fn a_csl_json_file_the_settings_list_is_a_bibliography() {
    let project = Project::new("csl-json", TOY, "fn 1\n");
    let settings = |list: &str| {
        format!(
            "[languages]\ngrammars = [\"toy.grammar\"]\n\n[build]\nmarkdown = \"gfmx\"\n\n\
             [cite]\nbibliography = [{list}]\n"
        )
    };
    project.write("Liminal.toml", &settings("\"refs.json\""));
    project.write("page.md", "# Page\n\n[@turing36] [@knuth84] [@nobody]\n");
    project.write(
        "refs.json",
        "[{\"id\": \"turing36\", \"type\": \"article-journal\", \"title\": \"On Computable \
         Numbers\"}, {\"title\": \"no id\"}, 7]\n",
    );
    project.write(
        "refs.bib",
        include_str!("../../../examples/paper/references.bib"),
    );
    let checked = project.lim(&["check", "."]);
    let output = said(&checked);
    assert_eq!(checked.status.code(), Some(4), "{output}");
    assert_eq!(
        problem_lines(&output),
        [
            "page.md:3:26: error[L0305]: no bibliography of the workspace gives @nobody",
            "  help: add @nobody to refs.bib or refs.json",
            "refs.json:1:118: error[L0306]: this item has no `id`, the key a citation names \
             it by",
            "  help: list a CSL-JSON file, an array of items each with an \"id\"; a BibTeX file \
             (.bib) is a bibliography without being listed",
            "refs.json:1:138: error[L0306]: an item of a CSL-JSON bibliography is an object",
            "  help: list a CSL-JSON file, an array of items each with an \"id\"; a BibTeX file \
             (.bib) is a bibliography without being listed",
        ],
        "{output}"
    );

    // A file the settings list that is missing, or is not JSON.
    project.write(
        "Liminal.toml",
        &settings("\"gone.json\", \"page.md\", \"refs.json\""),
    );
    let checked = project.lim(&["check", "."]);
    let output = said(&checked);
    let lines = problem_lines(&output);
    assert!(
        lines.contains(
            &"Liminal.toml:9:1: error[L0409]: `[cite] bibliography` lists gone.json, which is no \
              file of the directory being read"
        ),
        "{output}"
    );
    assert!(
        lines.iter().any(|line| line.starts_with(
            "Liminal.toml:9:1: error[L0306]: `[cite] bibliography` lists page.md, which is read \
             as gfmx@"
        )),
        "{output}"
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

/// What a program printed, with the `\r\n` a C program prints for each
/// newline on Windows read as `\n`.
fn printed(ran: &Output) -> String {
    String::from_utf8_lossy(&ran.stdout).replace("\r\n", "\n")
}

/// Whether the C compiler, which links programs, is here.
fn has_cc() -> bool {
    Command::new("cc")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Whether clang, which the LLVM backend uses, is here.
fn has_clang() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// The backends to build with here.
fn backends() -> Vec<&'static str> {
    let mut backends = vec!["cranelift"];
    if has_clang() {
        backends.push("llvm");
    } else {
        eprintln!("note: no clang, so only Cranelift is tried");
    }
    backends
}

#[test]
fn a_file_in_a_project_language_with_an_entry_is_a_program() {
    if !has_cc() {
        eprintln!("note: no cc; skipped");
        return;
    }
    let project = Project::new("make", TOY, "fn 7\n");
    for backend in backends() {
        let made = project.lim(&["make", "a.toy", "--out", "bin", "--backend", backend]);
        assert!(made.status.success(), "{backend}: {}", said(&made));
        assert!(said(&made).contains("toy"), "{}", said(&made));
        let ran = Command::new(project.0.join("bin/a")).output().unwrap();
        assert_eq!(ran.status.code(), Some(7), "{backend}");
    }
}

const SCALE: &str = r#"language scale 1
summary "Functions that scale a number"
extensions scale
token space /[ \t\r\n]+/ skip
token name /[a-z_]+/ name "a name"
token number /[0-9]+/ number "a number"
items item
item = "scale" ~ f:name "by" factor:number
  => (func $f export ((x i64)) i64 (mul x $factor))
"#;

#[test]
fn a_document_links_c_with_a_project_language() {
    if !has_cc() {
        eprintln!("note: no cc; skipped");
        return;
    }
    let project = Project::new("mixed", TOY, "fn 1\n");
    project.write("scale.grammar", SCALE);
    project.write(
        "Liminal.toml",
        "[languages]\ngrammars = [\"toy.grammar\", \"scale.grammar\"]\n",
    );
    project.write(
        "doc.md",
        "---\nprogram: mixed\n---\n\n```scale\nscale triple by 3\n```\n\n\
         ```c\n#include <stdio.h>\nlong long triple(long long);\n\
         int main(void) { printf(\"%lld\\n\", triple(14)); return 0; }\n```\n",
    );
    for backend in backends() {
        let made = project.lim(&["make", "doc.md", "--out", "bin", "--backend", backend]);
        assert!(made.status.success(), "{backend}: {}", said(&made));
        let ran = Command::new(project.0.join("bin/mixed")).output().unwrap();
        assert_eq!(printed(&ran), "42\n", "{backend}");
    }
    // A mistake in the block is said at its line in the document.
    project.write(
        "doc.md",
        "---\nprogram: mixed\n---\n\n```scale\nscale triple by\n```\n\n```c\nint main(void) { return 0; }\n```\n",
    );
    let made = project.lim(&["make", "doc.md", "--out", "bin"]);
    assert!(!made.status.success());
    assert!(
        said(&made).contains("doc.md:6: expected a number"),
        "{}",
        said(&made)
    );
}

/// Whether rustc, which builds the Rust part, is here.
fn has_rustc() -> bool {
    Command::new("rustc")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

#[test]
fn a_project_in_c_tessel_rust_and_a_defined_language_is_one_program() {
    if !has_cc() || !has_rustc() {
        eprintln!("note: no cc or rustc; skipped");
        return;
    }
    let project = Project::new("project", TOY, "fn 1\n");
    project.write("scale.grammar", SCALE);
    project.write(
        "Liminal.toml",
        "[languages]\ngrammars = [\"scale.grammar\"]\n\n\
         [programs.poly]\nsources = [\"main.c\", \"quad.tessel\", \"triple.scale\", \"twice.rs\"]\n",
    );
    project.write(
        "main.c",
        "#include <stdio.h>\n#include \"parts.h\"\n\
         int main(void) { printf(\"%lld\\n\", triple(quad(2))); return 0; }\n",
    );
    project.write(
        "parts.h",
        "long long quad(long long);\nlong long triple(long long);\n",
    );
    project.write(
        "quad.tessel",
        "extern fn twice(x)\nexport fn quad(x) = twice(twice(x))\n",
    );
    project.write("triple.scale", "scale triple by 3\n");
    project.write(
        "twice.rs",
        "#[unsafe(no_mangle)]\npub extern \"C\" fn twice(x: i64) -> i64 {\n    x * 2\n}\n",
    );
    for backend in backends() {
        let made = project.lim(&["make", "--out", "bin", "--backend", backend]);
        assert!(made.status.success(), "{backend}: {}", said(&made));
        let said_made = said(&made);
        for language in ["c", "tessel", "scale", "rust"] {
            assert!(said_made.contains(language), "{language}: {said_made}");
        }
        let ran = Command::new(project.0.join("bin/poly")).output().unwrap();
        assert_eq!(printed(&ran), "24\n", "{backend}");
    }
    // A mistake is said in its own file, at its own line.
    project.write(
        "quad.tessel",
        "extern fn twice(x)\n\nexport fn quad(x) = twice(twice(y))\n",
    );
    let made = project.lim(&["make", "--out", "bin"]);
    assert!(!made.status.success());
    assert!(said(&made).contains("quad.tessel:3: "), "{}", said(&made));
}

#[test]
fn a_project_without_programs_says_how_to_declare_one() {
    let project = Project::new("noprograms", TOY, "fn 1\n");
    let made = project.lim(&["make"]);
    assert_eq!(made.status.code(), Some(1));
    assert!(said(&made).contains("[programs.NAME]"), "{}", said(&made));
}

/// A project whose Tessel calls `twice`, which Rust defines and
/// `twice.iface` describes as `interface`.
fn interop_project(name: &str, interface: &str) -> Project {
    let project = Project::new(name, TOY, "fn 1\n");
    project.write(
        "Liminal.toml",
        "[programs.poly]\nsources = [\"main.c\", \"quad.tessel\", \"twice.rs\", \"twice.iface\"]\n",
    );
    project.write(
        "main.c",
        "#include <stdio.h>\nlong long quad(long long);\n\
         int main(void) { printf(\"%lld\\n\", quad(2)); return 0; }\n",
    );
    project.write(
        "quad.tessel",
        "extern fn twice(x)\nexport fn quad(x) = twice(twice(x))\n",
    );
    project.write(
        "twice.rs",
        "#[unsafe(no_mangle)]\npub extern \"C\" fn twice(x: i64) -> i64 {\n    x * 2\n}\n",
    );
    project.write("twice.iface", interface);
    project
}

#[test]
fn an_interface_that_agrees_builds() {
    if !has_cc() || !has_rustc() {
        eprintln!("note: no cc or rustc; skipped");
        return;
    }
    let project = interop_project("agrees", "# twice.rs\nfn twice(x: i64) -> i64\n");
    let checked = project.lim(&["check", "."]);
    assert!(checked.status.success(), "{}", said(&checked));
    let made = project.lim(&["make", "--out", "bin"]);
    assert!(made.status.success(), "{}", said(&made));
    let ran = Command::new(project.0.join("bin/poly")).output().unwrap();
    assert_eq!(printed(&ran), "8\n");
}

#[test]
fn a_call_across_languages_with_the_wrong_number_of_values_is_refused_before_compiling() {
    let project = interop_project("arity", "# twice.rs\nfn twice(x: i64, y: i64) -> i64\n");
    let made = project.lim(&["make", "--out", "bin"]);
    let said_made = said(&made);
    assert_eq!(made.status.code(), Some(1), "{said_made}");
    assert!(said_made.contains("(interop)"), "{said_made}");
    assert!(
        said_made.contains(
            "quad.tessel:1:11: error[L0143]: `twice` takes 2 values at twice.iface:2, \
             but this part imports it as taking 1 value"
        ),
        "{said_made}"
    );
    assert!(!project.0.join("bin/poly").exists());
    let checked = project.lim(&["check", "."]);
    assert_eq!(checked.status.code(), Some(4), "{}", said(&checked));
    assert!(
        said(&checked).contains("quad.tessel:1:11: error[L0143]"),
        "{}",
        said(&checked)
    );
}

#[test]
fn a_call_across_languages_with_the_wrong_types_is_refused_before_compiling() {
    let project = interop_project("types", "fn twice(x: f64) -> f64\n");
    let checked = project.lim(&["check", "."]);
    let said_checked = said(&checked);
    assert_eq!(checked.status.code(), Some(4), "{said_checked}");
    assert!(
        said_checked.contains(
            "quad.tessel:1:11: error[L0144]: `twice` is fn(f64) -> f64 at twice.iface:1, \
             but this part imports it as fn(i64) -> i64"
        ),
        "{said_checked}"
    );
}

#[test]
fn a_function_two_parts_define_is_refused() {
    let project = interop_project("twice", "fn twice(x: i64) -> i64\n");
    project.write("scale.grammar", SCALE);
    project.write(
        "Liminal.toml",
        "[languages]\ngrammars = [\"scale.grammar\"]\n\n\
         [programs.poly]\nsources = [\"main.c\", \"quad.tessel\", \"quad.scale\"]\n",
    );
    project.write("quad.scale", "scale quad by 4\n");
    let checked = project.lim(&["check", "."]);
    let said_checked = said(&checked);
    assert_eq!(checked.status.code(), Some(4), "{said_checked}");
    assert!(
        said_checked
            .contains("quad.scale:1:7: error[L0145]: `quad` is defined here and at quad.tessel:2"),
        "{said_checked}"
    );
}

/// The example project, `examples/languages`: Plumb, a language of its
/// own, and a program in C, Tessel, Plumb and Rust, built into one
/// executable by each backend.
#[test]
fn the_example_programs_build_with_each_backend() {
    if !has_cc() || !has_rustc() {
        eprintln!("note: no cc or rustc; skipped");
        return;
    }
    let example = Utf8PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/languages");
    let checked = Command::new(env!("CARGO_BIN_EXE_lim"))
        .args(["check", "--strict", "."])
        .current_dir(&example)
        .output()
        .unwrap();
    assert!(checked.status.success(), "{}", said(&checked));
    // The header the C includes is the one `lim bindings` writes now.
    let declared = Command::new(env!("CARGO_BIN_EXE_lim"))
        .args(["bindings", "steps.tessel", "mean.plumb", "bridge.iface"])
        .current_dir(example.join("polyglot"))
        .output()
        .unwrap();
    assert!(declared.status.success(), "{}", said(&declared));
    assert_eq!(
        String::from_utf8_lossy(&declared.stdout),
        std::fs::read_to_string(example.join("polyglot/parts.h")).unwrap(),
        "write polyglot/parts.h again with lim bindings"
    );
    for backend in backends() {
        let out = Utf8PathBuf::from_path_buf(std::env::temp_dir())
            .unwrap()
            .join(format!(
                "lim-languages-example-{backend}-{}",
                std::process::id()
            ));
        let made = Command::new(env!("CARGO_BIN_EXE_lim"))
            .args(["make", "--backend", backend, "--out", out.as_str()])
            .current_dir(&example)
            .output()
            .unwrap();
        assert!(made.status.success(), "{backend}: {}", said(&made));
        let polyglot = format!("polyglot{} (", std::env::consts::EXE_SUFFIX);
        assert!(
            said(&made).contains(&polyglot) && said(&made).contains("; c, tessel, plumb, rust)"),
            "{}",
            said(&made)
        );
        let ran = Command::new(out.join("polyglot")).output().unwrap();
        assert_eq!(
            printed(&ran),
            "27 takes 111 steps to reach 1\n\
             below 1000, 871 takes the most: 178\n\
             from 1 to 100, the mean is 31.42\n",
            "{backend}"
        );
        let ran = Command::new(out.join("geometry")).output().unwrap();
        assert!(
            printed(&ran).starts_with("root(2) = 1.414213562\n"),
            "{backend}: {}",
            printed(&ran)
        );
        let _ = std::fs::remove_dir_all(&out);
    }
}

/// A project built for ARM64 Linux with each backend, by the GNU cross
/// compiler, and run in qemu: where both are here.
#[test]
fn a_project_builds_for_another_machine() {
    let tools = ["aarch64-linux-gnu-gcc", "qemu-aarch64"];
    let sysroot = std::path::Path::new("/usr/aarch64-linux-gnu");
    if !tools.iter().all(|t| {
        Command::new(t)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    }) || !sysroot.is_dir()
    {
        eprintln!("note: no aarch64-linux-gnu-gcc, qemu-aarch64 or sysroot; skipped");
        return;
    }
    let project = Project::new("cross", TOY, "fn 1\n");
    project.write(
        "Liminal.toml",
        "[programs.arm]\nsources = [\"main.c\", \"quad.tessel\"]\n",
    );
    project.write(
        "main.c",
        "#include <stdio.h>\nlong long quad(long long);\n\
         int main(void) { printf(\"%lld\\n\", quad(6)); return 0; }\n",
    );
    project.write("quad.tessel", "export fn quad(x) = x * 4\n");
    for backend in backends() {
        let made = project.lim(&[
            "make",
            "--target",
            "aarch64-unknown-linux-gnu",
            "--backend",
            backend,
            "--out",
            backend,
        ]);
        assert!(made.status.success(), "{backend}: {}", said(&made));
        let ran = Command::new("qemu-aarch64")
            .arg("-L")
            .arg(sysroot)
            .arg(project.0.join(backend).join("arm"))
            .output()
            .unwrap();
        assert_eq!(printed(&ran), "24\n", "{backend}");
    }
}

#[test]
fn a_machine_lim_make_does_not_build_for_is_refused() {
    let project = Project::new("refused", TOY, "fn 1\n");
    let refused = project.lim(&["make", "--target", "sparc-sun-solaris"]);
    assert_eq!(refused.status.code(), Some(2), "{}", said(&refused));
    assert!(said(&refused).contains("Liminal does not compile for `sparc-sun-solaris`"));
    // Windows programs are linked by a GNU toolchain, which cannot link
    // MSVC's libraries.
    let refused = project.lim(&["make", "--target", "x86_64-pc-windows-msvc"]);
    assert_eq!(refused.status.code(), Some(2), "{}", said(&refused));
    assert!(
        said(&refused).contains("ask for x86_64-pc-windows-gnu instead of x86_64-pc-windows-msvc"),
        "{}",
        said(&refused)
    );
}
