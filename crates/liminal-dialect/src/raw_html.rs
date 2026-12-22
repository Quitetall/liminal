//! The attributes of tags in raw HTML that a page shows as written: the
//! ids they give, which a link's fragment can name, and the files they
//! link to, which a site checks and points at its pages as it does a
//! Markdown link's.
//!
//! Tags are read as a browser would find them in a page: from each `<`
//! and a letter, to the `>` that ends the tag. A comment (`<!-- … -->`) is
//! skipped, and so is the text of a `<script>` or `<style>` element, which
//! is not HTML.

use std::borrow::Cow;
use std::ops::Range;

/// An attribute with a value, of a tag in raw HTML (see [`attributes`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute<'a> {
    /// Where the tag starts (its `<`): the attributes of one element have
    /// the same.
    pub tag_start: usize,
    /// The tag's name, as written.
    pub tag: &'a str,
    /// The attribute's name, as written.
    pub name: &'a str,
    /// Where its value is written, without its quotes.
    pub value: Range<usize>,
}

impl Attribute<'_> {
    /// Whether the attribute gives its element an id that a link's
    /// fragment names: `id`, or `name` on an `a`.
    #[must_use]
    pub fn is_id(&self) -> bool {
        self.name.eq_ignore_ascii_case("id")
            || (self.name.eq_ignore_ascii_case("name") && self.tag.eq_ignore_ascii_case("a"))
    }

    /// Whether the attribute's value is a URL a page links to: an `href`,
    /// `src` or `poster`, on any tag but `base`, which sets where the
    /// others start from.
    #[must_use]
    pub fn is_link(&self) -> bool {
        ["href", "src", "poster"]
            .iter()
            .any(|name| self.name.eq_ignore_ascii_case(name))
            && !self.tag.eq_ignore_ascii_case("base")
    }

    /// Whether the URL is something the page shows, such as an image's,
    /// rather than a link to follow: a `src` or a `poster`.
    #[must_use]
    pub fn is_embedded(&self) -> bool {
        self.is_link() && !self.name.eq_ignore_ascii_case("href")
    }
}

/// Every attribute with a value of the tags of `html`, in order.
#[must_use]
pub fn attributes(html: &str) -> Vec<Attribute<'_>> {
    let b = html.as_bytes();
    let skip_space = |mut i: usize| {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        i
    };
    let mut found = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i..].starts_with(b"<!--") {
            i = html[i + 4..]
                .find("-->")
                .map_or(b.len(), |end| i + 4 + end + 3);
            continue;
        }
        if b[i] != b'<' || !b.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
            i += 1;
            continue;
        }
        let tag_start = i;
        i += 1;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'>' | b'/') {
            i += 1;
        }
        let tag = &html[tag_start + 1..i];
        loop {
            while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
                i += 1;
            }
            if i >= b.len() || b[i] == b'>' {
                break;
            }
            let start = i;
            while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'>' | b'/')
            {
                i += 1;
            }
            let name = &html[start..i];
            let mut j = skip_space(i);
            if j >= b.len() || b[j] != b'=' {
                i = j;
                continue;
            }
            j = skip_space(j + 1);
            let value = if j < b.len() && matches!(b[j], b'"' | b'\'') {
                let quote = char::from(b[j]);
                let from = j + 1;
                let end = html[from..].find(quote).map_or(b.len(), |n| from + n);
                i = (end + 1).min(b.len());
                from..end
            } else {
                let from = j;
                while j < b.len() && !b[j].is_ascii_whitespace() && b[j] != b'>' {
                    j += 1;
                }
                i = j;
                from..j
            };
            found.push(Attribute {
                tag_start,
                tag,
                name,
                value,
            });
        }
        // The text of a script or a style is not HTML.
        for raw in ["script", "style"] {
            if tag.eq_ignore_ascii_case(raw) {
                let close = format!("</{raw}");
                i = find_ignoring_case(html, i, &close).unwrap_or(b.len());
            }
        }
    }
    found
}

/// Where `needle`, ASCII, is in `html` from `from` on, in any case.
fn find_ignoring_case(html: &str, from: usize, needle: &str) -> Option<usize> {
    let b = html.as_bytes();
    let n = needle.as_bytes();
    (from..b.len().saturating_sub(n.len() - 1))
        .find(|&at| b[at..at + n.len()].eq_ignore_ascii_case(n))
}

