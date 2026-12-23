//! A small client that drives the server in process over
//! [`Connection::memory`]: it writes a workspace to a scratch directory,
//! initializes the server, sends requests and notifications, answers the
//! server's own requests, and keeps every notification it receives.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use liminal_dialect::Registry;
use liminal_scratch::ScratchDir;
use lsp_server::{Connection, Message, Notification, Request, RequestId, Response, ResponseError};
use serde_json::{Value, json};

/// No problem codes, to compare [`Client::codes`] with.
pub(crate) const NONE: [&str; 0] = [];

/// How long a test waits for any one answer.
pub(crate) const WAIT: Duration = Duration::from_secs(120);

/// The registry `lim` reads with.
pub(crate) fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&liminal_commonmark::CommonMark);
    registry.register(&liminal_commonmark::Gfm);
    registry.register(&liminal_commonmark::Gfmx);
    registry.register(&liminal_chess::Pgn);
    registry.register(&liminal_chess::Fen);
    registry.register(&liminal_plaintext::Text);
    registry.register(&liminal_org::Org);
    registry.register(&liminal_data::Json);
    registry.register(&liminal_data::Csv);
    registry.register(&liminal_tessel::Tessel);
    registry.register(&liminal_grammar::GrammarFile);
    registry.register(liminal_grammar::interface());
    registry.set_fallback(&liminal_plaintext::Text);
    registry
}

