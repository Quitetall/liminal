//! Regressions from using `lim` on real files: each test is one finding,
//! and failed before its fix.

use liminal_data::{Csv, DATA, Json};
use liminal_dialect::emit::{Loss, LossWhat, convert};
use liminal_dialect::schema::check;
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};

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

fn notes(losses: &[Loss]) -> Vec<&str> {
    losses
        .iter()
        .filter_map(|loss| match &loss.what {
            LossWhat::Note(note) => Some(note.as_str()),
            _ => None,
        })
        .collect()
}

fn diagnostics(dialect: &'static dyn Dialect, text: &str) -> Vec<String> {
    dialect
        .parse(text)
        .diagnostics()
        .into_iter()
        .map(|d| d.message)
        .collect()
}

fn canonical(dialect: &'static dyn Dialect, text: &str) -> String {
    dialect.parse(text).canonical().expect("a canonical form")
}

fn html(dialect: &'static dyn Dialect, text: &str) -> String {
    let registry = registry();
    let page = pipeline::html(&registry, dialect, "input", text).expect("html");
    assert!(page.unrendered.is_empty(), "{:?}", page.unrendered);
    page.html
}

/// The keys of every object member in `json`, in order, as JSON writes
/// them on their own lines.
fn json_keys(json: &str) -> Vec<&str> {
    json.lines()
        .filter_map(|line| line.trim_start().strip_prefix('"'))
        .filter_map(|rest| rest.split_once("\": ").map(|(key, _)| key))
        .collect()
}

// Finding 11 and 82: a header with no rows below it is content.
#[test]
fn a_header_without_rows_is_kept() {
    for text in ["a,b\n", "0,0.5,0.25,0.125\n", "name\n"] {
        assert!(diagnostics(&Csv, text).is_empty(), "{text:?}");
        assert_eq!(canonical(&Csv, text), text);
        let (csv, losses) = emit(&Csv, text, &Csv);
        assert_eq!(csv, text);
        assert!(losses.is_empty(), "{text:?}: {losses:?}");

        let (json, losses) = emit(&Csv, text, &Json);
        assert_eq!(json, "[]\n");
        assert_eq!(
            notes(&losses),
            ["the header row is not written; JSON keeps only the keys of the rows"],
            "{text:?}"
        );
    }
    assert!(
        html(&Csv, "a,b\n").starts_with("<table>\n<thead>\n<tr><th>a</th><th>b</th></tr>"),
        "{}",
        html(&Csv, "a,b\n")
    );
}

#[test]
fn header_cells_no_row_reaches_are_kept() {
    let text = "a,b,c\n1\n2,3\n";
    assert_eq!(canonical(&Csv, text), "a,b,c\n1,,\n2,3,\n");
    let (_, losses) = emit(&Csv, text, &Json);
    assert!(
        notes(&losses)
            .contains(&"the header row is not written; JSON keeps only the keys of the rows"),
        "{losses:?}"
    );
    // A header that a row fills is carried by the row's keys.
    let (_, losses) = emit(&Csv, "a,b\n1,2\n3\n", &Json);
    assert!(losses.is_empty(), "{losses:?}");
}

