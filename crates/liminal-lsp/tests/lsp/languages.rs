//! Languages a project defines in grammar files, named by `[languages]`
//! in its `Liminal.toml`: files in them are read as `lim` reads them, and
//! saving a grammar reads them again with the language as it now is,
//! without building anything.

use serde_json::json;

use crate::harness::Client;

const TOY: &str = r#"language toy 1
summary "A toy language: a function that is a number"
extensions toy
token space /[ \t\r\n]+/ skip
token number /[0-9]+/ number "a number"
items item
item = "fn" ~ body:e => (func main entry () i64 $body)
e = n:number => $n
"#;

fn project(grammar: &str) -> Client {
    Client::new(&[
        (
            "Liminal.toml",
            "[languages]\ngrammars = [\"toy.grammar\"]\n",
        ),
        ("toy.grammar", grammar),
        ("a.toy", "fn 1\n"),
    ])
}

fn saved(client: &Client, name: &str) {
    client.notify(
        "textDocument/didSave",
        json!({ "textDocument": { "uri": client.uri(name) } }),
    );
}

#[test]
fn a_saved_grammar_changes_the_diagnostics_of_its_files() {
    let mut client = project(TOY);
    client.wait_loaded();
    assert_eq!(client.codes("a.toy"), Vec::<String>::new());
    assert_eq!(client.codes("toy.grammar"), Vec::<String>::new());

    // The keyword is now `def`: `fn 1` no longer reads.
    client.write("toy.grammar", &TOY.replace("\"fn\"", "\"def\""));
    saved(&client, "toy.grammar");
    client.wait_loads(2);
    let codes = client.codes("a.toy");
    assert_eq!(codes, ["L0140"], "{:#?}", client.problems("a.toy"));

    // And back.
    client.write("toy.grammar", TOY);
    saved(&client, "toy.grammar");
    client.wait_loads(3);
    assert_eq!(client.codes("a.toy"), Vec::<String>::new());
    client.shutdown();
}

#[test]
fn a_grammar_with_problems_has_them_as_diagnostics_and_is_not_read() {
    let mut client = project(&TOY.replace("n:number", "n:digits"));
    client.wait_loaded();
    assert_eq!(client.codes("toy.grammar"), ["L0142"]);
    // Not read as toy, a.toy is plain text with no problems.
    assert_eq!(client.codes("a.toy"), Vec::<String>::new());
    let told: Vec<String> = client
        .notifications
        .iter()
        .filter(|n| n.method == "window/showMessage")
        .map(|n| n.params["message"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert!(
        told.iter().any(|m| m.contains("toy.grammar has 1 problem")),
        "{told:#?}"
    );
    client.shutdown();
}

#[test]
fn a_language_that_claims_a_known_extension_is_refused() {
    let mut client = project(&TOY.replace("extensions toy", "extensions toy md"));
    client.wait_loaded();
    let told: Vec<String> = client
        .notifications
        .iter()
        .filter(|n| n.method == "window/showMessage")
        .map(|n| n.params["message"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert!(
        told.iter()
            .any(|m| m.contains("files ending .md are already read as gfm")),
        "{told:#?}"
    );
    client.shutdown();
}
