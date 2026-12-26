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
    let get = |name: &str| {
        fields
            .iter()
            .find(|(field, _)| field.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .filter(|value| !value.trim().is_empty())
    };
    let kind = kind.to_ascii_lowercase();
    let csl_type = csl_type(&kind);
    let language = get("langid").map(language_tag);
    let english = match &language {
        None => true,
        Some(tag) => tag.is_some_and(|tag| tag.starts_with("en")),
    };
    let title_text = |tex: &str| -> String {
        let mut rich = tex::read(tex);
        if english {
            case::sentence(&mut rich);
        }
        tex::markup(&rich)
    };
    let text = |tex: &str| tex::markup(&tex::read(tex));
    let mut out = Map::new();
    let mut put = |key: &str, value: Value| {
        out.insert(key.to_owned(), value);
    };
    put("id", Value::String(key.to_owned()));
    put("type", Value::String(csl_type.to_owned()));
    if let Some(Some(tag)) = language {
        put("language", Value::String(tag.to_owned()));
    }
    for (field, csl) in [
        ("author", "author"),
        ("editor", "editor"),
        ("translator", "translator"),
    ] {
        if let Some(value) = get(field) {
            let names = names::names(value);
            if !names.is_empty() {
                put(csl, Value::Array(names));
            }
        }
    }
    // Titles: a subtitle joins its title after a colon, before casing,
    // so it starts a sentence.
    let with_subtitle = |title: &str, subtitle: Option<&str>| match subtitle {
        Some(subtitle) => format!("{title}: {subtitle}"),
        None => title.to_owned(),
    };
    let title = get("title").map(|title| with_subtitle(title, get("subtitle")));
    match (get("maintitle"), &title) {
        (Some(main), Some(title)) => {
            put(
                "title",
                Value::String(title_text(&with_subtitle(main, get("mainsubtitle")))),
            );
            put("volume-title", Value::String(title_text(title.as_str())));
        }
        (_, Some(title)) => {
            let cased = title_text(title.as_str());
            if get("shorttitle").is_none()
                && let Some((short, _)) = cased.split_once(": ")
            {
                put("title-short", Value::String(short.to_owned()));
            }
            put("title", Value::String(cased));
        }
        _ => {}
    }
    if let Some(short) = get("shorttitle") {
        put("title-short", Value::String(title_text(short)));
    }
    if let Some(journal) = get("journal").or_else(|| get("journaltitle")) {
        put(
            "container-title",
            Value::String(text(&with_subtitle(journal, get("journalsubtitle")))),
        );
    } else if let Some(book) = get("booktitle") {
        put(
            "container-title",
            Value::String(title_text(&with_subtitle(book, get("booksubtitle")))),
        );
    }
    if let Some(series) = get("series") {
        put("collection-title", Value::String(title_text(series)));
    }
    if let Some(event) = get("eventtitle") {
        put("event", Value::String(text(event)));
    }
    if let Some(venue) = get("venue") {
        put("event-place", Value::String(text(venue)));
    }
    let publishers: Vec<String> = [
        "organization",
        "school",
        "institution",
        "publisher",
        "howpublished",
    ]
    .into_iter()
    .filter_map(|field| get(field))
    .map(text)
    .collect();
    if !publishers.is_empty() {
        put("publisher", Value::String(publishers.join("; ")));
    }
    if let Some(place) = get("address").or_else(|| get("location")) {
        put("publisher-place", Value::String(text(place)));
    }
    number_fields(
        &kind,
        csl_type,
        get("number").map(text),
        get("issue").map(text),
        get("series").is_some(),
        &mut put,
    );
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
        if let Some(value) = get(field) {
            put(csl, Value::String(text(value)));
        }
    }
    if let Some(pages) = get("pages") {
        put(
            "page",
            Value::String(tex::plain(&tex::read(&pages.replace("--", "-")))),
        );
    }
    if let Some(genre) = genre(&kind, get("type"), &text) {
        put("genre", Value::String(genre));
    }
    for (field, csl) in [("doi", "DOI"), ("isbn", "ISBN"), ("issn", "ISSN")] {
        if let Some(value) = get(field) {
            put(csl, Value::String(verbatim(value)));
        }
    }
    let url = get("url").map(verbatim).or_else(|| {
        let eprint = get("eprint")?;
        get("eprinttype")
            .filter(|kind| kind.eq_ignore_ascii_case("arxiv"))
            .map(|_| format!("https://arxiv.org/abs/{}", verbatim(eprint)))
    });
    if let Some(url) = url {
        put("URL", Value::String(url));
    }
    if let Some(date) = get("date") {
        put("issued", dates::iso(date));
    } else if let Some(year) = get("year") {
        put(
            "issued",
            dates::year_month_day(year, get("month"), get("day")),
        );
        if year.trim().eq_ignore_ascii_case("forthcoming") {
            put("status", Value::String("forthcoming".to_owned()));
        }
    }
    if let Some(date) = get("urldate") {
        put("accessed", dates::iso(date));
    }
    Value::Object(out)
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
fn genre(kind: &str, written: Option<&str>, text: &dyn Fn(&str) -> String) -> Option<String> {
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