// Finding 12: a comment never becomes a member or an element.
#[test]
fn comments_are_skipped_whole() {
    const SKIPPED: &str = "comments are not JSON; this comment is skipped";
    let tsconfig = "{\n  \"strict\": true\n  // \"noEmit\": true,\n}\n";
    assert_eq!(canonical(&Json, tsconfig), "{\n  \"strict\": true\n}\n");
    assert_eq!(diagnostics(&Json, tsconfig), [SKIPPED]);

    let block = "{\"a\": 1 /* , \"b\": 2 */}";
    assert_eq!(canonical(&Json, block), "{\n  \"a\": 1\n}\n");
    assert_eq!(diagnostics(&Json, block), [SKIPPED]);

    let array = "[1, 2 /* , 3 */]";
    assert_eq!(canonical(&Json, array), "[\n  1,\n  2\n]\n");
    assert_eq!(diagnostics(&Json, array), [SKIPPED]);

    let (json, losses) = emit(&Json, array, &Json);
    assert_eq!(json, "[\n  1,\n  2\n]\n");
    assert_eq!(losses, [] as [Loss; 0]);

    assert_eq!(canonical(&Json, "// x\n[/* 3, */ 4] // 5"), "[\n  4\n]\n");
    assert_eq!(canonical(&Json, "[1, /*/ 2, */ 3]"), "[\n  1,\n  3\n]\n");

    let open = "[1 /* 2, 3]";
    assert_eq!(canonical(&Json, open), "[\n  1\n]\n");
    assert_eq!(
        diagnostics(&Json, open),
        [
            "array is not closed",
            "comments are not JSON; this comment is not closed, so the rest of the text is skipped"
        ]
    );

    // Unexpected text before a comment does not swallow the comment's start.
    assert_eq!(canonical(&Json, "[@// 3\n4]"), "[\n  4\n]\n");
    assert_eq!(
        canonical(&Json, "{\"a\": 1, @// \"b\": 2\n}"),
        "{\n  \"a\": 1\n}\n"
    );
}

/// Text the diagnostics say is skipped is skipped, and the members they do
/// not mention are kept.
#[test]
fn skipped_text_is_what_the_diagnostics_say() {
    assert_eq!(
        diagnostics(&Json, "{\"a\": 1, @ \"b\": 2}"),
        ["unexpected text is skipped"]
    );
    assert_eq!(
        canonical(&Json, "{\"a\": 1, @ \"b\": 2}"),
        "{\n  \"a\": 1,\n  \"b\": 2\n}\n"
    );
    assert_eq!(
        diagnostics(&Json, "{\"a\": 1, [2] \"b\": 2}"),
        ["a value without a member name is skipped"]
    );
    assert_eq!(
        diagnostics(&Json, "{1: 2, \"a\": 3}"),
        ["a member name must be a string; this member is skipped"]
    );
    assert_eq!(canonical(&Json, "{1: 2, \"a\": 3}"), "{\n  \"a\": 3\n}\n");
}

// Finding 15: the JSON emitter writes only JSON.
#[test]
fn numbers_json_cannot_write_are_strings_and_lost() {
    let text = "[01, 1., 1e, -, -01.0, 1.e5]";
    let (json, losses) = emit(&Json, text, &Json);
    assert_eq!(
        json,
        "[\n  \"01\",\n  \"1.\",\n  \"1e\",\n  \"-\",\n  \"-01.0\",\n  \"1.e5\"\n]\n"
    );
    assert_eq!(
        notes(&losses),
        ["a number JSON cannot write is written as a string"; 6]
    );
    let (json, losses) = emit(&Json, "[0, -0.5e+3, 12]", &Json);
    assert_eq!(json, "[\n  0,\n  -0.5e+3,\n  12\n]\n");
    assert_eq!(losses, [] as [Loss; 0]);
    // CSV cells are strings; a number from CSV is never a JSON number.
    let (json, losses) = emit(&Csv, "n\n01\n", &Json);
    assert_eq!(json, "[\n  {\n    \"n\": \"01\"\n  }\n]\n");
    assert_eq!(losses, [] as [Loss; 0]);
}

