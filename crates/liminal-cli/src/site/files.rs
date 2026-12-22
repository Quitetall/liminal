//! The files of the site besides its pages: the search index, the sitemap,
//! `robots.txt` and the Atom feed. Each is made from the pages alone, so
//! the same site gives the same bytes.

use std::collections::{BTreeMap, BTreeSet};

use super::frame::canonical;
use super::render::PageInfo;

/// Where the search index is written.
pub(super) const SEARCH_INDEX: &str = "search-index.json";

/// Where the sitemap is written, when the site has a base URL.
pub(super) const SITEMAP: &str = "sitemap.xml";

/// Where `robots.txt` is written, when the site has a base URL and no
/// `robots.txt` of its own.
pub(super) const ROBOTS: &str = "robots.txt";

/// Where the Atom feed is written, with `[site] feed = true`.
pub(super) const FEED: &str = "feed.xml";

/// How many characters of a section the search index keeps as they are,
/// to show around a match. Of the rest, it keeps each word once.
const SNIPPET_CHARS: usize = 120;

/// How many entries the feed lists: the latest.
const FEED_ENTRIES: usize = 50;

/// One section of a page, as the search index has it: the id and text of
/// the heading it starts at (none for the text before the first heading),
/// the start of its text, and the other words of its text, each once, in
/// lower case.
#[derive(Debug, Default, PartialEq, Eq)]
struct Section {
    id: String,
    heading: String,
    text: String,
}

/// The search index's entry for a page whose title is `title`, at `url`
/// from the root, with `html` as its body: `["Title","url",[["id",
/// "Heading","start of text","other words"],…]]`. The index is small
/// enough to load whole on the first search: the start of each section is
/// kept as it is, to show around a match, and of the rest each word once.
pub(super) fn search_entry(title: &str, url: &str, html: &str) -> String {
    let mut entry = String::from("[");
    push_json(&mut entry, title);
    entry.push(',');
    push_json(&mut entry, url);
    entry.push_str(",[");
    let mut first = true;
    for section in sections(html) {
        if section.heading.is_empty() && section.text.is_empty() {
            continue;
        }
        if !first {
            entry.push(',');
        }
        first = false;
        let (start, rest) = split_snippet(&section.text);
        let mut seen: BTreeSet<String> = start
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect();
        let mut words = String::new();
        for word in rest.split(|c: char| !c.is_alphanumeric()) {
            if word.is_empty() {
                continue;
            }
            let word = word.to_lowercase();
            if !seen.contains(&word) {
                if !words.is_empty() {
                    words.push(' ');
                }
                words.push_str(&word);
                seen.insert(word);
            }
        }
        entry.push('[');
        push_json(&mut entry, &section.id);
        entry.push(',');
        push_json(&mut entry, &section.heading);
        entry.push(',');
        push_json(&mut entry, start);
        entry.push(',');
        push_json(&mut entry, &words);
        entry.push(']');
    }
    entry.push_str("]]");
    entry
}

/// The search index: every page's entry, in the order given.
pub(super) fn search_index<'a>(entries: impl Iterator<Item = &'a str>) -> Vec<u8> {
    let mut json = String::from("{\"version\":1,\"pages\":[");
    for (at, entry) in entries.enumerate() {
        if at > 0 {
            json.push_str(",\n");
        }
        json.push_str(entry);
    }
    json.push_str("]}\n");
    json.into_bytes()
}

/// `text` split after about [`SNIPPET_CHARS`] characters, at a space.
fn split_snippet(text: &str) -> (&str, &str) {
    let Some((at, _)) = text.char_indices().nth(SNIPPET_CHARS) else {
        return (text, "");
    };
    let at = text[at..].find(' ').map_or(text.len(), |space| at + space);
    (&text[..at], &text[at..])
}

/// `text` as a JSON string.
fn push_json(out: &mut String, text: &str) {
    out.push_str(&serde_json::Value::from(text).to_string());
}

/// The tags whose text the search index leaves out, up to their end tag.
const SKIPPED: &[&str] = &["script", "style", "annotation", "template", "button"];

/// The tags that end a word: a space is put in their place.
const BREAKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "br",
    "dd",
    "details",
    "div",
    "dl",
    "dt",
    "figcaption",
    "figure",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "li",
    "math",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "td",
    "th",
    "tr",
    "ul",
];

