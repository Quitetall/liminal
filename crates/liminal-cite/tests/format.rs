//! Citations and bibliographies are formatted as Pandoc formats them: for
//! the citations of `format/author-date.md` and `format/note.md`, with the
//! works of `format/refs.json`, the HTML [`liminal_cite::format`] gives is
//! Pandoc's, but for how a note style's notes are numbered and linked:
//! Liminal keeps them apart from a page's footnotes.
//!
//! To make Pandoc's HTML again (with Pandoc 3.11; only its output is used,
//! never its code), in `crates/liminal-cite/tests/format`:
//!
//! ```sh
//! pandoc author-date.md --citeproc --bibliography refs.json \
//!     --csl "$WEAVON_DATA/data/csl/weavon-author-date.csl" \
//!     -M link-citations=true -t html --wrap=none > author-date.html
//! pandoc note.md --citeproc --bibliography refs.json --csl note.csl \
//!     -M link-citations=true -t html --wrap=none > note.html
//! ```
//!
//! where `$WEAVON_DATA` is the source of the `weavon-data` crate, whose
//! default style the citation processor uses when no style is given.

use liminal_cite::{Citation, Cite, Style, format};
use serde_json::Value;

fn works() -> Vec<Value> {
    serde_json::from_str(include_str!("format/refs.json")).expect("the works")
}

fn cite<'a>(key: &'a str, prefix: &'a str, suffix: &'a str) -> Cite<'a> {
    Cite {
        key,
        prefix,
        suffix,
        suppress_author: false,
    }
}

fn citation<'a>(cites: Vec<Cite<'a>>, note: Option<usize>) -> Citation<'a> {
    Citation { cites, note }
}

/// The spans of class `citation` in `html`, in order, each whole.
fn citation_spans(html: &str) -> Vec<&str> {
    let mut spans = Vec::new();
    let mut from = 0;
    while let Some(at) = html[from..].find("<span class=\"citation\"") {
        let start = from + at;
        let mut depth = 0usize;
        let mut end = start;
        while end < html.len() {
            if html[end..].starts_with("<span") {
                depth += 1;
                end += "<span".len();
            } else if html[end..].starts_with("</span>") {
                depth -= 1;
                end += "</span>".len();
                if depth == 0 {
                    break;
                }
            } else {
                end += html[end..].chars().next().map_or(1, char::len_utf8);
            }
        }
        spans.push(&html[start..end]);
        from = end;
    }
    spans
}

/// The bibliography of Pandoc's `html`, the `refs` div, its lines joined.
fn bibliography(html: &str) -> String {
    let start = html.find("<div id=\"refs\"").expect("a bibliography");
    let end = html[start..]
        .find("</div>\n</div>")
        .map_or(html.len(), |at| start + at + "</div>\n</div>".len());
    html[start..end].replace('\n', "")
}

#[test]
fn author_date_citations_and_bibliography_are_pandocs() {
    let works = works();
    let works: Vec<&Value> = works.iter().collect();
    let citations = [
        citation(
            vec![cite("knuth84", "see", ", p. 3"), cite("turing36", "", "")],
            None,
        ),
        citation(
            vec![Cite {
                suppress_author: true,
                ..cite("turing36", "", "")
            }],
            None,
        ),
        citation(vec![cite("knuth84", "", ", chap. 2")], None),
        citation(vec![cite("doe20a", "", ""), cite("doe20b", "", "")], None),
        citation(vec![cite("doe20b", "", ", pp. 4-5, and elsewhere")], None),
    ];
    let formatted = format(&citations, &works, None, None).expect("formatted");
    let pandoc = include_str!("format/author-date.html");
    assert_eq!(formatted.citations, citation_spans(pandoc));
    assert_eq!(formatted.noted, [false; 5]);
    assert_eq!(formatted.notes, Vec::<String>::new());
    assert_eq!(
        formatted
            .bibliography(Some("refs"))
            .map(|html| html.replace('\n', "")),
        Some(bibliography(pandoc))
    );
    assert_eq!(formatted.warnings, Vec::<String>::new());
}

#[test]
fn a_note_styles_citations_and_notes_are_pandocs() {
    let works = works();
    let works: Vec<&Value> = works.iter().collect();
    let style = Style::read(include_str!("format/note.csl")).expect("a style");
    // In Pandoc's order: a footnote's citation where it is referred to.
    let citations = [
        citation(vec![cite("knuth84", "", ", p. 3")], None),
        citation(vec![cite("turing36", "", "")], Some(1)),
        citation(vec![cite("turing36", "", ""), cite("doe20a", "", "")], None),
    ];
    let formatted = format(&citations, &works, Some(&style), Some("en-US")).expect("formatted");
    let pandoc = include_str!("format/note.html");
    let spans = citation_spans(pandoc);
    let reference = |key: &str, number: usize| {
        format!(
            "<span class=\"citation\" data-cites=\"{key}\"><a href=\"#citation-note-{number}\" \
             id=\"citation-noteref-{number}\" class=\"citation-note-ref\" \
             role=\"doc-noteref\"><sup>{number}</sup></a></span>"
        )
    };
    assert_eq!(
        formatted.citations,
        [
            reference("knuth84", 1),
            spans[2].to_owned(),
            reference("turing36 doe20a", 2),
        ]
    );
    assert_eq!(formatted.noted, [true, false, true]);
    // Pandoc's notes 1 and 3; its note 2 is the footnote.
    let note = |number: usize| {
        let start = pandoc
            .find(&format!("<li id=\"fn{number}\"><p>"))
            .expect("a note")
            + format!("<li id=\"fn{number}\"><p>").len();
        let end = start
            + pandoc[start..]
                .find(&format!("<a href=\"#fnref{number}\""))
                .expect("a back link");
        pandoc[start..end].to_owned()
    };
    assert_eq!(formatted.notes, [note(1), note(3)]);
    assert_eq!(
        formatted
            .bibliography(Some("refs"))
            .map(|html| html.replace('\n', "")),
        Some(bibliography(pandoc))
    );
}

#[test]
fn a_style_that_is_not_one_says_why() {
    assert!(Style::read("<style/>").is_err());
    assert!(Style::read("not XML").is_err());
    assert!(Style::read(include_str!("format/note.csl")).is_ok());
}

#[test]
fn no_citations_give_nothing() {
    let formatted = format(&[], &[], None, None).expect("formatted");
    assert_eq!(formatted.citations, Vec::<String>::new());
    assert_eq!(formatted.bibliography(Some("refs")), None);
    assert_eq!(formatted.notes_html(), None);
}
