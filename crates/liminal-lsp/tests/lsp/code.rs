//! Code in the languages grammars define, Tessel's among them: the names
//! the IR's checker finds, for definition, references, hover and symbols,
//! within a file and across the parts of a program.

use serde_json::{Value, json};

use crate::harness::Client;

const QUAD: &str = "extern fn twice(x)\n\nexport fn quad(x) {\n  let y = twice(x)\n  twice(y)\n}\n";
const MAIN: &str = "export fn twice(n) = n + n\n\nfn main() = print(quad(3))\nextern fn quad(x)\n";
const IFACE: &str = "# What lib.c defines.\nfn clamp(x: i64, lo: i64, hi: i64) -> i64\n";
const USE: &str = "extern fn clamp(x, lo, hi)\nfn main() = clamp(9, 0, 5)\n";

fn client() -> Client {
    Client::new(&[
        ("quad.tessel", QUAD),
        ("main.tessel", MAIN),
        ("lib.iface", IFACE),
        ("use.tessel", USE),
    ])
}

/// The line and column of the first `needle` in `text`, from 0, one
/// character in.
fn at(text: &str, needle: &str) -> (u32, u32) {
    let offset = text.find(needle).expect(needle) + 1;
    let line = text[..offset].matches('\n').count();
    let column = offset - text[..offset].rfind('\n').map_or(0, |n| n + 1);
    (u32::try_from(line).unwrap(), u32::try_from(column).unwrap())
}

/// Each location's file name and line, from 0, sorted.
fn places(client: &Client, found: &Value) -> Vec<(String, u64)> {
    let mut places: Vec<(String, u64)> = found
        .as_array()
        .expect("locations")
        .iter()
        .map(|l| {
            let uri = l["uri"].as_str().unwrap_or_default();
            let name = ["quad.tessel", "main.tessel", "lib.iface", "use.tessel"]
                .into_iter()
                .find(|n| client.uri(n) == uri)
                .unwrap_or(uri);
            (
                name.to_owned(),
                l["range"]["start"]["line"].as_u64().unwrap(),
            )
        })
        .collect();
    places.sort();
    places
}

#[test]
fn definition_goes_to_a_name_of_the_file_or_the_part_that_exports_it() {
    let mut client = client();
    client.wait_loaded();
    let definition = |client: &mut Client, file: &str, text: &str, needle: &str| {
        let (line, column) = at(text, needle);
        let found = client.request("textDocument/definition", client.at(file, line, column));
        let found = found
            .as_array()
            .and_then(|a| a.first())
            .cloned()
            .unwrap_or(found);
        (
            found["uri"].as_str().unwrap_or_default().to_owned(),
            found["range"]["start"]["line"].as_u64().unwrap_or(u64::MAX),
        )
    };
    // A local, to its `let`.
    assert_eq!(
        definition(&mut client, "quad.tessel", QUAD, "y)"),
        (client.uri("quad.tessel"), 3)
    );
    // An imported function, to the file that exports it.
    assert_eq!(
        definition(&mut client, "quad.tessel", QUAD, "twice(x)\n"),
        (client.uri("main.tessel"), 0)
    );
    assert_eq!(
        definition(&mut client, "main.tessel", MAIN, "quad(3)"),
        (client.uri("quad.tessel"), 2)
    );
    // A function of another language, to its interface.
    assert_eq!(
        definition(&mut client, "use.tessel", USE, "clamp(9"),
        (client.uri("lib.iface"), 1)
    );
    client.shutdown();
}

#[test]
fn references_of_a_shared_function_span_the_parts_of_a_program() {
    let mut client = client();
    client.wait_loaded();
    let (line, column) = at(MAIN, "twice(n)");
    let mut params = client.at("main.tessel", line, column);
    params["context"] = json!({ "includeDeclaration": true });
    let found = client.request("textDocument/references", params.clone());
    assert_eq!(
        places(&client, &found),
        [
            ("main.tessel".to_owned(), 0),
            ("quad.tessel".to_owned(), 0),
            ("quad.tessel".to_owned(), 3),
            ("quad.tessel".to_owned(), 4),
        ]
    );
    // A local's are its file's alone.
    let (line, column) = at(QUAD, "y = ");
    let mut params = client.at("quad.tessel", line, column);
    params["context"] = json!({ "includeDeclaration": false });
    let found = client.request("textDocument/references", params);
    assert_eq!(places(&client, &found), [("quad.tessel".to_owned(), 4)]);
    client.shutdown();
}

#[test]
fn hover_and_symbols_say_what_a_name_is() {
    let mut client = client();
    client.wait_loaded();
    let (line, column) = at(MAIN, "twice(n)");
    let hover = client.request("textDocument/hover", client.at("main.tessel", line, column));
    let text = hover["contents"]["value"].as_str().unwrap_or_default();
    assert!(text.contains("twice"), "{hover}");
    assert!(text.contains("exported"), "{hover}");
    let (line, column) = at(IFACE, "clamp");
    let hover = client.request("textDocument/hover", client.at("lib.iface", line, column));
    let text = hover["contents"]["value"].as_str().unwrap_or_default();
    assert!(text.contains("defined in another language"), "{hover}");

    let symbols = client.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": client.uri("main.tessel") } }),
    );
    let names: Vec<&str> = symbols
        .as_array()
        .expect("symbols")
        .iter()
        .filter_map(|s| s["name"].as_str())
        .collect();
    assert_eq!(names, ["twice", "main", "quad"], "{symbols}");
    let found = client.request("workspace/symbol", json!({ "query": "clamp" }));
    let found: Vec<(&str, &str)> = found
        .as_array()
        .expect("symbols")
        .iter()
        .map(|s| {
            (
                s["name"].as_str().unwrap_or_default(),
                s["containerName"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [("clamp", "lib.iface")],
        "an import is not a definition"
    );
    client.shutdown();
}

#[test]
fn calls_across_the_files_of_a_program_are_checked_as_you_type() {
    let mut client = Client::new(&[
        (
            "Liminal.toml",
            "[programs.calc]\nsources = [\"main.tessel\", \"lib.iface\"]\n",
        ),
        ("main.tessel", USE),
        ("lib.iface", IFACE),
    ]);
    client.wait_loaded();
    assert_eq!(client.codes("main.tessel"), Vec::<String>::new());
    // The interface now says `clamp` takes two values: the call that
    // imports it with three is the mistake.
    client.open("lib.iface");
    client.change(
        "lib.iface",
        2,
        json!([{ "text": "fn clamp(x: i64, hi: i64) -> i64\n" }]),
    );
    assert_eq!(client.codes("main.tessel"), ["L0143"]);
    let problems = client.problems("main.tessel");
    assert!(
        problems[0]["message"]
            .as_str()
            .is_some_and(|m| m.contains("`clamp` takes 2 values at")),
        "{problems:?}"
    );
    // And back.
    client.change("lib.iface", 3, json!([{ "text": IFACE }]));
    assert_eq!(client.codes("main.tessel"), Vec::<String>::new());
    client.shutdown();
}
