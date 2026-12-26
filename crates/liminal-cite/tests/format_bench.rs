//! Timings of formatting a page's citations: a page that cites one work,
//! and one with 200 citations of 100 works, in the default author-date
//! style and in a note style. Each format reads the style and the locale
//! anew, so the first is what every page that cites pays.
//!
//! Ignored by default. Run it in release:
//!
//! ```text
//! cargo test --release -p liminal-cite --test format_bench -- --ignored --nocapture
//! ```
//!
//! The budgets, and the times measured, are in `BENCH.md`.

use std::time::{Duration, Instant};

use liminal_cite::{Citation, Cite, Style, format};
use serde_json::{Value, json};

/// `count` works, each by its own author, of five kinds.
fn works(count: usize) -> Vec<Value> {
    (0..count)
        .map(|at| {
            let kind = ["book", "article-journal", "chapter", "report", "webpage"][at % 5];
            json!({
                "id": format!("w{at}"),
                "type": kind,
                "title": format!("A work on the subject numbered {at}"),
                "author": [{"family": format!("Author{}", at % 37), "given": "Ann"}],
                "container-title": "A Journal",
                "publisher": "A Press",
                "page": "1-20",
                "volume": "3",
                "issued": {"date-parts": [[1950 + at % 70]]},
                "URL": format!("https://example.org/{at}"),
            })
        })
        .collect()
}

/// The best time of `runs` runs of `run`.
fn best(runs: usize, mut run: impl FnMut()) -> Duration {
    (0..runs)
        .map(|_| {
            let start = Instant::now();
            run();
            start.elapsed()
        })
        .min()
        .unwrap_or_default()
}

#[test]
#[ignore = "a timing run: in release"]
fn one_citation_and_many() {
    let works = works(100);
    let all: Vec<&Value> = works.iter().collect();
    let keys: Vec<String> = (0..100).map(|at| format!("w{at}")).collect();
    let many: Vec<Citation<'_>> = (0..200)
        .map(|at| Citation {
            cites: vec![Cite {
                key: &keys[(at * 7) % 100],
                prefix: "",
                suffix: if at % 3 == 0 { ", p. 4" } else { "" },
                suppress_author: false,
            }],
            note: (at % 10 == 9).then_some(at),
        })
        .collect();
    let one = &many[..1];
    let note = Style::read(include_str!("format/note.csl")).expect("a style");
    let mut times = Vec::new();
    for (name, style) in [("author-date", None), ("note", Some(&note))] {
        let single = best(10, || {
            format(one, &all[..1], style, None).expect("formatted");
        });
        let page = best(5, || {
            format(&many, &all, style, None).expect("formatted");
        });
        println!(
            "{name}: one citation {:.1} ms; 200 citations of 100 works {:.1} ms",
            single.as_secs_f64() * 1e3,
            page.as_secs_f64() * 1e3
        );
        times.push((single, page));
    }
    if cfg!(debug_assertions) {
        println!("debug build: budgets are for release builds");
        return;
    }
    for (single, page) in times {
        assert!(single < Duration::from_millis(5), "one citation {single:?}");
        assert!(page < Duration::from_millis(100), "a page {page:?}");
    }
}
