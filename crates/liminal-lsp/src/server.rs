//! The server: initialization, the loop that handles messages, text
//! synchronization, file events, loading and publishing problems.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use liminal_dialect::Registry;
use liminal_workspace::config::Config as Settings;
use liminal_workspace::{Changed, Encoding, FileAnalysis, LineIndex};
use lsp_server::{
    Connection, ErrorCode, Message, Notification, Request, RequestId, Response, ResponseError,
};
use lsp_types::{Location, Uri};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::state::{self, Discovered, Document, Finished, Folder, Progress};
use crate::transport::log;
use crate::{Config, Error, convert, diagnostics, preview};

/// How long after an edit problems are published, if no other edit comes.
const DEBOUNCE: Duration = Duration::from_millis(50);

/// The longest problems wait while edits keep coming.
const MAX_WAIT: Duration = Duration::from_millis(250);

/// The largest buffer analysed on the thread that answers requests, in
/// bytes: about 60 ms of work. A larger one is analysed on a thread of its
/// own, and requests are answered from its last analysis meanwhile.
const INLINE_ANALYSIS: usize = 256 << 10;

/// What the main loop waits for.
pub(crate) enum Event {
    /// A message from the client.
    Message(Message),
    /// The client's end of the connection closed.
    Disconnected,
    /// A folder's files were read.
    Loaded(Box<Finished>),
    /// A buffer was analysed on a thread of its own.
    Analyzed(Box<Analyzed>),
    /// How far a load is, for the progress `token`.
    Progress(String, Progress),
    /// A `lim run` the client asked for ended.
    Ran(Box<crate::run::RunDone>),
}

/// An analysis of an open buffer, made on a thread of its own.
pub(crate) struct Analyzed {
    /// The folder's index.
    folder: usize,
    /// The file's name.
    name: String,
    /// Which analysis it is: the buffer's ticket when it was started.
    ticket: u64,
    /// The buffer's version it was made from.
    version: i32,
    /// The folder's generation when it was started.
    generation: u64,
    /// The analysis, if a dialect read the buffer.
    analysis: Option<FileAnalysis>,
}

/// What the client can do, from its `initialize` request.
#[derive(Debug, Clone, Copy)]
#[allow(clippy::struct_excessive_bools)] // each is one capability
pub(crate) struct Caps {
    /// The position encoding agreed on.
    pub(crate) encoding: Encoding,
    /// Whether a workspace edit may have `documentChanges`.
    pub(crate) document_changes: bool,
    /// Whether a workspace edit may create files.
    pub(crate) create_files: bool,
    /// Whether a workspace edit may rename files.
    pub(crate) rename_files: bool,
    /// Whether the server may report progress.
    pub(crate) progress: bool,
    /// Whether the server may register file watchers.
    pub(crate) watch_files: bool,
    /// Whether document symbols may nest.
    pub(crate) hierarchical_symbols: bool,
}