/// The `file:` URI of `path`, spelled as the server spells it.
pub(crate) fn uri_of(path: &Path) -> String {
    let text = path.to_str().expect("UTF-8 path");
    #[cfg(windows)]
    let text = text.replace('\\', "/");
    let mut uri = String::from("file://");
    if !text.starts_with('/') {
        uri.push('/');
    }
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/!$&'()*+,;=:@".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

/// What a client says it can do: everything the server uses, with UTF-8
/// and UTF-16 positions.
pub(crate) fn capabilities() -> Value {
    json!({
        "general": { "positionEncodings": ["utf-8", "utf-16"] },
        "window": { "workDoneProgress": true },
        "workspace": {
            "workspaceEdit": {
                "documentChanges": true,
                "resourceOperations": ["create", "rename", "delete"],
            },
            "didChangeWatchedFiles": { "dynamicRegistration": true },
            "workspaceFolders": true,
        },
        "textDocument": {
            "documentSymbol": { "hierarchicalDocumentSymbolSupport": true },
        },
    })
}

/// A session with a server.
pub(crate) struct Client {
    connection: Option<Connection>,
    server: Option<JoinHandle<Result<(), liminal_lsp::Error>>>,
    next_id: i32,
    /// The workspace directory.
    pub(crate) dir: ScratchDir,
    /// The answer to `initialize`.
    pub(crate) initialized: Value,
    /// Every notification from the server, in order.
    pub(crate) notifications: Vec<Notification>,
    /// Every request from the server, in order. Each is answered `null`.
    pub(crate) requests: Vec<Request>,
    /// The diagnostics last published for each URI.
    pub(crate) diagnostics: HashMap<String, Vec<Value>>,
    /// The URI of every publication, in order.
    pub(crate) published: Vec<String>,
    /// How many loads have ended.
    pub(crate) loads: usize,
}

impl Client {
    /// A server for a new directory holding `files`, initialized with the
    /// directory as its root and [`capabilities`].
    pub(crate) fn new(files: &[(&str, &str)]) -> Self {
        Self::with(files, |root| {
            json!({
                "processId": null,
                "rootUri": uri_of(root),
                "capabilities": capabilities(),
            })
        })
    }

    /// A server for a new directory holding `files`, initialized with the
    /// params `params` makes from the directory.
    pub(crate) fn with(files: &[(&str, &str)], params: impl FnOnce(&Path) -> Value) -> Self {
        Self::with_config(files, params, PathBuf::from("lim"))
    }

    /// As [`Client::with`], with `lim` as the executable for previews.
    pub(crate) fn with_config(
        files: &[(&str, &str)],
        params: impl FnOnce(&Path) -> Value,
        lim: PathBuf,
    ) -> Self {
        let dir = ScratchDir::new("lsp").expect("a scratch directory");
        for (name, text) in files {
            write(dir.as_ref(), name, text.as_bytes());
        }
        let params = params(dir.as_ref());
        let (server, connection) = Connection::memory();
        let config = liminal_lsp::Config {
            dialects: registry,
            lim,
        };
        let handle = std::thread::spawn(move || liminal_lsp::run(server, &config));
        let mut client = Self {
            connection: Some(connection),
            server: Some(handle),
            next_id: 0,
            dir,
            initialized: Value::Null,
            notifications: Vec::new(),
            requests: Vec::new(),
            diagnostics: HashMap::new(),
            published: Vec::new(),
            loads: 0,
        };
        client.initialized = client.request("initialize", params);
        client.notify("initialized", json!({}));
        client
    }

    fn connection(&self) -> &Connection {
        self.connection.as_ref().expect("connected")
    }

    /// The root directory.
    pub(crate) fn root(&self) -> &Path {
        self.dir.as_ref()
    }

    /// The URI of file `name` of the root.
    pub(crate) fn uri(&self, name: &str) -> String {
        uri_of(&self.root().join(name))
    }

    /// Writes file `name` of the root.
    pub(crate) fn write(&self, name: &str, text: &str) {
        write(self.root(), name, text.as_bytes());
    }

    /// Sends a notification.
    pub(crate) fn notify(&self, method: &str, params: Value) {
        self.connection()
            .sender
            .send(Notification::new(method.to_owned(), params).into())
            .expect("the server is listening");
    }

    /// Sends a request and waits for its answer.
    pub(crate) fn try_request(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<Value, ResponseError> {
        self.next_id += 1;
        let id = RequestId::from(self.next_id);
        self.connection()
            .sender
            .send(Request::new(id.clone(), method.to_owned(), params).into())
            .expect("the server is listening");
        let deadline = Instant::now() + WAIT;
        loop {
            match self.next(deadline) {
                Some(Message::Response(response)) if response.id == id => {
                    return response.response_result;
                }
                Some(_) => {}
                None => panic!("no answer to {method} in {WAIT:?}"),
            }
        }
    }

    /// Sends a request without waiting for its answer.
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) fn send_request(&mut self, method: &str, params: Value) {
        self.next_id += 1;
        let id = RequestId::from(self.next_id);
        self.connection()
            .sender
            .send(Request::new(id, method.to_owned(), params).into())
            .expect("the server is listening");
    }

    /// Sends a request and waits for its answer, which must not be an
    /// error.
    pub(crate) fn request(&mut self, method: &str, params: Value) -> Value {
        match self.try_request(method, params) {
            Ok(value) => value,
            Err(error) => panic!("{method} failed: {} ({})", error.message, error.code),
        }
    }

    /// The next message, keeping notifications and answering requests.
    fn next(&mut self, deadline: Instant) -> Option<Message> {
        let wait = deadline.saturating_duration_since(Instant::now());
        let message = self.connection().receiver.recv_timeout(wait).ok()?;
        match &message {
            Message::Request(request) => {
                self.requests.push(request.clone());
                let answer = Response::new_ok(request.id.clone(), Value::Null);
                let _ = self.connection().sender.send(answer.into());
            }
            Message::Notification(notification) => {
                if notification.method == "textDocument/publishDiagnostics" {
                    let uri = notification.params["uri"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned();
                    let diagnostics = notification.params["diagnostics"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    self.diagnostics.insert(uri.clone(), diagnostics);
                    self.published.push(uri);
                }
                if notification.method == "$/progress"
                    && notification.params["value"]["kind"] == "end"
                {
                    self.loads += 1;
                }
                self.notifications.push(notification.clone());
            }
            Message::Response(_) => {}
        }
        Some(message)
    }

    /// Waits until `loads` loads have ended: every file read and its
    /// problems published.
    pub(crate) fn wait_loads(&mut self, loads: usize) {
        let deadline = Instant::now() + WAIT;
        while self.loads < loads {
            assert!(
                self.next(deadline).is_some(),
                "the workspace did not load in {WAIT:?}"
            );
        }
    }

    /// Waits until the first load has ended.
    pub(crate) fn wait_loaded(&mut self) {
        self.wait_loads(1);
    }

    /// Waits for the next publication of diagnostics for file `name`, and
    /// gives them.
    pub(crate) fn next_publish(&mut self, name: &str) -> Vec<Value> {
        let uri = self.uri(name);
        let deadline = Instant::now() + WAIT;
        loop {
            match self.next(deadline) {
                Some(Message::Notification(n))
                    if n.method == "textDocument/publishDiagnostics" && n.params["uri"] == uri =>
                {
                    return n.params["diagnostics"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                }
                Some(_) => {}
                None => panic!("no diagnostics for {name} in {WAIT:?}"),
            }
        }
    }

    /// Lets the server handle everything sent so far: a request is answered
    /// only after the edits before it are read and their problems
    /// published.
    pub(crate) fn settle(&mut self) {
        let _ = self.request("workspace/symbol", json!({ "query": "\u{1}" }));
    }

    /// The diagnostics last published for file `name`, after
    /// [`Client::settle`].
    pub(crate) fn problems(&mut self, name: &str) -> Vec<Value> {
        self.settle();
        self.diagnostics
            .get(&self.uri(name))
            .cloned()
            .unwrap_or_default()
    }

    /// The codes of [`Client::problems`].
    pub(crate) fn codes(&mut self, name: &str) -> Vec<String> {
        self.problems(name)
            .iter()
            .map(|d| d["code"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    /// Opens file `name` with `text`.
    pub(crate) fn open_text(&self, name: &str, text: &str) {
        self.notify(
            "textDocument/didOpen",
            json!({
                "textDocument": {
                    "uri": self.uri(name),
                    "languageId": "markdown",
                    "version": 1,
                    "text": text,
                },
            }),
        );
    }

    /// Opens file `name` with its text on disk.
    pub(crate) fn open(&self, name: &str) {
        let text = std::fs::read_to_string(self.root().join(name)).expect("the file");
        self.open_text(name, &text);
    }

    /// Changes the open file `name` to version `version` by `changes`.
    pub(crate) fn change(&self, name: &str, version: i32, changes: Value) {
        let mut params = json!({
            "textDocument": { "uri": self.uri(name), "version": version },
        });
        params["contentChanges"] = changes;
        self.notify("textDocument/didChange", params);
    }

    /// A position in file `name` of the root.
    pub(crate) fn at(&self, name: &str, line: u32, character: u32) -> Value {
        json!({
            "textDocument": { "uri": self.uri(name) },
            "position": { "line": line, "character": character },
        })
    }

    /// Shuts the server down and checks it exits cleanly.
    pub(crate) fn shutdown(mut self) {
        let answer = self.request("shutdown", Value::Null);
        assert_eq!(answer, Value::Null);
        self.notify("exit", Value::Null);
        let result = self
            .server
            .take()
            .expect("running")
            .join()
            .expect("no panic");
        assert_eq!(result, Ok(()));
    }

    /// Says `exit` without `shutdown`, and gives the server's result.
    pub(crate) fn exit(mut self) -> Result<(), liminal_lsp::Error> {
        self.notify("exit", Value::Null);
        self.server
            .take()
            .expect("running")
            .join()
            .expect("no panic")
    }

    /// Closes the connection, and gives the server's result.
    pub(crate) fn disconnect(mut self) -> Result<(), liminal_lsp::Error> {
        self.connection = None;
        self.server
            .take()
            .expect("running")
            .join()
            .expect("no panic")
    }
}

/// Writes `bytes` to file `name` under `root`, making its directories.
pub(crate) fn write(root: &Path, name: &str, bytes: &[u8]) {
    let path = root.join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("the directory");
    }
    std::fs::write(path, bytes).expect("the file");
}

/// The text of `edit`'s changes to `uri` applied to `text`: a workspace
/// edit's `documentChanges` or `changes`, in UTF-8 positions.
pub(crate) fn apply(text: &str, edit: &Value, uri: &str) -> String {
    let mut edits: Vec<Value> = Vec::new();
    if let Some(changes) = edit["documentChanges"].as_array() {
        for change in changes {
            if change["textDocument"]["uri"] == uri {
                edits.extend(change["edits"].as_array().cloned().unwrap_or_default());
            }
        }
    }
    if let Some(changes) = edit["changes"][uri].as_array() {
        edits.extend(changes.iter().cloned());
    }
    let offset = |position: &Value| {
        let line = usize::try_from(position["line"].as_u64().expect("line")).expect("line");
        let column =
            usize::try_from(position["character"].as_u64().expect("character")).expect("character");
        let start: usize = text.split_inclusive('\n').take(line).map(str::len).sum();
        start + column
    };
    let mut spans: Vec<(usize, usize, String)> = edits
        .iter()
        .map(|edit| {
            (
                offset(&edit["range"]["start"]),
                offset(&edit["range"]["end"]),
                edit["newText"].as_str().expect("newText").to_owned(),
            )
        })
        .collect();
    spans.sort_by_key(|span| std::cmp::Reverse(span.0));
    let mut out = text.to_owned();
    for (start, end, new) in spans {
        out.replace_range(start..end, &new);
    }
    out
}

impl Drop for Client {
    fn drop(&mut self) {
        // A server not shut down stops when its connection closes.
        self.connection = None;
        if let Some(server) = self.server.take() {
            let _ = server.join();
        }
    }
}
