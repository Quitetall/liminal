//! Problems as diagnostics: published on load and as files change, only
//! for files whose problems changed, and cleared for files that are gone.

use serde_json::json;

use crate::harness::{Client, NONE, write};

#[test]
fn a_broken_link_is_a_diagnostic_with_its_code_help_and_guide() {
    let mut client = Client::new(&[
        (
            "a.md",
            "# A\n\nSee [the real part](b.md#real) and [nothing](c.md).\n",
        ),
        ("b.md", "# B\n\n## Real\n\nText.\n"),
    ]);
    client.wait_loaded();
    let problems = client.problems("a.md");
    assert_eq!(problems.len(), 1, "{problems:#?}");
    let problem = &problems[0];
    assert_eq!(problem["code"], "L0301");
    assert_eq!(problem["severity"], 1);
    assert_eq!(problem["source"], "liminal");
    assert_eq!(
        problem["codeDescription"]["href"],
        "https://github.com/Quitetall/liminal/blob/main/docs/guide/problems.md#l0301-a-broken-local-link-error"
    );
    let message = problem["message"].as_str().unwrap_or_default();
    assert!(message.contains("c.md"), "{message}");
    assert!(message.contains("\nhelp: "), "the help follows: {message}");
    assert_eq!(problem["range"]["start"]["line"], 2);
    client.shutdown();
}

#[test]
fn declared_classes_and_query_blocks_are_checked() {
    let mut client = Client::new(&[
        (
            "Liminal.toml",
            "[build]\nmarkdown = \"gfmx\"\n\n[classes.task]\nattributes = { due = \"date\" }\nrequired = [\"due\"]\n",
        ),
        (
            "a.md",
            "# A\n\n## Fix {.task due=soon}\n\n```lim-query\nclass:task limit:none\n```\n",
        ),
    ]);
    client.wait_loaded();
    let problems = client.problems("a.md");
    let codes: Vec<&str> = problems
        .iter()
        .filter_map(|problem| problem["code"].as_str())
        .collect();
    assert_eq!(codes, ["L0801", "L0804"], "{problems:#?}");
    assert_eq!(problems[0]["severity"], 2);
    assert_eq!(
        problems[0]["range"]["start"],
        json!({ "line": 2, "character": 14 })
    );
    assert_eq!(problems[1]["severity"], 1);
    assert_eq!(
        problems[1]["range"]["start"],
        json!({ "line": 5, "character": 17 })
    );
    client.shutdown();
}

#[test]
fn a_fragment_that_matches_nothing_is_a_diagnostic() {
    let mut client = Client::new(&[
        ("a.md", "# A\n\n[x](b.md#nowhere) [y](b.md#there) [z](#a)\n"),
        ("b.md", "# B\n\n<a id=\"there\"></a>\n"),
    ]);
    client.wait_loaded();
    let problems = client.problems("a.md");
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert_eq!(problems[0]["code"], "L0302");
    assert!(
        problems[0]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("#nowhere")
    );
    client.shutdown();
}

#[test]
fn edits_republish_only_the_files_whose_problems_change() {
    let mut client = Client::new(&[
        ("a.md", "# A\n\n[b](b.md#one)\n"),
        ("b.md", "# B\n\n## One\n"),
        ("c.md", "# C\n\n[gone](gone.md)\n"),
    ]);
    client.wait_loaded();
    client.open("b.md");
    client.settle();
    let before = client.published.len();
    // Renaming the heading breaks a.md's fragment; c.md is untouched.
    client.change(
        "b.md",
        2,
        json!([{ "range": { "start": { "line": 2, "character": 3 }, "end": { "line": 2, "character": 6 } }, "text": "Two" }]),
    );
    assert_eq!(client.codes("a.md"), ["L0302"]);
    let since: Vec<&String> = client.published[before..].iter().collect();
    assert!(since.contains(&&client.uri("a.md")), "{since:?}");
    assert!(
        !since.contains(&&client.uri("c.md")),
        "c.md was republished: {since:?}"
    );
    // Back again: a.md's problem goes.
    client.change(
        "b.md",
        3,
        json!([{ "range": { "start": { "line": 2, "character": 3 }, "end": { "line": 2, "character": 6 } }, "text": "One" }]),
    );
    assert_eq!(client.codes("a.md"), NONE);
    client.shutdown();
}

