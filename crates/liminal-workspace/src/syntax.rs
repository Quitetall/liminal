//! Where a link's destination is spelled in its source: inline links,
//! reference links and their definitions, autolinks and Org links.
//!
//! The graph keeps a link's whole range and its destination decoded and
//! percent-encoded (see [`crate::Link::destination`]), not where the
//! destination is written. These scanners read the link's source by the
//! rules of CommonMark and Org, and a spelling found is checked against
//! the destination: decoded and encoded again, it must be the same, or
//! the range is not given.

use std::ops::Range;

use liminal_dialect::html::encode_uri;

use crate::analysis::{LinkDefinition, LinkSyntax};

/// What reading a link's source found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Spelling {
    /// The syntax. A reference link's definition is not filled in yet.
    pub(crate) syntax: LinkSyntax,
    /// Where the destination is spelled, for links that spell it
    /// themselves.
    pub(crate) destination_range: Option<Range<usize>>,
}

fn is_ascii_punct(b: u8) -> bool {
    b.is_ascii_punctuation()
}

/// The few named character references a destination is likely to hold.
/// One not here makes a spelling unchecked, not wrong.
const NAMED: &[(&str, &str)] = &[
    ("amp", "&"),
    ("apos", "'"),
    ("gt", ">"),
    ("lt", "<"),
    ("nbsp", "\u{a0}"),
    ("quot", "\""),
];

/// A character reference at the start of `s` (which starts with `&`):
/// its text and length, or `Err(())` for a named reference not in
/// [`NAMED`], or `Ok(None)` for no reference.
fn entity(s: &str) -> Result<Option<(String, usize)>, ()> {
    let b = s.as_bytes();
    if b.get(1) == Some(&b'#') {
        let (radix, start, max) = if matches!(b.get(2), Some(b'x' | b'X')) {
            (16, 3, 6)
        } else {
            (10, 2, 7)
        };
        let mut i = start;
        while i < b.len() && i - start < max && char::from(b[i]).is_digit(radix) {
            i += 1;
        }
        if i == start || b.get(i) != Some(&b';') {
            return Ok(None);
        }
        let code = u32::from_str_radix(&s[start..i], radix).map_err(|_| ())?;
        let c = if code == 0 {
            '\u{fffd}'
        } else {
            char::from_u32(code).unwrap_or('\u{fffd}')
        };
        return Ok(Some((c.to_string(), i + 1)));
    }
    let mut i = 1;
    while i < b.len() && i <= 32 && b[i].is_ascii_alphanumeric() {
        i += 1;
    }
    if i == 1 || b.get(i) != Some(&b';') {
        return Ok(None);
    }
    match NAMED.iter().find(|(name, _)| *name == &s[1..i]) {
        Some((_, text)) => Ok(Some(((*text).to_owned(), i + 1))),
        None => Err(()),
    }
}

/// `s` with backslash escapes removed and character references decoded,
/// as CommonMark reads a destination. `None` if it holds a named
/// reference this crate does not know.
fn unescape(s: &str) -> Option<String> {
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
            match entity(&s[i..]) {
                Ok(Some((text, len))) => {
                    out.push_str(&s[run..i]);
                    out.push_str(&text);
                    i += len;
                    run = i;
                }
                Ok(None) => i += 1,
                Err(()) => return None,
            }
        } else {
            i += 1;
        }
    }
    out.push_str(&s[run..]);
    Some(out)
}

/// Whether `spelled`, a Markdown destination as written (without `<>`),
/// reads as `destination`. A spelling with a character reference this
/// crate does not know is taken as read.
pub(crate) fn spells(spelled: &str, destination: &str) -> bool {
    unescape(spelled).is_none_or(|text| encode_uri(&text.replace('\0', "\u{fffd}")) == destination)
}

/// Skip spaces and tabs and at most one line ending, with the spaces,
/// tabs and block quote markers after it.
fn skip_spnl(b: &[u8], mut at: usize) -> usize {
    while at < b.len() && matches!(b[at], b' ' | b'\t') {
        at += 1;
    }
    if at < b.len() && matches!(b[at], b'\n' | b'\r') {
        let line = at + if b[at..].starts_with(b"\r\n") { 2 } else { 1 };
        let end = b[line..]
            .iter()
            .position(|&c| c == b'\n' || c == b'\r')
            .map_or(b.len(), |n| line + n);
        at = after_markers(b, line, end, false);
    }
    at
}

