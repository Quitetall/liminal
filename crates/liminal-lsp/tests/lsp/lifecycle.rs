//! Initialize, progress, roots, shutdown and exit, and requests the server
//! cannot answer.

use serde_json::{Value, json};

use crate::harness::{Client, NONE, capabilities, uri_of};

#[test]
fn utf8_is_preferred_and_utf16_is_the_fallback() {
    let client = Client::new(&[("a.md", "# A\n")]);
    let caps = &client.initialized["capabilities"];
    assert_eq!(caps["positionEncoding"], "utf-8");
    assert_eq!(caps["textDocumentSync"]["change"], 2);
    for provider in [
        "documentSymbolProvider",
        "workspaceSymbolProvider",
        "definitionProvider",
        "referencesProvider",
        "hoverProvider",
        "completionProvider",
        "renameProvider",
        "codeActionProvider",
        "documentLinkProvider",
        "foldingRangeProvider",
        "selectionRangeProvider",
        "executeCommandProvider",
    ] {
        assert!(!caps[provider].is_null(), "{provider}");
    }
    assert_eq!(client.initialized["serverInfo"]["name"], "lim lsp");
    client.shutdown();

    let client = Client::with(
        &[("a.md", "# A\n")],
        |root| json!({ "rootUri": uri_of(root), "capabilities": {} }),
    );
    assert_eq!(
        client.initialized["capabilities"]["positionEncoding"],
        "utf-16"
    );
    client.shutdown();
}

#[test]
fn the_load_reports_progress_and_then_every_problem() {
    let mut client = Client::new(&[("a.md", "# A\n\n[gone](gone.md)\n"), ("b.md", "# B\n")]);
    client.wait_loaded();
    let kinds: Vec<&str> = client
        .notifications
        .iter()
        .filter(|n| n.method == "$/progress")
        .filter_map(|n| n.params["value"]["kind"].as_str())
        .collect();
    assert_eq!(kinds.first(), Some(&"begin"));
    assert_eq!(kinds.last(), Some(&"end"));
    assert!(kinds.contains(&"report"), "{kinds:?}");
    assert!(
        client
            .requests
            .iter()
            .any(|r| r.method == "window/workDoneProgress/create"),
        "the progress token is created"
    );
    // Problems are out by the end, with no request needed.
    let a = client.uri("a.md");
    assert_eq!(client.diagnostics[&a].len(), 1);
    assert!(!client.diagnostics.contains_key(&client.uri("b.md")));
    client.shutdown();
}

#[test]
fn file_watchers_are_registered_once_initialized() {
    let mut client = Client::new(&[("a.md", "# A\n")]);
    client.settle();
    let registration = client
        .requests
        .iter()
        .find(|r| r.method == "client/registerCapability")
        .expect("a registration");
    assert_eq!(
        registration.params["registrations"][0]["method"],
        "workspace/didChangeWatchedFiles"
    );
    client.shutdown();
}

#[test]
fn the_root_is_the_nearest_liminal_toml_above_the_folder() {
    let mut client = Client::with(
        &[
            ("Liminal.toml", ""),
            ("index.md", "# Index\n"),
            (
                "notes/deep/here.md",
                "# Here\n\n[up](../../index.md) [gone](../../gone.md)\n",
            ),
        ],
        |root| {
            json!({
                "rootUri": uri_of(&root.join("notes/deep")),
                "capabilities": capabilities(),
            })
        },
    );
    client.wait_loaded();
    // The link out of notes/deep to index.md finds it: the root is above.
    let codes = client.codes("notes/deep/here.md");
    assert_eq!(codes, ["L0301"], "only gone.md is broken");
    client.shutdown();
}

