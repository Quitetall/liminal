//! Citations formatted in a CSL style: any text read as a CSL-JSON
//! bibliography, as a style, or as the text around a cite formats without
//! a panic into one piece of HTML for each citation, and none of it runs
//! a script or links to one.

#![no_main]

use libfuzzer_sys::fuzz_target;
use liminal_cite::{Citation, Cite, Formatted, Style, format};
use serde_json::{Value, json};

/// Works with the variables most styles show: names, dates, titles,
/// pages and a URL.
fn works() -> Vec<Value> {
    vec![
        json!({
            "id": "a", "type": "book", "title": "A <i>book</i>",
            "author": [{"family": "Ames", "given": "Ann"}],
            "issued": {"date-parts": [[1999, 2]]}, "publisher": "P",
            "URL": "javascript:alert(1)",
        }),
        json!({
            "id": "b", "type": "article-journal", "title": "B",
            "author": [{"family": "Bo"}, {"literal": "Group"}],
            "container-title": "J", "page": "1-9", "volume": "2",
            "issued": {"date-parts": [[2001]]}, "DOI": "10.1/b",
        }),
    ]
}

fn cite<'a>(key: &'a str, prefix: &'a str, suffix: &'a str, suppress_author: bool) -> Cite<'a> {
    Cite {
        key,
        prefix,
        suffix,
        suppress_author,
    }
}

/// The tags the HTML of citations and bibliographies is written with.
const TAGS: [&str; 14] = [
    "span", "a", "em", "strong", "u", "del", "sup", "sub", "code", "br", "div", "section", "ol",
    "li",
];

/// Every piece of `formatted`, which formats `count` citations, is HTML
/// that runs nothing: each tag one of [`TAGS`], text written as text.
fn check(formatted: &Formatted, count: usize) {
    assert_eq!(formatted.citations.len(), count);
    assert_eq!(formatted.noted.len(), count);
    let bibliography = formatted.bibliography(Some("refs"));
    let notes = formatted.notes_html();
    let pieces = formatted
        .citations
        .iter()
        .chain(&formatted.notes)
        .chain(&formatted.entries)
        .chain(&bibliography)
        .chain(&notes);
    for piece in pieces {
        // Each link's URL as a browser reads it has a safe scheme or none.
        for (at, _) in piece.match_indices("href=\"") {
            let url = &piece[at + "href=\"".len()..];
            let url = &url[..url.find('"').unwrap_or(url.len())];
            assert!(
                !url.chars()
                    .any(|c| c.is_ascii_whitespace() || c.is_ascii_control()),
                "{url:?} in {piece}"
            );
            let head = url.find(['/', '?', '#']).map_or(url, |end| &url[..end]);
            if let Some(end) = head.find(':') {
                let scheme = head[..end].to_ascii_lowercase();
                assert!(
                    matches!(scheme.as_str(), "http" | "https" | "mailto" | "ftp"),
                    "{url:?} in {piece}"
                );
            }
        }
        for (at, _) in piece.match_indices('<') {
            let tag = piece[at + 1..]
                .trim_start_matches('/')
                .split([' ', '>'])
                .next()
                .unwrap_or("");
            assert!(TAGS.contains(&tag), "<{tag} in {piece}");
        }
    }
    for citation in &formatted.citations {
        assert!(
            citation.starts_with("<span class=\"citation\""),
            "{citation}"
        );
        assert!(citation.ends_with("</span>"), "{citation}");
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&pick, rest)) = data.split_first() else {
        return;
    };
    let text = String::from_utf8_lossy(rest);
    let text = text.as_ref();
    let fixed = works();
    match pick % 3 {
        0 => {
            // The text as a bibliography, every work of it cited, in the
            // text and in a footnote.
            let (items, _) = liminal_cite::csljson::items(text);
            let works: Vec<&Value> = items.iter().map(|item| &item.csl).collect();
            let citations: Vec<Citation<'_>> = items
                .iter()
                .enumerate()
                .map(|(at, item)| Citation {
                    cites: vec![cite(&item.key, "see", ", p. 3", at % 2 == 1)],
                    note: (at % 3 == 2).then_some(at),
                })
                .collect();
            if let Ok(formatted) = format(&citations, &works, None, None) {
                check(&formatted, citations.len());
            }
        }
        1 => {
            // The text as a style.
            let Ok(style) = Style::read(text) else {
                return;
            };
            let works: Vec<&Value> = fixed.iter().collect();
            let citations = [
                Citation {
                    cites: vec![cite("a", "", ", chap. 2", false), cite("b", "", "", false)],
                    note: None,
                },
                Citation {
                    cites: vec![cite("b", "", "", true)],
                    note: Some(1),
                },
                Citation {
                    cites: vec![cite("missing", "", "", false)],
                    note: None,
                },
            ];
            if let Ok(formatted) = format(&citations, &works, Some(&style), Some("de-DE")) {
                check(&formatted, citations.len());
            }
        }
        _ => {
            // The text around a cite, and as its key and language.
            let works: Vec<&Value> = fixed.iter().collect();
            let citations = [
                Citation {
                    cites: vec![cite("a", text, text, pick & 4 != 0)],
                    note: None,
                },
                Citation {
                    cites: vec![cite(text, "", "", false), cite("b", text, "", false)],
                    note: (pick & 8 != 0).then_some(0),
                },
            ];
            let lang = (pick & 16 != 0).then_some(text);
            if let Ok(formatted) = format(&citations, &works, None, lang) {
                check(&formatted, citations.len());
            }
        }
    }
});
