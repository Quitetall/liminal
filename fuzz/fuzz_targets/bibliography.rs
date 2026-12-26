//! Bibliographies: any text read as a BibTeX file gives a CSL item for
//! each entry, its `id` the entry's key; any text read as CSL-JSON gives
//! items whose objects are written where they say; and any text as each
//! field of an entry converts. Each item says what it is in a few words.

#![no_main]

use std::sync::{Arc, OnceLock};

use libfuzzer_sys::fuzz_target;
use liminal_dialect::Registry;
use liminal_workspace::{AnalyzeOptions, analyze};
use serde_json::Value;

/// The fields that are read as more than text: names, dates, pages,
/// titles and the ones a CSL type depends on.
const FIELDS: [&str; 14] = [
    "author",
    "editor",
    "title",
    "subtitle",
    "booktitle",
    "journal",
    "date",
    "year",
    "month",
    "day",
    "pages",
    "number",
    "type",
    "langid",
];

fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(liminal_workspace::dialects)
}

fn check(item: &liminal_cite::Item, text: &str) {
    assert_eq!(item.csl["id"], Value::String(item.key.clone()));
    assert!(item.csl["type"].is_string());
    assert!(item.range.start < item.range.end && item.range.end <= text.len());
    let _ = liminal_cite::summary(&item.csl);
}

fuzz_target!(|data: &[u8]| {
    let Some((&pick, rest)) = data.split_first() else {
        return;
    };
    let text = String::from_utf8_lossy(rest);
    let text = text.as_ref();
    match pick % 3 {
        0 => {
            let file = analyze(
                registry(),
                "refs.bib",
                Arc::from(text),
                liminal_grammar::bibtex(),
                &AnalyzeOptions::default(),
            );
            assert!(file.bibliography);
            for item in &file.works {
                check(item, text);
                assert!(text[item.range.clone()].starts_with('@'));
            }
        }
        1 => {
            let (items, unread) = liminal_cite::csljson::items(text);
            for item in &items {
                assert!(text[item.range.clone()].starts_with('{'));
                assert!(text[item.range.clone()].ends_with('}'));
                let _ = liminal_cite::summary(&item.csl);
            }
            for unread in &unread {
                assert!(unread.range.end <= text.len());
            }
        }
        _ => {
            let kind =
                ["article", "book", "thesis", "misc", "inproceedings"][usize::from(pick / 3) % 5];
            let fields: Vec<(String, String)> = FIELDS
                .iter()
                .map(|field| ((*field).to_owned(), text.to_owned()))
                .collect();
            let csl = liminal_cite::bibtex::item(kind, "key", &fields);
            assert_eq!(csl["id"], "key");
            let _ = liminal_cite::summary(&csl);
        }
    }
});
