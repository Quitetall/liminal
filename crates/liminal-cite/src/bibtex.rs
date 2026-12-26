//! A BibTeX or biblatex entry as a CSL item, as Pandoc converts one: the
//! entry type as a CSL type, names, titles in sentence case when the
//! entry is in English, dates, and the other fields under their CSL
//! names. The rules were found by reading Pandoc's output, not its code,
//! which is GPL; `crates/liminal-workspace/tests/csl/bibtex.bib` and
//! Pandoc's CSL-JSON of it pin them, with the deviations its test lists.

use serde_json::{Map, Value};

use crate::tex;
use crate::{case, dates, names};

/// The CSL item of the entry `key` of type `kind` (`book`, `article`)
/// with the fields `fields`, each value as written in the file between
/// its braces or quotes, string macros expanded.
#[must_use]
pub fn item(kind: &str, key: &str, fields: &[(String, String)]) -> Value {
    let kind = kind.to_ascii_lowercase();
    let csl_type = csl_type(&kind);
    let mut entry = Entry::new(fields);
    entry.put("id", key);
    entry.put("type", csl_type);
    if let Some(Some(tag)) = entry.get("langid").map(language_tag) {
        entry.put("language", tag);
    }
    entry.names();
    entry.titles();
    entry.containers();
    entry.publisher();
    number_fields(
        &kind,
        csl_type,
        entry.get("number").map(text),
        entry.get("issue").map(text),
        entry.get("series").is_some(),
        &mut |key, value| entry.put(key, value),
    );
    entry.plain();
    if let Some(genre) = genre(&kind, entry.get("type")) {
        entry.put("genre", genre);
    }
    entry.identifiers();
    entry.dates();
    Value::Object(entry.out)
}

/// An entry being converted: its fields, and the item made of them.
struct Entry<'a> {
    fields: &'a [(String, String)],
    /// Whether its titles are English, to be put in sentence case: they
    /// are unless `langid` names another language.
    english: bool,
    out: Map<String, Value>,
}

impl<'a> Entry<'a> {
    fn new(fields: &'a [(String, String)]) -> Self {
        let mut entry = Self {
            fields,
            english: true,
            out: Map::new(),
        };
        entry.english = entry
            .get("langid")
            .is_none_or(|langid| language_tag(langid).is_some_and(|tag| tag.starts_with("en")));
        entry
    }

    /// The field `name`, in any case, unless it is blank.
    fn get(&self, name: &str) -> Option<&'a str> {
        self.fields
            .iter()
            .find(|(field, _)| field.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .filter(|value| !value.trim().is_empty())
    }

    fn put(&mut self, key: &str, value: impl Into<Value>) {
        self.out.insert(key.to_owned(), value.into());
    }

    /// The TeX `tex` of a title: read, and in sentence case if English.
    fn title(&self, tex: &str) -> String {
        let mut rich = tex::read(tex);
        if self.english {
            case::sentence(&mut rich);
        }
        tex::markup(&rich)
    }

    /// `author`, `editor` and `translator`.
    fn names(&mut self) {
        for field in ["author", "editor", "translator"] {
            if let Some(value) = self.get(field) {
                let names = names::names(value);
                if !names.is_empty() {
                    self.put(field, Value::Array(names));
                }
            }
        }
    }

    /// The title, with its subtitle after a colon, before casing so that
    /// the subtitle starts a sentence; a short title, given or the part
    /// before the colon; and a volume's title under its whole work's.
    fn titles(&mut self) {
        let title = self
            .get("title")
            .map(|title| with_subtitle(title, self.get("subtitle")));
        match (self.get("maintitle"), title) {
            (Some(main), Some(title)) => {
                let main = self.title(&with_subtitle(main, self.get("mainsubtitle")));
                self.put("title", main);
                let volume = self.title(&title);
                self.put("volume-title", volume);
            }
            (_, Some(title)) => {
                let cased = self.title(&title);
                if self.get("shorttitle").is_none()
                    && let Some((short, _)) = cased.split_once(": ")
                {
                    self.put("title-short", short);
                }
                self.put("title", cased);
            }
            _ => {}
        }
        if let Some(short) = self.get("shorttitle") {
            let short = self.title(short);
            self.put("title-short", short);
        }
    }