impl Caps {
    fn of(params: &Value) -> Self {
        let get = |pointer: &str| params.pointer(pointer);
        let flag = |pointer: &str| get(pointer).and_then(Value::as_bool).unwrap_or(false);
        let strings = |pointer: &str| -> Vec<String> {
            get(pointer)
                .and_then(Value::as_array)
                .map_or_else(Vec::new, |items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
        };
        let encodings = strings("/capabilities/general/positionEncodings");
        let encoding = if encodings.iter().any(|e| e == "utf-8") {
            Encoding::Utf8
        } else {
            Encoding::Utf16
        };
        let operations = strings("/capabilities/workspace/workspaceEdit/resourceOperations");
        let document_changes = flag("/capabilities/workspace/workspaceEdit/documentChanges");
        Self {
            encoding,
            document_changes,
            create_files: document_changes && operations.iter().any(|o| o == "create"),
            rename_files: document_changes && operations.iter().any(|o| o == "rename"),
            progress: flag("/capabilities/window/workDoneProgress"),
            watch_files: flag("/capabilities/workspace/didChangeWatchedFiles/dynamicRegistration"),
            hierarchical_symbols: flag(
                "/capabilities/textDocument/documentSymbol/hierarchicalDocumentSymbolSupport",
            ),
        }
    }
}

/// The folders the client names at start: its workspace folders, or else
/// its root.
fn client_roots(params: &Value) -> Vec<PathBuf> {
    let from_uri = |uri: &str| {
        Uri::from_str(uri)
            .ok()
            .and_then(|uri| convert::uri_to_path(&uri))
    };
    if let Some(folders) = params.get("workspaceFolders").and_then(Value::as_array) {
        return folders
            .iter()
            .filter_map(|folder| folder.get("uri").and_then(Value::as_str))
            .filter_map(from_uri)
            .collect();
    }
    if let Some(root) = params
        .get("rootUri")
        .and_then(Value::as_str)
        .and_then(from_uri)
    {
        return vec![root];
    }
    params
        .get("rootPath")
        .and_then(Value::as_str)
        .map_or_else(Vec::new, |path| vec![PathBuf::from(path)])
}

/// The commands `workspace/executeCommand` knows.
pub(crate) const COMMANDS: [&str; 3] = ["liminal.preview", "liminal.query", "liminal.run"];

fn capabilities(caps: Caps) -> Value {
    let files = json!({ "filters": [{ "scheme": "file", "pattern": { "glob": "**/*" } }] });
    json!({
        "positionEncoding": convert::encoding_kind(caps.encoding),
        "textDocumentSync": {
            "openClose": true,
            "change": 2,
            "save": { "includeText": false },
        },
        "documentSymbolProvider": true,
        "workspaceSymbolProvider": true,
        "definitionProvider": true,
        "referencesProvider": true,
        "hoverProvider": true,
        "completionProvider": {
            "triggerCharacters": ["(", "#", "/", "^", "<", "[", ":"],
            "resolveProvider": false,
        },
        "renameProvider": { "prepareProvider": true },
        "codeActionProvider": { "codeActionKinds": ["quickfix"] },
        "documentLinkProvider": { "resolveProvider": false },
        "foldingRangeProvider": true,
        "selectionRangeProvider": true,
        "codeLensProvider": { "resolveProvider": false },
        "executeCommandProvider": { "commands": COMMANDS },
        "workspace": {
            "workspaceFolders": { "supported": true, "changeNotifications": true },
            "fileOperations": {
                "didCreate": files,
                "didRename": files,
                "didDelete": files,
                "willRename": files,
            },
        },
    })
}

/// A request's failure.
pub(crate) type Failure = ResponseError;

/// What a request handler gives.
pub(crate) type Answer = Result<Value, Failure>;

/// A failure with `code` and `message`.
pub(crate) fn failure(code: ErrorCode, message: impl Into<String>) -> Failure {
    ResponseError {
        code: code as i32,
        message: message.into(),
        data: None,
    }
}

/// The params of a request or notification as `T`.
pub(crate) fn params<T: DeserializeOwned>(value: Value) -> Result<T, Failure> {
    serde_json::from_value(value)
        .map_err(|error| failure(ErrorCode::InvalidParams, format!("invalid params: {error}")))
}

/// `value` as JSON.
pub(crate) fn to_json(value: impl serde::Serialize) -> Answer {
    serde_json::to_value(value)
        .map_err(|error| failure(ErrorCode::InternalError, error.to_string()))
}

/// A place in a file of a folder: the file and a byte offset in its text.
#[derive(Debug, Clone)]
pub(crate) struct Spot {
    /// The folder's index.
    pub(crate) folder: usize,
    /// The file's name.
    pub(crate) name: String,
    /// The byte offset.
    pub(crate) offset: usize,
}

/// The server's state.
pub(crate) struct Server {
    pub(crate) connection: Connection,
    pub(crate) events: mpsc::Sender<Event>,
    pub(crate) config: Config,
    pub(crate) caps: Caps,
    pub(crate) folders: Vec<Option<Folder>>,
    pub(crate) documents: BTreeMap<(usize, String), Document>,
    pub(crate) deadline: Option<Instant>,
    pub(crate) first_pending: Option<Instant>,
    pub(crate) next_id: i32,
    pub(crate) previews: preview::Previews,
    /// The runs of `lim run` the client asked for, going on.
    pub(crate) runs: crate::run::Runs,
    /// The dialects, made once and shared by every folder.
    pub(crate) registry: Arc<Registry>,
    /// The ticket of the last analysis started on a thread of its own.
    pub(crate) next_ticket: u64,
}

/// Runs the server on `connection`.
pub(crate) fn run(connection: Connection, config: &Config) -> Result<(), Error> {
    let (id, params) = initialize(&connection)?;
    let caps = Caps::of(&params);
    let result = json!({
        "capabilities": capabilities(caps),
        "serverInfo": { "name": "lim lsp", "version": env!("CARGO_PKG_VERSION") },
    });
    if connection
        .sender
        .send(Response::new_ok(id, result).into())
        .is_err()
    {
        return Err(Error("the client closed the connection".to_owned()));
    }
    let (events, receiver) = mpsc::channel();
    let incoming = connection.receiver.clone();
    let forward = events.clone();
    let forwarder = std::thread::Builder::new()
        .name("lim-lsp-in".to_owned())
        .spawn(move || {
            for message in incoming {
                if forward.send(Event::Message(message)).is_err() {
                    return;
                }
            }
            let _ = forward.send(Event::Disconnected);
        });
    if let Err(error) = forwarder {
        return Err(Error(format!("cannot start: {error}")));
    }
    let mut server = Server {
        connection,
        events,
        config: config.clone(),
        caps,
        folders: Vec::new(),
        documents: BTreeMap::new(),
        deadline: None,
        first_pending: None,
        next_id: 0,
        previews: preview::Previews::default(),
        runs: crate::run::Runs::default(),
        registry: Arc::new((config.dialects)()),
        next_ticket: 0,
    };
    let mut roots: Vec<Discovered> = Vec::new();
    for root in client_roots(&params) {
        let found = server.discover(&root);
        if !roots.iter().any(|known| known.root == found.root) {
            roots.push(found);
        }
    }
    for found in roots {
        server.add_folder(found.root, &found.config, false);
    }
    server.serve(&receiver)
}

/// Waits for the `initialize` request, refusing any other request before
/// it.
fn initialize(connection: &Connection) -> Result<(RequestId, Value), Error> {
    loop {
        let Ok(message) = connection.receiver.recv() else {
            return Err(Error(
                "the client closed the connection before initializing".to_owned(),
            ));
        };
        match message {
            Message::Request(request) if request.method == "initialize" => {
                return Ok((request.id, request.params));
            }
            Message::Request(request) => {
                let refused = Response::new_err(
                    request.id,
                    ErrorCode::ServerNotInitialized as i32,
                    "the server is not initialized yet".to_owned(),
                );
                let _ = connection.sender.send(refused.into());
            }
            Message::Notification(notification) if notification.method == "exit" => {
                return Err(Error(
                    "the client asked to exit before initializing".to_owned(),
                ));
            }
            _ => {}
        }
    }
}

/// The message of a caught panic.
fn panic_message(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic".to_owned())
}

impl Server {
    /// Handles events until the client says `exit`.
    fn serve(&mut self, events: &mpsc::Receiver<Event>) -> Result<(), Error> {
        let mut shut_down = false;
        loop {
            let event = match self.deadline {
                Some(deadline) => {
                    match events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                        Ok(event) => event,
                        Err(RecvTimeoutError::Timeout) => {
                            self.guarded("publishing problems", Self::flush);
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => Event::Disconnected,
                    }
                }
                None => events.recv().unwrap_or(Event::Disconnected),
            };
            match event {
                Event::Message(Message::Request(request)) => {
                    if shut_down {
                        self.respond(Response::new_err(
                            request.id,
                            ErrorCode::InvalidRequest as i32,
                            "the server is shutting down".to_owned(),
                        ));
                    } else if request.method == "shutdown" {
                        self.previews.stop_all();
                        self.runs.stop_all();
                        shut_down = true;
                        self.respond(Response::new_ok(request.id, Value::Null));
                    } else {
                        self.request(request);
                    }
                }
                Event::Message(Message::Notification(notification)) => {
                    if notification.method == "exit" {
                        self.previews.stop_all();
                        self.runs.stop_all();
                        return if shut_down {
                            Ok(())
                        } else {
                            Err(Error(
                                "the client asked to exit without shutting down".to_owned(),
                            ))
                        };
                    }
                    if !shut_down {
                        let method = notification.method.clone();
                        self.guarded(&method, |server| server.notification(notification));
                    }
                }
                Event::Message(Message::Response(_)) => {}
                Event::Loaded(loaded) => self.guarded("loading", |server| server.loaded(*loaded)),
                Event::Analyzed(analyzed) => {
                    self.guarded("analysing", |server| server.analyzed(*analyzed));
                }
                Event::Progress(token, progress) => self.report(&token, progress),
                Event::Ran(done) => self.guarded("running", |server| server.ran(*done)),
                Event::Disconnected => {
                    self.previews.stop_all();
                    self.runs.stop_all();
                    return Err(Error(
                        "the client closed the connection without exit".to_owned(),
                    ));
                }
            }
        }
    }

