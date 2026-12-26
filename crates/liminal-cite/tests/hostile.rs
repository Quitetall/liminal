//! Fields written to be costly convert in time near their length: names
//! of many words and `and`s, TeX of many accents, groups and commands that
//! never close, and titles of many words to case. A cost quadratic in a
//! field of a megabyte would take minutes.

use std::time::{Duration, Instant};

use serde_json::Value;

/// About a megabyte of `piece`.
fn mega(piece: &str) -> String {
    piece.repeat((1 << 20) / piece.len().max(1))
}

fn convert(field: &str, value: &str) -> (Value, Duration) {
    let fields = vec![(field.to_owned(), value.to_owned())];
    let started = Instant::now();
    let item = liminal_cite::bibtex::item("article", "k", &fields);
    let summary = liminal_cite::summary(&item);
    let _ = summary;
    (item, started.elapsed())
}

#[test]
fn costly_fields_convert_in_time_near_their_length() {
    let cases = [
        ("author", mega("a ")),
        ("author", format!("{}, X", mega("{van} "))),
        ("author", mega("A and ")),
        ("author", mega("{\\'e} ")),
        ("author", mega("Last, ")),
        ("title", mega("\\'{")),
        ("title", mega("{")),
        ("title", mega("}")),
        ("title", format!("${}", mega("x\\"))),
        ("title", mega("\\emph{")),
        ("title", mega("\\href{")),
        ("title", mega("Word ")),
        ("title", mega("A: ")),
        ("title", mega("``'")),
        ("title", mega("---")),
        ("date", mega("1-")),
        ("pages", mega("1--")),
    ];
    for (field, value) in &cases {
        let (item, took) = convert(field, value);
        assert_eq!(item["id"], "k");
        assert!(
            took < Duration::from_secs(10),
            "{field} of {:?}…: {took:?}",
            &value[..20]
        );
    }
}

#[test]
fn a_csl_json_file_of_many_items_reads_in_time_near_its_length() {
    let item = r#"{"id": "k", "title": "T", "author": [{"family": "F"}]},"#;
    let text = format!("[{}{{\"id\": \"last\"}}]", mega(item));
    let started = Instant::now();
    let (items, unread) = liminal_cite::csljson::items(&text);
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(unread, [] as [liminal_cite::csljson::Unread; 0]);
    assert_eq!(items.last().map(|item| item.key.as_str()), Some("last"));
}
