//! Code blocks marked `run`: found in each dialect, looked up in the
//! receipts of `lim run`, shown under the block when a page is rendered,
//! and read again when the receipts change. Nothing here runs anything.

use std::collections::BTreeSet;
use std::fs;
use std::sync::Arc;

use camino::Utf8Path;
use liminal_dialect::html::SiteOptions;
use liminal_effect::{CONTRACT_VERSION, Receipt, Receipts, Status};
use liminal_workspace::config::Config;
use liminal_workspace::run::{self, Language, RunReceipts, RunState};
use liminal_workspace::{LoadOptions, Loaded, Markdown, load};
use serde_json::json;

fn write(root: &Utf8Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = root.join(name);
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        fs::write(path, text).expect("write");
    }
}

/// Keep a receipt for `code`, run as `language` for the block `block` of
/// `file`, printing `stdout`.
fn keep(root: &Utf8Path, file: &str, block: &str, language: Language, code: &str, stdout: &str) {
    let request = run::request(file, block, language, code);
    let receipts = Receipts {
        version: CONTRACT_VERSION,
        receipts: vec![Receipt {
            request: request.id.clone(),
            status: Status::Ok,
            output: json!({
                "file": file,
                "block": block,
                "language": language.name(),
                "stdout": stdout,
                "stderr": "",
                "exit": 0,
            }),
            runner: "test".to_owned(),
        }],
    };
    let path = run::receipt_path(root, &request.id);
    fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
    fs::write(path, serde_json::to_vec_pretty(&receipts).expect("json")).expect("write");
}

fn loaded(root: &Utf8Path, markdown: Markdown) -> Loaded {
    let options = LoadOptions {
        markdown,
        bodies: Some(SiteOptions::default()),
        ..LoadOptions::default()
    };
    load(root, &Config::default(), &options).expect("load")
}

fn codes(loaded: &Loaded, name: &str) -> Vec<String> {
    loaded
        .workspace
        .problems(name)
        .iter()
        .map(|problem| problem.code.as_str().to_owned())
        .collect()
}

fn html(loaded: &Loaded, name: &str) -> String {
    let file = loaded.workspace.file(name).expect("the page");
    file.body.as_ref().expect("a body").html.clone()
}

#[test]
fn blocks_are_found_in_each_dialect() {
    let dir = liminal_scratch::ScratchDir::new("run-dialects").expect("scratch");
    let root = dir.path();
    write(
        root,
        &[
            (
                "a.md",
                "```sh run {#tally}\necho 1\n```\n\n```python run\nprint(2)\n```\n\n\
                 ```python\nnot run\n```\n\n```ruby run\nputs 3\n```\n",
            ),
            ("b.org", "#+begin_src sh run\necho 4\n#+end_src\n"),
        ],
    );
    for markdown in [Markdown::Gfm, Markdown::Gfmx] {
        let loaded = loaded(root, markdown);
        let blocks = &loaded.workspace.file("a.md").expect("a.md").run_blocks;
        let names: Vec<&str> = blocks.iter().map(|block| block.name.as_str()).collect();
        assert_eq!(names, ["tally", "2", "3"], "{markdown:?}");
        assert_eq!(blocks[0].code(), Some("echo 1\n"));
        assert_eq!(blocks[1].runs_as(), Some(Language::Python));
        assert_eq!(blocks[2].state, RunState::Unsupported);
        // No receipts directory: only the block that cannot be run is a
        // problem.
        assert_eq!(codes(&loaded, "a.md"), ["L0606"], "{markdown:?}");
        let org = &loaded.workspace.file("b.org").expect("b.org").run_blocks;
        assert_eq!(org.len(), 1);
        assert_eq!(org[0].code(), Some("echo 4\n"));
    }
}

#[test]
fn output_shows_under_its_block_and_goes_stale_when_the_code_changes() {
    let dir = liminal_scratch::ScratchDir::new("run-output").expect("scratch");
    let root = dir.path();
    write(
        root,
        &[(
            "a.md",
            "# A\n\n```sh run {#tally}\necho 1\n```\n\nAfter [b](b.md).\n\n```sh run\necho 2\n```\n",
        )],
    );
    write(root, &[("b.md", "# B\n")]);
    keep(root, "a.md", "tally", Language::Sh, "echo 1\n", "1 <one>\n");
    let loaded = loaded(root, Markdown::Gfmx);
    let page = html(&loaded, "a.md");
    let block = page.find("echo 1").expect("the block");
    let output = page
        .find("<div class=\"liminal-run\">")
        .expect("the output");
    assert!(block < output, "{page}");
    assert!(page.contains("<samp>1 &lt;one&gt;\n</samp>"), "{page}");
    let file = loaded.workspace.file("a.md").expect("a.md");
    // The link after the output still points where it did.
    let body = file.body.as_ref().expect("a body");
    for (range, _) in &body.hrefs {
        assert_eq!(&body.html[range.clone()], "b.md", "{}", body.html);
    }
    // The receipts directory is there: the second block has not been run.
    assert_eq!(codes(&loaded, "a.md"), ["L0601"]);
    assert!(matches!(file.run_blocks[0].state, RunState::Ran(_)));

    // The block changes: its old output shows, marked out of date.
    write(
        root,
        &[(
            "a.md",
            "# A\n\n```sh run {#tally}\necho 10\n```\n\n```sh run\necho 2\n```\n",
        )],
    );
    let mut loaded = loaded;
    loaded
        .refresh(&BTreeSet::from(["a.md".to_owned()]))
        .expect("refresh");
    let page = html(&loaded, "a.md");
    assert!(page.contains("liminal-run-stale"), "{page}");
    assert_eq!(codes(&loaded, "a.md"), ["L0605", "L0601"]);
}

