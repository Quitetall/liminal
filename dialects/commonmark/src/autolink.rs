//! GFM's extended autolinks (GFM 0.29 spec §6.9), found as cmark-gfm
//! 0.29.0.gfm.14's `autolink.c` finds them: `www.` links and `http`,
//! `https` and `ftp` URLs while the inline phase reads a leaf block's text,
//! and email addresses afterwards, over each run of merged text.
//!
//! The scanners work on the inline text (the subject) as bytes, as
//! cmark-gfm does, and match its quirks: a host name is checked only up to
//! the first character outside ASCII, the underscore rule looks at the last
//! two labels only, and the subject's last byte is never part of the check.
//! Where cmark-gfm would rescan text, they remember what they read, so
//! every scan is linear in the length of the text.

use std::ops::Range;

/// cmark's `cmark_isspace`: the ASCII whitespace that ends an extended
/// autolink. Vertical tab and form feed are not in it.
fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

/// cmark-gfm's `cmark_utf8proc_is_space`: Unicode `Zs`, tab, line feed,
/// form feed and carriage return.
fn is_unicode_space(c: char) -> bool {
    matches!(
        u32::from(c),
        9 | 10 | 12 | 13 | 32 | 160 | 5760 | 8192..=8202 | 8239 | 8287 | 12288
    )
}

/// cmark-gfm's `cmark_utf8proc_is_punctuation`: ASCII punctuation, and
/// general category P outside ASCII.
fn is_punctuation(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_punctuation()
    } else {
        liminal_dialect::unicode::is_punctuation(c)
    }
}

/// cmark-gfm's `is_valid_hostchar` for the byte at `at`: the character
/// that starts there is neither whitespace nor punctuation. A byte inside a
/// multi-byte character starts none, so it is not a host character. NUL
/// counts as the U+FFFD cmark-gfm reads in its place.
fn is_host_char(s: &str, at: usize) -> bool {
    if !s.is_char_boundary(at) {
        return false;
    }
    match s[at..].chars().next() {
        Some('\0') => true,
        Some(c) => !is_unicode_space(c) && !is_punctuation(c),
        None => false,
    }
}

/// The most dots a host name may have for an underscore in its last two
/// labels to keep it from linking.
const MAX_UNDERSCORE_DOTS: usize = 10;

/// One scan of a host name, as cmark-gfm's `check_domain` reads it: from
/// the byte after `start` up to `stop`, where it ended, with the dots and
/// underscores it passed.
///
/// A scan from a later start inside the same name reads the same bytes
/// from there on, so one scan answers for every `www.` that an underscore
/// joins to the name before it (`www._www._www.`), and those stay linear.
pub(crate) struct DomainScan {
    start: usize,
    stop: usize,
    dots: Vec<usize>,
    underscores: Vec<usize>,
}

impl DomainScan {
    /// Scan the host name that starts at `start` in `s`.
    fn new(s: &str, start: usize) -> DomainScan {
        let b = s.as_bytes();
        // cmark-gfm stops before the subject's last byte.
        let last = b.len().saturating_sub(1);
        let mut scan = DomainScan {
            start,
            stop: last.max(start + 1),
            dots: Vec::new(),
            underscores: Vec::new(),
        };
        let mut i = start + 1;
        // A multi-byte character, or NUL (U+FFFD to cmark-gfm), at the start
        // leaves cmark-gfm at a byte inside it.
        if b.get(start).is_some_and(|&c| c == 0 || c >= 0x80) {
            scan.stop = i;
            return scan;
        }
        while i < last {
            if b[i] == b'\\' && i + 1 < last {
                i += 1;
            }
            match b[i] {
                b'_' => scan.underscores.push(i),
                b'.' => scan.dots.push(i),
                b'-' => {}
                c if c < 0x80 && c != 0 => {
                    if !is_host_char(s, i) {
                        break;
                    }
                }
                // A host character outside ASCII ends the scan at its next
                // byte, which starts no character; one that is not a host
                // character ends it here. The dots and underscores are the
                // same either way.
                _ => break,
            }
            i += 1;
        }
        scan.stop = i;
        scan
    }

