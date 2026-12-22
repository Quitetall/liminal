//! The data dialects through the graph: the L4 conversion laws between CSV
//! and JSON, the HTML of the examples, the schema check, and loss
//! reporting.

use liminal_data::{Csv, DATA, Json};
use liminal_dialect::emit::{Loss, LossWhat, convert};
use liminal_dialect::schema::{check, check_kind_ids};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use proptest::prelude::*;

const PEOPLE_CSV: &str = include_str!("../../../examples/data/people.csv");
const PEOPLE_JSON: &str = include_str!("../../../examples/data/people.json");
const PEOPLE_CSV_HTML: &str = include_str!("golden/people.csv.html");
const PEOPLE_JSON_HTML: &str = include_str!("golden/people.json.html");

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&Json);
    registry.register(&Csv);
    registry
}

/// Read `text` as `from` and write it as `to`, with the losses.
fn emit(from: &'static dyn Dialect, text: &str, to: &dyn Dialect) -> (String, Vec<Loss>) {
    let registry = registry();
    let resolved = pipeline::graph(&registry, from, "input", text).expect("graph");
    let view = GraphView::new(&resolved.graph).expect("view");
    let document = view.documents().next().expect("one document");
    assert_eq!(check(&view, &[&DATA]), Vec::<String>::new(), "{text:?}");
    convert(&registry, document, to).expect("data dialects emit")
}

/// Write `text` as `to` and expect no loss.
fn lossless(from: &'static dyn Dialect, text: &str, to: &dyn Dialect) -> String {
    let (out, losses) = emit(from, text, to);
    assert!(losses.is_empty(), "{text:?} -> {}: {losses:?}", to.id());
    out
}

fn diagnostics(dialect: &'static dyn Dialect, text: &str) -> Vec<String> {
    dialect
        .parse(text)
        .diagnostics()
        .into_iter()
        .map(|d| d.message)
        .collect()
}

/// L4: csv → json → csv gives the canonical csv, losing nothing.
fn csv_round_trip(text: &str) {
    let canonical = lossless(&Csv, text, &Csv);
    let json = lossless(&Csv, text, &Json);
    assert_eq!(
        lossless(&Json, &json, &Csv),
        canonical,
        "{text:?} via {json}"
    );
    assert_eq!(lossless(&Csv, &canonical, &Csv), canonical, "idempotent");
}

/// L4: json (an array of flat string objects) → csv → json gives the
/// canonical json, losing nothing.
fn json_round_trip(text: &str) {
    let canonical = lossless(&Json, text, &Json);
    let csv = lossless(&Json, text, &Csv);
    assert_eq!(lossless(&Csv, &csv, &Json), canonical, "{text:?} via {csv}");
    assert_eq!(lossless(&Json, &canonical, &Json), canonical, "idempotent");
}

const TABLES: &[&str] = &[
    "a,b\n1,2\n",
    "a,b\r\n1,2\r\n3,4",
    "only\n\"\"\nx\n\"\"\n",
    "k,k,k\n1,2,3\n",
    "q,r\n\"a, b\",\"say \"\"hi\"\"\"\n\"line\nbreak\",\"cr\rhere\"\n",
    ",\n,\n",
    "",
    "é,ü\n\0,\t\n",
];

#[test]
fn csv_to_json_to_csv_is_the_canonical_csv() {
    csv_round_trip(PEOPLE_CSV);
    for table in TABLES {
        csv_round_trip(table);
    }
}

#[test]
fn the_csv_example_is_canonical() {
    assert_eq!(lossless(&Csv, PEOPLE_CSV, &Csv), PEOPLE_CSV);
    assert_eq!(diagnostics(&Csv, PEOPLE_CSV), [] as [String; 0]);
}

#[test]
fn json_to_csv_to_json_is_the_canonical_json() {
    for text in [
        "[]",
        r#"[{"a": "1", "b": "two"}, {"a": "", "b": "x,y"}]"#,
        r#"[{"k": "1", "k": "2"}]"#,
        r#"[{"only": ""}, {"only": "\"quoted\""}]"#,
        r#"[{"text": "line\nbreak\r\n", "tab": "\t\u0000"}]"#,
    ] {
        json_round_trip(text);
    }
}

