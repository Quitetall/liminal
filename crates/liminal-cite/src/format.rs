//! A page's citations and its bibliography in a CSL style, as Pandoc
//! formats them: by `weavon-citeproc`, a port of Pandoc's citation
//! processor, run as Pandoc runs it (`--citeproc`) over a document made
//! of the page's citations alone, each in a paragraph of its own or in a
//! note for those in a footnote, with the works cited as its CSL-JSON
//! bibliography. The citations link to their entries, as with Pandoc's
//! `link-citations`.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use serde_json::Value;
use weavon_ast::{Block, Citation as Cited, CitationMode, Inline, MetaValue, Pandoc};
use weavon_citeproc::filter::{Hooks, process_citations};
use weavon_core::{Context, LogMessage};

use crate::html::{self, Writer};

/// The name of the style among the citation processor's files, which are
/// kept in memory.
const STYLE_FILE: &str = "style.csl";

/// The name of the bibliography of the works cited among those files.
const BIBLIOGRAPHY_FILE: &str = "bibliography.json";

/// How long formatting one page's citations may take before it stops.
const DEADLINE: Duration = Duration::from_secs(10);

/// A CSL style, read and found to be one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Style {
    text: String,
}

impl Style {
    /// The style whose `.csl` file holds `text`; why it is not one, if it
    /// is not.
    ///
    /// # Errors
    ///
    /// The citation processor's reason, if `text` is not a CSL style.
    pub fn read(text: &str) -> Result<Self, String> {
        let mut context = Context::pure();
        weavon_citeproc::parse_style(&mut context, text).map_err(|error| error.to_string())?;
        Ok(Self {
            text: text.to_owned(),
        })
    }
}

/// One work a citation cites, as written: `see @knuth84, p. 3`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cite<'a> {
    /// The work's key.
    pub key: &'a str,
    /// The text before the key, such as `see`.
    pub prefix: &'a str,
    /// The text after the key, such as `, p. 3`: a locator, which the
    /// style writes as it says, and any text after it.
    pub suffix: &'a str,
    /// Written `-@key`: the author is left out.
    pub suppress_author: bool,
}

/// A citation: what it cites, and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Citation<'a> {
    /// Its cites, in order.
    pub cites: Vec<Cite<'a>>,
    /// The footnote it is in, by a number that tells a page's footnotes
    /// apart; `None` for a citation in the text.
    pub note: Option<usize>,
}

/// A page's citations and bibliography, formatted (see [`format`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Formatted {
    /// The HTML of each citation, in the order given: a span of class
    /// `citation`. A note style writes one in the text as a reference to
    /// its note, one of [`Formatted::notes`].
    pub citations: Vec<String>,
    /// Whether each citation is a reference to a note: a note style's
    /// citation in the text. As Pandoc writes one, the white space before
    /// it goes, and the punctuation after it comes before it.
    pub noted: Vec<bool>,
    /// The HTML of the notes a note style writes the citations of the
    /// text in, numbered from 1.
    pub notes: Vec<String>,
    /// The HTML of each entry of the bibliography, in the style's order:
    /// `<div id="ref-KEY" class="csl-entry" role="listitem">`. None if the
    /// style has no bibliography.
    pub entries: Vec<String>,
    /// The classes of the bibliography: `references csl-bib-body`, and
    /// `hanging-indent` if the style indents its entries so.
    pub classes: String,
    /// The bibliography's other attributes, each written `data-NAME`:
    /// `entry-spacing` and `line-spacing`, if the style sets them.
    pub attributes: Vec<(String, String)>,
    /// What the citation processor warns of, such as a date variable
    /// whose value is not a date. That a key names no work is not among
    /// them: the workspace says so.
    pub warnings: Vec<String>,
}

impl Formatted {
    /// The bibliography as HTML: a list of its entries, with the id `id`
    /// if it is given; `None` if it has no entries.
    #[must_use]
    pub fn bibliography(&self, id: Option<&str>) -> Option<String> {
        if self.entries.is_empty() {
            return None;
        }
        let mut out = String::from("<div");
        if let Some(id) = id {
            out.push_str(" id=\"");
            html::escape(id, &mut out);
            out.push('"');
        }
        out.push_str(" class=\"");
        html::escape(&self.classes, &mut out);
        out.push('"');
        for (name, value) in &self.attributes {
            html::data_attribute(name, value, &mut out);
        }
        out.push_str(" role=\"list\">\n");
        for entry in &self.entries {
            out.push_str(entry);
            out.push('\n');
        }
        out.push_str("</div>\n");
        Some(out)
    }