/// How deep parentheses may nest in a destination, as CommonMark reads it.
const MAX_PARENS: u32 = 32;

/// A destination at `at`: where it is spelled (inside `<>` if it has
/// them) and where it ends.
fn scan_destination(b: &[u8], at: usize, end: usize) -> Option<(Range<usize>, usize)> {
    if b.get(at) == Some(&b'<') {
        let mut i = at + 1;
        while i < end {
            match b[i] {
                b'>' => return Some((at + 1..i, i + 1)),
                b'<' | b'\n' | b'\r' => return None,
                b'\\' if i + 1 < end && b[i + 1] != b'\n' => i += 2,
                _ => i += 1,
            }
        }
        return None;
    }
    let mut i = at;
    let mut parens = 0u32;
    while i < end {
        let c = b[i];
        if c == b'\\' && i + 1 < end && is_ascii_punct(b[i + 1]) {
            i += 2;
        } else if c == b'(' {
            parens += 1;
            if parens > MAX_PARENS {
                return None;
            }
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
    (parens == 0).then_some((at..i, i))
}

/// The length of a link label `[…]` at `at`, or 0: no unescaped bracket
/// inside, at most 999 characters.
fn scan_link_label(s: &str, at: usize) -> usize {
    let b = s.as_bytes();
    if b.get(at) != Some(&b'[') {
        return 0;
    }
    let mut i = at + 1;
    let mut chars = 0;
    while i < b.len() {
        match b[i] {
            b']' => return i + 1 - at,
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

/// A link label as CommonMark matches it: white space collapsed and case
/// folded.
pub(crate) fn normalize_label(label: &str) -> String {
    let mut collapsed = String::with_capacity(label.len());
    for word in label
        .split([' ', '\t', '\r', '\n'])
        .filter(|w| !w.is_empty())
    {
        if !collapsed.is_empty() {
            collapsed.push(' ');
        }
        collapsed.push_str(word);
    }
    collapsed.to_lowercase().to_uppercase()
}

/// The `]` that closes the link text whose `[` is at `open`, before
/// `end`: brackets nest, and those in code spans, in raw HTML or
/// autolinks, or escaped do not count.
fn link_text_end(b: &[u8], open: usize, end: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = open;
    while i < end {
        match b[i] {
            b'\\' => {
                i += if i + 1 < end && is_ascii_punct(b[i + 1]) {
                    2
                } else {
                    1
                };
                continue;
            }
            b'`' => {
                let run = b[i..end].iter().take_while(|&&c| c == b'`').count();
                let mut j = i + run;
                let mut closed = None;
                while j < end {
                    if b[j] == b'`' {
                        let other = b[j..end].iter().take_while(|&&c| c == b'`').count();
                        if other == run {
                            closed = Some(j + other);
                            break;
                        }
                        j += other;
                    } else {
                        j += 1;
                    }
                }
                i = closed.unwrap_or(i + run);
                continue;
            }
            b'<' if b
                .get(i + 1)
                .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, b'/' | b'!' | b'?')) =>
            {
                if let Some(close) = b[i..end].iter().position(|&c| c == b'>') {
                    i += close + 1;
                    continue;
                }
            }
            b'[' => depth += 1,
            b']' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// How the Markdown link or image at `range` of `text` is written, and
/// where its destination is spelled when it spells it itself.
pub(crate) fn markdown(text: &str, range: Range<usize>, destination: &str) -> Spelling {
    let b = text.as_bytes();
    let end = range.end.min(b.len());
    let start = range.start.min(end);
    let open = if b.get(start) == Some(&b'!') {
        start + 1
    } else {
        start
    };
    let unknown = |syntax| Spelling {
        syntax,
        destination_range: None,
    };
    match b.get(open) {
        Some(b'[') => {}
        Some(b'<') if end > start + 1 && b[end - 1] == b'>' => {
            let inner = start + 1..end - 1;
            let spelled = &text[inner.clone()];
            let found = (encode_uri(spelled) == destination).then_some(inner);
            return Spelling {
                syntax: LinkSyntax::Autolink,
                destination_range: found,
            };
        }
        _ => {
            let found = (encode_uri(&text[start..end]) == destination).then_some(start..end);
            return Spelling {
                syntax: LinkSyntax::Bare,
                destination_range: found,
            };
        }
    }
    let Some(close) = link_text_end(b, open, end) else {
        return unknown(LinkSyntax::Other);
    };
    match b.get(close + 1) {
        Some(b'(') if close + 1 < end => {
            let at = skip_spnl(b, close + 2);
            let found = scan_destination(b, at, end)
                .map(|(spelled, _)| spelled)
                .filter(|spelled| spells(&text[spelled.clone()], destination));
            Spelling {
                syntax: LinkSyntax::Inline,
                destination_range: found,
            }
        }
        Some(b'[') if close + 1 < end => {
            let label = if b.get(close + 2) == Some(&b']') {
                &text[open + 1..close]
            } else {
                let len = scan_link_label(&text[..end], close + 1);
                if len < 2 {
                    return unknown(LinkSyntax::Other);
                }
                &text[close + 2..close + len]
            };
            unknown(LinkSyntax::Reference {
                label: label.to_owned(),
                definition: None,
            })
        }
        _ => unknown(LinkSyntax::Reference {
            label: text[open + 1..close].to_owned(),
            definition: None,
        }),
    }
}

/// Whether `range` starts inside one of the sorted, disjoint `ranges`.
fn inside(ranges: &[Range<usize>], at: usize) -> bool {
    let i = ranges.partition_point(|range| range.end <= at);
    ranges.get(i).is_some_and(|range| range.start <= at)
}

/// Every link reference definition of `text` that starts a line, after
/// any block quote markers and list markers, and is not inside the
/// sorted ranges `skip` (code and HTML blocks), with its normalized label,
/// in source order.
pub(crate) fn definitions(text: &str, skip: &[Range<usize>]) -> Vec<(String, LinkDefinition)> {
    let b = text.as_bytes();
    let mut found = Vec::new();
    let mut line = 0;
    while line < b.len() {
        let next = b[line..]
            .iter()
            .position(|&c| c == b'\n')
            .map_or(b.len(), |n| line + n + 1);
        if !inside(skip, line) {
            let at = after_markers(b, line, next, true);
            if b.get(at) == Some(&b'[')
                && b.get(at + 1) != Some(&b'^')
                && let Some(definition) = definition_at(text, at)
            {
                found.push(definition);
            }
        }
        line = next;
    }
    found
}

/// Every footnote definition of `text` (`[^label]: text`) that starts a
/// line, after any block quote markers, indented at most three spaces, and
/// is not inside the sorted ranges `skip`: its label, the range of its
/// line and the text on that line, in source order.
pub(crate) fn footnote_definitions(
    text: &str,
    skip: &[Range<usize>],
) -> Vec<(String, Range<usize>, String)> {
    let b = text.as_bytes();
    let mut found = Vec::new();
    let mut line = 0;
    while line < b.len() {
        let next = b[line..]
            .iter()
            .position(|&c| c == b'\n')
            .map_or(b.len(), |n| line + n + 1);
        if !inside(skip, line) {
            let at = after_markers(b, line, next, false);
            let indent = b[line..at].iter().rev().take_while(|&&c| c == b' ').count();
            let rest = text[at..next].trim_end_matches(['\n', '\r']);
            if indent <= 3
                && let Some(rest) = rest.strip_prefix("[^")
                && let Some((label, after)) = rest.split_once("]:")
                && !label.is_empty()
                && !label.contains(['[', ']'])
                && !label.contains(char::is_whitespace)
            {
                found.push((label.to_owned(), line..next, after.trim().to_owned()));
            }
        }
        line = next;
    }
    found
}

/// Where a line's text starts after its block quote markers, and its
/// list markers if `lists`.
fn after_markers(b: &[u8], mut at: usize, end: usize, lists: bool) -> usize {
    loop {
        let mut q = at;
        while q < end && matches!(b[q], b' ' | b'\t') {
            q += 1;
        }
        if q < end && b[q] == b'>' {
            at = q + 1;
            continue;
        }
        if !lists {
            return q;
        }
        if q + 1 < end && matches!(b[q], b'-' | b'*' | b'+') && matches!(b[q + 1], b' ' | b'\t') {
            at = q + 2;
            continue;
        }
        let digits = b[q..end].iter().take_while(|c| c.is_ascii_digit()).count();
        if (1..10).contains(&digits)
            && q + digits + 1 < end
            && matches!(b[q + digits], b'.' | b')')
            && matches!(b[q + digits + 1], b' ' | b'\t')
        {
            at = q + digits + 2;
            continue;
        }
        return q;
    }
}

/// The link reference definition whose `[` is at `at`, if one is.
fn definition_at(text: &str, at: usize) -> Option<(String, LinkDefinition)> {
    let b = text.as_bytes();
    let len = scan_link_label(text, at);
    if len < 2 {
        return None;
    }
    let label = &text[at + 1..at + len - 1];
    if label.trim().is_empty() || b.get(at + len) != Some(&b':') {
        return None;
    }
    let start = skip_spnl(b, at + len + 1);
    let (spelled, after) = scan_destination(b, start, b.len())?;
    if spelled.is_empty() && b.get(start) != Some(&b'<') {
        return None;
    }
    let end = b[after..]
        .iter()
        .position(|&c| c == b'\n' || c == b'\r')
        .map_or(b.len(), |n| after + n);
    Some((
        normalize_label(label),
        LinkDefinition {
            label: label.to_owned(),
            range: at..end,
            destination_range: spelled,
        },
    ))
}

/// A target as Org's `org-link-unescape` reads it: a run of backslashes
/// before a bracket or at the end is halved.
fn org_unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut run = 0;
    for c in raw.chars() {
        if c == '\\' {
            run += 1;
            continue;
        }
        let keep = if matches!(c, '[' | ']') { run / 2 } else { run };
        out.extend(std::iter::repeat_n('\\', keep));
        run = 0;
        out.push(c);
    }
    out.extend(std::iter::repeat_n('\\', run / 2));
    out.replace('\0', "\u{fffd}")
}

/// The path of Org's `file:PATH` link, as the Org dialect reads one: not
/// empty, not absolute, home-relative or a search, with no scheme of its
/// own.
fn org_file_path(target: &str) -> Option<&str> {
    let path = target.strip_prefix("file:")?;
    (!path.is_empty()
        && !path.starts_with(['/', '~', '#', '*'])
        && !crate::target::has_scheme(path)
        && !path.contains("::"))
    .then_some(path)
}

/// How the Org link at `range` of `text` (`[[target]]` or
/// `[[target][description]]`) spells its destination: the target, or the
/// path after `file:`.
pub(crate) fn org(text: &str, range: Range<usize>, destination: &str) -> Spelling {
    let b = text.as_bytes();
    let end = range.end.min(b.len());
    let start = range.start + 2;
    let mut found = None;
    if b.get(range.start..start) == Some(b"[[") {
        let mut run = 0;
        let mut i = start;
        while i < end {
            if b[i] == b'\\' {
                run += 1;
            } else if b[i] == b']' && run % 2 == 0 {
                break;
            } else {
                run = 0;
            }
            i += 1;
        }
        let raw = org_unescape(&text[start..i]);
        found = match org_file_path(&raw) {
            Some(path) => {
                let prefix = text[start..i].find(':').map_or(start, |n| start + n + 1);
                (encode_uri(path) == destination).then_some(prefix..i)
            }
            None => (encode_uri(&raw) == destination).then_some(start..i),
        };
    }
    Spelling {
        syntax: LinkSyntax::Org,
        destination_range: found,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spelled(text: &str, destination: &str) -> (LinkSyntax, Option<&'static str>) {
        let found = markdown(text, 0..text.len(), destination);
        let text: &'static str = Box::leak(text.to_owned().into_boxed_str());
        (
            found.syntax,
            found.destination_range.map(|range| &text[range]),
        )
    }

    #[test]
    fn inline_destinations_are_found() {
        assert_eq!(
            spelled("[a](b.md)", "b.md"),
            (LinkSyntax::Inline, Some("b.md"))
        );
        assert_eq!(
            spelled("[a [b] `]`](<c d.md> \"t\")", "c%20d.md"),
            (LinkSyntax::Inline, Some("c d.md"))
        );
        assert_eq!(
            spelled("![x](a\\_b.md#caf%C3%A9)", "a_b.md#caf%C3%A9"),
            (LinkSyntax::Inline, Some("a\\_b.md#caf%C3%A9"))
        );
        assert_eq!(
            spelled("[a](\n  caf\u{e9}.md)", "caf%C3%A9.md"),
            (LinkSyntax::Inline, Some("caf\u{e9}.md"))
        );
        assert_eq!(
            spelled("[a](\n> > b.md)", "b.md"),
            (LinkSyntax::Inline, Some("b.md"))
        );
        assert_eq!(spelled("[a]()", ""), (LinkSyntax::Inline, Some("")));
        assert_eq!(
            spelled("[a](x&amp;y.md)", "x&y.md"),
            (LinkSyntax::Inline, Some("x&amp;y.md"))
        );
        // A destination that reads otherwise is not given.
        assert_eq!(spelled("[a](b.md)", "c.md"), (LinkSyntax::Inline, None));
    }

    #[test]
    fn references_autolinks_and_bare_links() {
        let reference = |label: &str| LinkSyntax::Reference {
            label: label.to_owned(),
            definition: None,
        };
        assert_eq!(spelled("[a][Ref]", "x"), (reference("Ref"), None));
        assert_eq!(spelled("[Ref][]", "x"), (reference("Ref"), None));
        assert_eq!(spelled("[Ref]", "x"), (reference("Ref"), None));
        assert_eq!(
            spelled("<https://e.com/a>", "https://e.com/a"),
            (LinkSyntax::Autolink, Some("https://e.com/a"))
        );
        assert_eq!(
            spelled("<a@b.c>", "mailto:a@b.c"),
            (LinkSyntax::Autolink, None)
        );
        assert_eq!(
            spelled("https://e.com", "https://e.com"),
            (LinkSyntax::Bare, Some("https://e.com"))
        );
        assert_eq!(
            spelled("www.e.com", "http://www.e.com"),
            (LinkSyntax::Bare, None)
        );
    }

    #[test]
    fn footnote_definitions_are_found_outside_code() {
        let text = "Text[^a].\n\n[^a]: Used.\n   [^b]: Not yet used.\n    [^c]: Code.\n\
                    [^d e]: No.\n[^]: No.\n> [^q]: Quoted.\n```\n[^f]: Fenced.\n```\n";
        let fence = text.find("```").expect("fence")..text.len();
        let found: Vec<(String, String)> = footnote_definitions(text, &[fence])
            .into_iter()
            .map(|(label, _, text)| (label, text))
            .collect();
        let expected = [("a", "Used."), ("b", "Not yet used."), ("q", "Quoted.")];
        assert_eq!(
            found,
            expected.map(|(label, text)| (label.to_owned(), text.to_owned()))
        );
    }

    #[test]
    fn definitions_are_found_outside_code() {
        let text = "[a]: one.md\n> [B c]:\n>   <two words.md> \"t\"\n- [d]: three.md\n```\n[e]: no.md\n```\n[^f]: note\n";
        let code = text.find("```").unwrap()..text.rfind("```").unwrap() + 3;
        let found = definitions(text, &[code]);
        let labels: Vec<(&str, &str)> = found
            .iter()
            .map(|(label, definition)| {
                (label.as_str(), &text[definition.destination_range.clone()])
            })
            .collect();
        assert_eq!(
            labels,
            [("A", "one.md"), ("B C", "two words.md"), ("D", "three.md")]
        );
        assert_eq!(&text[found[0].1.range.clone()], "[a]: one.md");
    }

    #[test]
    fn org_targets_are_found() {
        let at = |text: &str, destination: &str| {
            org(text, 0..text.len(), destination)
                .destination_range
                .map(|range| text[range].to_owned())
        };
        assert_eq!(
            at("[[file:sub/a.org][x]]", "sub/a.org").as_deref(),
            Some("sub/a.org")
        );
        assert_eq!(
            at("[[./a b.org]]", "./a%20b.org").as_deref(),
            Some("./a b.org")
        );
        assert_eq!(
            at("[[file:a.org::*H]]", "file:a.org::*H").as_deref(),
            Some("file:a.org::*H")
        );
        assert_eq!(
            at("[[a\\]b.org]]", "a%5Db.org").as_deref(),
            Some("a\\]b.org")
        );
    }
}