// Finding 14: a short row does not turn the table into lists.
#[test]
fn ragged_rows_still_render_as_a_table() {
    let text = "name,size\nalpha,1\nbeta,2\ngamma\n";
    assert_eq!(
        diagnostics(&Csv, text),
        ["this row has 1 cell and the header has 2"]
    );
    let page = html(&Csv, text);
    assert_eq!(
        page,
        "<table>\n<thead>\n<tr><th>name</th><th>size</th></tr>\n</thead>\n<tbody>\n\
         <tr><td>alpha</td><td>1</td></tr>\n\
         <tr><td>beta</td><td>2</td></tr>\n\
         <tr><td>gamma</td><td></td></tr>\n\
         </tbody>\n</table>\n"
    );
    let page = html(&Csv, "a,b\n1,2,3\n4\n");
    assert!(
        page.starts_with("<table>\n<thead>\n<tr><th>a</th><th>b</th><th>column 3</th></tr>"),
        "{page}"
    );
    assert!(
        page.contains("<tr><td>4</td><td></td><td></td></tr>"),
        "{page}"
    );
    // Every row short of the header still shows every header column.
    let page = html(&Csv, "a,b,c\n1\n");
    assert!(
        page.contains("<th>c</th>") && page.contains("<tr><td>1</td><td></td><td></td></tr>"),
        "{page}"
    );
    // Objects whose keys are in a different order are not a table.
    assert!(html(&Json, r#"[{"a": "1", "b": "2"}, {"b": "3", "a": "4"}]"#).starts_with("<ol>"));
}

// Finding 19: a different member order is named as what it is.
#[test]
fn a_different_member_order_is_not_called_missing_cells() {
    let (csv, losses) = emit(&Json, r#"[{"a":"1","b":"2"},{"b":"3","a":"4"}]"#, &Csv);
    assert_eq!(csv, "a,b\n1,2\n4,3\n");
    assert_eq!(
        notes(&losses),
        ["row 2 has its members in a different order; they are written in column order"]
    );

    let (csv, losses) = emit(&Json, r#"[{"a":"1","b":"2"},{"a":"3"}]"#, &Csv);
    assert_eq!(csv, "a,b\n1,2\n3,\n");
    assert_eq!(
        notes(&losses),
        ["the rows do not all have the same keys; missing cells are written empty"]
    );
}

// Finding 22 and 47: made-up keys never collide, and counts read right.
#[test]
fn made_up_keys_are_unused_names() {
    let text = "x,column 3\n1,2,3\n";
    assert_eq!(
        diagnostics(&Csv, text),
        ["this row has 3 cells and the header has 2; the extra cell is keyed \"column 4\""]
    );
    let (json, losses) = emit(&Csv, text, &Json);
    assert_eq!(losses, [] as [Loss; 0]);
    assert_eq!(json_keys(&json), ["x", "column 3", "column 4"]);

    let text = "a,column 3\n1,2,3,4\n5,6,7\n";
    assert_eq!(
        diagnostics(&Csv, text),
        [
            "this row has 4 cells and the header has 2; the extra cells are keyed \"column 4\" and \"column 5\"",
            "this row has 3 cells and the header has 2; the extra cell is keyed \"column 4\"",
        ]
    );
    let (json, _) = emit(&Csv, text, &Json);
    assert_eq!(
        json_keys(&json),
        [
            "a", "column 3", "column 4", "column 5", "a", "column 3", "column 4"
        ]
    );

    assert_eq!(
        diagnostics(&Csv, "a\n1,2,3,4,5\n"),
        [
            "this row has 5 cells and the header has 1 cell; the extra cells are keyed \"column 2\", \"column 3\", \"column 4\" and 1 more"
        ]
    );
    assert_eq!(
        diagnostics(&Csv, "a,b\n1\n"),
        ["this row has 1 cell and the header has 2"]
    );
}

// Finding 89: the cap keeps the first problems in source order.
#[test]
fn the_diagnostic_cap_keeps_the_first_problems() {
    let text = "[".repeat(1000);
    let list = Json.parse(&text).diagnostics();
    assert_eq!(list.len(), 101);
    let starts: Vec<usize> = list.iter().map(|d| d.range.start).collect();
    assert_eq!(starts, (0..=100).collect::<Vec<_>>());
    assert_eq!(list[0].message, "array is not closed");
    assert_eq!(
        list[100].message,
        "more problems follow; they are not reported"
    );
}
