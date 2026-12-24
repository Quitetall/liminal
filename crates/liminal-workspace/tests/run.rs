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
use liminal_workspace::{LoadOptions, Loaded, Markdown, Render, load};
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
    let last = run::LastRun {
        file: file.to_owned(),
        block: block.to_owned(),
        request: request.id,
    };
    let path = run::last_run_path(root, file, block);
    fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
    fs::write(path, serde_json::to_vec_pretty(&last).expect("json")).expect("write");
}

fn loaded(root: &Utf8Path, markdown: Markdown) -> Loaded {
    let options = LoadOptions {
        markdown,
        render: Render::Body(SiteOptions::default()),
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
    assert!(loaded.may_hold(".liminal/receipts/blocks"));
    let changed = loaded.refresh(&BTreeSet::from([name])).expect("refresh");
    assert!(changed.files.contains("a.md"), "{changed:?}");
    assert!(html(&loaded, "a.md").contains("<samp>1\n</samp>"));
    assert_eq!(codes(&loaded, "a.md"), Vec::<String>::new());
    // The receipts are not pages.
    assert_eq!(loaded.workspace.files().count(), 1);
}

#[test]
fn only_the_receipts_blocks_ask_for_are_read() {
    let dir = liminal_scratch::ScratchDir::new("run-read").expect("scratch");
    let root = dir.path();
    keep(root, "a.md", "1", Language::Sh, "true\n", "");
    let store = root.join(run::RECEIPTS);
    let id = run::request("a.md", "1", Language::Sh, "true\n").id;
    // A receipt in another request's file is not that request's.
    let other = "1".repeat(64);
    fs::copy(
        store.join(format!("{id}.json")),
        store.join(format!("{other}.json")),
    )
    .expect("copy");
    // Files of other names are never looked at, however large: a page
    // reads the receipts of its blocks alone.
    fs::write(store.join("notes.txt"), b"x").expect("write");
    let huge = fs::File::create(store.join(format!("{}.json", "2".repeat(64)))).expect("create");
    huge.set_len(run::MAX_RECEIPT_BYTES + 1).expect("grow");
    let runs = RunReceipts::open(root);
    assert!(runs.is_present());
    assert!(runs.get(&id).is_some());
    assert!(runs.get(&other).is_none());
    assert!(
        runs.get(&"2".repeat(64)).is_none(),
        "a file too large is not read"
    );
    assert!(runs.get("../../a").is_none());
    assert_eq!(runs.last_run("a.md", "1"), Some(id));
    assert_eq!(runs.last_run("a.md", "2"), None);
    let none = RunReceipts::open(&root.join("missing"));
    assert!(!none.is_present());
}

#[test]
fn a_new_block_before_others_does_not_take_their_output() {
    let dir = liminal_scratch::ScratchDir::new("run-renumber").expect("scratch");
    let root = dir.path();
    keep(root, "a.md", "1", Language::Sh, "echo a\n", "a\n");
    write(
        root,
        &[(
            "a.md",
            "```sh run\necho new\n```\n\n```sh run\necho a\n```\n",
        )],
    );
    let loaded = loaded(root, Markdown::Gfm);
    let blocks = &loaded.workspace.file("a.md").expect("a.md").run_blocks;
    // Block 1 was run as `echo a`, which is block 2 now.
    assert_eq!(blocks[0].state, RunState::NotRun);
    assert!(matches!(blocks[1].state, RunState::Ran(_)));
    assert_eq!(codes(&loaded, "a.md"), ["L0601"]);
}

#[cfg(unix)]
#[test]
fn receipts_through_a_symbolic_link_are_not_read() {
    let dir = liminal_scratch::ScratchDir::new("run-link").expect("scratch");
    let root = dir.path();
    let elsewhere = root.join("elsewhere");
    keep(&elsewhere, "a.md", "1", Language::Sh, "true\n", "");
    let id = run::request("a.md", "1", Language::Sh, "true\n").id;
    let site = root.join("site");
    fs::create_dir_all(&site).expect("dirs");
    std::os::unix::fs::symlink(elsewhere.join(".liminal"), site.join(".liminal")).expect("link");
    let runs = RunReceipts::open(&site);
    assert!(!runs.is_present());
    assert!(runs.get(&id).is_none());
    // Nor a receipt file that is a link, nor a last run that is one.
    let other = root.join("other");
    fs::create_dir_all(other.join(run::RECEIPTS).join(run::LAST_RUNS)).expect("dirs");
    std::os::unix::fs::symlink(
        run::receipt_path(&elsewhere, &id),
        run::receipt_path(&other, &id),
    )
    .expect("link");
    std::os::unix::fs::symlink(
        run::last_run_path(&elsewhere, "a.md", "1"),
        run::last_run_path(&other, "a.md", "1"),
    )
    .expect("link");
    let runs = RunReceipts::open(&other);
    assert!(runs.is_present());
    assert!(runs.get(&id).is_none());
    assert_eq!(runs.last_run("a.md", "1"), None);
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
            render: Render::Body(SiteOptions::default()),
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

/// The help of a block not run yet says how to run it alone, but not for
/// a name another block has too, which `lim run --block` refuses.
#[test]
fn a_shared_name_is_not_offered_to_run_alone() {
    let dir = liminal_scratch::ScratchDir::new("run-shared-help").expect("scratch");
    let root = dir.path();
    write(
        root,
        &[(
            "a.md",
            "```sh run {#t}\necho a\n```\n\n```sh run {#t}\necho b\n```\n\n\
             ```sh run {#u}\necho c\n```\n",
        )],
    );
    fs::create_dir_all(root.join(run::RECEIPTS)).expect("receipts");
    let loaded = loaded(root, Markdown::Gfmx);
    let helps: Vec<(String, String)> = loaded
        .workspace
        .problems("a.md")
        .iter()
        .filter(|problem| problem.code.as_str() == "L0601")
        .map(|problem| {
            let line = problem
                .span
                .as_ref()
                .map_or(0, |span| span.start.one_based().0);
            (line.to_string(), problem.help.clone().unwrap_or_default())
        })
        .collect();
    assert_eq!(
        helps,
        [
            ("1".to_owned(), "run it with `lim run`".to_owned()),
            ("5".to_owned(), "run it with `lim run`".to_owned()),
            (
                "9".to_owned(),
                "run it with `lim run`; `--block u` runs this one alone".to_owned()
            ),
        ]
    );
}
