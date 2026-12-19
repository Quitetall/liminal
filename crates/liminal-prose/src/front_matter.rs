//! The title a document's front matter gives it.
//!
//! Front matter is YAML, and Liminal reads no YAML beyond this: the value
//! of a `title` key at the top level of the mapping, when it is a string
//! written plain, in quotes or as a block scalar. Anything else, such as a
//! list, a mapping, an alias, a tagged value or null (`~` or `null`), is
//! not a title.

use liminal_dialect::view::NodeRef;

use crate::kinds::FRONT_MATTER;

/// The title in the YAML front matter of `document`, if it has front
/// matter with a non-empty `title`: the string, with each run of white
/// space made one space and none at either end.
#[must_use]
pub fn front_matter_title(document: NodeRef<'_>) -> Option<String> {
    front_matter_string(document, "title")
}

/// The string value of the top-level `key` in the YAML front matter of
/// `document`, read as [`front_matter_title`] reads `title`.
#[must_use]
pub fn front_matter_string(document: NodeRef<'_>, key: &str) -> Option<String> {
    let front_matter = document
        .children()
        .find(|node| !node.is_shared() && node.is(FRONT_MATTER))?;
    if front_matter.str_attr("format").is_some_and(|f| f != "yaml") {
        return None;
    }
    yaml_string(front_matter.own_literal()?, key)
}

/// The value of the top-level `title` key of a YAML mapping, as
/// [`front_matter_title`] reads it.
#[cfg(test)]
fn yaml_title(yaml: &str) -> Option<String> {
    yaml_string(yaml, "title")
}

/// The value of the top-level `key` of a YAML mapping, as
/// [`front_matter_title`] reads `title`.
fn yaml_string(yaml: &str, key: &str) -> Option<String> {
    let lines: Vec<&str> = yaml.lines().collect();
    let (at, value) = lines
        .iter()
        .enumerate()
        .find_map(|(at, line)| key_value(line, key).map(|value| (at, value)))?;
    // The lines of the value after the first: those indented, and blank
    // ones among them.
    let more: Vec<&str> = lines[at + 1..]
        .iter()
        .copied()
        .take_while(|line| line.trim().is_empty() || line.starts_with([' ', '\t']))
        .collect();
    let value = value.trim();
    // A quoted scalar may hold a `#`; anything else ends at a comment.
    let plain = strip_comment(value).trim();
    let text = match value.chars().next() {
        Some('"') => double_quoted(value, &more)?,
        Some('\'') => single_quoted(value, &more)?,
        Some('|' | '>') if block_header(plain) => more.join(" "),
        Some('[' | '{' | '*' | '&' | '!' | '%' | '@' | '`' | '|' | '>') => return None,
        Some('-' | '?' | ':') if value.chars().nth(1).is_none_or(char::is_whitespace) => {
            return None;
        }
        _ => {
            let mut text = plain.to_owned();
            // A comment line ends a plain scalar.
            for line in more
                .iter()
                .take_while(|line| !line.trim_start().starts_with('#'))
            {
                text.push(' ');
                text.push_str(strip_comment(line).trim());
            }
            // YAML's null, written plain, is no title.
            if matches!(text.trim(), "~" | "null" | "Null" | "NULL") {
                return None;
            }
            text
        }
    };
    let title = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!title.is_empty()).then_some(title)
}

/// The value after `key:` if `line` is the top-level key `key`, plain or
/// quoted.
fn key_value<'l>(line: &'l str, key: &str) -> Option<&'l str> {
    let rest = line
        .strip_prefix(key)
        .or_else(|| line.strip_prefix('"')?.strip_prefix(key)?.strip_prefix('"'))
        .or_else(|| {
            line.strip_prefix('\'')?
                .strip_prefix(key)?
                .strip_prefix('\'')
        })?;
    let rest = rest.trim_start_matches([' ', '\t']).strip_prefix(':')?;
    (rest.is_empty() || rest.starts_with([' ', '\t'])).then_some(rest)
}

/// `value` without a comment: from a `#` after white space to the end.
fn strip_comment(value: &str) -> &str {
    let bytes = value.as_bytes();
    let at = (0..bytes.len())
        .find(|&i| bytes[i] == b'#' && (i == 0 || bytes[i - 1] == b' ' || bytes[i - 1] == b'\t'));
    at.map_or(value, |at| &value[..at])
}

