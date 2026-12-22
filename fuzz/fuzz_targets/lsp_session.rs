//! A session with `lim lsp`: documents opened, changed at any place
//! (ranges past the end included), saved and closed, and requests at any
//! place, over the in-memory connection the tests use. See
//! `liminal_fuzz::session` for the input.
//!
//! Checks: the server neither panics nor stops answering; every request
//! gets a response, a result or an error; and it shuts down when asked.

#![no_main]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use libfuzzer_sys::fuzz_target;
use liminal_fuzz::session::{self, Message};
use lsp_server::{Connection, Message as Rpc, Notification, Request, RequestId, Response};
use serde_json::{Value, json};

/// How long one answer may take before the server counts as stuck.
const WAIT: Duration = Duration::from_secs(20);

/// The workspace every session opens: a few files on disk, made once.
fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let root = std::env::temp_dir().join(format!("liminal-fuzz-lsp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (name, text) in [
            ("Liminal.toml", "[build]\nmarkdown = \"gfmx\"\n"),
            (
                "a.md",
                "# A\n\n## Part {.task status=open}\n\n[b](sub/b.md#x) [^1]\n\n[^1]: Note.\n",
            ),
            ("sub/b.md", "# B {#x}\n\n[back](../a.md#part)\n"),
            ("notes.org", "* Heading\n[[file:a.md][a]]\n"),
            ("data.csv", "a,b\n1,2\n"),
        ] {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
            std::fs::write(path, text).expect("write");
        }
        root
    })
}

fn uri(name: &str) -> String {
    let path = root().join(name);
    let text = path.to_string_lossy().replace('\\', "/");
    let mut uri = String::from("file://");
    if !text.starts_with('/') {
        uri.push('/');
    }
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

fn language(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, extension)| extension) {
        Some("org") => "org",
        Some("md" | "markdown") => "markdown",
        _ => "plaintext",
    }
}

/// The request a [`Message::Request`] makes: its method and parameters.
fn request(kind: char, name: &str, line: u32, column: u32, text: &str) -> (&'static str, Value) {
    let document = json!({ "uri": uri(name) });
    let position = json!({ "line": line, "character": column });
    let at = json!({ "textDocument": document, "position": position });
    let first = text.lines().next().unwrap_or_default();
    match kind {
        'd' => ("textDocument/definition", at),
        'h' => ("textDocument/hover", at),
        'c' => ("textDocument/completion", at),
        'f' => (
            "textDocument/references",
            json!({ "textDocument": document, "position": position, "context": { "includeDeclaration": true } }),
        ),
        'n' => (
            "textDocument/rename",
            json!({ "textDocument": document, "position": position, "newName": first }),
        ),
        'p' => ("textDocument/prepareRename", at),
        's' => (
            "textDocument/documentSymbol",
            json!({ "textDocument": document }),
        ),
        'a' => (
            "textDocument/codeAction",
            json!({
                "textDocument": document,
                "range": { "start": position, "end": position },
                "context": { "diagnostics": [] },
            }),
        ),
        'o' => (
            "textDocument/foldingRange",
            json!({ "textDocument": document }),
        ),
        'e' => (
            "textDocument/selectionRange",
            json!({ "textDocument": document, "positions": [position] }),
        ),
        'l' => (
            "textDocument/documentLink",
            json!({ "textDocument": document }),
        ),
        'w' => ("workspace/symbol", json!({ "query": first })),
        _ => (
            "workspace/executeCommand",
            json!({ "command": "liminal.query", "arguments": [first] }),
        ),
    }
}

fn notify(connection: &Connection, method: &str, params: Value) {
    let notification = Notification::new(method.to_owned(), params);
    connection
        .sender
        .send(notification.into())
        .expect("the server is listening");
}

