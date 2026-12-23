//! Symbols, definition, references, hover, document links, folding and
//! selection ranges.

use serde_json::{Value, json};

use crate::harness::Client;

const A: &str = "\
# Alpha

Intro to [Beta](b.md) and [its part](b.md#part-two) and [here](#details).
A [reference link][ref] and a note[^n].

## Details

```rust
fn main() {}
```

### Deeper

[ref]: b.md
[^n]: The note's own text.
";

const B: &str = "\
---
title: The Beta Page
---

# Beta

Beta's first paragraph, with *emphasis*.

## Part two

More.
";

fn client() -> Client {
    let mut client = Client::new(&[
        ("a.md", A),
        ("b.md", B),
        ("c.md", "# Gamma\n\n[a](a.md#details)\n"),
    ]);
    client.wait_loaded();
    client.open("a.md");
    client.settle();
    client
}

/// The position of the first `needle` in `text`, in characters (the tests
/// use ASCII, where every encoding agrees).
fn find(text: &str, needle: &str) -> (u32, u32) {
    let offset = text.find(needle).expect(needle);
    let line = text[..offset].matches('\n').count();
    let column = offset - text[..offset].rfind('\n').map_or(0, |n| n + 1);
    (
        u32::try_from(line).expect("line"),
        u32::try_from(column).expect("column"),
    )
}

fn uri_and_line(location: &Value) -> (String, u64) {
    let uri = location["uri"]
        .as_str()
        .or_else(|| location["targetUri"].as_str())
        .unwrap_or_default();
    let range = if location["range"].is_null() {
        &location["targetSelectionRange"]
    } else {
        &location["range"]
    };
    (
        uri.to_owned(),
        range["start"]["line"].as_u64().unwrap_or(u64::MAX),
    )
}

#[test]
fn document_symbols_are_the_heading_outline() {
    let mut client = client();
    let symbols = client.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": client.uri("a.md") } }),
    );
    assert_eq!(symbols.as_array().map(Vec::len), Some(1), "{symbols:#}");
    assert_eq!(symbols[0]["name"], "Alpha");
    assert_eq!(symbols[0]["children"][0]["name"], "Details");
    assert_eq!(symbols[0]["children"][0]["children"][0]["name"], "Deeper");
    assert_eq!(symbols[0]["children"][0]["detail"], "#details");
    // The section runs to the end; the selection is the heading's text.
    assert_eq!(symbols[0]["range"]["start"]["line"], 0);
    assert!(symbols[0]["range"]["end"]["line"].as_u64() > Some(10));
    assert_eq!(
        symbols[0]["selectionRange"]["start"],
        json!({ "line": 0, "character": 2 })
    );
    client.shutdown();
}

#[test]
fn document_symbols_are_flat_for_a_client_that_wants_them_so() {
    let mut client = Client::with(
        &[("a.md", A)],
        |root| json!({ "rootUri": crate::harness::uri_of(root), "capabilities": {} }),
    );
    client.settle();
    client.open("a.md");
    let symbols = client.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": client.uri("a.md") } }),
    );
    assert_eq!(symbols.as_array().map(Vec::len), Some(3));
    assert_eq!(symbols[2]["name"], "Deeper");
    assert_eq!(symbols[2]["containerName"], "Details");
    client.shutdown();
}

#[test]
fn workspace_symbols_match_headings_and_files_fuzzily() {
    let mut client = client();
    let symbols = client.request("workspace/symbol", json!({ "query": "prttwo" }));
    let names: Vec<&str> = symbols
        .as_array()
        .expect("symbols")
        .iter()
        .filter_map(|s| s["name"].as_str())
        .collect();
    assert_eq!(names.first(), Some(&"Part two"), "{names:?}");
    let symbols = client.request("workspace/symbol", json!({ "query": "beta page" }));
    assert_eq!(symbols[0]["name"], "The Beta Page");
    assert_eq!(symbols[0]["kind"], 1, "a file");
    client.shutdown();
}