/// A citation's key is looked up in every bibliography: when one changes,
/// the pages that cite have their problems again.
#[test]
fn a_bibliography_that_changes_republishes_the_pages_that_cite() {
    let mut client = Client::new(&[
        ("Liminal.toml", "[build]\nmarkdown = \"gfmx\"\n"),
        ("a.md", "# A\n\nAs [@knuth84, p. 3] says.\n"),
        ("b.md", "# B\n\nNo citations.\n"),
        ("refs.bib", "@book{knuth, title = {T}}\n"),
    ]);
    client.wait_loaded();
    let problems = client.problems("a.md");
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert_eq!(problems[0]["code"], "L0305");
    // At `@knuth84`, not the whole cite.
    assert_eq!(problems[0]["range"]["start"]["character"], 4);
    assert_eq!(problems[0]["range"]["end"]["character"], 12);
    let message = problems[0]["message"].as_str().unwrap_or_default();
    assert!(message.contains("did you mean @knuth?"), "{message}");
    client.open("refs.bib");
    client.settle();
    let before = client.published.len();
    client.change(
        "refs.bib",
        2,
        json!([{ "text": "@book{knuth84, title = {T}}\n" }]),
    );
    assert_eq!(client.codes("a.md"), NONE);
    let since: Vec<&String> = client.published[before..].iter().collect();
    assert!(
        !since.contains(&&client.uri("b.md")),
        "b.md was republished: {since:?}"
    );
    client.shutdown();
}

#[test]
fn incremental_edits_count_utf16_and_utf8_columns() {
    for encoding in ["utf-16", "utf-8"] {
        let mut client = Client::with(
            &[("a.md", "# A\n\n😀 é [x](b.md)\n"), ("b.md", "# B\n")],
            |root| {
                json!({
                    "rootUri": crate::harness::uri_of(root),
                    "capabilities": {
                        "general": { "positionEncodings": [encoding] },
                        "window": { "workDoneProgress": true },
                    },
                })
            },
        );
        client.wait_loaded();
        client.open("a.md");
        client.settle();
        assert_eq!(client.codes("a.md"), NONE);
        // Replace `b.md` with `c.md`: after 😀 (2 UTF-16 units, 4 bytes),
        // a space, é (1 unit, 2 bytes), a space and `[x](`.
        let start = if encoding == "utf-16" { 9 } else { 12 };
        client.change(
            "a.md",
            2,
            json!([{ "range": { "start": { "line": 2, "character": start }, "end": { "line": 2, "character": start + 1 } }, "text": "c" }]),
        );
        let problems = client.problems("a.md");
        assert_eq!(problems.len(), 1, "{encoding}: {problems:#?}");
        assert!(
            problems[0]["message"]
                .as_str()
                .unwrap_or_default()
                .contains("c.md")
        );
        // The diagnostic is placed in the same encoding: at `[x](c.md)`.
        let at = if encoding == "utf-16" { 5 } else { 8 };
        assert_eq!(problems[0]["range"]["start"]["character"], at, "{encoding}");
        // A whole-text change.
        client.change("a.md", 3, json!([{ "text": "# A\n\nNo links.\n" }]));
        assert_eq!(client.codes("a.md"), NONE);
        client.shutdown();
    }
}

