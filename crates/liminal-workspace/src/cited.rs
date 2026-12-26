//! A page's citations formatted in a CSL style, with its bibliography, as
//! a site shows them (see [`liminal_cite::format()`]).

use std::borrow::Cow;
use std::collections::BTreeSet;

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cite::{Formatted, Style};
use liminal_dialect::{Code, Problem};
use serde_json::Value;

use crate::{FileAnalysis, Workspace};

/// [`format_citations`] for each of `files`, pages of `workspace`, in
/// their order, on as many threads as pay: formatting a page's citations
/// reads the style and the locale anew. `shown` gives the name of the file
/// each page's problems are in.
#[must_use]
pub fn format_pages(
    workspace: &Workspace,
    files: &[&FileAnalysis],
    style: Option<&Style>,
    lang: Option<&str>,
    shown: &(dyn Fn(&str) -> Utf8PathBuf + Sync),
) -> Vec<(Option<Formatted>, Vec<Problem>)> {
    let one =
        |file: &&FileAnalysis| format_citations(workspace, file, style, lang, &shown(&file.name));
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .min(files.len());
    if threads <= 1 {
        return files.iter().map(one).collect();
    }
    let part = files.len().div_ceil(threads);
    std::thread::scope(|scope| {
        let running: Vec<_> = files
            .chunks(part)
            .map(|files| scope.spawn(move || files.iter().map(one).collect::<Vec<_>>()))
            .collect();
        running
            .into_iter()
            .flat_map(|thread| {
                thread
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    })
}

/// The citations of `file`, a page of `workspace`, in the order of
/// [`FileAnalysis::citations`], formatted in `style`, or else the citation
/// processor's default author-date style, in the language `lang` (a BCP 47
/// tag such as `en-US`), or else the style's; with the bibliography of the
/// works they cite. With them, the problems formatting found, in the file
/// `shown`: why the citations could not be formatted, or each warning the
/// citation processor gave. `None` if the page has no citations, or they
/// could not be formatted.
#[must_use]
pub fn format_citations(
    workspace: &Workspace,
    file: &FileAnalysis,
    style: Option<&Style>,
    lang: Option<&str>,
    shown: &Utf8Path,
) -> (Option<Formatted>, Vec<Problem>) {
    if file.citations.is_empty() {
        return (None, Vec::new());
    }
    let markdown = file.dialect.starts_with("gfmx@");
    let affixes: Vec<(Cow<'_, str>, Cow<'_, str>)> = file
        .cites
        .iter()
        .map(|cite| (text(markdown, &cite.prefix), text(markdown, &cite.suffix)))
        .collect();
    let citations: Vec<liminal_cite::Citation<'_>> = file
        .citations
        .iter()
        .map(|citation| liminal_cite::Citation {
            cites: file.cites[citation.cites.clone()]
                .iter()
                .zip(&affixes[citation.cites.clone()])
                .map(|(cite, (prefix, suffix))| liminal_cite::Cite {
                    key: &cite.key,
                    prefix,
                    suffix,
                    suppress_author: cite.suppress_author,
                })
                .collect(),
            note: citation.footnote,
        })
        .collect();
    // Each work cited, once, in order of first citation.
    let mut seen = BTreeSet::new();
    let works: Vec<&Value> = citations
        .iter()
        .flat_map(|citation| &citation.cites)
        .filter(|cite| seen.insert(cite.key))
        .filter_map(|cite| workspace.work(cite.key))
        .map(|work| &work.item.csl)
        .collect();
    let at = file.citations[0].range.clone();
    let problem = |says: String| {
        Problem::new(Code::CitationsNotFormatted, says)
            .in_file(shown)
            .at(at.clone(), &file.lines)
    };
    match liminal_cite::format(&citations, &works, style, lang) {
        Ok(formatted) => {
            let problems = formatted
                .warnings
                .iter()
                .map(|warning| {
                    problem(format!(
                        "a citation of this page is not formatted as its style says: {warning}"
                    ))
                })
                .collect();
            (Some(formatted), problems)
        }
        Err(why) => (
            None,
            vec![problem(format!(
                "the citations of this page cannot be formatted, so they are shown as \
                 written: {why}"
            ))],
        ),
    }
}

/// The text of a cite's prefix or suffix `written`, which the Markdown
/// superset (if `markdown`) keeps as written, backslash escapes and
/// character references and all.
fn text(markdown: bool, written: &str) -> Cow<'_, str> {
    if markdown && written.contains(['\\', '&']) {
        Cow::Owned(liminal_commonmark::unescape(written))
    } else {
        Cow::Borrowed(written)
    }
}