    /// What `check_domain` returns for a host name starting at `from`,
    /// which this scan passed: its length, or 0 if an underscore is in one
    /// of its last two labels and it has at most 10 dots, or (unless
    /// `allow_short`) it has no dot. Past 10 dots cmark-gfm skips the
    /// underscore rule, its fix for advisory GHSA-29g3-96g3-jg6c.
    fn length_from(&self, from: usize, allow_short: bool) -> usize {
        let first = self.dots.partition_point(|&d| d <= from);
        let dots = &self.dots[first..];
        let underscores_in = |range: Range<usize>| {
            self.underscores.partition_point(|&u| u < range.end)
                - self.underscores.partition_point(|&u| u <= range.start)
        };
        let (last_two, after) = match dots {
            [] => (0, underscores_in(from..self.stop)),
            [only] => (
                underscores_in(from..*only),
                underscores_in(*only..self.stop),
            ),
            [.., before, last] => (
                underscores_in(*before..*last),
                underscores_in(*last..self.stop),
            ),
        };
        let underscore = (last_two > 0 || after > 0) && dots.len() <= MAX_UNDERSCORE_DOTS;
        if underscore || (!allow_short && dots.is_empty()) {
            0
        } else {
            self.stop - from
        }
    }
}

/// cmark-gfm's `autolink_delim`: the length of the link `link` starts,
/// once text after a `<` and trailing punctuation are cut off. A `)` at the
/// end stays while the link has no more `)` than `(`; `&name;` at the end
/// is an entity, not part of the link.
fn delimit(link: &[u8]) -> usize {
    let mut end = link.iter().position(|&c| c == b'<').unwrap_or(link.len());
    let (mut opening, mut closing) = (0, 0);
    for &c in &link[..end] {
        match c {
            b'(' => opening += 1,
            b')' => closing += 1,
            _ => {}
        }
    }
    while end > 0 {
        match link[end - 1] {
            b')' => {
                if closing <= opening {
                    return end;
                }
                closing -= 1;
                end -= 1;
            }
            b'?' | b'!' | b'.' | b',' | b':' | b'*' | b'_' | b'~' | b'\'' | b'"' => end -= 1,
            b';' => {
                let mut at = end.saturating_sub(2);
                while at > 0 && link[at].is_ascii_alphabetic() {
                    at -= 1;
                }
                if end >= 2 && at < end - 2 && link[at] == b'&' {
                    end = at;
                } else {
                    end -= 1;
                }
            }
            _ => return end,
        }
    }
    end
}

/// The end of a link whose host name ends at `from`: the next ASCII
/// whitespace, or a `<`, where [`delimit`] would cut it anyway.
fn extend(b: &[u8], from: usize) -> usize {
    let mut end = from;
    while end < b.len() && !is_space(b[end]) && b[end] != b'<' {
        end += 1;
    }
    end
}

/// A `www.` autolink at `at` in the subject `s`: the end of its text, or
/// `None`. It must start the subject or follow ASCII whitespace or one of
/// `*_~(`. `memo` keeps the last host name scan for the next call.
pub(crate) fn www(s: &str, at: usize, memo: &mut Option<DomainScan>) -> Option<usize> {
    let b = s.as_bytes();
    if at > 0 && !(is_space(b[at - 1]) || b"*_~(".contains(&b[at - 1])) {
        return None;
    }
    if b.len() - at < 4 || !b[at..].starts_with(b"www.") {
        return None;
    }
    let scan = match memo {
        Some(scan) if scan.start <= at && at < scan.stop => scan,
        _ => memo.insert(DomainScan::new(s, at)),
    };
    let domain = scan.length_from(at, false);
    if domain == 0 {
        return None;
    }
    let end = extend(b, at + domain);
    let len = delimit(&b[at..end]);
    (len > 0).then_some(at + len)
}