/// Wait for the response to `id`, answering what the server asks of the
/// client meanwhile. Panics if none comes in time.
fn wait_for(connection: &Connection, id: &RequestId, answered: &mut usize) {
    loop {
        let message = connection
            .receiver
            .recv_timeout(WAIT)
            .unwrap_or_else(|error| panic!("no answer to {id:?}: {error}"));
        match message {
            Rpc::Response(response) => {
                *answered += 1;
                if &response.id == id {
                    return;
                }
            }
            Rpc::Request(asked) => {
                let reply = Response::new_ok(asked.id, Value::Null);
                connection
                    .sender
                    .send(reply.into())
                    .expect("the server is listening");
            }
            Rpc::Notification(_) => {}
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let text = liminal_fuzz::text(data);
    let messages = session::parse(&text);
    let (server, client) = Connection::memory();
    let config = liminal_lsp::Config {
        dialects: liminal_workspace::dialects,
        // Never run: no `liminal.preview` is sent.
        lim: PathBuf::from("/nonexistent/lim"),
    };
    let handle = std::thread::spawn(move || liminal_lsp::run(server, &config));
    // The first byte picks the position encoding the client offers.
    let encodings = if data.first().is_some_and(|byte| byte & 1 == 1) {
        json!(["utf-8", "utf-16"])
    } else {
        json!(["utf-16"])
    };
    let mut next = 0;
    let mut send = |method: &str, params: Value| {
        next += 1;
        let id = RequestId::from(next);
        let request = Request::new(id.clone(), method.to_owned(), params);
        client
            .sender
            .send(request.into())
            .expect("the server is listening");
        id
    };
    let mut answered = 0;
    let initialize = send(
        "initialize",
        json!({
            "processId": null,
            "rootUri": uri(""),
            "capabilities": {
                "general": { "positionEncodings": encodings },
                "window": { "workDoneProgress": true },
                "textDocument": { "documentSymbol": { "hierarchicalDocumentSymbolSupport": true } },
            },
        }),
    );
    wait_for(&client, &initialize, &mut answered);
    notify(&client, "initialized", json!({}));
    let mut versions = std::collections::HashMap::new();
    let mut requests = 1;
    for message in messages {
        match message {
            Message::Open(name, text) => {
                let item = json!({ "uri": uri(&name), "languageId": language(&name), "version": 1, "text": text });
                versions.insert(name, 1);
                notify(
                    &client,
                    "textDocument/didOpen",
                    json!({ "textDocument": item }),
                );
            }
            Message::Replace(name, text) | Message::Change(name, _, text)
                if !versions.contains_key(&name) =>
            {
                // A change to a document not open: as an editor never
                // sends, but the server must not trust that.
                let document = json!({ "uri": uri(&name), "version": 1 });
                notify(
                    &client,
                    "textDocument/didChange",
                    json!({ "textDocument": document, "contentChanges": [{ "text": text }] }),
                );
            }
            Message::Replace(name, text) => {
                let version = versions.entry(name.clone()).or_insert(1);
                *version += 1;
                let document = json!({ "uri": uri(&name), "version": *version });
                notify(
                    &client,
                    "textDocument/didChange",
                    json!({ "textDocument": document, "contentChanges": [{ "text": text }] }),
                );
            }
            Message::Change(name, [l1, c1, l2, c2], text) => {
                let version = versions.entry(name.clone()).or_insert(1);
                *version += 1;
                let document = json!({ "uri": uri(&name), "version": *version });
                let range = json!({
                    "start": { "line": l1, "character": c1 },
                    "end": { "line": l2, "character": c2 },
                });
                notify(
                    &client,
                    "textDocument/didChange",
                    json!({ "textDocument": document, "contentChanges": [{ "range": range, "text": text }] }),
                );
            }
            Message::Save(name) => {
                notify(
                    &client,
                    "textDocument/didSave",
                    json!({ "textDocument": { "uri": uri(&name) } }),
                );
            }
            Message::Close(name) => {
                versions.remove(&name);
                notify(
                    &client,
                    "textDocument/didClose",
                    json!({ "textDocument": { "uri": uri(&name) } }),
                );
            }
            Message::Request(kind, name, line, column, text) => {
                let (method, params) = request(kind, &name, line, column, &text);
                send(method, params);
                requests += 1;
            }
        }
    }
    let shutdown = send("shutdown", Value::Null);
    requests += 1;
    wait_for(&client, &shutdown, &mut answered);
    notify(&client, "exit", Value::Null);
    let ended = handle.join().expect("the server panicked");
    assert!(ended.is_ok(), "the server ended with {ended:?}");
    // Every request was answered before the server ended.
    while let Ok(message) = client.receiver.try_recv() {
        if let Rpc::Response(_) = message {
            answered += 1;
        }
    }
    assert_eq!(answered, requests, "a request went unanswered");
});
