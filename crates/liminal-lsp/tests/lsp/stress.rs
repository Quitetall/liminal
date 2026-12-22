//! The hard cases: rapid edits, a 5 MB file, a file that is not UTF-8, a
//! file deleted while open, requests while the workspace loads; and the
//! latency of an edit in a workspace of 1,000 files.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::harness::{Client, NONE, write};

#[test]
fn rapid_edits_are_read_in_order_and_published_in_few_batches() {
    let mut client = Client::new(&[("a.md", "# A\n\n\n"), ("bee.md", "# Bee\n")]);
    client.wait_loaded();
    client.open_text("a.md", "# A\n\n\n");
    client.settle();
    let before = client.published.len();
    // Type `[x](bee.md)` one character at a time, then 100 characters more.
    let typed = format!("[x](bee.md){}", "z".repeat(100));
    for (i, c) in typed.chars().enumerate() {
        let column = u32::try_from(i).expect("column");
        client.change(
            "a.md",
            i32::try_from(i + 2).expect("version"),
            json!([{ "range": { "start": { "line": 2, "character": column }, "end": { "line": 2, "character": column } }, "text": c.to_string() }]),
        );
    }
    assert_eq!(client.codes("a.md"), NONE, "the link resolves once typed");
    let symbols = client.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": client.uri("a.md") } }),
    );
    assert_eq!(symbols[0]["name"], "A");
    let links = client.request(
        "textDocument/documentLink",
        json!({ "textDocument": { "uri": client.uri("a.md") } }),
    );
    assert_eq!(links[0]["target"], client.uri("bee.md"));
    let published = client.published.len() - before;
    assert!(
        published < typed.len() / 4,
        "{published} publications for {} edits",
        typed.len()
    );
    client.shutdown();
}

/// About `bytes` of Markdown: sections of headings, paragraphs, links and
/// code.
fn large_page(bytes: usize) -> String {
    let mut text = String::with_capacity(bytes + 4096);
    text.push_str("# Large\n\n");
    let mut section = 0;
    while text.len() < bytes {
        let _ = write!(
            text,
            "## Section {section}\n\nA paragraph about section {section}, with *emphasis*, `code`, \
             a [link to the small page](small.md#small), a [link here](#section-{}) and a \
             [broken one](missing-{section}.md). It goes on for a while so that the file is \
             large and has many lines.\n\n```text\nsome code {section}\n```\n\n",
            section / 2
        );
        section += 1;
    }
    text
}

#[test]
fn a_5_mb_file_still_answers() {
    let text = large_page(5 << 20);
    let lines = u32::try_from(text.lines().count()).expect("lines");
    let mut client = Client::new(&[("small.md", "# Small\n\n[big](big.md#section-3)\n")]);
    client.wait_loaded();
    let started = Instant::now();
    client.open_text("big.md", &text);
    let problems = client.next_publish("big.md");
    let opened = started.elapsed();
    assert!(problems.len() > 1000, "{} problems", problems.len());
    let started = Instant::now();
    let symbols = client.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": client.uri("big.md") } }),
    );
    let outlined = started.elapsed();
    assert!(
        symbols[0]["children"]
            .as_array()
            .is_some_and(|c| c.len() > 1000)
    );
    let started = Instant::now();
    // The link to small.md in the last paragraph.
    let hover = client.request("textDocument/hover", client.at("big.md", lines - 6, 70));
    let hovered = started.elapsed();
    assert!(
        hover["contents"]["value"]
            .as_str()
            .is_some_and(|text| text.contains("Small")),
        "{hover}"
    );
    // An edit at the top that adds a problem, so it is published.
    let started = Instant::now();
    client.change(
        "big.md",
        2,
        json!([{ "range": { "start": { "line": 0, "character": 2 }, "end": { "line": 0, "character": 7 } }, "text": "[x](gone.md)" }]),
    );
    let after = client.next_publish("big.md");
    let edited = started.elapsed();
    assert_eq!(after.len(), problems.len() + 1);
    let started = Instant::now();
    let found = client.request("textDocument/completion", client.at("small.md", 2, 15));
    let completed = started.elapsed();
    assert!(!found.is_null());
    eprintln!(
        "5 MB file ({lines} lines): open to diagnostics {opened:?}, outline {outlined:?}, hover \
         {hovered:?}, edit to diagnostics {edited:?}, completion elsewhere {completed:?}"
    );
    client.shutdown();
}

