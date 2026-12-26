//! Citation keys in the Markdown superset: completion, definition, hover
//! and references, from a page to a bibliography and back: a BibTeX
//! file, or a CSL-JSON file the settings list.

use serde_json::{Value, json};

use crate::harness::Client;

const PAPER: &str = "\
# Paper

As [see @knuth84, p. 3] and [-@{shannon48}] say.

[@

[see @sh

[@{Kn

No [@nobody] here.
";

const OTHER: &str = "# Other\n\nAgain [@knuth84].\n";

const BIB: &str = "\
@book{knuth84,
  author = {Donald E. Knuth},
  title  = {The {\\TeX}book},
  year   = 1984,
}

@article{shannon48,
  author = \"Claude E. Shannon\",
  title  = \"A Mathematical Theory of Communication\",
  year   = 1948,
}
";

fn client() -> Client {
    let mut client = Client::new(&[
        ("Liminal.toml", "[build]\nmarkdown = \"gfmx\"\n"),
        ("paper.md", PAPER),
        ("other.md", OTHER),
        ("refs.bib", BIB),
    ]);
    client.wait_loaded();
    client
}

/// The line and column of `needle` in `text`, plus `skip` columns.
fn find(text: &str, needle: &str, skip: u32) -> (u32, u32) {
    let offset = text.find(needle).expect(needle);
    let line = text[..offset].matches('\n').count();
    let column = offset - text[..offset].rfind('\n').map_or(0, |n| n + 1);
    (
        u32::try_from(line).expect("line"),
        u32::try_from(column).expect("column") + skip,
    )
}

/// Each location's file and first line, sorted.
fn places(client: &Client, answer: &Value) -> Vec<(String, u64)> {
    let mut places: Vec<(String, u64)> = answer
        .as_array()
        .expect("locations")
        .iter()
        .map(|location| {
            let uri = location["uri"].as_str().unwrap_or_default();
            let name = ["paper.md", "other.md", "refs.bib", "refs.json"]
                .into_iter()
                .find(|name| client.uri(name) == uri)
                .unwrap_or(uri);
            let line = location["range"]["start"]["line"]
                .as_u64()
                .unwrap_or(u64::MAX);
            (name.to_owned(), line)
        })
        .collect();
    places.sort();
    places
}

#[test]
fn keys_complete_after_an_at_in_a_bracket() {
    let mut client = client();
    let complete = |client: &mut Client, line: u32, column: u32| {
        client.request(
            "textDocument/completion",
            client.at("paper.md", line, column),
        )
    };
    let answer = complete(&mut client, 4, 2);
    let items = answer["items"].as_array().expect("items");
    let labels: Vec<&str> = items.iter().filter_map(|i| i["label"].as_str()).collect();
    assert_eq!(labels, ["knuth84", "shannon48"]);
    let knuth = &items[0];
    assert_eq!(knuth["detail"], "Donald E. Knuth, 1984");
    // The title as the bibliography's CSL item has it: TeX read, and in
    // sentence case.
    assert_eq!(knuth["documentation"], "The TeXbook");
    assert_eq!(knuth["textEdit"]["newText"], "knuth84");
    // The edit replaces what is written of the key.
    let answer = complete(&mut client, 6, 8);
    let edit = &answer["items"][1]["textEdit"];
    assert_eq!(edit["newText"], "shannon48");
    assert_eq!(edit["range"]["start"], json!({ "line": 6, "character": 6 }));
    // A key begun in braces stays in them.
    let answer = complete(&mut client, 8, 5);
    let edit = &answer["items"][0]["textEdit"];
    assert_eq!(edit["newText"], "{knuth84}");
    assert_eq!(answer["items"][0]["filterText"], "{knuth84}");
    assert_eq!(edit["range"]["start"], json!({ "line": 8, "character": 2 }));
    // Not outside a bracket.
    let (line, column) = find(PAPER, "# Paper", 7);
    assert_eq!(complete(&mut client, line, column), Value::Null);
    client.shutdown();
}

#[test]
fn a_key_goes_to_its_entry_and_shows_its_work() {
    let mut client = client();
    let definition = |client: &mut Client, needle: &str| {
        let (line, column) = find(PAPER, needle, 2);
        let answer = client.request(
            "textDocument/definition",
            client.at("paper.md", line, column),
        );
        places(client, &answer)
    };
    assert_eq!(
        definition(&mut client, "@knuth84"),
        [("refs.bib".to_owned(), 0)]
    );
    assert_eq!(
        definition(&mut client, "@{shannon48}"),
        [("refs.bib".to_owned(), 6)]
    );
    assert_eq!(
        client.request(
            "textDocument/definition",
            client.at(
                "paper.md",
                find(PAPER, "@nobody", 2).0,
                find(PAPER, "@nobody", 2).1
            )
        ),
        Value::Null
    );
    // The hover names the work and its entry, over the key as written.
    let (line, column) = find(PAPER, "@knuth84", 3);
    let hover = client.request("textDocument/hover", client.at("paper.md", line, column));
    assert_eq!(
        hover["contents"]["value"],
        "**The TeXbook**\n\nDonald E. Knuth, 1984\n\n`@knuth84` in `refs.bib`"
    );
    assert_eq!(
        hover["range"],
        json!({
            "start": { "line": 2, "character": 8 },
            "end": { "line": 2, "character": 16 },
        })
    );
    let (line, column) = find(PAPER, "@nobody", 2);
    let hover = client.request("textDocument/hover", client.at("paper.md", line, column));
    assert_eq!(hover, Value::Null);
    client.shutdown();
}

#[test]
fn references_are_the_cites_of_a_work() {
    let mut client = client();
    let references = |client: &mut Client, name: &str, (line, column): (u32, u32), declare| {
        let mut params = client.at(name, line, column);
        params["context"] = json!({ "includeDeclaration": declare });
        let answer = client.request("textDocument/references", params);
        places(client, &answer)
    };
    let cites = vec![("other.md".to_owned(), 2), ("paper.md".to_owned(), 2)];
    // From a cite, with the entry.
    let mut with_entry = cites.clone();
    with_entry.push(("refs.bib".to_owned(), 0));
    assert_eq!(
        references(&mut client, "paper.md", find(PAPER, "@knuth84", 2), true),
        with_entry
    );
    // From the entry, in the bibliography.
    assert_eq!(
        references(&mut client, "refs.bib", find(BIB, "Donald", 0), false),
        cites
    );
    client.shutdown();
}

const JSON: &str = r#"[
  {
    "id": "turing36",
    "type": "article-journal",
    "title": "On Computable Numbers, with an Application to the <i>Entscheidungsproblem</i>",
    "author": [{"family": "Turing", "given": "Alan M."}],
    "issued": {"date-parts": [[1936]]}
  },
  {"title": "no id"}
]
"#;

#[test]
fn a_csl_json_file_the_settings_list_gives_works() {
    let mut client = Client::new(&[
        (
            "Liminal.toml",
            "[build]\nmarkdown = \"gfmx\"\n\n[cite]\nbibliography = [\"refs.json\"]\n",
        ),
        ("paper.md", "# Paper\n\nAs [@turing36] shows, [@knuth84].\n"),
        ("refs.json", JSON),
        ("refs.bib", BIB),
    ]);
    client.wait_loaded();
    let paper = "# Paper\n\nAs [@turing36] shows, [@knuth84].\n";
    let (line, column) = find(paper, "@turing36", 2);
    let hover = client.request("textDocument/hover", client.at("paper.md", line, column));
    assert_eq!(
        hover["contents"]["value"],
        "**On Computable Numbers, with an Application to the Entscheidungsproblem**\n\n\
         Alan M. Turing, 1936\n\n`@turing36` in `refs.json`"
    );
    let answer = client.request(
        "textDocument/definition",
        client.at("paper.md", line, column),
    );
    assert_eq!(places(&client, &answer), [("refs.json".to_owned(), 1)]);
    let mut params = client.at("refs.json", 5, 10);
    params["context"] = json!({ "includeDeclaration": false });
    let answer = client.request("textDocument/references", params);
    assert_eq!(places(&client, &answer), [("paper.md".to_owned(), 2)]);
    // The item without an id is a problem of the file.
    assert_eq!(client.codes("refs.json"), ["L0306"]);
    client.shutdown();
}