/// The sections of a page's body, as plain text: split at each heading
/// with an id, with the text of tags in [`SKIPPED`] and of the link each
/// heading has to itself left out.
fn sections(html: &str) -> Vec<Section> {
    let mut sections = vec![Section::default()];
    let mut skip: Option<(String, usize)> = None;
    let mut in_heading = false;
    let mut at = 0;
    while at < html.len() {
        let rest = &html[at..];
        if !rest.starts_with('<') {
            let end = rest.find('<').unwrap_or(rest.len());
            if skip.is_none() {
                let section = sections.last_mut().expect("one section at least");
                let into = if in_heading {
                    &mut section.heading
                } else {
                    &mut section.text
                };
                decode_into(&rest[..end], into);
            }
            at += end;
            continue;
        }
        let Some(close) = rest.find('>') else {
            break;
        };
        let tag = &rest[1..close];
        at += close + 1;
        if tag.starts_with('!') || tag.starts_with('?') {
            continue;
        }
        let closing = tag.starts_with('/');
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect();
        if let Some((skipped, depth)) = &mut skip {
            if *skipped == name {
                if closing {
                    *depth -= 1;
                    if *depth == 0 {
                        skip = None;
                    }
                } else if !tag.ends_with('/') {
                    *depth += 1;
                }
            }
            continue;
        }
        // A heading's anchor `#`, and a label only a screen reader reads,
        // such as the "Tags:" before an Org heading's tags, are not text.
        let anchor = (name == "a" && tag.contains("class=\"liminal-anchor\""))
            || (name == "span" && tag.contains("class=\"liminal-sr\""));
        if !closing && (SKIPPED.contains(&name.as_str()) || anchor) && !tag.ends_with('/') {
            skip = Some((name, 1));
            continue;
        }
        let level = name
            .strip_prefix('h')
            .filter(|level| level.len() == 1 && matches!(level.as_bytes()[0], b'1'..=b'6'));
        if level.is_some() {
            if closing {
                in_heading = false;
            } else if let Some(id) = attribute(tag, "id") {
                sections.push(Section {
                    id,
                    ..Section::default()
                });
                in_heading = true;
            }
        }
        if BREAKS.contains(&name.as_str()) {
            let section = sections.last_mut().expect("one section at least");
            let into = if in_heading {
                &mut section.heading
            } else {
                &mut section.text
            };
            into.push(' ');
        }
    }
    for section in &mut sections {
        section.heading = collapse(&section.heading);
        section.text = collapse(&section.text);
    }
    sections
}

/// The value of attribute `name` in the start tag `tag`, if it is written
/// in double quotes.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let end = tag[start..].find('"')? + start;
    let mut value = String::new();
    decode_into(&tag[start..end], &mut value);
    Some(value)
}

/// `text` with its runs of white space made one space, and trimmed.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Append `text`, HTML with no tags, to `out` with its character
/// references decoded.
fn decode_into(text: &str, out: &mut String) {
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // The `;` is looked for in bytes: the first 12 can end inside a
        // character, and `;` is never part of one.
        let Some(end) = rest.as_bytes()[..rest.len().min(12)]
            .iter()
            .position(|&byte| byte == b';')
        else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let decoded = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => name
                .strip_prefix("#x")
                .or_else(|| name.strip_prefix("#X"))
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| name.strip_prefix('#').and_then(|dec| dec.parse().ok()))
                .and_then(char::from_u32),
        };
        if let Some(c) = decoded {
            out.push(c);
            rest = &rest[end + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
}

/// `text` escaped for XML text and quoted attributes, without the
/// characters XML 1.0 does not allow (control characters other than tab
/// and line endings, and U+FFFE and U+FFFF).
fn escape_xml(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c.is_control() || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
}

/// The sitemap of the pages at `paths`, under `base`.
pub(super) fn sitemap<'a>(base: &str, paths: impl Iterator<Item = &'a str>) -> Vec<u8> {
    let mut urls: Vec<String> = paths.map(|path| canonical(base, path)).collect();
    urls.sort();
    urls.dedup();
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    for url in urls {
        xml.push_str("<url><loc>");
        escape_xml(&url, &mut xml);
        xml.push_str("</loc></url>\n");
    }
    xml.push_str("</urlset>\n");
    xml.into_bytes()
}

/// `robots.txt`: every page may be read, and the sitemap is at `base`.
pub(super) fn robots(base: &str) -> Vec<u8> {
    format!("User-agent: *\nAllow: /\n\nSitemap: {base}{SITEMAP}\n").into_bytes()
}