#[test]
fn a_large_buffer_is_analysed_without_holding_up_requests() {
    // Larger than the server analyses on the thread that answers requests.
    let text = large_page(600 << 10);
    let mut client = Client::new(&[("small.md", "# Small\n\n[big](big.md)\n")]);
    client.wait_loaded();
    let big = client.uri("big.md");
    client.open_text("big.md", &text);
    // Requests on another file, and on the large one, are answered from
    // what is known before its analysis is done.
    let hover = client.request("textDocument/hover", client.at("small.md", 2, 2));
    assert!(!hover.is_null());
    let symbols = client.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": big } }),
    );
    // Not analysed yet, so not known.
    assert!(symbols.is_null(), "{symbols}");
    assert!(
        !client.published.contains(&big),
        "published before the answers"
    );
    // An edit while it is analysed: that analysis is dropped, and the
    // first problems published are of the text as edited.
    client.change(
        "big.md",
        2,
        json!([{ "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } }, "text": "[x](gone.md) " }]),
    );
    let problems = client.next_publish("big.md");
    assert!(
        problems.iter().any(|problem| problem["message"]
            .as_str()
            .is_some_and(|m| m.contains("gone.md"))),
        "{problems:?}"
    );
    let symbols = client.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": big } }),
    );
    assert!(
        symbols.as_array().is_some_and(|s| !s.is_empty()),
        "{symbols}"
    );
    client.shutdown();
}

#[test]
fn a_file_that_is_not_utf8_is_a_problem_not_a_crash() {
    let mut client = Client::with(&[("a.md", "# A\n\n[bad](bad.md)\n")], |root| {
        write(root, "bad.md", &[b'#', b' ', 0xff, 0xfe, b'\n', 0xc3]);
        json!({ "rootUri": crate::harness::uri_of(root), "capabilities": crate::harness::capabilities() })
    });
    client.wait_loaded();
    assert_eq!(client.codes("bad.md"), ["L0002"]);
    assert_eq!(
        client.codes("a.md"),
        NONE,
        "the link finds the file, an asset"
    );
    // An editor that decodes it some way opens it as text.
    client.open_text("bad.md", "# ÿþ\n");
    assert_eq!(client.codes("bad.md"), NONE);
    let symbols = client.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": client.uri("bad.md") } }),
    );
    assert_eq!(symbols[0]["name"], "ÿþ");
    // Closed, it is read from disk again.
    client.notify(
        "textDocument/didClose",
        json!({ "textDocument": { "uri": client.uri("bad.md") } }),
    );
    assert_eq!(client.codes("bad.md"), ["L0002"]);
    // A file that turns bad while the workspace watches it.
    write(client.root(), "a.md", &[0xff]);
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": client.uri("a.md"), "type": 2 }] }),
    );
    assert_eq!(client.codes("a.md"), ["L0002"]);
    client.shutdown();
}

#[test]
fn a_file_deleted_while_open_is_its_buffer_until_closed() {
    let mut client = Client::new(&[("a.md", "# A\n\n## Part\n"), ("b.md", "[a](a.md#part)\n")]);
    client.wait_loaded();
    client.open("a.md");
    client.settle();
    std::fs::remove_file(client.root().join("a.md")).expect("remove");
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": client.uri("a.md"), "type": 3 }] }),
    );
    assert_eq!(
        client.codes("b.md"),
        NONE,
        "the buffer stands in for the file"
    );
    let symbols = client.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": client.uri("a.md") } }),
    );
    assert_eq!(symbols[0]["name"], "A");
    client.notify(
        "textDocument/didClose",
        json!({ "textDocument": { "uri": client.uri("a.md") } }),
    );
    assert_eq!(client.codes("b.md"), ["L0301"]);
    // Requests about a file that is gone answer nothing, and fail nothing.
    let answer = client.request("textDocument/hover", client.at("a.md", 0, 0));
    assert!(answer.is_null());
    client.shutdown();
}