    /// The notes as HTML, a list each of whose items links back to the
    /// reference to it, in a section of class `citation-notes`; `None` if
    /// there are none.
    #[must_use]
    pub fn notes_html(&self) -> Option<String> {
        if self.notes.is_empty() {
            return None;
        }
        let mut out =
            String::from("<section class=\"citation-notes\" role=\"doc-endnotes\">\n<ol>\n");
        for (at, note) in self.notes.iter().enumerate() {
            let number = at + 1;
            let _ = writeln!(
                out,
                "<li id=\"{}{number}\">{note} <a href=\"#{}{number}\" \
                 class=\"citation-note-backref\" role=\"doc-backlink\">\u{21a9}\u{fe0e}</a></li>",
                html::NOTE,
                html::NOTE_REFERENCE,
            );
        }
        out.push_str("</ol>\n</section>\n");
        Some(out)
    }
}

/// The citations `citations` of a page, in the order Pandoc reads them (a
/// footnote's where it is referred to), formatted in `style`, or the
/// default author-date style if `None`, in the language `lang` (a BCP 47
/// tag such as `en-US`), or the style's; and the bibliography of the works
/// they cite. `works` are the CSL items of the works the page cites.
///
/// # Errors
///
/// Why the citations could not be formatted, such as items that nest too
/// deeply or a style that takes too long.
pub fn format(
    citations: &[Citation<'_>],
    works: &[&Value],
    style: Option<&Style>,
    lang: Option<&str>,
) -> Result<Formatted, String> {
    let mut context = Context::pure();
    context.set_deadline(Some(Instant::now() + DEADLINE));
    let mut doc = Pandoc::default();
    let items = Value::Array(works.iter().map(|&work| work.clone()).collect());
    write(&mut context, BIBLIOGRAPHY_FILE, &items.to_string())?;
    doc.meta.insert(
        "bibliography",
        MetaValue::MetaString(BIBLIOGRAPHY_FILE.into()),
    );
    if let Some(style) = style {
        write(&mut context, STYLE_FILE, &style.text)?;
        doc.meta
            .insert("csl", MetaValue::MetaString(STYLE_FILE.into()));
    }
    if let Some(lang) = lang {
        doc.meta.insert("lang", MetaValue::MetaString(lang.into()));
    }
    doc.meta.insert("link-citations", MetaValue::MetaBool(true));
    let (blocks, groups) = blocks(citations);
    let written = blocks.len();
    doc.blocks = blocks;
    let hooks = Hooks {
        find_resource: &mut |context, name| {
            context.host().file_exists(name).then(|| name.to_owned())
        },
        yaml_references: &mut |_, _, _| Ok(Vec::new()),
        bib_references: None,
    };
    process_citations(&mut context, &mut doc, hooks).map_err(|error| error.to_string())?;
    let mut formatted = read_back(&doc.blocks[..written], &groups);
    if formatted.citations.len() != citations.len() {
        return Err(format!(
            "the citation processor gave {} citations of {}",
            formatted.citations.len(),
            citations.len()
        ));
    }
    if let Some(Block::Div(refs)) = doc.blocks[written..]
        .iter()
        .find(|block| matches!(block, Block::Div(div) if div.0.id == "refs"))
    {
        let (attr, entries) = &**refs;
        formatted.classes = joined(&attr.classes);
        formatted.attributes = attr
            .attributes
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        formatted.entries = entries.iter().filter_map(entry).collect();
    }
    formatted.warnings = context
        .take_log_from(0)
        .into_iter()
        .filter_map(|message| match message {
            LogMessage::CiteprocWarning(warning) => Some(warning.to_string()),
            _ => None,
        })
        .filter(|warning| !(warning.starts_with("citation ") && warning.ends_with(" not found")))
        .collect();
    Ok(formatted)
}

/// Put `text` among the processor's files as `name`.
fn write(context: &mut Context, name: &str, text: &str) -> Result<(), String> {
    context
        .host()
        .write_file(name, text.as_bytes())
        .map_err(|error| error.to_string())
}

/// The document's blocks: a paragraph for each citation in the text, and
/// for each footnote one holding a note, a paragraph in it for each of
/// its citations. With them, whether each is a footnote's.
fn blocks(citations: &[Citation<'_>]) -> (Vec<Block>, Vec<bool>) {
    let mut blocks = Vec::new();
    let mut groups = Vec::new();
    let mut at = 0;
    while at < citations.len() {
        let Some(note) = citations[at].note else {
            blocks.push(Block::Para(vec![cite(&citations[at])]));
            groups.push(false);
            at += 1;
            continue;
        };
        let end = at
            + citations[at..]
                .iter()
                .take_while(|citation| citation.note == Some(note))
                .count();
        let paragraphs = citations[at..end]
            .iter()
            .map(|citation| Block::Para(vec![cite(citation)]))
            .collect();
        blocks.push(Block::Para(vec![Inline::Note(paragraphs)]));
        groups.push(true);
        at = end;
    }
    (blocks, groups)
}

/// The citation `citation` as the document holds it.
fn cite(citation: &Citation<'_>) -> Inline {
    let cites = citation
        .cites
        .iter()
        .map(|cite| Cited {
            id: cite.key.into(),
            prefix: words(cite.prefix),
            suffix: words(cite.suffix),
            mode: if cite.suppress_author {
                CitationMode::SuppressAuthor
            } else {
                CitationMode::NormalCitation
            },
            note_num: 0,
            hash: 0,
        })
        .collect();
    Inline::Cite(Box::new((cites, Vec::new())))
}

/// `text` as words and the spaces between them, as Pandoc's Markdown
/// reader gives a cite's prefix and suffix.
fn words(text: &str) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let space = rest.len() - rest.trim_start().len();
        if space > 0 {
            out.push(Inline::Space);
            rest = &rest[space..];
            continue;
        }
        let word = rest.find(char::is_whitespace).unwrap_or(rest.len());
        out.push(Inline::Str(rest[..word].into()));
        rest = &rest[word..];
    }
    out
}