/// An attribute's value as written, with the character references a
/// browser decodes there decoded: `&amp;`, `&lt;`, `&gt;`, `&quot;`,
/// `&apos;` and numeric ones such as `&#39;` and `&#x27;`. Others are kept
/// as they are.
#[must_use]
pub fn value(written: &str) -> Cow<'_, str> {
    if !written.contains('&') {
        return Cow::Borrowed(written);
    }
    let mut out = String::with_capacity(written.len());
    let mut rest = written;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';').filter(|&end| end <= 10) else {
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
            _ => name.strip_prefix('#').and_then(|number| {
                let code = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => number.parse().ok(),
                };
                code.and_then(char::from_u32).filter(|c| *c != '\0')
            }),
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
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(html: &str) -> Vec<(&str, &str, &str)> {
        attributes(html)
            .into_iter()
            .map(|attribute| (attribute.tag, attribute.name, &html[attribute.value]))
            .collect()
    }

    #[test]
    fn attributes_are_read_with_their_values() {
        let html = "<h2 id=\"a&amp;b\">x</h2><a name='n' href=\"#q\">id=\"no\"</a>\
                    <p>id=&quot;no&quot;</p><span\nID=bare><img src=x.png/><br/>";
        assert_eq!(
            read(html),
            [
                ("h2", "id", "a&amp;b"),
                ("a", "name", "n"),
                ("a", "href", "#q"),
                ("span", "ID", "bare"),
                ("img", "src", "x.png/"),
            ]
        );
        assert_eq!(read("<p id=\"open"), [("p", "id", "open")]);
        assert_eq!(read("<"), []);
        assert_eq!(read("a < b, <3"), []);
        assert_eq!(
            read("é<!-- ü <a id=x> -->ö<b id=\"ü\">"),
            [("b", "id", "ü")]
        );
        assert_eq!(
            read("<p 東=\"京\" id=都>"),
            [("p", "東", "京"), ("p", "id", "都")]
        );
    }

    #[test]
    fn comments_scripts_and_styles_are_skipped() {
        let html = "<!-- <a href=\"gone.md\"> --><a href=\"kept.md\"><!-- open\n\
                    <script src=\"s.js\">var a = '<a href=\"no.md\">';</SCRIPT>\
                    <style>p::after { content: '<a id=x>' }</style><b id=\"y\">";
        assert_eq!(
            read(html),
            [("a", "href", "kept.md")],
            "an open comment runs to the end"
        );
        let html = "<script src=\"s.js\">var a = '<a href=\"no.md\">';</SCRIPT>\
                    <style>p::after { content: '<a id=x>' }</style><b id=\"y\">";
        assert_eq!(read(html), [("script", "src", "s.js"), ("b", "id", "y")]);
        assert_eq!(read("<script>never closed <a id=x>"), []);
    }

    #[test]
    fn ids_and_links_are_told_apart() {
        let html = "<a id=i name=n href=h><input name=q src=s><base href=b>\
                    <video poster=p><link HREF=l>";
        let kinds: Vec<(&str, bool, bool, bool)> = attributes(html)
            .iter()
            .map(|a| {
                (
                    &html[a.value.clone()],
                    a.is_id(),
                    a.is_link(),
                    a.is_embedded(),
                )
            })
            .collect();
        assert_eq!(
            kinds,
            [
                ("i", true, false, false),
                ("n", true, false, false),
                ("h", false, true, false),
                ("q", false, false, false),
                ("s", false, true, true),
                ("b", false, false, false),
                ("p", false, true, true),
                ("l", false, true, false),
            ]
        );
    }

    #[test]
    fn values_decode_character_references() {
        assert_eq!(value("a.md?x=1&amp;y=2"), "a.md?x=1&y=2");
        assert_eq!(value("&quot;&#39;&#x27;&lt;&gt;&apos;"), "\"''<>'");
        assert_eq!(value("&copy; & &#0; &#xZZ; &;"), "&copy; & &#0; &#xZZ; &;");
        assert!(matches!(value("plain"), Cow::Borrowed("plain")));
    }
}