#[test]
fn requests_while_loading_are_answered_from_what_is_read() {
    let files: Vec<(String, String)> = (0..1500)
        .map(|n| {
            (
                format!("dir{}/p{n}.md", n % 15),
                format!("# Page {n}\n\n[next](p{}.md)\n", n + 15),
            )
        })
        .collect();
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(n, t)| (n.as_str(), t.as_str()))
        .collect();
    let mut client = Client::new(&borrowed);
    // No waiting for the load.
    client.open("dir0/p0.md");
    let symbols = client.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": client.uri("dir0/p0.md") } }),
    );
    assert_eq!(symbols[0]["name"], "Page 0");
    let _ = client.request("textDocument/hover", client.at("dir0/p0.md", 2, 2));
    let _ = client.request("workspace/symbol", json!({ "query": "page 7" }));
    client.wait_loaded();
    assert_eq!(client.codes("dir0/p0.md"), NONE);
    client.shutdown();
}

/// A page of a synthetic workspace of `files` pages, in 20 directories,
/// each linking to several others.
fn synthetic(n: usize, files: usize) -> (String, String) {
    let name = format!("sec{}/page{n}.md", n % 20);
    let mut text = format!("# Page {n}\n\nThis page links to others and is linked to in turn.\n\n");
    for part in 0..6 {
        let to = (n * 7 + part * 13) % files;
        let _ = write!(
            text,
            "## Part {part}\n\nA paragraph with a [link](../sec{}/page{to}.md#part-{part}) and \
             [another](/sec{}/page{}.md) and [a missing one](nowhere-{n}.md).\n\n",
            to % 20,
            (to + 1) % 20,
            to + 1
        );
    }
    (name, text)
}

/// Edit → publishDiagnostics on a workspace of 1,000 files: run in
/// release with `--ignored --nocapture`.
#[test]
#[ignore = "a measurement: run in release with --ignored --nocapture"]
fn latency_of_an_edit_in_1000_files() {
    let pages: Vec<(String, String)> = (0..1000).map(|n| synthetic(n, 1000)).collect();
    let borrowed: Vec<(&str, &str)> = pages
        .iter()
        .map(|(n, t)| (n.as_str(), t.as_str()))
        .collect();
    let started = Instant::now();
    let mut client = Client::new(&borrowed);
    client.wait_loaded();
    let loaded = started.elapsed();
    let name = "sec3/page3.md";
    let text = pages[3].1.clone();
    // The same text as on disk: nothing to publish.
    client.open_text(name, &text);
    client.settle();
    let line = u32::try_from(text.lines().count()).expect("lines");
    let mut debounced = Vec::new();
    let mut immediate = Vec::new();
    for round in 0..40u32 {
        // Each edit changes the file's problems, so each is published: a
        // new broken link at the end.
        let edit = json!([{ "range": { "start": { "line": line, "character": 0 }, "end": { "line": line + 1, "character": 0 } }, "text": format!("[x](gone-{round}.md)\n") }]);
        let version = i32::try_from(round).expect("version") + 2;
        let sent = Instant::now();
        client.change(name, version, edit.clone());
        let _ = client.next_publish(name);
        debounced.push(sent.elapsed());
        // The same, with a request right after: requests read edits at
        // once, so this is the time without the debounce.
        let edit = json!([{ "range": { "start": { "line": line, "character": 0 }, "end": { "line": line + 1, "character": 0 } }, "text": format!("[y](gone-{round}.md)\n") }]);
        let sent = Instant::now();
        client.change(name, version + 1000, edit);
        let _ = client.request(
            "textDocument/documentSymbol",
            json!({ "textDocument": { "uri": client.uri(name) } }),
        );
        immediate.push(sent.elapsed());
    }
    let summary = |times: &mut Vec<Duration>| {
        times.sort();
        format!(
            "min {:?}, median {:?}, p90 {:?}, max {:?}",
            times[0],
            times[times.len() / 2],
            times[times.len() * 9 / 10],
            times[times.len() - 1]
        )
    };
    eprintln!("1,000 files loaded and published in {loaded:?}");
    eprintln!(
        "edit → publishDiagnostics (50 ms debounce): {}",
        summary(&mut debounced)
    );
    eprintln!(
        "edit → answered request (no debounce): {}",
        summary(&mut immediate)
    );
    client.shutdown();
    // The budget: problems within 100 ms of an edit, in a release build.
    let median = debounced[debounced.len() / 2];
    assert!(
        cfg!(debug_assertions) || median < Duration::from_millis(100),
        "median edit → publishDiagnostics {median:?}, over the 100 ms budget"
    );
}