/// The HTML of each citation, from `blocks`, those [`blocks`] made, after
/// the processor formatted them (`groups` says which are a footnote's);
/// and of the notes it put citations in.
fn read_back(blocks: &[Block], groups: &[bool]) -> Formatted {
    let mut writer = Writer::default();
    let mut out = Vec::new();
    let mut noted = Vec::new();
    for (block, &group) in blocks.iter().zip(groups) {
        let Block::Para(inlines) = block else {
            continue;
        };
        if !group {
            let before = writer.notes.len();
            out.push(html_of(&mut writer, inlines));
            noted.push(writer.notes.len() > before);
            continue;
        }
        // A footnote's citations, each in a paragraph of its note.
        for inline in inlines {
            let Inline::Note(paragraphs) = inline else {
                continue;
            };
            for paragraph in paragraphs {
                if let Block::Para(inlines) = paragraph {
                    out.push(html_of(&mut writer, inlines));
                    noted.push(false);
                }
            }
        }
    }
    Formatted {
        citations: out,
        noted,
        notes: writer.notes,
        ..Formatted::default()
    }
}

/// The HTML of `inlines`, written by `writer`, whose notes it adds to.
fn html_of(writer: &mut Writer, inlines: &[Inline]) -> String {
    writer.out.clear();
    writer.inlines(inlines);
    std::mem::take(&mut writer.out)
}

/// The HTML of a bibliography entry, a div of id `ref-KEY`.
fn entry(block: &Block) -> Option<String> {
    let Block::Div(div) = block else {
        return None;
    };
    let (attr, blocks) = &**div;
    let mut writer = Writer::default();
    writer.out.push_str("<div id=\"");
    html::escape(&attr.id, &mut writer.out);
    writer.out.push_str("\" class=\"");
    html::escape(&joined(&attr.classes), &mut writer.out);
    writer.out.push_str("\" role=\"listitem\">");
    writer.blocks(blocks);
    writer.out.push_str("</div>");
    Some(writer.out)
}

/// `classes`, a space between each two.
fn joined(classes: &[weavon_ast::Text]) -> String {
    classes
        .iter()
        .map(weavon_ast::Text::as_str)
        .collect::<Vec<_>>()
        .join(" ")
}
