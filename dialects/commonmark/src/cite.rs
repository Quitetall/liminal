//! `gfmx@1` citations, Pandoc's bracketed form: `[@knuth84]`, `[see
//! @knuth84, p. 3; -@sicp]`. A citation is cites separated by `;`, each a
//! key after `@` (see [`liminal_prose::cite::key`]) with the text before
//! and after it, its prefix and suffix. Those are text as written, as a
//! footnote reference's label is: Markdown in them is not read.

use std::ops::Range;

use crate::Cite;
use crate::scan::decode_entity;

/// The cites of a bracket whose inside is `inner`, each with its range in
/// `inner` without the white space around it, or `None` if it is not a
/// citation. Each part of it between `;`s holds one key, after an `@`
/// that starts the part or follows white space, or after `-` there. An
/// `@` there with no key after it, a second key in a part, or a bracket
/// inside make it no citation. `skip` are the ranges of `inner`, in
/// order, read as code, math, HTML or links: no `;`, `@` or bracket
/// counts in them, nor one escaped with `\` or in an entity.
pub(crate) fn cites(inner: &str, skip: &[Range<usize>]) -> Option<Vec<(Range<usize>, Cite)>> {
    let bytes = inner.as_bytes();
    let mut cites = Vec::new();
    // Where the part being read starts, and its key once found: where its
    // `@` (or `-`) is, where the key ends, the key, and whether it has a
    // `-`.
    let mut part = 0;
    let mut found: Option<(usize, usize, &str, bool)> = None;
    let mut skips = skip.iter().peekable();
    let mut at = 0;
    while at < bytes.len() {
        if let Some(range) = skips.peek() {
            if at >= range.end {
                skips.next();
                continue;
            }
            if at >= range.start {
                at = range.end;
                continue;
            }
        }
        match bytes[at] {
            b'\\' if bytes.get(at + 1).is_some_and(u8::is_ascii_punctuation) => at += 2,
            b'&' => at += decode_entity(&inner[at..]).map_or(1, |(_, taken)| taken),
            b'[' | b']' => return None,
            b';' => {
                cites.push(cite(inner, part, at, found.take()?));
                part = at + 1;
                at += 1;
            }
            b'@' if starts_key(bytes, part, at) => {
                let (key, taken) = liminal_prose::cite::key(&inner[at + 1..])?;
                if found.is_some() {
                    return None;
                }
                let suppress = at > part && bytes[at - 1] == b'-';
                let marker = if suppress { at - 1 } else { at };
                found = Some((marker, at + 1 + taken, key, suppress));
                at += 1 + taken;
            }
            _ => at += 1,
        }
    }
    cites.push(cite(inner, part, bytes.len(), found?));
    Some(cites)
}

/// Whether the `@` at `at`, in a part that starts at `part`, may start a
/// key: it starts the part, but for white space, or follows white space;
/// or a `-` before it does.
fn starts_key(bytes: &[u8], part: usize, at: usize) -> bool {
    let before = |end: usize| {
        end == part
            || bytes[end - 1].is_ascii_whitespace()
            || bytes[part..end].iter().all(u8::is_ascii_whitespace)
    };
    before(at) || (at > part && bytes[at - 1] == b'-' && before(at - 1))
}

/// The cite of the part of `inner` from `part` to `end`, whose key is
/// `found`, with its range without the white space around it.
fn cite(
    inner: &str,
    part: usize,
    end: usize,
    found: (usize, usize, &str, bool),
) -> (Range<usize>, Cite) {
    let (marker, key_end, key, suppress_author) = found;
    let text = &inner[part..end];
    let start = part + (text.len() - text.trim_start().len());
    let end = part + text.trim_end().len();
    let cite = Cite {
        key: key.to_owned(),
        prefix: one_line(inner[part..marker].trim()),
        suffix: one_line(&inner[key_end..end]),
        suppress_author,
    };
    (start..end, cite)
}

/// `text` with each line break, and the spaces and tabs around it, one
/// space, as a citation broken across lines reads.
pub(crate) fn one_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' || c == '\r' {
            out.truncate(out.trim_end_matches([' ', '\t']).len());
            out.push(' ');
            while chars
                .next_if(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
                .is_some()
            {}
        } else {
            out.push(c);
        }
    }
    out
}