    /// The journal, which keeps its case, or the book, which is a title;
    /// the series; and the event and where it was.
    fn containers(&mut self) {
        if let Some(journal) = self.get("journal").or_else(|| self.get("journaltitle")) {
            let journal = text(&with_subtitle(journal, self.get("journalsubtitle")));
            self.put("container-title", journal);
        } else if let Some(book) = self.get("booktitle") {
            let book = self.title(&with_subtitle(book, self.get("booksubtitle")));
            self.put("container-title", book);
        }
        if let Some(series) = self.get("series") {
            let series = self.title(series);
            self.put("collection-title", series);
        }
        if let Some(event) = self.get("eventtitle") {
            self.put("event", text(event));
        }
        if let Some(venue) = self.get("venue") {
            self.put("event-place", text(venue));
        }
    }

    /// Who published it, each of the fields that may say, and where.
    fn publisher(&mut self) {
        let publishers: Vec<String> = [
            "organization",
            "school",
            "institution",
            "publisher",
            "howpublished",
        ]
        .into_iter()
        .filter_map(|field| self.get(field))
        .map(text)
        .collect();
        if !publishers.is_empty() {
            self.put("publisher", publishers.join("; "));
        }
        if let Some(place) = self.get("address").or_else(|| self.get("location")) {
            self.put("publisher-place", text(place));
        }
    }

    /// The fields that are text under another name, and the pages.
    fn plain(&mut self) {
        for (field, csl) in [
            ("volume", "volume"),
            ("volumes", "number-of-volumes"),
            ("edition", "edition"),
            ("chapter", "chapter-number"),
            ("pagetotal", "number-of-pages"),
            ("version", "version"),
            ("note", "note"),
            ("annote", "annote"),
            ("annotation", "annote"),
            ("abstract", "abstract"),
            ("keywords", "keyword"),
        ] {
            if let Some(value) = self.get(field) {
                self.put(csl, text(value));
            }
        }
        if let Some(pages) = self.get("pages") {
            self.put("page", tex::plain(&tex::read(&pages.replace("--", "-"))));
        }
    }

    /// The DOI, ISBN, ISSN and URL, as written; an arXiv eprint's URL.
    fn identifiers(&mut self) {
        for (field, csl) in [("doi", "DOI"), ("isbn", "ISBN"), ("issn", "ISSN")] {
            if let Some(value) = self.get(field) {
                self.put(csl, verbatim(value));
            }
        }
        let url = self.get("url").map(verbatim).or_else(|| {
            let eprint = self.get("eprint")?;
            self.get("eprinttype")
                .filter(|kind| kind.eq_ignore_ascii_case("arxiv"))
                .map(|_| format!("https://arxiv.org/abs/{}", verbatim(eprint)))
        });
        if let Some(url) = url {
            self.put("URL", url);
        }
    }

    /// When it was issued, from `date` or `year`, `month` and `day`; a
    /// work to come; and when its URL was read.
    fn dates(&mut self) {
        if let Some(date) = self.get("date") {
            self.put("issued", dates::iso(date));
        } else if let Some(year) = self.get("year") {
            let issued = dates::year_month_day(year, self.get("month"), self.get("day"));
            self.put("issued", issued);
            if year.trim().eq_ignore_ascii_case("forthcoming") {
                self.put("status", "forthcoming");
            }
        }
        if let Some(date) = self.get("urldate") {
            self.put("accessed", dates::iso(date));
        }
    }
}

/// `title`, and its subtitle after a colon.
fn with_subtitle(title: &str, subtitle: Option<&str>) -> String {
    match subtitle {
        Some(subtitle) => format!("{title}: {subtitle}"),
        None => title.to_owned(),
    }
}

/// The TeX `tex` as CSL-JSON text, its case as written.
fn text(tex: &str) -> String {
    tex::markup(&tex::read(tex))
}

