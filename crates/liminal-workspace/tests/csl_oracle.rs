//! BibTeX entries become the CSL items Pandoc makes of them: for each
//! entry of `csl/bibtex.bib`, the item the workspace gives equals the one
//! `pandoc -f bibtex -t csljson` gives, field by field, but for the
//! deviations listed here, each of which must still hold.
//!
//! To make `csl/pandoc.json` again, after changing `csl/bibtex.bib`:
//!
//! ```sh
//! pandoc -f bibtex -t csljson crates/liminal-workspace/tests/csl/bibtex.bib \
//!     > crates/liminal-workspace/tests/csl/pandoc.json
//! ```
//!
//! (with Pandoc 3.11). Only Pandoc's output is used, never its code.

use std::collections::BTreeMap;
use std::sync::Arc;

use liminal_workspace::{AnalyzeOptions, analyze, dialects};
use serde_json::{Value, json};

/// Where this deliberately differs from Pandoc: the entry, the field, and
/// what it is here (`null` for no field), with why.
fn deviations() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        // An entry type Pandoc has no CSL type for is given none (""): a
        // style then formats it as nothing in particular. `document` says
        // that in CSL, and `@conference` is BibTeX's other name for
        // `@inproceedings`.
        ("cf", "type", json!("paper-conference")),
        // and so keeps its book's title, as a paper in proceedings does.
        ("cf", "container-title", json!("Conf")),
        ("misc", "type", json!("document")),
        ("webby", "type", json!("document")),
        ("m2", "type", json!("document")),
        ("w1", "type", json!("document")),
        // biblatex's `location` is where the work was published, as
        // Pandoc's biblatex reader has it; its BibTeX reader, which this
        // fixture is read with, leaves the field out.
        ("b2", "publisher-place", json!("Berlin")),
        ("loc1", "publisher-place", json!("Berlin")),
        // `{\relax Ch}ristopher` starts with a capital, as BibTeX reads a
        // braced group that starts with a command; Pandoc reads it as a
        // lowercase word, a particle.
        (
            "nested",
            "author",
            json!([
                {"literal": "Barnes and Noble"},
                {"family": "Ma", "given": "Christopher"},
                {"family": "Laval", "given": "Ann", "non-dropping-particle": "de"},
            ]),
        ),
    ]
}

#[test]
fn bibtex_entries_are_the_items_pandoc_makes() {
    let text = include_str!("csl/bibtex.bib");
    let oracle: Vec<Value> =
        serde_json::from_str(include_str!("csl/pandoc.json")).expect("Pandoc's CSL-JSON");
    let registry = dialects();
    let file = analyze(
        &registry,
        "bibtex.bib",
        Arc::from(text),
        liminal_grammar::bibtex(),
        &AnalyzeOptions::default(),
    );
    assert!(file.bibliography);
    let ours: BTreeMap<&str, &Value> = file
        .works
        .iter()
        .map(|work| (work.key.as_str(), &work.csl))
        .collect();
    let mut deviations: BTreeMap<(&str, &str), Value> = deviations()
        .into_iter()
        .map(|(id, field, value)| ((id, field), value))
        .collect();
    let mut wrong = Vec::new();
    for theirs in &oracle {
        let id = theirs["id"].as_str().expect("an id");
        let Some(ours) = ours.get(id) else {
            wrong.push(format!("{id}: no work"));
            continue;
        };
        let (Value::Object(theirs), Value::Object(ours)) = (theirs, ours) else {
            wrong.push(format!("{id}: not an object"));
            continue;
        };
        let fields: std::collections::BTreeSet<&String> =
            theirs.keys().chain(ours.keys()).collect();
        for field in fields {
            let mine = ours.get(field.as_str()).cloned().unwrap_or(Value::Null);
            let expected = match deviations.remove(&(id, field.as_str())) {
                Some(deviation) => deviation,
                None => theirs.get(field.as_str()).cloned().unwrap_or(Value::Null),
            };
            if mine != expected {
                wrong.push(format!("{id}.{field}: ours {mine}, expected {expected}"));
            }
        }
    }
    assert_eq!(ours.len(), oracle.len(), "as many works as Pandoc's items");
    assert!(
        deviations.is_empty(),
        "deviations of no entry's field: {deviations:?}"
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
