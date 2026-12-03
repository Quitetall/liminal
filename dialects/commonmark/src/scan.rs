//! Character classes, escapes, entities, and the small hand-written scanners
//! the block and inline phases share.

use crate::entities::ENTITIES;
use crate::punct::PUNCT_RANGES;

/// ASCII punctuation, the set a backslash may escape (spec §2.4).
pub(crate) fn is_ascii_punct(b: u8) -> bool {
    b.is_ascii_punctuation()
}

/// Unicode punctuation for flanking rules: general categories P and S (spec §2.1).
pub(crate) fn is_punct(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_punctuation();
    }
    let cp = c as u32;
    PUNCT_RANGES
        .binary_search_by(|&(lo, hi)| {
            if cp < lo {
                std::cmp::Ordering::Greater
            } else if cp > hi {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Unicode whitespace for flanking rules (spec §2.1).
pub(crate) fn is_unicode_ws(c: char) -> bool {
    c.is_whitespace()
}

/// Space, tab, newline, vertical tab, form feed, carriage return.
pub(crate) fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

pub(crate) fn is_space_or_tab(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

/// Decode a character reference at the start of `s` (which begins with `&`).
/// Returns the replacement text and the number of bytes consumed.
pub(crate) fn decode_entity(s: &str) -> Option<(String, usize)> {
    let b = s.as_bytes();
    if b.first() != Some(&b'&') {
        return None;
    }
    if b.get(1) == Some(&b'#') {
        let (radix, start, max) = if matches!(b.get(2), Some(b'x' | b'X')) {
            (16, 3, 6)
        } else {
            (10, 2, 7)
        };
        let mut i = start;
        while i < b.len() && i - start < max && (b[i] as char).is_digit(radix) {
            i += 1;
        }
        if i == start || b.get(i) != Some(&b';') {
            return None;
        }
        let cp = u32::from_str_radix(&s[start..i], radix).ok()?;
        let c = match cp {
            0 => '\u{fffd}',
            _ => char::from_u32(cp).unwrap_or('\u{fffd}'),
        };
        return Some((c.to_string(), i + 1));
    }
    let mut i = 1;
    while i < b.len() && i <= 32 && b[i].is_ascii_alphanumeric() {
        i += 1;
    }
    if i == 1 || b.get(i) != Some(&b';') {
        return None;
    }
    let name = &s[1..i];
    let at = ENTITIES.binary_search_by(|(k, _)| (*k).cmp(name)).ok()?;
    Some((ENTITIES[at].1.to_owned(), i + 1))
}

/// Remove backslash escapes and decode character references.
pub(crate) fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut run = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() && is_ascii_punct(b[i + 1]) {
            out.push_str(&s[run..i]);
            run = i + 1;
            i += 2;
        } else if b[i] == b'&' {
            if let Some((text, len)) = decode_entity(&s[i..]) {
                out.push_str(&s[run..i]);
                out.push_str(&text);
                i += len;
                run = i;
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out.push_str(&s[run..]);
    out
}

/// Percent-encode a link destination. `%` itself is kept, so existing
/// escapes survive.
pub(crate) fn normalize_uri(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_alphanumeric() || b";/?:@&=+$,-_.!~*'()#%".contains(&c) {
            out.push(c as char);
        } else {
            out.push('%');
            out.push(HEX[(c >> 4) as usize] as char);
            out.push(HEX[(c & 15) as usize] as char);
        }
        i += 1;
    }
    out
}

/// Append `s` to `out` with `&`, `<`, `>` and `"` escaped.
pub(crate) fn escape_html(s: &str, out: &mut String) {
    let mut run = 0;
    for (i, b) in s.bytes().enumerate() {
        let rep = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            _ => continue,
        };
        out.push_str(&s[run..i]);
        out.push_str(rep);
        run = i + 1;
    }
    out.push_str(&s[run..]);
}

/// Append a link destination to `out` for use in an attribute. As
/// [`escape_html`], and `'` is escaped too.
pub(crate) fn escape_href(s: &str, out: &mut String) {
    for (i, part) in s.split('\'').enumerate() {
        if i > 0 {
            out.push_str("&#x27;");
        }
        escape_html(part, out);
    }
}

/// Normalize a link label (given with its brackets) for matching (spec §6.3).
pub(crate) fn normalize_label(raw: &str) -> String {
    let inner = &raw[1..raw.len() - 1];
    let mut collapsed = String::with_capacity(inner.len());
    for word in inner.split([' ', '\t', '\r', '\n']).filter(|w| !w.is_empty()) {
        if !collapsed.is_empty() {
            collapsed.push(' ');
        }
        collapsed.push_str(word);
    }
    collapsed.to_lowercase().to_uppercase()
}

/// Length of a link label `[...]` at `pos`, or 0.
pub(crate) fn scan_link_label(s: &str, pos: usize) -> usize {
    let b = s.as_bytes();
    if b.get(pos) != Some(&b'[') {
        return 0;
    }
    let mut i = pos + 1;
    let mut chars = 0;
    while i < b.len() {
        match b[i] {
            b']' => return i + 1 - pos,
            b'[' => return 0,
            b'\\' => {
                if i + 1 >= b.len() {
                    return 0;
                }
                i += 1;
                chars += 1;
                i += s[i..].chars().next().map_or(1, char::len_utf8);
            }
            _ => i += s[i..].chars().next().map_or(1, char::len_utf8),
        }
        chars += 1;
        if chars > 1000 {
            return 0;
        }
    }
    0
}

/// Parse a link destination at `pos`. Returns the decoded destination and the
/// position after it.
pub(crate) fn scan_link_destination(s: &str, pos: usize) -> Option<(String, usize)> {
    let b = s.as_bytes();
    if b.get(pos) == Some(&b'<') {
        let mut i = pos + 1;
        while i < b.len() {
            match b[i] {
                b'>' => return Some((normalize_uri(&unescape(&s[pos + 1..i])), i + 1)),
                b'<' | b'\n' => return None,
                b'\\' if i + 1 < b.len() && b[i + 1] != b'\n' => i += 2,
                _ => i += 1,
            }
        }
        return None;
    }
    let mut i = pos;
    let mut parens = 0u32;
    while i < b.len() {
        let c = b[i];
        if c == b'\\' && i + 1 < b.len() && is_ascii_punct(b[i + 1]) {
            i += 2;
        } else if c == b'(' {
            parens += 1;
            i += 1;
        } else if c == b')' {
            if parens == 0 {
                break;
            }
            parens -= 1;
            i += 1;
        } else if c <= 0x20 || c == 0x7f {
            break;
        } else {
            i += 1;
        }
    }
    if i == pos && b.get(i) != Some(&b')') {
        return None;
    }
    if parens != 0 {
        return None;
    }
    Some((normalize_uri(&unescape(&s[pos..i])), i))
}

/// Parse a link title at `pos`. Returns the decoded title and the position
/// after it.
pub(crate) fn scan_link_title(s: &str, pos: usize) -> Option<(String, usize)> {
    let b = s.as_bytes();
    let close = match b.get(pos)? {
        b'"' => b'"',
        b'\'' => b'\'',
        b'(' => b')',
        _ => return None,
    };
    let mut i = pos + 1;
    while i < b.len() {
        let c = b[i];
        if c == close {
            return Some((unescape(&s[pos + 1..i]), i + 1));
        }
        if c == b'(' && close == b')' {
            return None;
        }
        if c == b'\\' && i + 1 < b.len() {
            i += 1;
            i += s[i..].chars().next().map_or(1, char::len_utf8);
        } else {
            i += 1;
        }
    }
    None
}

/// Skip spaces and at most one line ending (with the spaces after it).
pub(crate) fn skip_spnl(s: &str, mut pos: usize) -> usize {
    let b = s.as_bytes();
    while pos < b.len() && is_space_or_tab(b[pos]) {
        pos += 1;
    }
    if pos < b.len() && b[pos] == b'\n' {
        pos += 1;
        while pos < b.len() && is_space_or_tab(b[pos]) {
            pos += 1;
        }
    }
    pos
}

fn skip_ws(b: &[u8], mut pos: usize) -> usize {
    while pos < b.len() && is_ws(b[pos]) {
        pos += 1;
    }
    pos
}

fn scan_tag_name(b: &[u8], pos: usize) -> Option<usize> {
    if !b.get(pos)?.is_ascii_alphabetic() {
        return None;
    }
    let mut i = pos + 1;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'-') {
        i += 1;
    }
    Some(i)
}

/// An open tag at `pos` (which holds `<`). Returns the position after `>`.
pub(crate) fn scan_open_tag(b: &[u8], pos: usize) -> Option<usize> {
    let mut i = scan_tag_name(b, pos + 1)?;
    loop {
        let after_ws = skip_ws(b, i);
        if after_ws == i {
            break;
        }
        let Some(&first) = b.get(after_ws) else { break };
        if !(first.is_ascii_alphabetic() || first == b'_' || first == b':') {
            break;
        }
        let mut j = after_ws + 1;
        while j < b.len() && (b[j].is_ascii_alphanumeric() || matches!(b[j], b':' | b'.' | b'_' | b'-'))
        {
            j += 1;
        }
        i = j;
        let eq = skip_ws(b, j);
        if b.get(eq) == Some(&b'=') {
            let v = skip_ws(b, eq + 1);
            match b.get(v)? {
                q @ (b'"' | b'\'') => {
                    let close = b[v + 1..].iter().position(|c| c == q)?;
                    i = v + 1 + close + 1;
                }
                _ => {
                    let mut k = v;
                    while k < b.len()
                        && !matches!(b[k], b'"' | b'\'' | b'=' | b'<' | b'>' | b'`')
                        && b[k] > 0x20
                    {
                        k += 1;
                    }
                    if k == v {
                        return None;
                    }
                    i = k;
                }
            }
        }
    }
    i = skip_ws(b, i);
    if b.get(i) == Some(&b'/') {
        i += 1;
    }
    (b.get(i) == Some(&b'>')).then_some(i + 1)
}

/// A closing tag at `pos` (which holds `<`, followed by `/`).
pub(crate) fn scan_close_tag(b: &[u8], pos: usize) -> Option<usize> {
    if b.get(pos + 1) != Some(&b'/') {
        return None;
    }
    let i = skip_ws(b, scan_tag_name(b, pos + 2)?);
    (b.get(i) == Some(&b'>')).then_some(i + 1)
}

fn find(b: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    if from > b.len() {
        return None;
    }
    b[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|at| from + at)
}

/// Any raw inline HTML construct at `pos` (which holds `<`): open or closing
/// tag, comment, processing instruction, declaration or CDATA (spec §6.6).
pub(crate) fn scan_html_inline(b: &[u8], pos: usize) -> Option<usize> {
    match *b.get(pos + 1)? {
        b'/' => scan_close_tag(b, pos),
        b'?' => find(b, pos + 2, b"?>").map(|at| at + 2),
        b'!' => {
            let rest = &b[pos..];
            if rest.starts_with(b"<!--") {
                if rest.starts_with(b"<!-->") {
                    Some(pos + 5)
                } else if rest.starts_with(b"<!--->") {
                    Some(pos + 6)
                } else {
                    find(b, pos + 4, b"-->").map(|at| at + 3)
                }
            } else if rest.starts_with(b"<![CDATA[") {
                find(b, pos + 9, b"]]>").map(|at| at + 3)
            } else if b.get(pos + 2).is_some_and(u8::is_ascii_alphabetic) {
                find(b, pos + 2, b">").map(|at| at + 1)
            } else {
                None
            }
        }
        _ => scan_open_tag(b, pos),
    }
}