#[test]
fn json_is_written_canonically() {
    let text =
        r#" {"name":"x","list":[1,-2.5e3,true,false,null,{}],"empty":[],"s":"q\"\\\u0001é"} "#;
    assert_eq!(
        lossless(&Json, text, &Json),
        "{\n  \"name\": \"x\",\n  \"list\": [\n    1,\n    -2.5e3,\n    true,\n    false,\n    null,\n    {}\n  ],\n  \"empty\": [],\n  \"s\": \"q\\\"\\\\\\u0001é\"\n}\n"
    );
    assert_eq!(lossless(&Json, PEOPLE_JSON, &Json), PEOPLE_JSON);
    assert_eq!(diagnostics(&Json, PEOPLE_JSON), [] as [String; 0]);
}

fn kind_losses(losses: &[Loss]) -> Vec<&str> {
    losses
        .iter()
        .filter(|loss| loss.what == LossWhat::Kind)
        .map(|loss| loss.kind.as_str())
        .collect()
}

fn notes(losses: &[Loss]) -> Vec<&str> {
    losses
        .iter()
        .filter_map(|loss| match &loss.what {
            LossWhat::Note(note) => Some(note.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn json_with_numbers_loses_them_in_csv() {
    let (csv, losses) = emit(
        &Json,
        r#"[{"n": 1, "b": true, "z": null, "s": "x"}, {"n": 2.5, "b": false, "z": null, "s": "y"}]"#,
        &Csv,
    );
    assert_eq!(csv, "n,b,z,s\n1,true,,x\n2.5,false,,y\n");
    assert_eq!(
        kind_losses(&losses),
        [
            "data.number",
            "data.bool",
            "data.null",
            "data.number",
            "data.bool",
            "data.null"
        ]
    );
    assert!(losses.iter().all(|loss| loss.range.is_some()));
}

#[test]
fn a_shape_that_is_not_a_table_is_a_note() {
    let (csv, losses) = emit(&Json, PEOPLE_JSON, &Csv);
    assert!(csv.starts_with("name,born,fields,note\n"), "{csv}");
    assert!(
        csv.contains("Ada Lovelace,1815,\"[\"\"mathematics\"\"]\",\n"),
        "{csv}"
    );
    let listed = notes(&losses);
    assert!(listed.contains(&"a nested value is written as JSON text in one cell"));
    assert!(
        listed.contains(&"the rows do not all have the same keys; missing cells are written empty")
    );

    let (csv, losses) = emit(&Json, r#"{"a": "1"}"#, &Csv);
    assert_eq!(csv, "a\n1\n");
    assert_eq!(
        notes(&losses),
        ["values that are not in one array are written as rows"]
    );

    let (csv, losses) = emit(&Json, r#"[["x", "y"]]"#, &Csv);
    assert_eq!(csv, "value\n\"[\"\"x\"\", \"\"y\"\"]\"\n");
    assert_eq!(
        notes(&losses),
        [
            "a nested value is written as JSON text in one cell",
            "a row that is not an object is written as one cell named value"
        ]
    );
}

#[test]
fn ragged_csv_rows_are_reported_and_keyed() {
    let text = "a,b\n1,2,3\n4\n";
    assert_eq!(
        diagnostics(&Csv, text),
        [
            "this row has 3 cells and the header has 2; the extra cell is keyed \"column 3\"",
            "this row has 1 cell and the header has 2"
        ]
    );
    let (json, losses) = emit(&Csv, text, &Json);
    assert_eq!(losses, [] as [Loss; 0]);
    assert_eq!(
        json,
        "[\n  {\n    \"a\": \"1\",\n    \"b\": \"2\",\n    \"column 3\": \"3\"\n  },\n  {\n    \"a\": \"4\"\n  }\n]\n"
    );
}

#[test]
fn the_examples_render_from_the_graph() {
    let registry = registry();
    for (dialect, name, text, golden) in [
        (
            &Csv as &'static dyn Dialect,
            "people.csv",
            PEOPLE_CSV,
            PEOPLE_CSV_HTML,
        ),
        (&Json, "people.json", PEOPLE_JSON, PEOPLE_JSON_HTML),
    ] {
        let page = pipeline::html(&registry, dialect, name, text).expect("html");
        assert!(page.unrendered.is_empty(), "{:?}", page.unrendered);
        assert_eq!(page.html, golden, "{name}");
    }
}

#[test]
fn scalars_and_lists_render() {
    let registry = registry();
    let html = |text: &str| {
        pipeline::html(&registry, &Json, "x.json", text)
            .unwrap()
            .html
    };
    assert_eq!(html("\"a<b\""), "<p>a&lt;b</p>\n");
    assert_eq!(
        html("[1, [true]]"),
        "<ol>\n<li>1</li>\n<li><ol>\n<li>true</li>\n</ol>\n</li>\n</ol>\n"
    );
    assert_eq!(
        html("{\"k\": null}"),
        "<dl>\n<dt>k</dt>\n<dd>null</dd>\n</dl>\n"
    );
    assert_eq!(html(""), "");
}

/// On a site page a table scrolls in a `<div>` of its own, and a cell
/// holding a short value with a hyphen, such as a date, is kept on one
/// line; `lim compile` writes neither.
#[test]
fn a_site_table_scrolls_and_keeps_dates_together() {
    use liminal_dialect::html::{Links, Page, SiteOptions, render_into};
    let registry = registry();
    let csv = "title,finished\nMiddlemarch,2026-05-30\nLong-winded book title,\n";
    let resolved = pipeline::graph(&registry, &Csv, "r.csv", csv).expect("graph");
    let view = GraphView::new(&resolved.graph).expect("view");
    let document = view.documents().next().expect("one document");
    let mut page = Page::new(&registry, Links::Verbatim).with_site(SiteOptions::ALL);
    render_into(document, &mut page);
    assert_eq!(
        page.finish().html,
        "<div class=\"liminal-table\">\n<table>\n<thead>\n<tr><th>title</th><th>finished</th></tr>\n\
         </thead>\n<tbody>\n<tr><td>Middlemarch</td><td class=\"liminal-nowrap\">2026-05-30</td></tr>\n\
         <tr><td>Long-winded book title</td><td></td></tr>\n</tbody>\n</table>\n</div>\n"
    );
    let compiled = pipeline::html(&registry, &Csv, "r.csv", csv)
        .expect("renders")
        .html;
    assert!(compiled.starts_with("<table>") && !compiled.contains("liminal-"));
}

#[test]
fn kind_ids_do_not_collide() {
    assert_eq!(check_kind_ids(&[&DATA]), Ok(()));
}

#[test]
fn canonical_is_the_emitter_output() {
    assert_eq!(
        Csv.parse(PEOPLE_CSV).canonical().as_deref(),
        Some(PEOPLE_CSV)
    );
    assert_eq!(
        Json.parse(PEOPLE_JSON).canonical().as_deref(),
        Some(PEOPLE_JSON)
    );
}

/// A field: plain text, or text that needs quoting.
fn cell() -> impl Strategy<Value = String> {
    "[a-z ,\"\n\ré0]{0,8}"
}

/// A table of string cells: 1 to 4 keys, 0 to 5 rows.
fn table() -> impl Strategy<Value = (Vec<String>, Vec<Vec<String>>)> {
    (1usize..=4).prop_flat_map(|width| {
        (
            prop::collection::vec("[a-z]{1,4}", width),
            prop::collection::vec(prop::collection::vec(cell(), width), 0..=5),
        )
    })
}

fn csv_field(text: &str, alone: bool) -> String {
    if (alone && text.is_empty()) || text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Any table of strings with rows goes csv → json → csv and json →
    /// csv → json without loss. A header with no rows is its own canonical
    /// CSV, and JSON cannot carry it.
    #[test]
    fn tables_round_trip((keys, rows) in table()) {
        let alone = keys.len() == 1;
        let mut csv = String::new();
        let line = |cells: &[String]| {
            cells.iter().map(|c| csv_field(c, alone)).collect::<Vec<_>>().join(",") + "\n"
        };
        csv.push_str(&line(&keys));
        for row in &rows {
            csv.push_str(&line(row));
        }
        prop_assert_eq!(lossless(&Csv, &csv, &Csv), csv.clone());
        if rows.is_empty() {
            let (json, losses) = emit(&Csv, &csv, &Json);
            prop_assert_eq!(json, "[]\n");
            prop_assert_eq!(losses.len(), 1);
            return Ok(());
        }
        csv_round_trip(&csv);
        let json = lossless(&Csv, &csv, &Json);
        json_round_trip(&json);
    }
}