#[test]
fn receipts_are_read_again_when_they_change() {
    let dir = liminal_scratch::ScratchDir::new("run-refresh").expect("scratch");
    let root = dir.path();
    write(root, &[("a.md", "```python run\nprint(1)\n```\n")]);
    let mut loaded = loaded(root, Markdown::Gfm);
    assert_eq!(codes(&loaded, "a.md"), Vec::<String>::new());
    assert!(!html(&loaded, "a.md").contains("liminal-run"));
    keep(root, "a.md", "1", Language::Python, "print(1)\n", "1\n");
    let id = run::request("a.md", "1", Language::Python, "print(1)\n").id;
    let name = format!("{}/{id}.json", run::RECEIPTS);
    assert!(run::is_receipt(&name));
    assert!(loaded.may_hold(&name));
    let changed = loaded.refresh(&BTreeSet::from([name])).expect("refresh");
    assert!(changed.files.contains("a.md"), "{changed:?}");
    assert!(html(&loaded, "a.md").contains("<samp>1\n</samp>"));
    assert_eq!(codes(&loaded, "a.md"), Vec::<String>::new());
    // The receipts are not pages.
    assert_eq!(loaded.workspace.files().count(), 1);
}

#[test]
fn only_receipt_files_are_read() {
    let dir = liminal_scratch::ScratchDir::new("run-read").expect("scratch");
    let root = dir.path();
    keep(root, "a.md", "1", Language::Sh, "true\n", "");
    let store = root.join(run::RECEIPTS);
    // Not named for its request, or not a receipt at all.
    fs::write(store.join(format!("{}.json", "0".repeat(64))), b"{}").expect("write");
    let id = run::request("a.md", "1", Language::Sh, "true\n").id;
    fs::copy(
        store.join(format!("{id}.json")),
        store.join(format!("{}.json", "1".repeat(64))),
    )
    .expect("copy");
    fs::write(store.join("notes.txt"), b"x").expect("write");
    let runs = RunReceipts::read(root);
    assert!(runs.is_present());
    assert_eq!(runs.len(), 1);
    assert!(runs.get(&id).is_some());
    assert_eq!(runs.of_block("a.md", "1").len(), 1);
    let none = RunReceipts::read(&root.join("missing"));
    assert!(!none.is_present());
}

#[cfg(unix)]
#[test]
fn receipts_through_a_symbolic_link_are_not_read() {
    let dir = liminal_scratch::ScratchDir::new("run-link").expect("scratch");
    let root = dir.path();
    let elsewhere = root.join("elsewhere");
    keep(&elsewhere, "a.md", "1", Language::Sh, "true\n", "");
    let site = root.join("site");
    fs::create_dir_all(&site).expect("dirs");
    std::os::unix::fs::symlink(elsewhere.join(".liminal"), site.join(".liminal")).expect("link");
    assert!(!RunReceipts::read(&site).is_present());
    // Nor a receipt file that is a link.
    let other = root.join("other");
    let id = run::request("a.md", "1", Language::Sh, "true\n").id;
    fs::create_dir_all(other.join(run::RECEIPTS)).expect("dirs");
    std::os::unix::fs::symlink(
        run::receipt_path(&elsewhere, &id),
        run::receipt_path(&other, &id),
    )
    .expect("link");
    let runs = RunReceipts::read(&other);
    assert!(runs.is_present());
    assert!(runs.is_empty());
}

#[test]
fn a_failed_run_says_why() {
    let request = run::request("a.md", "1", Language::Python, "print(1)\n");
    let receipts = RunReceipts::from_receipts([Receipt {
        request: request.id.clone(),
        status: Status::Failed,
        output: json!({ "file": "a.md", "block": "1", "reason": "python3 was not found" }),
        runner: "test".to_owned(),
    }]);
    let registry = liminal_workspace::dialects();
    let file = liminal_workspace::analyze(
        &registry,
        "a.md",
        Arc::from("```python run\nprint(1)\n```\n"),
        &liminal_commonmark::Gfm,
        &liminal_workspace::AnalyzeOptions {
            runs: Some(&receipts),
            body: Some(SiteOptions::default()),
            ..Default::default()
        },
    );
    let problems: Vec<(&str, &str)> = file
        .problems
        .iter()
        .map(|problem| (problem.code.as_str(), problem.message.as_str()))
        .collect();
    assert_eq!(
        problems,
        [(
            "L0602",
            "this block could not be run: python3 was not found"
        )]
    );
    let body = file.body.as_ref().expect("a body");
    assert!(
        body.html.contains("Not run: python3 was not found."),
        "{}",
        body.html
    );
}