/// An `http://`, `https://` or `ftp://` autolink whose `:` is at `colon`
/// in the subject `s`: where it starts (its scheme is the run of ASCII
/// letters before `colon`) and where it ends, or `None`.
pub(crate) fn url(s: &str, colon: usize) -> Option<Range<usize>> {
    const SCHEMES: [&[u8]; 3] = [b"http://", b"https://", b"ftp://"];
    let b = s.as_bytes();
    if b.len() - colon < 4 || b[colon + 1] != b'/' || b[colon + 2] != b'/' {
        return None;
    }
    // No scheme is longer than five letters, so a longer run is none.
    let rewind = b[..colon]
        .iter()
        .rev()
        .take(6)
        .take_while(|c| c.is_ascii_alphabetic())
        .count();
    let start = colon - rewind;
    let link = &b[start..];
    let safe = SCHEMES.iter().any(|scheme| {
        link.len() > scheme.len()
            && link[..scheme.len()].eq_ignore_ascii_case(scheme)
            && is_host_char(s, start + scheme.len())
    });
    if !safe {
        return None;
    }
    let host = colon + 3;
    let domain = DomainScan::new(s, host).length_from(host, true);
    if domain == 0 {
        return None;
    }
    let end = extend(b, host + domain);
    let len = delimit(&b[colon..end]);
    (len > 0).then_some(start..colon + len)
}

/// The email autolinks in one run of text, as cmark-gfm's
/// `postprocess_text` finds them: each a range of `text` and whether its
/// destination needs `mailto:` (it does unless the text starts with
/// `mailto:` or `xmpp:`).
///
/// It follows cmark-gfm's loop, quirks included. The address before an
/// `@` reaches back no further than the text after the last `@` looked
/// at; a failed address skips the text it read; and when the part after
/// an `@` runs into another `@`, the search moves to that one but keeps
/// what it learned so far: whether `mailto:` or `xmpp:` was seen, and how
/// many dots (so in `x@y.co@www.` the dot before the second `@` counts,
/// and `y.co@www` is a link). Every byte is read a bounded number of
/// times.
pub(crate) fn emails(text: &[u8]) -> Vec<(Range<usize>, bool)> {
    let mut found = Vec::new();
    // Where to look for the next `@`; no address reaches back past it.
    let mut from = 0;
    'search: while let Some(first) = text[from..]
        .iter()
        .position(|&c| c == b'@')
        .map(|i| from + i)
    {
        let mut at = first;
        let mut mailto = true;
        let mut xmpp = false;
        let mut dots = 0;
        'at: loop {
            let room = at - from;
            let mut rewind = 0;
            while rewind < room {
                let c = text[at - rewind - 1];
                if c.is_ascii_alphanumeric() || b".+-_".contains(&c) {
                    rewind += 1;
                    continue;
                }
                if c == b':' {
                    if protocol(text, b"mailto:", at - rewind, room - rewind) {
                        mailto = false;
                        rewind += 1;
                        continue;
                    }
                    if protocol(text, b"xmpp:", at - rewind, room - rewind) {
                        mailto = false;
                        xmpp = true;
                        rewind += 1;
                        continue;
                    }
                }
                break;
            }
            if rewind == 0 {
                from = at + 1;
                continue 'search;
            }
            let mut end = 1;
            while at + end < text.len() {
                let c = text[at + end];
                if c == b'@' {
                    // Look again from that `@`, after this one.
                    from = at + 1;
                    at += end;
                    continue 'at;
                }
                if c == b'.'
                    && text
                        .get(at + end + 1)
                        .is_some_and(u8::is_ascii_alphanumeric)
                {
                    dots += 1;
                } else if !(c.is_ascii_alphanumeric()
                    || c == b'-'
                    || c == b'_'
                    || (c == b'/' && xmpp))
                {
                    break;
                }
                end += 1;
            }
            let last = text[at + end - 1];
            if end < 2 || dots == 0 || !(last.is_ascii_alphabetic() || last == b'.') {
                from = at + end;
                continue 'search;
            }
            let end = delimit(&text[at..at + end]);
            if end == 0 {
                from = at + 1;
                continue 'search;
            }
            found.push((at - rewind..at + end, mailto));
            from = at + end;
            continue 'search;
        }
    }
    found
}

