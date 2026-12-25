//! `workspace/executeCommand`: the preview, queries, and running code
//! blocks.

use serde_json::json;

use crate::harness::Client;

#[test]
fn a_query_finds_elements_across_the_workspace() {
    let mut client = Client::new(&[
        ("Liminal.toml", "[build]\nmarkdown = \"gfmx\"\n"),
        (
            "a.md",
            "# A\n\n## Fix login {.task status=open}\n\n- [ ] Write tests {#tests}\n",
        ),
        ("b.md", "# B {.task status=done}\n"),
    ]);
    client.wait_loaded();
    let found = client.request(
        "workspace/executeCommand",
        json!({ "command": "liminal.query", "arguments": [{ "query": "class:task attr.status=open" }] }),
    );
    assert_eq!(
        found,
        json!([{
            "uri": client.uri("a.md"),
            "range": { "start": { "line": 2, "character": 0 }, "end": { "line": 2, "character": 32 } },
            "kind": "heading",
            "id": "fix-login",
            "text": "Fix login",
            "classes": ["task"],
            "attributes": { "status": "open" },
        }])
    );
    let found = client.request(
        "workspace/executeCommand",
        json!({ "command": "liminal.query", "arguments": ["kind:task,heading sort:-path limit:2"] }),
    );
    let texts: Vec<&str> = found
        .as_array()
        .expect("matches")
        .iter()
        .filter_map(|found| found["text"].as_str())
        .collect();
    assert_eq!(texts, ["B", "A"]);
    let found = client.request(
        "workspace/executeCommand",
        json!({ "command": "liminal.query", "arguments": [{ "query": "kind:task attr.done=false" }] }),
    );
    assert_eq!(found[0]["attributes"], json!({ "done": "false" }));
    assert_eq!(found[0]["id"], "tests");
    // A query that does not parse is an error that says where and why.
    let error = client
        .try_request(
            "workspace/executeCommand",
            json!({ "command": "liminal.query", "arguments": [{ "query": "class:task kind:nope" }] }),
        )
        .expect_err("malformed");
    assert_eq!(error.code, -32602);
    assert_eq!(
        error.message,
        "the query does not parse at column 17: `nope` is not a kind; the kinds are heading, \
         task, list-item, paragraph, div, span, code, link, table or record"
    );
    let error = client
        .try_request(
            "workspace/executeCommand",
            json!({ "command": "liminal.query", "arguments": [] }),
        )
        .expect_err("no query");
    assert_eq!(error.code, -32602);
    client.shutdown();
}

#[test]
fn an_unknown_command_is_refused() {
    let mut client = Client::new(&[("a.md", "# A\n")]);
    let error = client
        .try_request(
            "workspace/executeCommand",
            json!({ "command": "liminal.nothing" }),
        )
        .expect_err("unknown");
    assert!(
        error.message.contains("liminal.preview"),
        "{}",
        error.message
    );
    let error = client
        .try_request(
            "workspace/executeCommand",
            json!({ "command": "liminal.run", "arguments": [] }),
        )
        .expect_err("no page");
    assert_eq!(error.code, -32602);
    client.shutdown();
}

#[cfg(unix)]
mod preview {
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    use liminal_scratch::ScratchDir;
    use serde_json::json;

    use crate::harness::{Client, capabilities, uri_of};

    /// A stand-in for `lim` that records its arguments and process id,
    /// says where it serves as `lim serve --message-format json` does, and
    /// waits to be killed.
    fn fake_lim(dir: &Path, says: &str) -> PathBuf {
        let script = dir.join("lim");
        let text = format!(
            "#!/bin/sh\n\
             printf '%s\\n' \"$@\" > '{dir}/args'\n\
             echo $$ >> '{dir}/pids'\n\
             echo '{says}' >&2\n\
             exec sleep 600\n",
            dir = dir.display()
        );
        std::fs::write(&script, text).expect("script");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("mode");
        script
    }