#[test]
fn definition_follows_links_fragments_labels_and_footnotes() {
    let mut client = client();
    let at = |needle: &str| {
        let (line, column) = find(A, needle);
        (line, column + 1)
    };
    let definition = |client: &mut Client, needle: &str| {
        let (line, column) = at(needle);
        let answer = client.request("textDocument/definition", client.at("a.md", line, column));
        let first = answer
            .as_array()
            .and_then(|a| a.first())
            .cloned()
            .unwrap_or(answer);
        uri_and_line(&first)
    };
    let b = client.uri("b.md");
    let a = client.uri("a.md");
    assert_eq!(definition(&mut client, "[Beta]").0, b);
    assert_eq!(
        definition(&mut client, "[its part]"),
        (b.clone(), u64::from(find(B, "## Part two").0))
    );
    assert_eq!(
        definition(&mut client, "[here]"),
        (a.clone(), u64::from(find(A, "## Details").0))
    );
    // A reference link goes to its definition's target; a footnote to its
    // text.
    let (uri, _) = definition(&mut client, "[reference link]");
    assert!(uri == b || uri == a, "{uri}");
    assert_eq!(
        definition(&mut client, "[^n]."),
        (a.clone(), u64::from(find(A, "[^n]:").0))
    );
    // Nothing to go to on plain text.
    let (line, column) = find(A, "Intro");
    assert_eq!(
        client.request("textDocument/definition", client.at("a.md", line, column)),
        Value::Null
    );
    client.shutdown();
}

#[test]
fn references_are_backlinks_to_a_heading_or_a_file() {
    let mut client = client();
    // From the heading: every link to it, here and in c.md.
    let (line, _) = find(A, "## Details");
    let mut params = client.at("a.md", line, 4);
    params["context"] = json!({ "includeDeclaration": false });
    let found = client.request("textDocument/references", params.clone());
    let mut uris: Vec<String> = found
        .as_array()
        .expect("locations")
        .iter()
        .map(|l| uri_and_line(l).0)
        .collect();
    uris.sort();
    let mut expected = vec![client.uri("a.md"), client.uri("c.md")];
    expected.sort();
    assert_eq!(uris, expected);
    params["context"] = json!({ "includeDeclaration": true });
    let found = client.request("textDocument/references", params);
    assert_eq!(found.as_array().map(Vec::len), Some(3));
    // From plain text in a file: its backlinks.
    client.open("b.md");
    let mut params = client.at("b.md", 6, 2);
    params["context"] = json!({ "includeDeclaration": false });
    let found = client.request("textDocument/references", params);
    let lines: Vec<u64> = found
        .as_array()
        .expect("locations")
        .iter()
        .map(|l| uri_and_line(l).1)
        .collect();
    assert!(lines.len() >= 2, "the links in a.md: {found:#}");
    client.shutdown();
}

#[test]
fn hover_shows_a_targets_title_and_paragraph_and_a_footnotes_text() {
    let mut client = client();
    let (line, column) = find(A, "[Beta]");
    let hover = client.request("textDocument/hover", client.at("a.md", line, column + 1));
    let text = hover["contents"]["value"].as_str().unwrap_or_default();
    assert!(text.contains("The Beta Page"), "{text}");
    assert!(text.contains("first paragraph"), "{text}");
    assert!(text.contains("`b.md`"), "{text}");
    let (line, column) = find(A, "[its part]");
    let hover = client.request("textDocument/hover", client.at("a.md", line, column + 1));
    assert!(
        hover["contents"]["value"]
            .as_str()
            .unwrap_or_default()
            .contains("Part two")
    );
    let (line, column) = find(A, "[^n].");
    let hover = client.request("textDocument/hover", client.at("a.md", line, column + 1));
    assert!(
        hover["contents"]["value"]
            .as_str()
            .unwrap_or_default()
            .contains("own text"),
        "{hover:#}"
    );
    client.shutdown();
}