/// Whether `value` is the header of a block scalar: `|` or `>` with an
/// optional chomping indicator and indentation digit.
fn block_header(value: &str) -> bool {
    value[1..]
        .chars()
        .all(|c| matches!(c, '+' | '-' | '1'..='9'))
}

/// A double-quoted scalar that starts `first` and goes on into `more`,
/// with its escapes read. `None` if it does not end.
fn double_quoted(first: &str, more: &[&str]) -> Option<String> {
    let mut text = String::new();
    let mut lines = std::iter::once(&first[1..]).chain(more.iter().map(|line| line.trim()));
    let mut line = lines.next()?;
    loop {
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => return Some(text),
                '\\' => match chars.next() {
                    Some('n') => text.push('\n'),
                    Some('t') => text.push('\t'),
                    Some('0') => text.push('\0'),
                    Some('x') => text.push(hex(&mut chars, 2)?),
                    Some('u') => text.push(hex(&mut chars, 4)?),
                    Some('U') => text.push(hex(&mut chars, 8)?),
                    Some(other) => text.push(other),
                    None => {}
                },
                c => text.push(c),
            }
        }
        line = lines.next()?;
        text.push(' ');
    }
}

/// The character whose code is the next `digits` hexadecimal digits.
fn hex(chars: &mut std::str::Chars<'_>, digits: usize) -> Option<char> {
    let code: String = chars.take(digits).collect();
    char::from_u32(u32::from_str_radix(&code, 16).ok()?)
}

/// A single-quoted scalar that starts `first` and goes on into `more`, with
/// `''` read as `'`. `None` if it does not end.
fn single_quoted(first: &str, more: &[&str]) -> Option<String> {
    let mut text = String::new();
    let mut lines = std::iter::once(&first[1..]).chain(more.iter().map(|line| line.trim()));
    let mut line = lines.next()?;
    loop {
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            if c != '\'' {
                text.push(c);
            } else if chars.peek() == Some(&'\'') {
                chars.next();
                text.push('\'');
            } else {
                return Some(text);
            }
        }
        line = lines.next()?;
        text.push(' ');
    }
}

#[cfg(test)]
mod tests {
    use super::yaml_title;

    #[test]
    fn titles() {
        for (yaml, title) in [
            ("title: T\ntags: [a]\n", Some("T")),
            ("id: x\ntitle:   Hello   world  \n", Some("Hello world")),
            ("title: Plain # a comment\n", Some("Plain")),
            ("title: C# in a #day\n", Some("C# in a")),
            (
                "title: \"Quoted: \\\"yes\\\" \\u00e9\"\n",
                Some("Quoted: \"yes\" \u{e9}"),
            ),
            ("title: 'It''s # here'\n", Some("It's # here")),
            (
                "title: >-\n  Folded\n  over lines\nnext: 1\n",
                Some("Folded over lines"),
            ),
            ("title: > # a comment\n  Folded\n", Some("Folded")),
            ("title: |\n  Kept\n\n  apart\n", Some("Kept apart")),
            (
                "title: A long\n  plain title\nnext: 1\n",
                Some("A long plain title"),
            ),
            ("title: Cut\n  # comment\n  short\n", Some("Cut")),
            ("title: \"over\n  two lines\"\n", Some("over two lines")),
            ("\"title\": Q\n", Some("Q")),
            ("title:\n", None),
            // YAML's null is no title; a quoted one is the string.
            ("title: ~\n", None),
            ("title: null\n", None),
            ("title: Null # a comment\n", None),
            ("title: NULL\n", None),
            ("title: \"null\"\n", Some("null")),
            ("title: '~'\n", Some("~")),
            ("title: ~ x\n", Some("~ x")),
            ("title: nullable\n", Some("nullable")),
            ("title: null\n  more\n", Some("null more")),
            ("title: ''\n", None),
            ("title: [a, b]\n", None),
            ("title: {a: b}\n", None),
            ("title: *anchor\n", None),
            ("title: !!str x\n", None),
            ("title: - x\n", None),
            ("title: \"unterminated\n", None),
            ("  title: nested\n", None),
            ("titles: no\n", None),
            ("subtitle: no\n", None),
            ("title:x\n", None),
            ("parent:\n  title: nested\n", None),
            ("", None),
        ] {
            assert_eq!(yaml_title(yaml).as_deref(), title, "{yaml:?}");
        }
    }

    #[test]
    fn the_first_title_counts() {
        assert_eq!(yaml_title("title: a\ntitle: b\n").as_deref(), Some("a"));
    }
}