/// `cite` as [`liminal_prose::cite`] takes it.
pub(crate) fn view(cite: &Cite) -> liminal_prose::cite::Cite<'_> {
    liminal_prose::cite::Cite {
        key: &cite.key,
        prefix: &cite.prefix,
        suffix: &cite.suffix,
        suppress_author: cite.suppress_author,
    }
}

/// One cite as the Markdown superset writes it.
pub(crate) fn written_one(cite: &Cite) -> String {
    let mut out = String::new();
    liminal_prose::cite::write(&mut out, view(cite));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(inner: &str) -> Option<Vec<(String, String, String, bool)>> {
        cites(inner, &[]).map(|cites| {
            cites
                .into_iter()
                .map(|(_, c)| (c.prefix, c.key, c.suffix, c.suppress_author))
                .collect()
        })
    }

    fn one(
        prefix: &str,
        key: &str,
        suffix: &str,
        suppress: bool,
    ) -> (String, String, String, bool) {
        (
            prefix.to_owned(),
            key.to_owned(),
            suffix.to_owned(),
            suppress,
        )
    }

    #[test]
    fn cites_are_read_with_their_prefixes_and_suffixes() {
        assert_eq!(read("@a"), Some(vec![one("", "a", "", false)]));
        assert_eq!(
            read("see @a, p. 3; also -@b"),
            Some(vec![
                one("see", "a", ", p. 3", false),
                one("also", "b", "", true)
            ])
        );
        assert_eq!(
            read(" @a ;@b."),
            Some(vec![one("", "a", "", false), one("", "b", ".", false)])
        );
        assert_eq!(read("@{a.b.}"), Some(vec![one("", "a.b.", "", false)]));
        assert_eq!(read("@a--b"), Some(vec![one("", "a", "--b", false)]));
        assert_eq!(read("@a, \\@b"), Some(vec![one("", "a", ", \\@b", false)]));
        assert_eq!(
            read("@a &amp; more"),
            Some(vec![one("", "a", " &amp; more", false)])
        );
    }

    #[test]
    fn what_is_not_a_citation_is_not_read_as_one() {
        for inner in [
            "",
            "a",
            "me@example.com",
            "@a @b",
            "@a;",
            "; @a",
            "@",
            "@ a",
            "x@a",
            "@a [b",
            "@a; c",
            "-@",
            "@{}",
            "@{a b}",
        ] {
            assert_eq!(read(inner), None, "{inner:?}");
        }
    }

    #[test]
    fn what_was_read_as_code_holds_no_key_or_separator() {
        // `@a, `x;y`` with the code span at 4..9.
        let code = 4..9;
        assert_eq!(
            cites("@a, `x;y`", std::slice::from_ref(&code)).map(|c| c[0].1.suffix.clone()),
            Some(", `x;y`".to_owned())
        );
        let code = 0..4;
        assert_eq!(cites("`@a`", std::slice::from_ref(&code)), None);
    }

    #[test]
    fn a_citation_is_written_as_it_reads() {
        for inner in ["@a", "see @a, p. 3; also -@b", "@{a.b.}", "@{a}b", "@a--b"] {
            let read: Vec<Cite> = cites(inner, &[])
                .unwrap()
                .into_iter()
                .map(|(_, c)| c)
                .collect();
            let mut written = String::new();
            liminal_prose::cite::write_citation(&mut written, read.iter().map(view));
            let again: Vec<Cite> = cites(&written[1..written.len() - 1], &[])
                .unwrap()
                .into_iter()
                .map(|(_, c)| c)
                .collect();
            assert_eq!(again, read, "{inner:?}");
        }
    }

    #[test]
    fn a_citation_broken_across_lines_reads_as_one_line() {
        assert_eq!(
            read("see\nalso  \n  @a, pp.\r\n3"),
            Some(vec![one("see also", "a", ", pp. 3", false)])
        );
    }

    #[test]
    fn each_cite_has_its_range_without_the_white_space_around_it() {
        let ranges: Vec<_> = cites(" see @a ; @b ", &[])
            .unwrap()
            .into_iter()
            .map(|(r, _)| r)
            .collect();
        assert_eq!(ranges, [1..7, 10..12]);
    }
}