    /// Runs `f`, logging a panic instead of dying of it.
    fn guarded(&mut self, what: &str, f: impl FnOnce(&mut Self)) {
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| f(self))) {
            log(format_args!(
                "lim lsp: {what} failed: {}",
                panic_message(&*panic)
            ));
        }
    }

    pub(crate) fn send(&self, message: Message) {
        let _ = self.connection.sender.send(message);
    }

    pub(crate) fn respond(&self, response: Response) {
        self.send(response.into());
    }

    /// Sends the notification `method`.
    pub(crate) fn notify(&self, method: &str, params: Value) {
        self.send(Notification::new(method.to_owned(), params).into());
    }

    /// Sends the request `method` to the client; its answer is not waited
    /// for.
    pub(crate) fn ask(&mut self, method: &str, params: Value) {
        self.next_id += 1;
        let id = RequestId::from(format!("liminal-{}", self.next_id));
        self.send(Request::new(id, method.to_owned(), params).into());
    }

    /// The root for the folder `dir` and its settings (see
    /// [`state::discover`]), telling the user why a `Liminal.toml` found
    /// is not used.
    fn discover(&self, dir: &std::path::Path) -> Discovered {
        let found = state::discover(dir);
        if let Some(why) = &found.refused {
            self.show(2, why.clone());
        }
        found
    }

    /// Shows the user `message`: 1 an error, 2 a warning, 3 information.
    pub(crate) fn show(&self, kind: u8, message: impl Into<String>) {
        self.notify(
            "window/showMessage",
            json!({ "type": kind, "message": message.into() }),
        );
    }

    fn request(&mut self, request: Request) {
        // `liminal.run` is answered when the run ends.
        if request.method == "workspace/executeCommand"
            && request.params.get("command").and_then(Value::as_str) == Some("liminal.run")
        {
            self.flush();
            let id = request.id.clone();
            let started = catch_unwind(AssertUnwindSafe(|| {
                self.start_run(id.clone(), &request.params)
            }))
            .unwrap_or_else(|panic| {
                Err(failure(
                    ErrorCode::InternalError,
                    format!("liminal.run failed: {}", panic_message(&*panic)),
                ))
            });
            if let Err(error) = started {
                self.respond(Response {
                    id,
                    response_result: Err(error),
                });
            }
            return;
        }
        let id = request.id.clone();
        let method = request.method.clone();
        let answer = match catch_unwind(AssertUnwindSafe(|| self.answer(request))) {
            Ok(answer) => answer,
            Err(panic) => {
                let message = format!("{method} failed: {}", panic_message(&*panic));
                log(format_args!("lim lsp: {message}"));
                Err(failure(ErrorCode::InternalError, message))
            }
        };
        self.respond(Response {
            id,
            response_result: answer,
        });
    }

    fn answer(&mut self, request: Request) -> Answer {
        // Requests see every edit made before them.
        self.flush();
        let value = request.params;
        match request.method.as_str() {
            "textDocument/documentSymbol" => self.document_symbols(params(value)?),
            "workspace/symbol" => self.workspace_symbols(&params(value)?),
            "textDocument/definition" => self.definition(&params(value)?),
            "textDocument/references" => self.references(&params(value)?),
            "textDocument/hover" => self.hover(&params(value)?),
            "textDocument/completion" => self.completion(&params(value)?),
            "textDocument/prepareRename" => self.prepare_rename(&params(value)?),
            "textDocument/rename" => self.rename(&params(value)?),
            "workspace/willRenameFiles" => self.will_rename_files(&params(value)?),
            "textDocument/codeAction" => self.code_actions(&params(value)?),
            "textDocument/documentLink" => self.document_links(&params(value)?),
            "textDocument/foldingRange" => self.folding_ranges(&params(value)?),
            "textDocument/selectionRange" => self.selection_ranges(&params(value)?),
            "textDocument/codeLens" => Ok(self.code_lenses(&params(value)?)),
            "workspace/executeCommand" => self.execute_command(&params(value)?),
            method => Err(failure(
                ErrorCode::MethodNotFound,
                format!("lim lsp does not answer {method}"),
            )),
        }
    }

    fn notification(&mut self, notification: Notification) {
        let value = notification.params;
        let result = match notification.method.as_str() {
            "initialized" => {
                self.initialized();
                Ok(())
            }
            "textDocument/didOpen" => params(value).map(|p| self.did_open(p)),
            "textDocument/didChange" => params(value).map(|p| self.did_change(p)),
            "textDocument/didClose" => params(value).map(|p| self.did_close(&p)),
            "textDocument/didSave" => params(value).map(|p| self.did_save(&p)),
            "workspace/didChangeWatchedFiles" => params(value).map(|p| self.did_change_watched(&p)),
            "workspace/didCreateFiles" => params(value).map(|p| self.did_create_files(&p)),
            "workspace/didDeleteFiles" => params(value).map(|p| self.did_delete_files(&p)),
            "workspace/didRenameFiles" => params(value).map(|p| self.did_rename_files(&p)),
            "workspace/didChangeWorkspaceFolders" => {
                params(value).map(|p| self.did_change_folders(&p))
            }
            _ => Ok(()),
        };
        if let Err(error) = result {
            log(format_args!(
                "lim lsp: {}: {}",
                notification.method, error.message
            ));
        }
    }

    /// Once the client is ready: watch files changed outside the editor.
    fn initialized(&mut self) {
        if self.caps.watch_files {
            self.ask(
                "client/registerCapability",
                json!({
                    "registrations": [{
                        "id": "liminal-watched-files",
                        "method": "workspace/didChangeWatchedFiles",
                        "registerOptions": { "watchers": [{ "globPattern": "**/*" }] },
                    }],
                }),
            );
        }
    }

    // ---- folders and loading ----

    /// Adds a folder for `root` with the settings `config` and starts
    /// reading its files.
    fn add_folder(&mut self, root: PathBuf, config: &Settings, shallow: bool) -> usize {
        let folder = Folder::new(root, config, &self.registry, shallow);
        self.folders.push(Some(folder));
        let index = self.folders.len() - 1;
        self.tell_language_problems(index);
        self.start_load(index);
        index
    }

    /// Reads the folder `index` again with the languages its settings
    /// define as their grammar files now are: after one is saved.
    fn reload_languages(&mut self, index: usize) {
        let base = Arc::clone(&self.registry);
        let Some(folder) = self.folders.get_mut(index).and_then(Option::as_mut) else {
            return;
        };
        let config = folder.loaded.config().clone();
        let (registry, problems) = state::languages_of(&folder.root, &config, &base);
        folder.registry = registry;
        folder.language_problems = problems;
        folder.loaded = state::unread(&folder.root, &config, &folder.registry, folder.shallow);
        folder.dirty.clear();
        self.tell_language_problems(index);
        self.start_load(index);
    }

    /// Tells the user why a language the folder `index` defines is not
    /// read. A grammar's own problems are its file's diagnostics.
    fn tell_language_problems(&self, index: usize) {
        let Some(folder) = self.folder(index) else {
            return;
        };
        for problem in &folder.language_problems {
            self.show(2, problem.clone());
        }
    }

    fn did_save(&mut self, params: &lsp_types::DidSaveTextDocumentParams) {
        let Some((index, name)) = self.locate(&params.text_document.uri) else {
            return;
        };
        if self
            .folder(index)
            .is_some_and(|folder| folder.languages.contains(&name))
        {
            self.reload_languages(index);
        }
    }

    fn start_load(&mut self, index: usize) {
        let Some(folder) = self.folders.get_mut(index).and_then(Option::as_mut) else {
            return;
        };
        folder.loading = true;
        folder.generation += 1;
        let generation = folder.generation;
        let root = folder.root.clone();
        let shallow = folder.shallow;
        let config = folder.loaded.config().clone();
        let registry = Arc::clone(&folder.registry);
        let token = self
            .caps
            .progress
            .then(|| format!("liminal/load/{index}/{generation}"));
        if let Some(token) = &token {
            self.ask("window/workDoneProgress/create", json!({ "token": token }));
            self.notify(
                "$/progress",
                json!({
                    "token": token,
                    "value": {
                        "kind": "begin",
                        "title": "Reading documents",
                        "message": root.display().to_string(),
                        "percentage": 0,
                        "cancellable": false,
                    },
                }),
            );
        }
        let events = self.events.clone();
        let spawned = std::thread::Builder::new()
            .name("lim-lsp-load".to_owned())
            .spawn(move || {
                let report = |progress: Progress| {
                    if let Some(token) = &token {
                        let _ = events.send(Event::Progress(token.clone(), progress));
                    }
                };
                let loaded = catch_unwind(AssertUnwindSafe(|| {
                    state::load(&root, &config, &registry, shallow, &report)
                }))
                .unwrap_or_else(|panic| Err(panic_message(&*panic)));
                let _ = events.send(Event::Loaded(Box::new(Finished {
                    folder: index,
                    generation,
                    loaded,
                })));
            });
        if let Err(error) = spawned {
            log(format_args!("lim lsp: cannot start reading: {error}"));
            if let Some(folder) = self.folders.get_mut(index).and_then(Option::as_mut) {
                folder.loading = false;
            }
        }
    }

    /// Sends how far a load is.
    fn report(&self, token: &str, progress: Progress) {
        let percentage = (progress.done * 100)
            .checked_div(progress.total)
            .unwrap_or(100)
            .min(100);
        let value = json!({
            "kind": "report",
            "message": format!("{} of {} documents", progress.done, progress.total),
            "percentage": percentage,
        });
        self.notify("$/progress", json!({ "token": token, "value": value }));
    }

    /// Ends the progress of load `generation` of folder `index`.
    fn end_progress(&self, index: usize, generation: u64) {
        if self.caps.progress {
            let token = format!("liminal/load/{index}/{generation}");
            self.notify(
                "$/progress",
                json!({ "token": token, "value": { "kind": "end" } }),
            );
        }
    }

    /// A folder's files were read: open buffers stand in for theirs, files
    /// changed meanwhile are read again, and every problem is published.
    fn loaded(&mut self, finished: Finished) {
        let index = finished.folder;
        let open: BTreeSet<String> = self
            .documents
            .keys()
            .filter(|(folder, _)| *folder == index)
            .map(|(_, name)| name.clone())
            .collect();
        let Some(folder) = self.folders.get_mut(index).and_then(Option::as_mut) else {
            return;
        };
        if folder.generation != finished.generation {
            self.end_progress(index, finished.generation);
            return;
        }
        match finished.loaded {
            Ok(loaded) => folder.loaded = loaded,
            Err(why) => log(format_args!(
                "lim lsp: reading {} failed: {why}",
                folder.root.display()
            )),
        }
        folder.loading = false;
        let dirty = std::mem::take(&mut folder.dirty);
        if !dirty.is_empty()
            && let Err(why) = folder.sync(&dirty, &|name| open.contains(name))
        {
            log(format_args!("lim lsp: {why}"));
        }
        let truncated = folder.loaded.truncated();
        let root = folder.root.display().to_string();
        // Open buffers stand in for the files read.
        for ((folder, _), document) in &mut self.documents {
            if *folder == index {
                document.pending = true;
            }
        }
        if truncated {
            self.show(
                2,
                format!(
                    "Liminal read only the first {} files under {root}",
                    state::MAX_FILES
                ),
            );
        }
        self.flush();
        self.publish_all(index);
        // The end says every problem is published.
        self.end_progress(index, finished.generation);
    }

    /// Publishes the problems of every file of folder `index` that has
    /// any, or had.
    fn publish_all(&mut self, index: usize) {
        let Some(folder) = self.folder(index) else {
            return;
        };
        let mut names: BTreeSet<String> = folder
            .loaded
            .workspace
            .files()
            .map(|file| file.name.clone())
            .collect();
        names.extend(folder.loaded.problem_files().map(str::to_owned));
        names.extend(folder.published.keys().cloned());
        for name in names {
            self.publish(index, &name);
        }
    }

    /// Publishes the problems of the files `changed` names.
    pub(crate) fn publish_changed(
        &mut self,
        index: usize,
        changed: &Changed,
        more: &BTreeSet<String>,
    ) {
        let names: BTreeSet<String> = changed
            .problems_changed
            .iter()
            .chain(&changed.files)
            .chain(&changed.removed)
            .chain(more)
            .cloned()
            .collect();
        for name in names {
            self.publish(index, &name);
        }
    }

    /// Publishes the problems of file `name`, if they are not the ones
    /// last published.
    fn publish(&mut self, index: usize, name: &str) {
        let encoding = self.caps.encoding;
        let uri = self.uri(index, name);
        let version = self
            .documents
            .get(&(index, name.to_owned()))
            .map(|document| document.version);
        let Some(folder) = self.folders.get_mut(index).and_then(Option::as_mut) else {
            return;
        };
        if folder.loading {
            return;
        }
        let lines = folder.loaded.workspace.file(name).map(|file| &file.lines);
        let diagnostics: Vec<_> = state::problems(folder, name)
            .iter()
            .map(|problem| diagnostics::diagnostic(problem, lines, encoding))
            .collect();
        let same = match folder.published.get(name) {
            Some(published) => *published == diagnostics,
            None => diagnostics.is_empty(),
        };
        if same {
            return;
        }
        if diagnostics.is_empty() {
            folder.published.remove(name);
        } else {
            folder
                .published
                .insert(name.to_owned(), diagnostics.clone());
        }
        let Some(uri) = uri else {
            return;
        };
        let mut params = json!({ "uri": uri, "diagnostics": diagnostics });
        if let Some(version) = version {
            params["version"] = json!(version);
        }
        self.notify("textDocument/publishDiagnostics", params);
    }

    // ---- where things are ----

    /// The folder `index`, if it is still a folder.
    pub(crate) fn folder(&self, index: usize) -> Option<&Folder> {
        self.folders.get(index).and_then(Option::as_ref)
    }

    /// The folder and name of the file `uri` names, the deepest folder
    /// first.
    pub(crate) fn locate(&self, uri: &Uri) -> Option<(usize, String)> {
        let path = convert::uri_to_path(uri)?;
        self.folders
            .iter()
            .enumerate()
            .filter_map(|(index, folder)| {
                let folder = folder.as_ref()?;
                let name = folder.name_of(&path)?;
                Some((folder.root.components().count(), index, name))
            })
            .max_by_key(|(depth, ..)| *depth)
            .map(|(_, index, name)| (index, name))
    }

    /// As [`Server::locate`], adding a folder for a file under none: the
    /// nearest directory above it with a `Liminal.toml`, or else the file's
    /// own directory, read without its subdirectories.
    fn locate_or_add(&mut self, uri: &Uri) -> Option<(usize, String)> {
        if let Some(found) = self.locate(uri) {
            return Some(found);
        }
        let path = convert::uri_to_path(uri)?;
        let dir = path.parent()?.to_owned();
        let found = self.discover(&dir);
        if found.marked() {
            self.add_folder(found.root, &found.config, false);
        } else {
            self.add_folder(dir, &found.config, true);
        }
        self.locate(uri)
    }

    /// The URI of file `name` of folder `index`: the client's own for an
    /// open buffer.
    pub(crate) fn uri(&self, index: usize, name: &str) -> Option<Uri> {
        if let Some(document) = self.documents.get(&(index, name.to_owned())) {
            return Some(document.uri.clone());
        }
        self.folder(index)?.uri_of(name)
    }

    /// The file a request is about and the byte offset of its position.
    pub(crate) fn spot(&self, uri: &Uri, position: lsp_types::Position) -> Option<Spot> {
        let (folder, name) = self.locate(uri)?;
        let file = self.folder(folder)?.loaded.workspace.file(&name)?;
        let offset = convert::offset(&file.lines, position, self.caps.encoding);
        Some(Spot {
            folder,
            name,
            offset,
        })
    }

    /// The analysis of the file at `spot`.
    pub(crate) fn file(&self, folder: usize, name: &str) -> Option<&FileAnalysis> {
        self.folder(folder)?.loaded.workspace.file(name)
    }

    /// The range of bytes `range` of file `name`, or the start of the file
    /// if it is not a page.
    pub(crate) fn range(
        &self,
        folder: usize,
        name: &str,
        range: &Range<usize>,
    ) -> lsp_types::Range {
        match self.file(folder, name) {
            Some(file) => convert::range(&file.lines, range, self.caps.encoding),
            None => convert::start(),
        }
    }

    /// The location of bytes `range` of file `name`.
    pub(crate) fn location(
        &self,
        folder: usize,
        name: &str,
        range: &Range<usize>,
    ) -> Option<Location> {
        Some(Location::new(
            self.uri(folder, name)?,
            self.range(folder, name, range),
        ))
    }

    // ---- text synchronization ----

    /// Publishes problems after `delay`, or sooner if edits have waited
    /// long.
    fn schedule(&mut self, delay: Duration) {
        let now = Instant::now();
        let first = *self.first_pending.get_or_insert(now);
        self.deadline = Some((now + delay).min(first + MAX_WAIT));
    }

    /// Reads every buffer edited since the workspace last read it and
    /// publishes the problems that changed. A large buffer is analysed on
    /// a thread of its own (see [`Server::analyzed`]).
    pub(crate) fn flush(&mut self) {
        self.deadline = None;
        self.first_pending = None;
        let mut changed: BTreeMap<usize, Changed> = BTreeMap::new();
        let mut elsewhere = Vec::new();
        for ((index, name), document) in &mut self.documents {
            // One being analysed is analysed again once that is done.
            if !document.pending || document.analysing.is_some() {
                continue;
            }
            let Some(folder) = self.folders.get_mut(*index).and_then(Option::as_mut) else {
                continue;
            };
            document.pending = false;
            let workspace = &mut folder.loaded.workspace;
            let mut more = Changed::default();
            more.files.insert(name.clone());
            let same = workspace
                .file(name)
                .is_some_and(|file| *file.text == *document.text);
            if !same {
                if document.text.len() > INLINE_ANALYSIS {
                    elsewhere.push((*index, name.clone()));
                    continue;
                }
                more.merge(workspace.update(name, Arc::from(document.text.as_str())));
            }
            changed.entry(*index).or_default().merge(more);
        }
        for (index, name) in elsewhere {
            self.analyse_elsewhere(index, name);
        }
        for (index, changed) in changed {
            self.publish_changed(index, &changed, &BTreeSet::new());
        }
    }

    /// Starts analysing the buffer `name` of folder `index` on a thread of
    /// its own.
    fn analyse_elsewhere(&mut self, index: usize, name: String) {
        let Some(folder) = self.folders.get(index).and_then(Option::as_ref) else {
            return;
        };
        let analyzer = folder.loaded.workspace.analyzer();
        let generation = folder.generation;
        let Some(document) = self.documents.get_mut(&(index, name.clone())) else {
            return;
        };
        self.next_ticket += 1;
        let ticket = self.next_ticket;
        document.analysing = Some(ticket);
        let version = document.version;
        let text: Arc<str> = Arc::from(document.text.as_str());
        let events = self.events.clone();
        let spawned = std::thread::Builder::new()
            .name("lim-lsp-analyse".to_owned())
            .spawn(move || {
                let analysis = catch_unwind(AssertUnwindSafe(|| analyzer.analyze(&name, text)))
                    .unwrap_or_else(|panic| {
                        log(format_args!(
                            "lim lsp: analysing {name} failed: {}",
                            panic_message(&*panic)
                        ));
                        None
                    });
                let _ = events.send(Event::Analyzed(Box::new(Analyzed {
                    folder: index,
                    name,
                    ticket,
                    version,
                    generation,
                    analysis,
                })));
            });
        if let Err(error) = spawned {
            log(format_args!("lim lsp: cannot start analysing: {error}"));
            document.analysing = None;
        }
    }

    /// An analysis made on a thread of its own is put in, if it is of the
    /// buffer's text as it is now; else it is dropped, and the buffer is
    /// analysed again.
    fn analyzed(&mut self, done: Analyzed) {
        let key = (done.folder, done.name);
        let Some(document) = self.documents.get_mut(&key) else {
            return;
        };
        if document.analysing != Some(done.ticket) {
            return;
        }
        document.analysing = None;
        let Some(folder) = self.folders.get_mut(key.0).and_then(Option::as_mut) else {
            return;
        };
        let current = document.version == done.version
            && !document.pending
            && folder.generation == done.generation;
        if !current {
            document.pending = true;
            self.schedule(Duration::ZERO);
            return;
        }
        let mut changed = match done.analysis {
            Some(analysis) => folder.loaded.workspace.insert(analysis),
            None => Changed::default(),
        };
        changed.files.insert(key.1);
        self.publish_changed(key.0, &changed, &BTreeSet::new());
    }

    fn did_open(&mut self, params: lsp_types::DidOpenTextDocumentParams) {
        let document = params.text_document;
        let Some(key) = self.locate_or_add(&document.uri) else {
            return;
        };
        self.documents.insert(
            key,
            Document {
                uri: document.uri,
                version: document.version,
                text: document.text,
                pending: true,
                analysing: None,
            },
        );
        self.schedule(Duration::ZERO);
    }

    fn did_change(&mut self, params: lsp_types::DidChangeTextDocumentParams) {
        let encoding = self.caps.encoding;
        let Some(key) = self.locate(&params.text_document.uri) else {
            return;
        };
        let Some(document) = self.documents.get_mut(&key) else {
            return;
        };
        for change in params.content_changes {
            match change.range {
                None => document.text = change.text,
                Some(range) => {
                    let lines = LineIndex::new(&document.text);
                    let bytes = convert::byte_range(&lines, range, encoding);
                    document.text.replace_range(bytes, &change.text);
                }
            }
        }
        document.version = params.text_document.version;
        document.pending = true;
        self.schedule(DEBOUNCE);
    }

    fn did_close(&mut self, params: &lsp_types::DidCloseTextDocumentParams) {
        let Some(key) = self.locate(&params.text_document.uri) else {
            return;
        };
        if self.documents.remove(&key).is_none() {
            return;
        }
        // The file on disk stands for it again, if there is one.
        self.sync(key.0, &[key.1]);
    }

    /// Reads the files `names` of folder `index` again from disk, unless
    /// they are open, and publishes what changed. While the folder loads,
    /// they are read once it is loaded.
    pub(crate) fn sync(&mut self, index: usize, names: &[String]) {
        let open: BTreeSet<String> = self
            .documents
            .keys()
            .filter(|(folder, _)| *folder == index)
            .map(|(_, name)| name.clone())
            .collect();
        let Some(folder) = self.folders.get_mut(index).and_then(Option::as_mut) else {
            return;
        };
        // A grammar a language is read with changed on disk.
        let grammar_changed = names
            .iter()
            .any(|name| folder.languages.contains(name) && !open.contains(name));
        if grammar_changed {
            self.reload_languages(index);
            return;
        }

        if folder.loading {
            folder.dirty.extend(names.iter().cloned());
            return;
        }
        // The output `lim run` keeps changed: what pages show and their
        // problems change, so an analysis made before is of no use.
        if names
            .iter()
            .any(|name| name == ".liminal" || name.starts_with(".liminal/"))
        {
            folder.generation += 1;
        }
        let names: BTreeSet<String> = names.iter().cloned().collect();
        match folder.sync(&names, &|name| open.contains(name)) {
            // A file gone from the workspace, or no longer a page, may
            // have problems no more.
            Ok(changed) => self.publish_changed(index, &changed, &names),
            Err(why) => log(format_args!("lim lsp: {why}")),
        }
    }

    /// Syncs the files `uris` name, by folder.
    fn sync_uris<'a>(&mut self, uris: impl IntoIterator<Item = &'a Uri>) {
        let mut by_folder: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for uri in uris {
            if let Some((index, name)) = self.locate(uri) {
                by_folder.entry(index).or_default().push(name);
            }
        }
        for (index, names) in by_folder {
            self.sync(index, &names);
        }
    }

    fn did_change_watched(&mut self, params: &lsp_types::DidChangeWatchedFilesParams) {
        self.sync_uris(params.changes.iter().map(|change| &change.uri));
    }

    fn did_create_files(&mut self, params: &lsp_types::CreateFilesParams) {
        let uris: Vec<Uri> = params
            .files
            .iter()
            .filter_map(|file| Uri::from_str(&file.uri).ok())
            .collect();
        self.sync_uris(&uris);
    }

    fn did_delete_files(&mut self, params: &lsp_types::DeleteFilesParams) {
        let uris: Vec<Uri> = params
            .files
            .iter()
            .filter_map(|file| Uri::from_str(&file.uri).ok())
            .collect();
        self.sync_uris(&uris);
    }

    fn did_rename_files(&mut self, params: &lsp_types::RenameFilesParams) {
        let mut uris = Vec::new();
        for file in &params.files {
            let (Ok(old), Ok(new)) = (Uri::from_str(&file.old_uri), Uri::from_str(&file.new_uri))
            else {
                continue;
            };
            // Buffers open under the old name are open under the new one.
            if let (Some((old_folder, old_name)), Some((new_folder, new_name))) =
                (self.locate(&old), self.locate(&new))
            {
                let moved: Vec<(usize, String)> = self
                    .documents
                    .keys()
                    .filter(|(folder, name)| {
                        *folder == old_folder
                            && (*name == old_name || name.starts_with(&format!("{old_name}/")))
                    })
                    .cloned()
                    .collect();
                for key in moved {
                    let Some(mut document) = self.documents.remove(&key) else {
                        continue;
                    };
                    let name = format!("{new_name}{}", &key.1[old_name.len()..]);
                    if let Some(uri) = self.folder(new_folder).and_then(|f| f.uri_of(&name)) {
                        document.uri = uri;
                    }
                    document.pending = true;
                    document.analysing = None;
                    self.documents.insert((new_folder, name), document);
                }
            }
            uris.push(old);
            uris.push(new);
        }
        self.sync_uris(&uris);
        self.flush();
    }

    fn did_change_folders(&mut self, params: &lsp_types::DidChangeWorkspaceFoldersParams) {
        for removed in &params.event.removed {
            let Some(path) = convert::uri_to_path(&removed.uri) else {
                continue;
            };
            let root = state::discover(&path).root;
            let Some(index) = self
                .folders
                .iter()
                .position(|folder| folder.as_ref().is_some_and(|f| f.root == root))
            else {
                continue;
            };
            let Some(folder) = self.folders[index].take() else {
                continue;
            };
            for name in folder.published.keys() {
                if let Some(uri) = self.uri(index, name).or_else(|| folder.uri_of(name)) {
                    self.notify(
                        "textDocument/publishDiagnostics",
                        json!({ "uri": uri, "diagnostics": [] }),
                    );
                }
            }
            // Buffers of the folder find another.
            let orphans: Vec<(usize, String)> = self
                .documents
                .keys()
                .filter(|(folder, _)| *folder == index)
                .cloned()
                .collect();
            for key in orphans {
                if let Some(mut document) = self.documents.remove(&key)
                    && let Some(key) = self.locate_or_add(&document.uri)
                {
                    document.pending = true;
                    document.analysing = None;
                    self.documents.insert(key, document);
                }
            }
        }
        for added in &params.event.added {
            let Some(path) = convert::uri_to_path(&added.uri) else {
                continue;
            };
            let found = self.discover(&path);
            if !self
                .folders
                .iter()
                .any(|folder| folder.as_ref().is_some_and(|f| f.root == found.root))
            {
                self.add_folder(found.root, &found.config, false);
            }
        }
        if self.documents.values().any(|document| document.pending) {
            self.schedule(Duration::ZERO);
        }
    }
}