    fn alive(pid: &str) -> bool {
        std::process::Command::new("kill")
            .args(["-0", pid])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    #[test]
    fn preview_starts_lim_serve_once_and_stops_it_on_shutdown() {
        let bin = ScratchDir::new("lsp-fake-lim").expect("bin");
        let lim = fake_lim(
            bin.as_ref(),
            r#"{"type":"note","message":"serving /tmp/x at http://127.0.0.1:4321/ (Ctrl-C to stop)"}"#,
        );
        let mut client = Client::with_config(
            &[("a.md", "# A\n")],
            |root| json!({ "rootUri": uri_of(root), "capabilities": capabilities() }),
            lim,
        );
        let a = client.uri("a.md");
        let answer = client.request(
            "workspace/executeCommand",
            json!({ "command": "liminal.preview", "arguments": [a] }),
        );
        assert_eq!(answer["url"], "http://127.0.0.1:4321/");
        let again = client.request(
            "workspace/executeCommand",
            json!({ "command": "liminal.preview" }),
        );
        assert_eq!(again["url"], "http://127.0.0.1:4321/");
        let pids = std::fs::read_to_string(bin.join("pids")).expect("pids");
        let pids: Vec<&str> = pids.lines().collect();
        assert_eq!(pids.len(), 1, "started once");
        let args = std::fs::read_to_string(bin.join("args")).expect("args");
        let args: Vec<&str> = args.lines().collect();
        assert_eq!(args[0], "serve");
        assert_eq!(Path::new(args[1]), client.root());
        assert!(args.contains(&"--port") && args.contains(&"0"), "{args:?}");
        let out = PathBuf::from(args[args.iter().position(|a| *a == "--out").expect("--out") + 1]);
        let scratch = out.parent().expect("its directory").to_owned();
        assert!(scratch.is_dir());
        assert!(alive(pids[0]));
        client.shutdown();
        assert!(!alive(pids[0]), "lim serve is stopped");
        assert!(!scratch.exists(), "its directory is removed");
    }

    #[test]
    fn a_preview_that_fails_says_why() {
        let bin = ScratchDir::new("lsp-fake-lim").expect("bin");
        let script = bin.join("lim");
        std::fs::write(
            &script,
            "#!/bin/sh\necho '{\"type\":\"error\",\"message\":\"cannot listen\"}' >&2\nexit 1\n",
        )
        .expect("script");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("mode");
        let mut client = Client::with_config(
            &[("a.md", "# A\n")],
            |root| json!({ "rootUri": uri_of(root), "capabilities": capabilities() }),
            script.into_std_path_buf(),
        );
        let error = client
            .try_request(
                "workspace/executeCommand",
                json!({ "command": "liminal.preview" }),
            )
            .expect_err("failed");
        assert!(error.message.contains("cannot listen"), "{}", error.message);
        client.shutdown();
    }
}

#[cfg(unix)]
mod run {
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    use camino::Utf8Path;
    use liminal_scratch::ScratchDir;
    use liminal_workspace::run::{self, Language};
    use serde_json::json;

    use crate::harness::{Client, capabilities, uri_of};

    const PAGE: &str = "# A\n\n```sh run {#t}\necho hi\n```\n";

    /// Output kept for the block `t` of `PAGE`, written under `dir` as
    /// `lim run` would write it under a root.
    fn kept(dir: &Utf8Path) {
        let request = run::request("a.md", "t", Language::Sh, "echo hi\n");
        let receipts = json!({
            "version": 1,
            "receipts": [{
                "request": request.id,
                "status": "ok",
                "output": {
                    "file": "a.md", "block": "t", "language": "sh",
                    "stdout": "hi\n", "stderr": "", "exit": 0,
                },
                "runner": "test",
            }],
        });
        let path = run::receipt_path(dir, &request.id);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        std::fs::write(&path, receipts.to_string()).expect("receipt");
        let last = run::LastRun {
            file: "a.md".to_owned(),
            block: "t".to_owned(),
            request: request.id,
        };
        let path = run::last_run_path(dir, "a.md", "t");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        std::fs::write(&path, serde_json::to_vec(&last).expect("json")).expect("last run");
    }