#[test]
fn files_made_and_removed_outside_the_editor_are_followed() {
    let mut client = Client::new(&[("a.md", "# A\n\n[b](b.md) [img](pic.png)\n")]);
    client.wait_loaded();
    assert_eq!(client.codes("a.md").len(), 2);
    // Watched files: a page and an asset appear.
    client.write("b.md", "# B\n");
    write(client.root(), "pic.png", &[0x89, b'P', b'N', b'G']);
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [
            { "uri": client.uri("b.md"), "type": 1 },
            { "uri": client.uri("pic.png"), "type": 1 },
        ] }),
    );
    assert_eq!(client.codes("a.md"), NONE);
    // A file operation: b.md is deleted.
    std::fs::remove_file(client.root().join("b.md")).expect("remove");
    client.notify(
        "workspace/didDeleteFiles",
        json!({ "files": [{ "uri": client.uri("b.md") }] }),
    );
    assert_eq!(client.codes("a.md"), ["L0301"]);
    // And made again.
    client.write("b.md", "# B\n");
    client.notify(
        "workspace/didCreateFiles",
        json!({ "files": [{ "uri": client.uri("b.md") }] }),
    );
    assert_eq!(client.codes("a.md"), NONE);
    client.shutdown();
}

#[test]
fn a_deleted_file_has_its_diagnostics_cleared() {
    let mut client = Client::new(&[("a.md", "# A\n\n[gone](gone.md)\n"), ("b.md", "# B\n")]);
    client.wait_loaded();
    assert_eq!(client.codes("a.md"), ["L0301"]);
    std::fs::remove_file(client.root().join("a.md")).expect("remove");
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": client.uri("a.md"), "type": 3 }] }),
    );
    assert_eq!(
        client.problems("a.md"),
        Vec::<serde_json::Value>::new(),
        "cleared"
    );
    assert_eq!(
        client.diagnostics.get(&client.uri("a.md")),
        Some(&Vec::new())
    );
    client.shutdown();
}

#[test]
fn a_renamed_file_keeps_its_links_and_its_buffer() {
    let mut client = Client::new(&[("a.md", "# A\n\n[b](b.md)\n"), ("b.md", "# B\n")]);
    client.wait_loaded();
    client.open("b.md");
    std::fs::rename(client.root().join("b.md"), client.root().join("c.md")).expect("rename");
    client.notify(
        "workspace/didRenameFiles",
        json!({ "files": [{ "oldUri": client.uri("b.md"), "newUri": client.uri("c.md") }] }),
    );
    assert_eq!(client.codes("a.md"), ["L0301"], "b.md is gone");
    let symbols = client.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": client.uri("c.md") } }),
    );
    assert_eq!(symbols[0]["name"], "B", "the buffer moved with the file");
    client.shutdown();
}

#[test]
fn the_settings_of_liminal_toml_decide_what_is_read() {
    let mut client = Client::new(&[
        (
            "Liminal.toml",
            "[build]\nexclude = [\"drafts\"]\ncopy = [\"raw.md\"]\nout = \"site\"\nmarkdown = \"gfmx\"\n",
        ),
        (
            "a.md",
            "# Title {#custom}\n\n[t](#custom) [r](raw.md) [d](drafts/x.md) [s](site/index.md)\n",
        ),
        ("drafts/x.md", "[broken](nowhere.md)\n"),
        ("raw.md", "[broken](nowhere.md)\n"),
        ("site/index.md", "[broken](nowhere.md)\n"),
    ]);
    client.wait_loaded();
    // Excluded, copied as it is, and the output directory: none is read
    // as a page, so none has problems.
    for name in ["drafts/x.md", "raw.md", "site/index.md"] {
        assert_eq!(client.codes(name), NONE, "{name}");
    }
    // `{#custom}` is an id in gfmx; links into what is left out say so.
    let problems = client.problems("a.md");
    let said: Vec<&str> = problems
        .iter()
        .filter_map(|problem| problem["message"].as_str())
        .collect();
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said.iter().any(|m| m.contains("drafts/x.md")), "{said:?}");
    assert!(said.iter().any(|m| m.contains("site/index.md")), "{said:?}");
}
