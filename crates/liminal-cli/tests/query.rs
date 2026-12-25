//! `lim query` and `lim-query` blocks: what a query finds, the formats it
//! is written in, its exit statuses, and the tables a built page shows.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// `lim ARGS`, run in `dir`, with no colour and no terminal width.
fn lim(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(dir)
        .args(args)
        .env_remove("COLUMNS")
        .env_remove("CLICOLOR_FORCE")
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("UTF-8")
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("UTF-8")
}

/// A fresh scratch directory holding `files`.
fn scratch(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("query")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    for (file, text) in files {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

const SETTINGS: &str = "[build]\nmarkdown = \"gfmx\"\nexclude = [\"skip\"]\n";

const NOTES: &str = "\
# Notes

## Fix login {.task status=open due=2026-12-30}

See [the plan](sub/plan.md#steps).

## Ship it {.task status=done due=2026-12-01}

- [ ] Write the tests
- [x] Read the spec {#spec}
";

const PLAN: &str = "\
# Plan

## Steps {.task status=open}

1. [Fix login](../notes.md#fix-login)
";

fn site(name: &str) -> PathBuf {
    scratch(
        name,
        &[
            ("Liminal.toml", SETTINGS),
            ("notes.md", NOTES),
            ("sub/plan.md", PLAN),
            (
                "sub/draft.md",
                "---\ndraft: true\n---\n# Draft {.task status=open}\n",
            ),
            ("skip/a.md", "# Skipped {.task status=open}\n"),
        ],
    )
}

#[test]
fn the_formats_say_what_a_query_finds() {
    let dir = site("formats");
    // Paths, when standard output is not a terminal: each file once.
    let output = lim(&dir, &["query", "class:task attr.status=open"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), "notes.md\nsub/plan.md\n");
    assert!(
        stderr(&output).starts_with("2 matches in 2 files, in 0."),
        "{}",
        stderr(&output)
    );
    // A table, asked for.
    let output = lim(
        &dir,
        &["query", "class:task sort:-attr.due", "--format", "table"],
    );
    assert_eq!(
        stdout(&output),
        "\
WHERE          KIND     TEXT       CLASSES  ATTRIBUTES
notes.md:3     heading  Fix login  .task    due=2026-12-30 status=open
notes.md:7     heading  Ship it    .task    due=2026-12-01 status=done
sub/plan.md:3  heading  Steps      .task    status=open
"
    );
    // JSON: one object for each element.
    let output = lim(&dir, &["query", "kind:task", "--format", "json"]);
    let found: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(found.as_array().map(Vec::len), Some(2));
    assert_eq!(found[1]["file"], "notes.md");
    assert_eq!(found[1]["line"], 10);
    assert_eq!(found[1]["column"], 1);
    assert_eq!(found[1]["range"]["start"]["line"], 9);
    assert_eq!(found[1]["kind"], "task");
    assert_eq!(found[1]["id"], "spec");
    assert_eq!(found[1]["text"], "Read the spec");
    assert_eq!(
        found[1]["attributes"],
        serde_json::json!({ "done": "true" })
    );
    // Links, both ways.
    let output = lim(&dir, &["query", "links-to:sub/plan.md#steps"]);
    assert_eq!(stdout(&output), "notes.md\n");
    let output = lim(
        &dir,
        &["query", "linked-from:sub/plan.md", "--format", "json"],
    );
    let found: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(found[0]["text"], "Fix login");
}

#[test]
fn drafts_and_excluded_files_are_left_out_as_the_site_leaves_them() {
    let dir = site("drafts");
    let output = lim(&dir, &["query", "text:draft,skipped"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert_eq!(stdout(&output), "");
    assert!(
        stderr(&output).starts_with("no matches in 2 files, in 0."),
        "{}",
        stderr(&output)
    );
    let output = lim(&dir, &["query", "text:draft,skipped", "--drafts"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), "sub/draft.md\n");
    // From a directory below, the root its settings are in is read, and
    // paths are given from where lim runs.
    let output = lim(&dir.join("sub"), &["query", "class:task"]);
    assert_eq!(stdout(&output), "../notes.md\n../sub/plan.md\n");
    // Without the settings, Markdown is GFM, with no attributes.
    let output = lim(&dir, &["query", "kind:heading", "sub", "--no-config"]);
    assert_eq!(stdout(&output), "sub/plan.md\n");
    let output = lim(&dir, &["query", "class:task", "sub", "--no-config"]);
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn exit_statuses_say_whether_anything_was_found() {
    let dir = site("status");
    let found = lim(&dir, &["query", "class:task", "-q"]);
    assert_eq!(found.status.code(), Some(0));
    assert_eq!(stderr(&found), "");
    let none = lim(&dir, &["query", "class:nothing", "-q"]);
    assert_eq!(none.status.code(), Some(1));
    assert_eq!(stderr(&none), "");
    let malformed = lim(&dir, &["query", "class:task kind:nope"]);
    assert_eq!(malformed.status.code(), Some(2));
    assert_eq!(stdout(&malformed), "");
    assert_eq!(
        stderr(&malformed),
        "<query>:1:17: error[L0804]: `nope` is not a kind\n  help: the kinds are heading, \
         task, list-item, paragraph, div, span, code, link, table or record\n  class:task kind:nope\n                  ^^^^\n"
    );
    let json = lim(&dir, &["query", "attr.due<", "--message-format", "json"]);
    assert_eq!(json.status.code(), Some(2));
    let problem: serde_json::Value = serde_json::from_str(stderr(&json).trim()).unwrap();
    assert_eq!(problem["code"], "L0804");
    assert_eq!(problem["file"], "<query>");
    let missing = lim(&dir, &["query", "class:task", "nowhere"]);
    assert_eq!(missing.status.code(), Some(1));
}

/// A query may start with a negated term; a flag before it is still a
/// flag, and a mistyped option before it is a usage error, not the query.
#[test]
fn a_query_may_start_with_a_negated_term() {
    let dir = site("negated");
    let output = lim(&dir, &["query", "-path:sub class:task"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), "notes.md\n");
    let output = lim(&dir, &["query", "-attr.status=done", "--format", "json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let quiet = lim(&dir, &["query", "-q", "class:task"]);
    assert_eq!(quiet.status.code(), Some(0), "{}", stderr(&quiet));
    assert_eq!(stderr(&quiet), "");
    for args in [
        &["query", "--no-confg", "class:task"][..],
        &["query", "--formt"],
        &["query", "--formt", "json", "class:task"],
    ] {
        let typo = lim(&dir, args);
        assert_eq!(typo.status.code(), Some(2), "{args:?}: {}", stderr(&typo));
        assert_eq!(stdout(&typo), "", "{args:?}");
        let said = stderr(&typo);
        assert!(
            said.starts_with(&format!(
                "error: unexpected argument '{}' found\n\n  tip: one `-` before a term \
                 negates it",
                args[1]
            )),
            "{args:?}: {said}"
        );
        // `lim.exe` on Windows.
        assert!(
            said.contains("Usage: lim query ") || said.contains("Usage: lim.exe query "),
            "{args:?}: {said}"
        );
    }
}

const PAGE: &str = "\
# Tasks

```lim-query title=\"Open tasks\" {#open}
class:task attr.status=open sort:attr.due
```

```lim-query
class:nothing
```

```lim-query
kind:nope
```
";

#[test]
fn a_built_page_shows_a_query_block_as_a_table() {
    let dir = site("built");
    std::fs::write(dir.join("tasks.md"), PAGE).unwrap();
    let out = dir.join("out");
    let output = lim(&dir, &["build", "-o", out.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("tasks.md:12:6: error[L0804]: the query of this lim-query block"),
        "{}",
        stderr(&output)
    );
    let html = std::fs::read_to_string(out.join("tasks.html")).unwrap();
    let main = &html[html.find("<main").unwrap()..html.find("</main>").unwrap()];
    let table = "\
<div id=\"open\" class=\"liminal-table liminal-query\">
<table>
<caption>Open tasks</caption>
<thead>
<tr>
<th>Item</th>
<th>Page</th>
<th>due</th>
<th>status</th>
</tr>
</thead>
<tbody>
<tr>
<td><a href=\"notes.html#fix-login\">Fix login</a></td>
<td><a href=\"notes.html\">Notes</a></td>
<td class=\"liminal-nowrap\">2026-12-30</td>
<td>open</td>
</tr>
<tr>
<td><a href=\"sub/plan.html#steps\">Steps</a></td>
<td><a href=\"sub/plan.html\">Plan</a></td>
<td></td>
<td>open</td>
</tr>
</tbody>
</table>
</div>
<p class=\"liminal-query\">No matches</p>
<pre><code class=\"language-lim-query\">kind:nope
</code></pre>";
    assert!(main.contains(table), "{main}");
    // The search index has the page's own text, not a query or the items
    // it finds, which are found on their own pages; a block whose query
    // does not parse is shown as code, and indexed as code is.
    let index = std::fs::read_to_string(out.join("search-index.json")).unwrap();
    let tasks = index
        .lines()
        .find(|line| line.contains("\"tasks.html\""))
        .unwrap_or(&index);
    assert!(tasks.contains("kind:nope"), "{tasks}");
    for shown_elsewhere in [
        "class:task",
        "class:nothing",
        "Open tasks",
        "Fix login",
        "No matches",
    ] {
        assert!(
            !tasks.contains(shown_elsewhere),
            "{shown_elsewhere} in {tasks}"
        );
    }
    // `lim compile` reads one file, so it shows the block as code.
    let output = lim(&dir, &["compile", "tasks.md", "--dialect", "gfmx"]);
    let html = stdout(&output);
    assert!(
        html.contains("<code class=\"language-lim-query\">class:task attr.status=open"),
        "{html}"
    );
}
