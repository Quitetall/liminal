//! `workspace/executeCommand`: the preview, and the commands to come.

use serde_json::json;

use crate::harness::Client;

#[test]
fn query_and_run_are_not_available_yet() {
    let mut client = Client::new(&[("a.md", "# A\n")]);
    for command in ["liminal.query", "liminal.run"] {
        let error = client
            .try_request(
                "workspace/executeCommand",
                json!({ "command": command, "arguments": [] }),
            )
            .expect_err(command);
        assert_eq!(error.code, -32803);
        assert!(
            error.message.contains("not available yet"),
            "{}",
            error.message
        );
    }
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
