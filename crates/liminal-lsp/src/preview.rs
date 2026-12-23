//! `liminal.preview`: `lim serve` for a workspace root, as a child process,
//! and the address it serves at.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// How long `lim serve` has to say where it serves.
const START: Duration = Duration::from_secs(30);

/// A running `lim serve`.
#[derive(Debug)]
struct Preview {
    child: Child,
    url: String,
    /// The directory made for its site, removed when it stops.
    scratch: PathBuf,
}

impl Drop for Preview {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.scratch);
    }
}

/// The running previews, by root.
#[derive(Debug, Default)]
pub(crate) struct Previews {
    running: BTreeMap<PathBuf, Preview>,
}

/// The address in a line `lim serve` writes on standard error, in either
/// message format: `serving DIR at http://127.0.0.1:8000/ (Ctrl-C to stop)`.
fn address(line: &str) -> Option<String> {
    let message = match serde_json::from_str::<serde_json::Value>(line) {
        Ok(value) => value.get("message")?.as_str()?.to_owned(),
        Err(_) => line.to_owned(),
    };
    if !message.starts_with("serving ") {
        return None;
    }
    let at = message.rfind(" at http")?;
    let url = message[at + 4..].split_whitespace().next()?;
    Some(url.to_owned())
}

/// Why a line says `lim serve` stopped, if it does.
fn failure(line: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    (value.get("type")?.as_str()? == "error")
        .then(|| value.get("message")?.as_str().map(str::to_owned))
        .flatten()
}

impl Previews {
    /// The address of `lim serve` (the executable `lim`) for `root`:
    /// the one running, or a new one on a free port.
    pub(crate) fn start(&mut self, lim: &Path, root: &Path) -> Result<String, String> {
        if let Some(preview) = self.running.get_mut(root) {
            if matches!(preview.child.try_wait(), Ok(None)) {
                return Ok(preview.url.clone());
            }
            self.running.remove(root);
        }
        // A directory of its own, that no one else can have made first.
        let scratch = liminal_scratch::private_dir(&std::env::temp_dir(), "liminal-preview-")
            .map_err(|error| format!("cannot make a directory for the preview: {error}"))?;
        let spawned = Command::new(lim)
            .arg("serve")
            .arg(root)
            .args(["--port", "0", "--message-format", "json", "--out"])
            .arg(scratch.join("site"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match spawned {
            Ok(child) => child,
            Err(error) => {
                let _ = fs::remove_dir_all(&scratch);
                return Err(format!("cannot run {} serve: {error}", lim.display()));
            }
        };
        let (found, wait) = mpsc::channel();
        if let Some(stderr) = child.stderr.take() {
            // Read on until it stops, so its writes never block.
            let _ = std::thread::Builder::new()
                .name("lim-lsp-preview".to_owned())
                .spawn(move || {
                    for line in BufReader::new(stderr).lines() {
                        let Ok(line) = line else {
                            return;
                        };
                        if let Some(url) = address(&line) {
                            let _ = found.send(Ok(url));
                        } else if let Some(why) = failure(&line) {
                            let _ = found.send(Err(why));
                        }
                    }
                });
        }
        let preview = Preview {
            child,
            url: String::new(),
            scratch,
        };
        match wait.recv_timeout(START) {
            Ok(Ok(url)) => {
                let mut preview = preview;
                preview.url.clone_from(&url);
                self.running.insert(root.to_owned(), preview);
                Ok(url)
            }
            Ok(Err(why)) => Err(format!("lim serve stopped: {why}")),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err("lim serve stopped before it served the site".to_owned())
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                Err("lim serve did not start serving in time".to_owned())
            }
        }
    }

    /// Stops every preview.
    pub(crate) fn stop_all(&mut self) {
        self.running.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_is_read_in_both_formats() {
        let human = "serving /tmp/x at http://127.0.0.1:8001/ (Ctrl-C to stop)";
        assert_eq!(address(human).as_deref(), Some("http://127.0.0.1:8001/"));
        let json = serde_json::json!({ "type": "note", "message": human }).to_string();
        assert_eq!(address(&json).as_deref(), Some("http://127.0.0.1:8001/"));
        assert_eq!(address("built /tmp/x (3 pages)"), None);
        let error = r#"{"type":"error","message":"cannot listen"}"#;
        assert_eq!(failure(error).as_deref(), Some("cannot listen"));
    }
}
