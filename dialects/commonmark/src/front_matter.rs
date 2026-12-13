//! GFM front matter: a YAML block between `---` lines at the very start of
//! a document, as GitHub shows it above a Markdown file. cmark-gfm does not
//! read it; GitHub strips it before rendering.
//!
//! The rule:
//! - the text's first line is `---`, optionally followed by spaces or tabs;
//! - its second line starts a YAML mapping: it does not start with a space,
//!   a tab, `#` or `-`, and has a key, then `:` followed by a space, a tab
//!   or the end of the line;
//! - a later line is `---` or `...`, optionally followed by spaces or tabs,
//!   and closes the block.
//!
//! Otherwise there is no front matter, and the text reads as CommonMark: a
//! thematic break, and perhaps a setext heading. The second rule keeps
//! CommonMark's own `---\nFoo\n---` (example 96) a heading.

/// Front matter found at the start of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    /// The lines between the fences, each ending in `\n`.
    pub(crate) text: String,
    /// The end of the closing line, before its line ending.
    pub(crate) end: usize,
    /// Where the text after the front matter starts.
    pub(crate) next: usize,
}

/// One line of `source` from `at`: its end (before the line ending) and
/// where the next line starts. Line endings are `\n`, `\r\n` and `\r`.
fn line(source: &[u8], at: usize) -> (usize, usize) {
    let mut end = at;
    while end < source.len() && source[end] != b'\n' && source[end] != b'\r' {
        end += 1;
    }
    let next = match source.get(end) {
        Some(b'\r') if source.get(end + 1) == Some(&b'\n') => end + 2,
        Some(_) => end + 1,
        None => end,
    };
    (end, next)
}

/// Whether `line` is `fence` followed only by spaces and tabs.
fn is_fence(line: &[u8], fence: &[u8]) -> bool {
    line.starts_with(fence) && line[fence.len()..].iter().all(|&c| c == b' ' || c == b'\t')
}

/// Whether `line` can start a YAML mapping: `key:` then a space, a tab or
/// the end of the line, with a key that is not empty and does not start
/// with a space, a tab, `#` or `-`.
fn starts_mapping(line: &[u8]) -> bool {
    if line
        .first()
        .is_none_or(|c| matches!(c, b' ' | b'\t' | b'#' | b'-'))
    {
        return false;
    }
    line.iter()
        .enumerate()
        .any(|(i, &c)| c == b':' && i > 0 && matches!(line.get(i + 1), None | Some(b' ' | b'\t')))
}

/// The front matter at `at`, the start of the text (after a byte order
/// mark), if there is one. Reads each line once.
pub(crate) fn find(source: &str, at: usize) -> Option<Found> {
    let bytes = source.as_bytes();
    let (end, next) = line(bytes, at);
    if !is_fence(&bytes[at..end], b"---") || next == end {
        return None;
    }
    let mut text = String::new();
    let mut start = next;
    let mut first = true;
    while start < bytes.len() {
        let (end, next) = line(bytes, start);
        let content = &bytes[start..end];
        if first {
            if !starts_mapping(content) {
                return None;
            }
            first = false;
        } else if is_fence(content, b"---") || is_fence(content, b"...") {
            return Some(Found { text, end, next });
        }
        text.push_str(&source[start..end]);
        text.push('\n');
        start = next;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str, end: usize, next: usize) -> Found {
        Found {
            text: text.to_owned(),
            end,
            next,
        }
    }

    #[test]
    fn front_matter_is_found() {
        for (text, at, yaml, end, next) in [
            ("---\na: b\n---\nx\n", 0, "a: b\n", 12, 13),
            ("---\na: b\n...\n", 0, "a: b\n", 12, 13),
            ("--- \t\na:\n\nb\n--- \n", 0, "a:\n\nb\n", 16, 17),
            ("---\r\na: 1\r\n---", 0, "a: 1\n", 14, 14),
            ("---\ra:\r---\r", 0, "a:\n", 10, 11),
            ("\u{feff}---\na: b\n---\n", 3, "a: b\n", 15, 16),
            ("---\n\"q\": x\n---\n", 0, "\"q\": x\n", 14, 15),
        ] {
            assert_eq!(find(text, at), Some(found(yaml, end, next)), "{text:?}");
        }
    }

    #[test]
    fn anything_else_is_not_front_matter() {
        for text in [
            "",
            "---",
            "---\n",
            "---\n---\n",
            "---\n\na: b\n---\n",
            "--- \n \t\na: b\n---\n",
            "---\na: b\n",
            "---\na: b\n----\n",
            "---\na: b\n ---\n",
            " ---\na: b\n---\n",
            "----\na: b\n---\n",
            "---x\na: b\n---\n",
            "***\na: b\n***\n",
            "x\n---\na: b\n---\n",
            "---\nFoo\n---\nBar\n---\nBaz\n",
            "---\nkey:value\n---\n",
            "---\n# a: b\n---\n",
            "---\n- a: b\n---\n",
            "---\n a: b\n---\n",
            "---\n: b\n---\n",
        ] {
            assert_eq!(find(text, 0), None, "{text:?}");
        }
    }
}