/// Whether `protocol` ends just before `at` (with its `:` there) and
/// starts the text cmark-gfm is looking at, or follows a character that is
/// not an ASCII letter or digit. `room` is how many bytes come before `at`
/// in that text.
fn protocol(text: &[u8], protocol: &[u8], at: usize, room: usize) -> bool {
    let len = protocol.len();
    if len > room || &text[at - len..at] != protocol {
        return false;
    }
    len == room || !text[at - len - 1].is_ascii_alphanumeric()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delimit_cuts_as_cmark_gfm_does() {
        for (link, kept) in [
            ("www.a.b/c(d)", "www.a.b/c(d)"),
            ("www.a.b/c(d))", "www.a.b/c(d)"),
            ("www.a.b/c((d))", "www.a.b/c((d))"),
            ("www.a.b.,:", "www.a.b"),
            ("www.a.b/c&amp;", "www.a.b/c"),
            ("www.a.b&;", "www.a.b&"),
            ("www.a.b/c<d", "www.a.b/c"),
            ("www..", "www"),
        ] {
            assert_eq!(&link[..delimit(link.as_bytes())], kept, "{link:?}");
        }
    }

    #[test]
    fn host_names_follow_the_underscore_rule() {
        let mut memo = None;
        assert_eq!(www("www.a_b.c.d", 0, &mut memo), Some(11));
        assert_eq!(www("www.a.b_c.d", 0, &mut None), None);
        assert_eq!(www("www.a.b.c_d", 0, &mut None), None);
        // One scan answers for both: the second has only one label left
        // before its last.
        let text = "www._www.x";
        let mut memo = None;
        assert_eq!(www(text, 0, &mut memo), None);
        assert_eq!(www(text, 5, &mut memo), Some(10));
        assert_eq!(url("http://a_", 4), Some(0..8));
        assert_eq!(url("http://a_b.c", 4), None);
        assert_eq!(url("xhttp://a.b", 5), None);
        assert_eq!(url("1http://a.b", 5), Some(1..11));
    }

    #[test]
    fn emails_are_found_as_cmark_gfm_finds_them() {
        let links = |text: &str| -> Vec<(String, bool)> {
            emails(text.as_bytes())
                .into_iter()
                .map(|(range, mailto)| (text[range].to_owned(), mailto))
                .collect()
        };
        assert_eq!(links("a@b@c.de"), [("b@c.de".to_owned(), true)]);
        assert_eq!(links("mailto:@b.c"), [("mailto:@b.c".to_owned(), false)]);
        assert_eq!(links("MAILTO:a@b.c"), [("a@b.c".to_owned(), true)]);
        assert_eq!(
            links("x:mailto:a@b.c"),
            [("mailto:a@b.c".to_owned(), false)]
        );
        assert_eq!(
            links("xmpp:mailto:a@b.c"),
            [("xmpp:mailto:a@b.c".to_owned(), false)]
        );
        assert_eq!(links("xmpp:a@b.c/"), []);
        assert_eq!(links("a@b.c-"), [] as [(String, bool); 0]);
        assert_eq!(links("@a.b.c@. x"), [] as [(String, bool); 0]);
        // Quirks of cmark-gfm's loop: a failed address hides a protocol
        // in the text it read, and an address that runs into another `@`
        // keeps its dots and protocol.
        assert_eq!(links("p@xmpp:a@b.c"), [("a@b.c".to_owned(), true)]);
        assert_eq!(links("x@y.co@www."), [("y.co@www".to_owned(), true)]);
        assert_eq!(
            links("mailto:a@b.cx@y.co"),
            [("b.cx@y.co".to_owned(), false)]
        );
    }

    #[test]
    fn every_at_sign_is_examined() {
        let text = format!("{}a@b.co", "@ ".repeat(5000));
        assert_eq!(emails(text.as_bytes()).len(), 1);
        let text = format!("{}a@b.co", "x@".repeat(5000));
        assert_eq!(emails(text.as_bytes()), [(10_000..10_006, true)]);
    }
}