#[test]
fn hover_escapes_what_documents_write() {
    let mut client = Client::new(&[
        ("a.md", "[x](b`c.md)\n"),
        (
            "b`c.md",
            "---\ntitle: \"<img src=x onerror=alert(1)> [click](javascript:x)\"\n---\n\nSome *text* & more.\n",
        ),
    ]);
    client.wait_loaded();
    client.open("a.md");
    let hover = client.request("textDocument/hover", client.at("a.md", 0, 1));
    let text = hover["contents"]["value"].as_str().unwrap_or_default();
    assert!(!text.replace("\\<", "").contains('<'), "{text}");
    assert!(text.contains("\\<img"), "{text}");
    assert!(text.contains("\\[click\\]\\(javascript:x\\)"), "{text}");
    assert!(text.contains("\\&"), "{text}");
    assert!(text.contains("``b`c.md``"), "{text}");
    client.shutdown();
}

#[test]
fn document_links_resolve_files_and_only_web_and_mail_urls() {
    let mut client = Client::new(&[
        (
            "a.md",
            "\
[b](b.md) [web](https://example.com/x) [mail](mailto:a@example.com)
[js](javascript:alert(1)) [data](data:text/html,x) [file](file:///etc/passwd)
[app](vscode://settings) [gone](gone.md)
",
        ),
        ("b.md", "# B\n"),
    ]);
    client.wait_loaded();
    client.open("a.md");
    let links = client.request(
        "textDocument/documentLink",
        json!({ "textDocument": { "uri": client.uri("a.md") } }),
    );
    let targets: Vec<&str> = links
        .as_array()
        .expect("links")
        .iter()
        .filter_map(|l| l["target"].as_str())
        .collect();
    assert_eq!(
        targets,
        [
            client.uri("b.md").as_str(),
            "https://example.com/x",
            "mailto:a@example.com"
        ]
    );
    assert_eq!(links[1]["tooltip"], "https://example.com/x");
    assert_eq!(links[0]["tooltip"], "B");
    client.shutdown();
}

#[test]
fn folding_ranges_are_sections_and_code_blocks() {
    let mut client = client();
    let ranges = client.request(
        "textDocument/foldingRange",
        json!({ "textDocument": { "uri": client.uri("a.md") } }),
    );
    let spans: Vec<(u64, u64)> = ranges
        .as_array()
        .expect("ranges")
        .iter()
        .map(|r| {
            (
                r["startLine"].as_u64().unwrap_or(0),
                r["endLine"].as_u64().unwrap_or(0),
            )
        })
        .collect();
    let code = u64::from(find(A, "```rust").0);
    assert!(
        spans.contains(&(code, code + 2)),
        "the code block: {spans:?}"
    );
    assert!(
        spans.iter().any(|(start, _)| *start == 0),
        "the Alpha section: {spans:?}"
    );
    assert!(
        spans
            .iter()
            .any(|(start, _)| *start == u64::from(find(A, "## Details").0)),
        "{spans:?}"
    );
    client.shutdown();
}

#[test]
fn selection_ranges_grow_from_the_link_to_the_document() {
    let mut client = client();
    let (line, column) = find(A, "[Beta]");
    let answer = client.request(
        "textDocument/selectionRange",
        json!({
            "textDocument": { "uri": client.uri("a.md") },
            "positions": [{ "line": line, "character": column + 2 }],
        }),
    );
    let mut depth = 0;
    let mut at = &answer[0];
    let mut previous: Option<(u64, u64, u64, u64)> = None;
    while !at.is_null() {
        let range = &at["range"];
        let span = (
            range["start"]["line"].as_u64().unwrap_or(0),
            range["start"]["character"].as_u64().unwrap_or(0),
            range["end"]["line"].as_u64().unwrap_or(0),
            range["end"]["character"].as_u64().unwrap_or(0),
        );
        if let Some(inner) = previous {
            assert!(
                (span.0, span.1) <= (inner.0, inner.1) && (span.2, span.3) >= (inner.2, inner.3)
            );
        }
        previous = Some(span);
        depth += 1;
        at = &at["parent"];
    }
    assert!(depth >= 3, "link, line, section, document: {answer:#}");
    client.shutdown();
}