/// `number` and `issue`: an article's issue, a report's number, and
/// another work's number in its series.
fn number_fields(
    kind: &str,
    csl_type: &str,
    number: Option<String>,
    issue: Option<String>,
    in_series: bool,
    put: &mut dyn FnMut(&str, Value),
) {
    if csl_type == "article-journal" || kind == "article" {
        let both: Vec<String> = number.into_iter().chain(issue).collect();
        if !both.is_empty() {
            put("issue", Value::String(both.join(", ")));
        }
        return;
    }
    if let Some(number) = number {
        let csl = if csl_type == "report" || !in_series {
            "number"
        } else {
            "collection-number"
        };
        put(csl, Value::String(number));
    }
    if let Some(issue) = issue {
        put("issue", Value::String(issue));
    }
}

/// The genre of a thesis or report: its `type`, with BibTeX's entry types
/// named as Pandoc names them; or the kind of thesis its entry type says.
fn genre(kind: &str, written: Option<&str>) -> Option<String> {
    let named = |name: &str| match name.to_ascii_lowercase().as_str() {
        "phdthesis" => Some("PhD thesis".to_owned()),
        "mastersthesis" => Some("Master\u{2019}s thesis".to_owned()),
        "techreport" => Some("technical report".to_owned()),
        _ => None,
    };
    match written {
        Some(written) => Some(named(written.trim()).unwrap_or_else(|| text(written))),
        None if matches!(kind, "phdthesis" | "mastersthesis") => named(kind),
        None => None,
    }
}

/// The CSL type of the BibTeX or biblatex entry type `kind`, lowercase.
fn csl_type(kind: &str) -> &'static str {
    match kind {
        "article" => "article-journal",
        "book" | "mvbook" | "manual" | "proceedings" | "mvproceedings" => "book",
        "booklet" => "pamphlet",
        "inbook" | "incollection" | "bookinbook" | "suppbook" => "chapter",
        "inproceedings" | "conference" => "paper-conference",
        "mastersthesis" | "phdthesis" | "thesis" => "thesis",
        "techreport" | "report" => "report",
        "unpublished" => "manuscript",
        "online" | "electronic" | "www" => "webpage",
        "patent" => "patent",
        "periodical" => "periodical",
        "dataset" => "dataset",
        "software" => "software",
        _ => "document",
    }
}

/// The language tag of biblatex's `langid`, if it names a language this
/// knows; `None` within if not.
fn language_tag(langid: &str) -> Option<&'static str> {
    Some(match langid.trim().to_ascii_lowercase().as_str() {
        "english" | "american" | "usenglish" => "en-US",
        "british" | "ukenglish" => "en-GB",
        "canadian" => "en-CA",
        "australian" => "en-AU",
        "newzealand" => "en-NZ",
        "german" | "ngerman" => "de-DE",
        "austrian" | "naustrian" => "de-AT",
        "swissgerman" | "nswissgerman" => "de-CH",
        "french" => "fr-FR",
        "spanish" => "es-ES",
        "italian" => "it-IT",
        "dutch" => "nl-NL",
        "portuguese" => "pt-PT",
        "brazilian" => "pt-BR",
        "russian" => "ru-RU",
        "polish" => "pl-PL",
        "czech" => "cs-CZ",
        "swedish" => "sv-SE",
        "norwegian" | "norsk" => "nb-NO",
        "danish" => "da-DK",
        "finnish" => "fi-FI",
        "greek" => "el-GR",
        "turkish" => "tr-TR",
        "japanese" => "ja-JP",
        "chinese" => "zh-CN",
        "korean" => "ko-KR",
        _ => return None,
    })
}

/// A field that is not TeX, such as a DOI or URL: as written, without a
/// `\url{…}` around it or braces.
fn verbatim(value: &str) -> String {
    let value = value.trim();
    let value = value
        .strip_prefix("\\url{")
        .and_then(|rest| rest.strip_suffix('}'))
        .unwrap_or(value);
    value.replace(['{', '}'], "")
}
