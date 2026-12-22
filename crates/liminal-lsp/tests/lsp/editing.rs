//! Completion, rename, file renames and quick fixes.

use serde_json::{Value, json};

use crate::harness::{Client, apply, uri_of};

fn labels(answer: &Value) -> Vec<String> {
    let items = answer["items"]
        .as_array()
        .or_else(|| answer.as_array())
        .cloned()
        .unwrap_or_default();
    items
        .iter()
        .filter_map(|i| i["label"].as_str().map(str::to_owned))
        .collect()
}

#[test]
fn completion_offers_paths_anchors_and_footnotes() {
    let mut client = Client::new(&[
        (
            "notes/a.md",
            "# A\n\n## Local part\n\n[^first]: The first note.\n",
        ),
        ("notes/b.md", "# Bee\n\n## Part two\n"),
        ("top.md", "# Top\n"),
        ("pic.png", "png"),
    ]);
    client.wait_loaded();
    client.open_text(
        "notes/a.md",
        "# A\n\n## Local part\n\nSee [x](\n\n[^first]: The first note.\n",
    );
    // Paths after `](`, relative to the file, pages first, titled.
    let answer = client.request("textDocument/completion", client.at("notes/a.md", 4, 8));
    let paths = labels(&answer);
    assert!(paths.contains(&"b.md".to_owned()), "{paths:?}");
    assert!(paths.contains(&"../top.md".to_owned()), "{paths:?}");
    assert!(paths.contains(&"../pic.png".to_owned()), "{paths:?}");
    let b = answer["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|i| i["label"] == "b.md")
        .expect("b.md");
    assert_eq!(b["detail"], "Bee");
    assert_eq!(
        b["textEdit"]["range"]["start"],
        json!({ "line": 4, "character": 8 })
    );
    // Anchors of the target after `#`.
    client.change("notes/a.md", 2, json!([{ "range": { "start": { "line": 4, "character": 8 }, "end": { "line": 4, "character": 8 } }, "text": "b.md#pa" }]));
    let answer = client.request("textDocument/completion", client.at("notes/a.md", 4, 15));
    assert!(
        labels(&answer).contains(&"part-two".to_owned()),
        "{answer:#}"
    );
    let item = answer["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|i| i["label"] == "part-two")
        .expect("part-two");
    assert_eq!(item["detail"], "Part two");
    assert_eq!(
        item["textEdit"]["range"]["start"],
        json!({ "line": 4, "character": 13 })
    );
    assert_eq!(
        item["textEdit"]["range"]["end"],
        json!({ "line": 4, "character": 15 })
    );
    // This file's anchors after `](#`.
    client.change("notes/a.md", 3, json!([{ "range": { "start": { "line": 4, "character": 8 }, "end": { "line": 4, "character": 15 } }, "text": "#" }]));
    let answer = client.request("textDocument/completion", client.at("notes/a.md", 4, 9));
    assert!(
        labels(&answer).contains(&"local-part".to_owned()),
        "{answer:#}"
    );
    // Footnote labels after `[^`.
    client.change("notes/a.md", 4, json!([{ "range": { "start": { "line": 4, "character": 0 }, "end": { "line": 4, "character": 9 } }, "text": "Note[^f" }]));
    let answer = client.request("textDocument/completion", client.at("notes/a.md", 4, 7));
    let item = &answer["items"][0];
    assert_eq!(item["label"], "first");
    assert_eq!(item["textEdit"]["newText"], "first]");
    assert_eq!(item["detail"], "The first note.");
    // Nothing in plain text.
    let answer = client.request("textDocument/completion", client.at("notes/a.md", 0, 2));
    assert_eq!(answer, Value::Null);
    client.shutdown();
}

#[test]
fn completion_ranges_count_utf16() {
    let mut client = Client::with(&[("a.md", "# A\n"), ("b.md", "# B\n")], |root| {
        json!({
            "rootUri": uri_of(root),
            "capabilities": {
                "general": { "positionEncodings": ["utf-16"] },
                "window": { "workDoneProgress": true },
            },
        })
    });
    client.wait_loaded();
    client.open_text("a.md", "😀 [x](b\n");
    // `😀 [x](` is 7 UTF-16 units (the emoji is 2); the cursor is after `b`.
    let answer = client.request("textDocument/completion", client.at("a.md", 0, 8));
    let item = answer["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|i| i["label"] == "b.md")
        .expect("b.md");
    assert_eq!(item["textEdit"]["range"]["start"]["character"], 7);
    assert_eq!(item["textEdit"]["range"]["end"]["character"], 8);
    client.shutdown();
}

#[test]
fn renaming_a_heading_updates_every_fragment_that_names_it() {
    let a = "# A\n\n[r](b.md#real) and [r again](b.md#real)\n";
    let b = "# B\n\n## Real\n\n[self](#real)\n";
    let mut client = Client::new(&[("a.md", a), ("b.md", b)]);
    client.wait_loaded();
    client.open("b.md");
    let prepared = client.request("textDocument/prepareRename", client.at("b.md", 2, 4));
    assert_eq!(prepared["placeholder"], "Real");
    assert_eq!(
        prepared["range"]["start"],
        json!({ "line": 2, "character": 3 })
    );
    let mut params = client.at("b.md", 2, 4);
    params["newName"] = json!("Better");
    let edit = client.request("textDocument/rename", params);
    assert_eq!(
        apply(b, &edit, &client.uri("b.md")),
        "# B\n\n## Better\n\n[self](#better)\n"
    );
    assert_eq!(
        apply(a, &edit, &client.uri("a.md")),
        "# A\n\n[r](b.md#better) and [r again](b.md#better)\n"
    );
    // The open buffer's edit carries its version.
    let changes = edit["documentChanges"].as_array().expect("documentChanges");
    let b_edit = changes
        .iter()
        .find(|c| c["textDocument"]["uri"] == client.uri("b.md"))
        .expect("b.md");
    assert_eq!(b_edit["textDocument"]["version"], 1);
    client.shutdown();
}

#[test]
fn renaming_an_explicit_id_updates_its_links() {
    let a = "[x](b.md#old)\n";
    let b = "# B\n\n<a id=\"old\"></a>\n\nText.\n";
    let mut client = Client::new(&[("a.md", a), ("b.md", b)]);
    client.wait_loaded();
    client.open("b.md");
    let (line, column) = (2, b.lines().nth(2).expect("line").find("old").expect("old"));
    let column = u32::try_from(column).expect("column");
    let prepared = client.request(
        "textDocument/prepareRename",
        client.at("b.md", line, column + 1),
    );
    assert_eq!(prepared["placeholder"], "old");
    let mut params = client.at("b.md", line, column + 1);
    params["newName"] = json!("new");
    let edit = client.request("textDocument/rename", params);
    assert_eq!(
        apply(b, &edit, &client.uri("b.md")),
        "# B\n\n<a id=\"new\"></a>\n\nText.\n"
    );
    assert_eq!(apply(a, &edit, &client.uri("a.md")), "[x](b.md#new)\n");
    client.shutdown();
}

#[test]
fn a_written_id_is_renamed_where_liminal_toml_reads_markdown_as_gfmx() {
    let a = "[x](b.md#old)\n";
    let b = "# B\n\n## Title {#old}\n\nA [span]{#twice} and [another]{#twice}.\n";
    let mut client = Client::new(&[
        ("Liminal.toml", "[build]\nmarkdown = \"gfmx\"\n"),
        ("a.md", a),
        ("b.md", b),
    ]);
    client.wait_loaded();
    assert_eq!(client.codes("b.md"), ["L0401", "L0401"]);
    client.open("b.md");
    let column =
        u32::try_from(b.lines().nth(2).expect("line").find("old").expect("old")).expect("column");
    let prepared = client.request(
        "textDocument/prepareRename",
        client.at("b.md", 2, column + 1),
    );
    assert_eq!(prepared["placeholder"], "old");
    let mut params = client.at("b.md", 2, column + 1);
    params["newName"] = json!("new");
    let edit = client.request("textDocument/rename", params);
    assert!(apply(b, &edit, &client.uri("b.md")).starts_with("# B\n\n## Title {#new}\n"));
    assert_eq!(apply(a, &edit, &client.uri("a.md")), "[x](b.md#new)\n");
    client.shutdown();
}

#[test]
fn renaming_a_link_renames_its_file_and_every_link() {
    let a = "[b](b.md) [again](./b.md#x)\n";
    let c = "[b](notes/../b.md)\n";
    let mut client = Client::new(&[("a.md", a), ("b.md", "# B\n\n## X\n"), ("c.md", c)]);
    client.wait_loaded();
    client.open("a.md");
    let prepared = client.request("textDocument/prepareRename", client.at("a.md", 0, 5));
    assert_eq!(prepared["placeholder"], "b.md");
    let mut params = client.at("a.md", 0, 5);
    params["newName"] = json!("sub/new.md");
    let edit = client.request("textDocument/rename", params);
    let operations = edit["documentChanges"].as_array().expect("operations");
    let rename = operations
        .iter()
        .find(|o| o["kind"] == "rename")
        .expect("a RenameFile");
    assert_eq!(rename["oldUri"], client.uri("b.md"));
    assert_eq!(rename["newUri"], client.uri("sub/new.md"));
    let renamed = apply(a, &edit, &client.uri("a.md"));
    assert!(renamed.starts_with("[b](sub/new.md) "), "{renamed}");
    assert!(renamed.contains("sub/new.md#x"), "{renamed}");
    assert!(apply(c, &edit, &client.uri("c.md")).contains("sub/new.md"));
    // Nothing to rename in plain text.
    client.open_text("c.md", "Plain text\n");
    let error = client
        .try_request("textDocument/prepareRename", client.at("c.md", 0, 2))
        .expect_err("nothing here");
    assert!(
        error.message.contains("nothing to rename"),
        "{}",
        error.message
    );
    client.shutdown();
}

#[test]
fn files_renamed_in_the_editor_have_their_links_updated() {
    let a = "[b](b.md) [in dir](dir/x.md)\n";
    let mut client = Client::new(&[
        ("a.md", a),
        ("b.md", "# B\n"),
        ("dir/x.md", "[back](../a.md)\n"),
    ]);
    client.wait_loaded();
    let edit = client.request(
        "workspace/willRenameFiles",
        json!({ "files": [
            { "oldUri": client.uri("b.md"), "newUri": client.uri("c.md") },
            { "oldUri": client.uri("dir"), "newUri": client.uri("folder/dir") },
        ] }),
    );
    assert_eq!(
        apply(a, &edit, &client.uri("a.md")),
        "[b](c.md) [in dir](folder/dir/x.md)\n"
    );
    assert_eq!(
        apply("[back](../a.md)\n", &edit, &client.uri("dir/x.md")),
        "[back](../../a.md)\n"
    );
    client.shutdown();
}

#[test]
fn quick_fixes_create_the_missing_file_or_change_the_link() {
    let text = "# A\n\n[New page](notes/new-page.md) [typo](b.mdd) [frag](b.md#partt-two)\n";
    let mut client = Client::new(&[("a.md", text), ("b.md", "# B\n\n## Part two\n")]);
    client.wait_loaded();
    client.open("a.md");
    let diagnostics = client.problems("a.md");
    let actions = |client: &mut Client, column: u32| {
        client.request(
            "textDocument/codeAction",
            json!({
                "textDocument": { "uri": client.uri("a.md") },
                "range": { "start": { "line": 2, "character": column }, "end": { "line": 2, "character": column } },
                "context": { "diagnostics": diagnostics },
            }),
        )
    };
    // Create the missing file, with a heading from the link's text.
    let found = actions(&mut client, 2);
    let create = found
        .as_array()
        .expect("actions")
        .iter()
        .find(|a| {
            a["title"]
                .as_str()
                .unwrap_or_default()
                .starts_with("Create")
        })
        .expect("create");
    assert_eq!(create["kind"], "quickfix");
    let operations = create["edit"]["documentChanges"]
        .as_array()
        .expect("operations");
    assert_eq!(operations[0]["kind"], "create");
    assert_eq!(operations[0]["uri"], client.uri("notes/new-page.md"));
    assert_eq!(operations[0]["options"]["ignoreIfExists"], false);
    assert_eq!(operations[1]["edits"][0]["newText"], "# New page\n");
    // The closest existing path.
    let column = u32::try_from(
        text.lines()
            .nth(2)
            .expect("line")
            .find("[typo]")
            .expect("typo"),
    )
    .expect("column")
        + 1;
    let found = actions(&mut client, column);
    let change = found
        .as_array()
        .expect("actions")
        .iter()
        .find(|a| a["title"] == "Change the link to b.md")
        .expect("a change");
    assert_eq!(change["isPreferred"], true);
    assert!(apply(text, &change["edit"], &client.uri("a.md")).contains("[typo](b.md)"));
    // The closest existing anchor.
    let column = u32::try_from(
        text.lines()
            .nth(2)
            .expect("line")
            .find("[frag]")
            .expect("frag"),
    )
    .expect("column")
        + 1;
    let found = actions(&mut client, column);
    let change = found
        .as_array()
        .expect("actions")
        .iter()
        .find(|a| a["title"] == "Change #partt-two to #part-two")
        .expect("a change");
    assert!(apply(text, &change["edit"], &client.uri("a.md")).contains("[frag](b.md#part-two)"));
    client.shutdown();
}

#[test]
fn a_file_is_offered_only_where_it_may_be_made() {
    let text = "[a](late.md) [b](%ff.md) [c](/)\n";
    let mut client = Client::new(&[("a.md", text)]);
    client.wait_loaded();
    // late.md is on disk, but the workspace has not heard of it.
    client.write("late.md", "# Late\n");
    client.open("a.md");
    for needle in ["[a]", "[b]", "[c]"] {
        let column = u32::try_from(text.find(needle).expect(needle)).expect("column") + 1;
        let found = client.request(
            "textDocument/codeAction",
            json!({
                "textDocument": { "uri": client.uri("a.md") },
                "range": { "start": { "line": 0, "character": column }, "end": { "line": 0, "character": column } },
                "context": { "diagnostics": [] },
            }),
        );
        let titles: Vec<&str> = found.as_array().map_or_else(Vec::new, |a| {
            a.iter().filter_map(|x| x["title"].as_str()).collect()
        });
        assert!(
            !titles.iter().any(|t| t.starts_with("Create")),
            "{needle}: {titles:?}"
        );
    }
    client.shutdown();
}

#[cfg(unix)]
#[test]
fn a_file_is_not_offered_through_a_symbolic_link() {
    let outside = liminal_scratch::ScratchDir::new("lsp-outside").expect("outside");
    let mut client = Client::new(&[("a.md", "[x](out/new.md)\n")]);
    std::os::unix::fs::symlink(&*outside, client.root().join("out")).expect("link");
    client.wait_loaded();
    client.open("a.md");
    let found = client.request(
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": client.uri("a.md") },
            "range": { "start": { "line": 0, "character": 1 }, "end": { "line": 0, "character": 1 } },
            "context": { "diagnostics": [] },
        }),
    );
    let titles: Vec<&str> = found.as_array().map_or_else(Vec::new, |a| {
        a.iter().filter_map(|x| x["title"].as_str()).collect()
    });
    assert!(
        !titles.iter().any(|t| t.starts_with("Create")),
        "{titles:?}"
    );
    client.shutdown();
}

#[test]
fn a_footnote_without_a_definition_can_have_one_added() {
    let text = "# A\n\nA claim[^source] and a known one[^known].\n\n[^known]: Known.";
    let mut client = Client::new(&[("a.md", text)]);
    client.wait_loaded();
    client.open("a.md");
    let found = client.request(
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": client.uri("a.md") },
            "range": { "start": { "line": 2, "character": 9 }, "end": { "line": 2, "character": 9 } },
            "context": { "diagnostics": [] },
        }),
    );
    let actions = found.as_array().expect("actions");
    assert_eq!(actions.len(), 1, "{found:#}");
    assert_eq!(actions[0]["title"], "Add a definition for [^source]");
    let fixed = apply(text, &actions[0]["edit"], &client.uri("a.md"));
    assert!(
        fixed.ends_with("[^known]: Known.\n\n[^source]: \n"),
        "{fixed:?}"
    );
    client.shutdown();
}

