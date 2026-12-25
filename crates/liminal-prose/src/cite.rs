//! Citations ([`crate::kinds::CITATION`]): what a key is, and how a cite
//! is written, as the Markdown superset reads and writes them, after
//! Pandoc: `[see @knuth84, p. 3; -@sicp]`.

use liminal_dialect::html::escape_html;
use liminal_dialect::view::NodeRef;

/// One work a citation cites, as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cite<'a> {
    /// The work's key in a bibliography.
    pub key: &'a str,
    /// The text written before the key, such as `see`.
    pub prefix: &'a str,
    /// The text written after the key, such as `, p. 3`.
    pub suffix: &'a str,
    /// Written `-@key`: the author is left out.
    pub suppress_author: bool,
}

/// The cites of `citation`, a [`crate::kinds::CITATION`] node, from its
/// [`crate::kinds::CITE`] children.
#[must_use]
pub fn of(citation: NodeRef<'_>) -> Vec<Cite<'_>> {
    citation
        .children()
        .filter(|child| child.is(crate::kinds::CITE))
        .map(|cite| Cite {
            key: cite.str_attr("key").unwrap_or(""),
            prefix: cite.str_attr("prefix").unwrap_or(""),
            suffix: cite.str_attr("suffix").unwrap_or(""),
            suppress_author: cite.bool_attr("suppress-author") == Some(true),
        })
        .collect()
}

/// The punctuation a key may hold where a letter, digit or `_` follows.
const INNER: &[char] = &[
    ':', '.', '#', '$', '%', '&', '-', '+', '?', '<', '>', '~', '/',
];

/// The key at the start of `text`, written after an `@`, as Pandoc reads
/// it: a letter, digit or `_`; then those, and the punctuation
/// `:.#$%&-+?<>~/` where one of those follows, or `:` or `/` where `/`
/// does (`https://…`). Or `{…}`: text without white space, its braces
/// balanced. Gives the key and how many bytes of `text` it takes.
#[must_use]
pub fn key(text: &str) -> Option<(&str, usize)> {
    if let Some(braced) = text.strip_prefix('{') {
        let mut depth = 0usize;
        for (at, c) in braced.char_indices() {
            match c {
                '{' => depth += 1,
                '}' if depth == 0 => return (at > 0).then_some((&braced[..at], at + 2)),
                '}' => depth -= 1,
                c if c.is_whitespace() => return None,
                _ => {}
            }
        }
        return None;
    }
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut chars = text.char_indices().peekable();
    let (_, first) = chars.next()?;
    if !word(first) {
        return None;
    }
    let mut end = first.len_utf8();
    while let Some((at, c)) = chars.next() {
        let next = chars.peek().map(|&(_, next)| next);
        let takes = word(c)
            || (INNER.contains(&c) && next.is_some_and(word))
            || (matches!(c, ':' | '/') && next == Some('/'));
        if !takes {
            break;
        }
        end = at + c.len_utf8();
    }
    Some((&text[..end], end))
}

/// Whether `c` may be part of a key written without braces: a letter,
/// digit or `_`, or punctuation a key holds where one of those follows.
#[must_use]
pub fn in_key(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || INNER.contains(&c)
}

/// `key` as a citation writes it after its `@` with nothing after it:
/// `knuth84`, or `{Knuth and Plass}` when, without braces, less would be
/// read as the key.
#[must_use]
pub fn named(key: &str) -> String {
    if self::key(key) == Some((key, key.len())) {
        key.to_owned()
    } else {
        format!("{{{key}}}")
    }
}

/// Write one cite of a citation as the Markdown superset writes it: its
/// prefix and a space, `-` if its author is suppressed, `@`, its key
/// (in braces if, without them, more or less would be read as the key),
/// and its suffix.
pub fn write(out: &mut String, cite: Cite<'_>) {
    let Cite {
        key,
        prefix,
        suffix,
        suppress_author,
    } = cite;
    if !prefix.is_empty() {
        out.push_str(prefix);
        out.push(' ');
    }
    if suppress_author {
        out.push('-');
    }
    out.push('@');
    // A key is written in braces unless, without them, it would be read
    // whole and no more: `@{a.}` and `@{a}b` keep theirs.
    let mut plain = String::with_capacity(key.len() + suffix.len());
    plain.push_str(key);
    plain.push_str(suffix);
    if self::key(&plain).is_some_and(|(_, taken)| taken == key.len()) {
        out.push_str(key);
    } else {
        out.push('{');
        out.push_str(key);
        out.push('}');
    }
    out.push_str(suffix);
}

/// Write a citation as the Markdown superset writes it: its cites,
/// separated by `; `, in brackets.
pub fn write_citation<'a>(out: &mut String, cites: impl IntoIterator<Item = Cite<'a>>) {
    out.push('[');
    for (at, cite) in cites.into_iter().enumerate() {
        if at > 0 {
            out.push_str("; ");
        }
        write(out, cite);
    }
    out.push(']');
}