    /// A stand-in for `lim` that records its arguments, then runs `then`.
    fn fake_lim(dir: &Path, then: &str) -> PathBuf {
        let script = dir.join("lim");
        let text = format!(
            "#!/bin/sh\n\
             printf '%s\\n' \"$@\" > '{dir}/args'\n\
             echo $$ >> '{dir}/pids'\n\
             {then}\n",
            dir = dir.display()
        );
        std::fs::write(&script, text).expect("script");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("mode");
        script
    }

    fn client(lim: PathBuf, files: &[(&str, &str)]) -> Client {
        let mut client = Client::with_config(
            files,
            |root| json!({ "rootUri": uri_of(root), "capabilities": capabilities() }),
            lim,
        );
        client.wait_loaded();
        client
    }

    fn hover(client: &mut Client) -> String {
        let at = client.at("a.md", 3, 1);
        let hover = client.request("textDocument/hover", at);
        hover["contents"]["value"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    fn lenses(client: &mut Client) -> Vec<String> {
        let uri = client.uri("a.md");
        let lenses = client.request(
            "textDocument/codeLens",
            json!({ "textDocument": { "uri": uri } }),
        );
        lenses
            .as_array()
            .expect("lenses")
            .iter()
            .map(|lens| {
                lens["command"]["title"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect()
    }

    #[test]
    fn run_starts_lim_run_and_shows_what_it_kept() {
        let bin = ScratchDir::new("lsp-fake-lim").expect("bin");
        kept(&bin.join("kept"));
        let lim = fake_lim(
            bin.as_ref(),
            &format!(
                "cp -R '{bin}/kept/.liminal' \"$4/\"\n\
                 echo '{{\"type\":\"note\",\"message\":\"ran 1 block\"}}' >&2"
            ),
        );
        let mut client = client(lim, &[("Liminal.toml", ""), ("a.md", PAGE)]);
        // The command it gives runs as written: it names the page.
        assert!(
            hover(&mut client).contains("Not run yet. Run it with `lim run a.md --block t`."),
            "{}",
            hover(&mut client)
        );
        assert_eq!(lenses(&mut client), ["Run: t"]);
        let uri = client.uri("a.md");
        let lens = client.request(
            "textDocument/codeLens",
            json!({ "textDocument": { "uri": uri } }),
        );
        let answer = client.request("workspace/executeCommand", lens[0]["command"].clone());
        assert_eq!(answer["status"], 0);
        assert_eq!(answer["messages"][0]["message"], "ran 1 block");
        let args = std::fs::read_to_string(bin.join("args")).expect("args");
        let args: Vec<&str> = args.lines().collect();
        assert_eq!(args[0], "run");
        assert_eq!(Path::new(args[1]), client.root().join("a.md"));
        assert_eq!(
            &args[2..4],
            ["--root", &client.root().display().to_string()]
        );
        assert_eq!(args[args.len() - 1], "--block=t");
        let shown = hover(&mut client);
        assert!(shown.contains("```text\nhi\n```"), "{shown}");
        assert_eq!(lenses(&mut client), ["Run again: t"]);
        assert_eq!(client.codes("a.md"), Vec::<String>::new());
        client.shutdown();
    }

    #[test]
    fn a_run_that_fails_says_why() {
        let bin = ScratchDir::new("lsp-fake-lim").expect("bin");
        let lim = fake_lim(
            bin.as_ref(),
            "echo '{\"type\":\"error\",\"message\":\"no block marked run is named \\\"x\\\"\"}' >&2\nexit 2",
        );
        let mut client = client(lim, &[("a.md", PAGE)]);
        let a = client.uri("a.md");
        let error = client
            .try_request(
                "workspace/executeCommand",
                json!({ "command": "liminal.run", "arguments": [{ "uri": a, "block": "x" }] }),
            )
            .expect_err("failed");
        assert!(
            error.message.contains("no block marked run"),
            "{}",
            error.message
        );
        // A page with changes not saved is not run: its output would be
        // of other code.
        client.open_text("a.md", "# A\n\n```sh run {#t}\necho other\n```\n");
        let error = client
            .try_request(
                "workspace/executeCommand",
                json!({ "command": "liminal.run", "arguments": [a] }),
            )
            .expect_err("unsaved");
        assert!(
            error.message.contains("save a.md first"),
            "{}",
            error.message
        );
        // Text without the final line ending the file has is the page on
        // disk: an editor may send it so and write the file with one, as
        // Neovim does with 'fixeol'.
        client.change(
            "a.md",
            2,
            json!([{ "text": PAGE.strip_suffix('\n').expect("a line ending") }]),
        );
        let error = client
            .try_request(
                "workspace/executeCommand",
                json!({ "command": "liminal.run", "arguments": [a] }),
            )
            .expect_err("the stand-in fails");
        assert!(
            error.message.contains("no block marked run"),
            "{}",
            error.message
        );
        client.shutdown();
    }

    #[test]
    fn a_run_going_on_is_killed_when_the_server_stops() {
        let bin = ScratchDir::new("lsp-fake-lim").expect("bin");
        let lim = fake_lim(bin.as_ref(), "exec sleep 600");
        let mut client = client(lim, &[("a.md", PAGE)]);
        let a = client.uri("a.md");
        client.send_request(
            "workspace/executeCommand",
            json!({ "command": "liminal.run", "arguments": [a] }),
        );
        // Other requests are answered while it runs.
        client.settle();
        let pids = bin.join("pids");
        let started = std::time::Instant::now();
        while !pids.exists() && started.elapsed().as_secs() < 30 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let pid = std::fs::read_to_string(&pids)
            .expect("pids")
            .trim()
            .to_owned();
        assert!(alive(&pid));
        client.shutdown();
        assert!(!alive(&pid), "lim run is stopped");
    }

    fn alive(pid: &str) -> bool {
        std::process::Command::new("kill")
            .args(["-0", pid])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    /// Opening, reading, hovering, changing and saving a page with blocks
    /// marked run, and listing its lenses, run none of them, and start no
    /// `lim`.
    #[test]
    fn nothing_but_the_run_command_runs_a_block() {
        let bin = ScratchDir::new("lsp-fake-lim").expect("bin");
        let marks = bin.join("marks");
        let lim = fake_lim(bin.as_ref(), &format!("touch '{marks}/lim'"));
        std::fs::create_dir_all(&marks).expect("marks");
        let page = format!(
            "# A\n\n```sh run {{#t}}\ntouch '{marks}/sh'\n```\n\n\
             ```python run\nopen('{marks}/python', 'w')\n```\n\n\
             ```c run\nint main(void) {{ return 0; }}\n```\n"
        );
        let mut client = client(
            lim,
            &[
                ("Liminal.toml", ""),
                ("a.md", &page),
                ("b.md", "[a](a.md)\n"),
            ],
        );
        client.open("a.md");
        let _ = hover(&mut client);
        let _ = lenses(&mut client);
        let uri = client.uri("a.md");
        client.change(
            "a.md",
            2,
            json!([{ "text": format!("{page}\n```sh run\ntouch '{marks}/new'\n```\n") }]),
        );
        client.notify(
            "textDocument/didSave",
            json!({ "textDocument": { "uri": uri } }),
        );
        std::fs::create_dir_all(client.root().join(".liminal/receipts")).expect("store");
        client.notify(
            "workspace/didChangeWatchedFiles",
            json!({ "changes": [{ "uri": uri_of(&client.root().join(".liminal/receipts")), "type": 1 }] }),
        );
        let _ = client.request(
            "workspace/executeCommand",
            json!({ "command": "liminal.query", "arguments": [".code"] }),
        );
        let _ = client.request(
            "textDocument/documentSymbol",
            json!({ "textDocument": { "uri": uri } }),
        );
        let codes = client.codes("a.md");
        assert!(codes.iter().any(|code| code == "L0601"), "{codes:?}");
        std::thread::sleep(std::time::Duration::from_millis(200));
        let made: Vec<String> = std::fs::read_dir(&marks)
            .expect("marks")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(made, Vec::<String>::new());
        assert!(!bin.join("args").exists());
        client.shutdown();
    }
}