#[test]
fn each_workspace_folder_is_a_workspace() {
    let mut client = Client::with(
        &[
            ("one/a.md", "# A\n\n[b](b.md)\n"),
            ("one/b.md", "# B\n"),
            ("two/c.md", "# C\n\n[b](b.md)\n"),
        ],
        |root| {
            json!({
                "workspaceFolders": [
                    { "uri": uri_of(&root.join("one")), "name": "one" },
                    { "uri": uri_of(&root.join("two")), "name": "two" },
                ],
                "capabilities": capabilities(),
            })
        },
    );
    client.wait_loads(2);
    assert_eq!(client.codes("one/a.md"), NONE);
    assert_eq!(client.codes("two/c.md"), ["L0301"], "two has no b.md");
    // A folder added later is read too.
    std::fs::create_dir_all(client.root().join("three")).expect("dir");
    client.write("three/d.md", "[x](x.md)\n");
    let three = uri_of(&client.root().join("three"));
    client.notify(
        "workspace/didChangeWorkspaceFolders",
        json!({ "event": { "added": [{ "uri": three, "name": "three" }], "removed": [] } }),
    );
    client.wait_loads(3);
    assert_eq!(client.codes("three/d.md"), ["L0301"]);
    // A folder removed takes its problems with it.
    let two = uri_of(&client.root().join("two"));
    client.notify(
        "workspace/didChangeWorkspaceFolders",
        json!({ "event": { "added": [], "removed": [{ "uri": two, "name": "two" }] } }),
    );
    assert_eq!(client.codes("two/c.md"), NONE);
    client.shutdown();
}

#[test]
fn a_file_under_no_root_gets_a_folder_of_its_own() {
    let mut client = Client::with(
        &[
            ("loose/a.md", "# A\n\n[b](b.md) [c](c.md)\n"),
            ("loose/b.md", "# B\n"),
        ],
        |_| json!({ "capabilities": capabilities() }),
    );
    client.open("loose/a.md");
    client.wait_loaded();
    assert_eq!(
        client.codes("loose/a.md"),
        ["L0301"],
        "c.md is missing, b.md is not"
    );
    client.shutdown();
}

#[test]
fn requests_before_initialize_are_refused_and_exit_without_shutdown_fails() {
    use lsp_server::{Connection, Message, Request, RequestId};
    let (server, client) = Connection::memory();
    let config = liminal_lsp::Config {
        dialects: crate::harness::registry,
        lim: "lim".into(),
    };
    let handle = std::thread::spawn(move || liminal_lsp::run(server, &config));
    let early = Request::new(
        RequestId::from(1),
        "textDocument/hover".to_owned(),
        json!({}),
    );
    client.sender.send(early.into()).expect("send");
    match client.receiver.recv().expect("an answer") {
        Message::Response(response) => {
            let error = response.response_result.expect_err("refused");
            assert_eq!(error.code, -32002);
        }
        other => panic!("{other:?}"),
    }
    drop(client);
    assert!(handle.join().expect("no panic").is_err());

    let client = Client::new(&[("a.md", "# A\n")]);
    assert!(client.exit().is_err(), "exit without shutdown is an error");
    let client = Client::new(&[("a.md", "# A\n")]);
    assert!(client.disconnect().is_err(), "a lost client is an error");
}

#[test]
fn unknown_methods_bad_params_and_requests_after_shutdown_are_errors() {
    let mut client = Client::new(&[("a.md", "# A\n")]);
    let error = client
        .try_request("textDocument/unknown", json!({}))
        .expect_err("unknown");
    assert_eq!(error.code, -32601);
    let error = client
        .try_request("textDocument/hover", json!({ "nonsense": true }))
        .expect_err("bad params");
    assert_eq!(error.code, -32602);
    // A notification with bad params is logged, not fatal.
    client.notify("textDocument/didOpen", json!({ "textDocument": 3 }));
    client.notify("textDocument/didChange", Value::Null);
    let answer = client.request("workspace/symbol", json!({ "query": "A" }));
    assert!(answer.is_array());
    assert_eq!(client.request("shutdown", Value::Null), Value::Null);
    let error = client
        .try_request("workspace/symbol", json!({ "query": "A" }))
        .expect_err("shut down");
    assert_eq!(error.code, -32600);
    client.notify("exit", Value::Null);
}