/// The Atom feed of the dated pages of `pages`, the latest
/// [`FEED_ENTRIES`] first, under `base`. It is as new as its newest page.
pub(super) fn feed(base: &str, title: &str, pages: &BTreeMap<String, PageInfo>) -> Vec<u8> {
    let mut dated: Vec<(&str, &PageInfo)> = pages
        .values()
        .filter(|info| info.listed())
        .filter_map(|info| Some((info.date.as_deref()?, info)))
        .collect();
    dated.sort_by(|a, b| b.0.cmp(a.0).then_with(|| a.1.page.cmp(&b.1.page)));
    dated.truncate(FEED_ENTRIES);
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <feed xmlns=\"http://www.w3.org/2005/Atom\">\n<title>",
    );
    escape_xml(title, &mut xml);
    xml.push_str("</title>\n<link href=\"");
    escape_xml(base, &mut xml);
    xml.push_str("\"/>\n<link rel=\"self\" href=\"");
    escape_xml(base, &mut xml);
    escape_xml(FEED, &mut xml);
    xml.push_str("\"/>\n<id>");
    escape_xml(base, &mut xml);
    xml.push_str("</id>\n<updated>");
    escape_xml(
        dated
            .first()
            .map_or("1970-01-01T00:00:00Z", |(date, _)| date),
        &mut xml,
    );
    xml.push_str("</updated>\n<author><name>");
    escape_xml(title, &mut xml);
    xml.push_str("</name></author>\n<generator>Liminal</generator>\n");
    for (date, info) in dated {
        let url = canonical(base, &info.page);
        xml.push_str("<entry>\n<title>");
        escape_xml(&info.title, &mut xml);
        xml.push_str("</title>\n<link href=\"");
        escape_xml(&url, &mut xml);
        xml.push_str("\"/>\n<id>");
        escape_xml(&url, &mut xml);
        xml.push_str("</id>\n<updated>");
        escape_xml(date, &mut xml);
        xml.push_str("</updated>\n");
        if let Some(description) = &info.description {
            xml.push_str("<summary>");
            escape_xml(description, &mut xml);
            xml.push_str("</summary>\n");
        }
        xml.push_str("</entry>\n");
    }
    xml.push_str("</feed>\n");
    xml.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An `&` followed by characters of several bytes, where the 12 bytes
    /// looked at for a `;` end inside one, used to crash the build.
    #[test]
    fn references_are_decoded_beside_characters_of_several_bytes() {
        for (text, want) in [
            ("x < 東京都", "x < 東京都"),
            ("x &lt; 東京都", "x < 東京都"),
            ("a &───", "a &───"),
            ("&東京都;", "&東京都;"),
            ("é&eacute;&#233;&amp;", "é&eacute;é&"),
        ] {
            let mut out = String::new();
            decode_into(text, &mut out);
            assert_eq!(out, want, "{text}");
        }
        for len in 0..16 {
            let text = format!("&{}", "都".repeat(len));
            let mut out = String::new();
            decode_into(&text, &mut out);
            assert_eq!(out, text);
        }
    }

    proptest::proptest! {
        /// Any text, tags and references among characters of several
        /// bytes, is read into sections without a panic.
        #[test]
        fn any_page_text_is_read_without_a_panic(
            html in r"(<[a-z0-9 =/\x22]{0,12}>|&[#a-z0-9]{0,8};?|[a-z &<>;#東京都é─\n]){0,40}"
        ) {
            let _ = sections(&html);
            let mut out = String::new();
            decode_into(&html, &mut out);
        }
    }

    #[test]
    fn sections_split_at_headings_and_skip_anchors_and_tex() {
        let html = "<p>Intro &amp; more.</p>\n<div class=\"liminal-heading\"><h2 id=\"a-b\">A \
                    <em>b</em></h2><a class=\"liminal-anchor\" href=\"#a-b\" aria-label=\"x\">#</a>\
                    </div>\n<p>Text<br>here <math><mi>x</mi><annotation encoding=\"x\">\\x</annotation>\
                    </math>.</p><script>no()</script><h3>No id</h3><p>tail&#x27;s</p>\
                    <h2 id=\"c\">C <span class=\"org-tags\"><span class=\"liminal-sr\">Tags:</span> \
                    <span class=\"org-tag\">t</span></span></h2>";
        assert_eq!(
            sections(html),
            [
                Section {
                    id: String::new(),
                    heading: String::new(),
                    text: "Intro & more.".to_owned(),
                },
                Section {
                    id: "a-b".to_owned(),
                    heading: "A b".to_owned(),
                    text: "Text here x . No id tail's".to_owned(),
                },
                Section {
                    id: "c".to_owned(),
                    heading: "C t".to_owned(),
                    text: String::new(),
                },
            ]
        );
    }

    #[test]
    fn an_entry_keeps_the_start_of_a_section_and_each_word_of_the_rest_once() {
        let long = "word ".repeat(100);
        let html = format!("<h1 id=\"t\">T</h1><p>{long} Other other OTHER words</p>");
        let entry = search_entry("T \"q\"", "a b.html", &html);
        let value: serde_json::Value = serde_json::from_str(&entry).unwrap();
        assert_eq!(value[0], "T \"q\"");
        assert_eq!(value[1], "a b.html");
        assert_eq!(value[2][0][0], "t");
        assert_eq!(value[2][0][1], "T");
        assert!(value[2][0][2].as_str().unwrap().starts_with("word word"));
        assert_eq!(value[2][0][3], "other words");
    }

    #[test]
    fn the_feed_lists_dated_pages_newest_first() {
        let page = |name: &str, date: Option<&str>| PageInfo {
            name: format!("{name}.md"),
            page: format!("{name}.html"),
            title: name.to_uppercase(),
            description: Some(format!("About {name} & more")),
            date: date.map(str::to_owned),
            order: None,
            draft: false,
            toc: None,
        };
        let pages: BTreeMap<String, PageInfo> = [
            page("a", Some("2026-01-02T00:00:00Z")),
            page("b", None),
            page("c", Some("2026-03-04T05:06:07+01:00")),
        ]
        .into_iter()
        .map(|info| (info.name.clone(), info))
        .collect();
        let xml = String::from_utf8(feed("https://e.com/", "Site", &pages)).unwrap();
        assert!(xml.contains("<updated>2026-03-04T05:06:07+01:00</updated>\n<author>"));
        let c = xml.find("https://e.com/c.html").unwrap();
        let a = xml.find("https://e.com/a.html").unwrap();
        assert!(c < a, "{xml}");
        assert!(!xml.contains("b.html"));
        assert!(xml.contains("<summary>About a &amp; more</summary>"));
    }

    /// Every value written into the feed is escaped, and a date the feed
    /// is given is written only as escaped text.
    #[test]
    fn every_value_in_the_feed_is_escaped() {
        let info = PageInfo {
            name: "a.md".to_owned(),
            page: "a <b>.html".to_owned(),
            title: "x ]]> <y> & 'z' \u{1}".to_owned(),
            description: Some("<script>".to_owned()),
            date: Some("2026-01-01T10:00:00.1</updated><x>".to_owned()),
            order: None,
            draft: false,
            toc: None,
        };
        let pages = BTreeMap::from([(info.name.clone(), info)]);
        let xml = String::from_utf8(feed("https://e.com/\"<", "S & <T>", &pages)).unwrap();
        assert!(!xml.contains("<x>") && !xml.contains("<y>") && !xml.contains("<script>"));
        assert!(!xml.contains("]]>") && !xml.contains('\u{1}'));
        assert!(
            xml.contains("<title>x ]]&gt; &lt;y&gt; &amp; &apos;z&apos; </title>"),
            "{xml}"
        );
        assert!(xml.contains("<updated>2026-01-01T10:00:00.1&lt;/updated&gt;&lt;x&gt;</updated>"));
        assert!(xml.contains("<title>S &amp; &lt;T&gt;</title>"));
        assert!(
            xml.contains("<link href=\"https://e.com/&quot;&lt;\"/>"),
            "{xml}"
        );
    }

    #[test]
    fn sitemaps_name_index_pages_by_directory() {
        let xml = String::from_utf8(sitemap(
            "https://e.com/n/",
            ["b.html", "index.html", "d/index.html"].into_iter(),
        ))
        .unwrap();
        assert!(xml.contains(
            "<url><loc>https://e.com/n/</loc></url>\n<url><loc>https://e.com/n/b.html</loc></url>\n\
             <url><loc>https://e.com/n/d/</loc></url>\n"
        ));
        assert_eq!(
            robots("https://e.com/n/"),
            b"User-agent: *\nAllow: /\n\nSitemap: https://e.com/n/sitemap.xml\n"
        );
    }
}
