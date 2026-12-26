//! A site's citations and bibliographies are formatted as Pandoc formats
//! them. `citations/page.html` is Pandoc's HTML for `citations/page.md`
//! with the works of `liminal-cite`'s `tests/format/refs.json` (only its
//! output is used, never its code). To make it again, with Pandoc 3.11, in
//! `crates/liminal-cli/tests/citations`:
//!
//! ```sh
//! pandoc page.md --citeproc --bibliography ../../../liminal-cite/tests/format/refs.json \
//!     --csl "$WEAVON_DATA/data/csl/weavon-author-date.csl" \
//!     -M link-citations=true -t html --wrap=none > page.html
//! ```
//!
//! where `$WEAVON_DATA` is the source of the `weavon-data` crate, whose
//! author-date style a site formats citations in when no style is named.

use std::process::{Command, Output};

use camino::Utf8PathBuf;

const REFS: &str = include_str!("../../liminal-cite/tests/format/refs.json");
const NOTE_STYLE: &str = include_str!("../../liminal-cite/tests/format/note.csl");

/// A directory to build, removed when dropped.
struct Project(Utf8PathBuf);

impl Project {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let dir = Utf8PathBuf::from_path_buf(std::env::temp_dir())
            .unwrap()
            .join(format!("lim-citations-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (file, text) in files {
            std::fs::write(dir.join(file), text).unwrap();
        }
        Self(dir)
    }

    fn lim(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_lim"))
            .args(args)
            .current_dir(&self.0)
            .env("NO_COLOR", "1")
            .output()
            .unwrap()
    }

    /// The page `page` of the site built into `out`.
    fn built(&self, page: &str) -> String {
        let output = self.lim(&["build", "--out", "out"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        std::fs::read_to_string(self.0.join("out").join(page)).unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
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

/// The bibliography entries of `html`, each on one line.
fn entries(html: &str) -> Vec<String> {
    html.match_indices("<div id=\"ref-")
        .map(|(start, _)| {
            let end = start + html[start..].find("</div>").unwrap() + "</div>".len();
            html[start..end].replace('\n', "")
        })
        .collect()
}

#[test]
fn citations_and_entries_are_pandocs() {
    let project = Project::new(
        "pandoc",
        &[
            (
                "Liminal.toml",
                "[build]\nmarkdown = \"gfmx\"\n\n[cite]\nbibliography = [\"refs.json\"]\n",
            ),
            ("refs.json", REFS),
            ("page.md", include_str!("citations/page.md")),
        ],
    );
    let page = project.built("page.html");
    let pandoc = include_str!("citations/page.html");
    assert_eq!(citation_spans(&page), citation_spans(pandoc));
    assert_eq!(entries(&page), entries(pandoc));
    // The bibliography is in the div `refs`, after what is written there,
    // a list of the entries alone.
    let refs = page.find("<div id=\"refs\">").expect("the div refs");
    let list = page[refs..]
        .find("<div class=\"references csl-bib-body hanging-indent\" role=\"list\">")
        .expect("the bibliography in the div")
        + refs;
    assert!(page[refs..list].contains("<p>Works cited.</p>"), "{page}");
    assert_eq!(page.matches("<div id=\"ref-").count(), 4);
}

#[test]
fn a_note_styles_citations_are_notes_after_the_footnotes() {
    let project = Project::new(
        "notes",
        &[
            (
                "Liminal.toml",
                "[site]\nlang = \"en-US\"\n\n[build]\nmarkdown = \"gfmx\"\n\n\
                 [cite]\nbibliography = [\"refs.json\"]\nstyle = \"note.csl\"\n",
            ),
            ("refs.json", REFS),
            ("note.csl", NOTE_STYLE),
            (
                "page.md",
                "# Notes\n\nKnuth [@knuth84], and Turing [see @turing36].\nA footnote.[^a]\n\n\
                 [^a]: Its citation [@doe20a].\n",
            ),
        ],
    );
    let page = project.built("page.html");
    // As Pandoc writes a note: the space before it goes, and the
    // punctuation after it comes before it.
    let note = |key: &str, number: usize| {
        format!(
            "<span class=\"citation\" data-cites=\"{key}\"><a href=\"#citation-note-{number}\" \
             id=\"citation-noteref-{number}\" class=\"citation-note-ref\" \
             role=\"doc-noteref\"><sup>{number}</sup></a></span>"
        )
    };
    let text = format!(
        "<p>Knuth,{} and Turing.{}\nA footnote.",
        note("knuth84", 1),
        note("turing36", 2)
    );
    assert!(page.contains(&text), "{page}");
    // The footnote's citation is written there, as a note's text.
    let footnotes = page
        .find("<section class=\"footnotes\"")
        .expect("footnotes");
    let notes = page
        .find("<section class=\"citation-notes\" role=\"doc-endnotes\">")
        .expect("the citations' notes");
    let bibliography = page
        .find("<div id=\"refs\" class=\"references csl-bib-body\"")
        .expect("the bibliography");
    assert!(footnotes < notes && notes < bibliography, "{page}");
    assert!(
        page[footnotes..notes].contains("Jane Doe, Richard Roe"),
        "{page}"
    );
    assert!(page[notes..bibliography].contains(
        "<li id=\"citation-note-1\"><a href=\"#ref-knuth84\" role=\"doc-biblioref\">\
         Donald E. Knuth, <em>The TeXbook</em></a>."
    ));
    assert_eq!(page.matches("<div id=\"ref-").count(), 3);
}

#[test]
fn a_style_that_is_not_one_is_a_problem_and_the_default_is_used() {
    let project = Project::new(
        "bad-style",
        &[
            (
                "Liminal.toml",
                "[build]\nmarkdown = \"gfmx\"\n\n[cite]\nbibliography = [\"refs.json\"]\n\
                 style = \"bad.csl\"\n",
            ),
            ("refs.json", REFS),
            ("bad.csl", "<style/>\n"),
            ("page.md", "# A\n\nText [@knuth84].\n"),
        ],
    );
    let output = project.lim(&["check"]);
    let said = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(4), "{said}");
    assert!(
        said.contains("Liminal.toml:6:1: error[L0307]: `[cite] style` names bad.csl"),
        "{said}"
    );
    let page = project.built("page.html");
    assert!(page.contains("(<a href=\"#ref-knuth84\" role=\"doc-biblioref\">Knuth 1984</a>)"));
}

#[test]
fn a_query_finds_the_sections_that_cite_a_work() {
    let project = Project::new(
        "query",
        &[
            ("Liminal.toml", "[build]\nmarkdown = \"gfmx\"\n"),
            (
                "refs.bib",
                "@book{k, title = {T}, year = 2020}\n@book{j, title = {U}, year = 2021}\n",
            ),
            (
                "a.md",
                "# A\n\n## One\n\nText [@k].\n\n## Two\n\nMore [see @j; -@k].\n\n## Three\n\nNone.\n",
            ),
        ],
    );
    let texts = |query: &str| -> Vec<String> {
        let output = project.lim(&["query", query, "--format", "json"]);
        let found: serde_json::Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&output.stderr)));
        found
            .as_array()
            .unwrap()
            .iter()
            .map(|element| element["text"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(texts("kind:heading cites:k"), ["A", "One", "Two"]);
    assert_eq!(texts("kind:heading cites:@j"), ["A", "Two"]);
    assert_eq!(texts("kind:heading -cites:k,j"), ["Three"]);
    // An @ alone names no work.
    let output = project.lim(&["query", "cites:@"]);
    let said = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{said}");
    assert!(said.contains("`cites:` needs the key of a work"), "{said}");
}