#[test]
fn classes_attributes_and_values_complete_in_gfmx_attribute_blocks() {
    let mut client = Client::new(&[
        (
            "Liminal.toml",
            "[build]\nmarkdown = \"gfmx\"\n\n[classes.task]\nattributes = { due = \"date\", status = [\"open\", \"done\"], urgent = \"bool\" }\nrequired = [\"status\"]\n\n[classes.aside]\n",
        ),
        ("a.md", "# A {.note}\n\n[Text]{.warning}\n"),
        (
            "b.md",
            "# B {.}\n\n# C {.task s}\n\n# D {.task status=}\n\n# E {.task status=open urgent=}\n",
        ),
    ]);
    client.wait_loaded();
    // Classes declared and used.
    let answer = client.request("textDocument/completion", client.at("b.md", 0, 6));
    assert_eq!(labels(&answer), ["aside", "note", "task", "warning"]);
    let task = answer["items"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["label"] == "task"))
        .expect("task");
    assert_eq!(task["detail"], "declared in Liminal.toml");
    // The attributes the block's classes declare.
    let answer = client.request("textDocument/completion", client.at("b.md", 2, 12));
    assert_eq!(labels(&answer), ["due", "status", "urgent"]);
    let detail = |label: &str| {
        answer["items"]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["label"] == label))
            .expect(label)
            .clone()
    };
    assert_eq!(detail("status")["textEdit"]["newText"], "status=");
    assert_eq!(
        detail("status")["detail"],
        "one of its values, required by .task"
    );
    assert_eq!(detail("due")["detail"], "a date, YYYY-MM-DD, of .task");
    // And an attribute's allowed values: those of a list, or true and
    // false.
    let answer = client.request("textDocument/completion", client.at("b.md", 4, 18));
    assert_eq!(labels(&answer), ["open", "done"]);
    let answer = client.request("textDocument/completion", client.at("b.md", 6, 30));
    assert_eq!(labels(&answer), ["true", "false"]);
}