/// Write a citation as HTML when no bibliography is formatted, as Pandoc
/// does: a span of class `citation` whose `data-cites` are the keys of
/// `cites`, holding `written`, the citation as written.
pub fn html(out: &mut String, cites: &[Cite<'_>], written: &str) {
    out.push_str("<span class=\"citation\" data-cites=\"");
    for (at, cite) in cites.iter().enumerate() {
        if at > 0 {
            out.push(' ');
        }
        escape_html(cite.key, out);
    }
    out.push_str("\">");
    escape_html(written, out);
    out.push_str("</span>");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_named_in_braces_only_when_it_must_be() {
        for (key, named_as) in [
            ("knuth84", "knuth84"),
            ("https://x.org/a", "https://x.org/a"),
            ("a.", "{a.}"),
            ("Knuth and Plass", "{Knuth and Plass}"),
            ("-a", "{-a}"),
        ] {
            assert_eq!(named(key), named_as, "{key:?}");
        }
        assert!("a_1:.#$%&-+?<>~/é".chars().all(in_key));
        assert!(!" ,;[]{}@!".chars().any(in_key));
    }

    #[test]
    fn a_key_holds_punctuation_only_before_a_word_character() {
        assert_eq!(key("knuth84, p. 3"), Some(("knuth84", 7)));
        assert_eq!(key("doe:2001.x."), Some(("doe:2001.x", 10)));
        assert_eq!(key("_a-b]"), Some(("_a-b", 4)));
        assert_eq!(key("a--b"), Some(("a", 1)));
        assert_eq!(key("https://x.org/a"), Some(("https://x.org/a", 15)));
        assert_eq!(key("Ünïcode"), Some(("Ünïcode", 9)));
        assert_eq!(key("-a"), None);
        assert_eq!(key(""), None);
    }

    #[test]
    fn a_braced_key_has_no_white_space_and_balanced_braces() {
        assert_eq!(
            key("{https://x.org/?a=b&c}!"),
            Some(("https://x.org/?a=b&c", 22))
        );
        assert_eq!(key("{a{b}c}d"), Some(("a{b}c", 7)));
        assert_eq!(key("{a b}"), None);
        assert_eq!(key("{a\nb}"), None);
        assert_eq!(key("{}"), None);
        assert_eq!(key("{a"), None);
        assert_eq!(key("{a{b}"), None);
    }

    fn cite<'a>(prefix: &'a str, key: &'a str, suffix: &'a str, suppress: bool) -> Cite<'a> {
        Cite {
            key,
            prefix,
            suffix,
            suppress_author: suppress,
        }
    }

    #[test]
    fn a_cite_is_written_so_that_it_reads_back() {
        for (written, one) in [
            (
                "see @knuth84, p. 3",
                cite("see", "knuth84", ", p. 3", false),
            ),
            ("-@{a/b/}", cite("", "a/b/", "", true)),
            ("@{ends.}", cite("", "ends.", "", false)),
            ("@{a}b", cite("", "a", "b", false)),
            ("@a.", cite("", "a", ".", false)),
        ] {
            let mut out = String::new();
            write(&mut out, one);
            assert_eq!(out, written);
        }
    }

    #[test]
    fn a_citation_renders_as_written_with_its_keys() {
        let mut out = String::new();
        html(
            &mut out,
            &[cite("see", "a&b", "", false), cite("", "c", ", <p>", false)],
            "[see @a&b;@c, <p>]",
        );
        assert_eq!(
            out,
            "<span class=\"citation\" data-cites=\"a&amp;b c\">[see @a&amp;b;@c, &lt;p&gt;]</span>"
        );
    }
}
