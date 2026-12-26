//! The names of a BibTeX name field (`author`, `editor`) as CSL names.
//!
//! A field holds names separated by `and`. Each is written as BibTeX
//! writes one: `First von Last`, `von Last, First` or `von Last, Jr,
//! First`, where `von` is the words starting in lowercase, and a braced
//! group is one word whose case is its first letter's if it starts with a
//! command (`{\"O}`) and a capital's otherwise (`{van}`). A name wholly in
//! braces is a literal name, such as an organization's.

use serde_json::{Map, Value};

use crate::tex;

/// The CSL names of the BibTeX name field `field`.
pub(crate) fn names(field: &str) -> Vec<Value> {
    split_and(field)
        .into_iter()
        .filter_map(|name| one(name.trim()))
        .collect()
}

/// `field` split at each `and` outside braces with white space around it.
fn split_and(field: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    let bytes = field.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            b if depth == 0
                && b.is_ascii_whitespace()
                && bytes.len() >= at + 5
                && bytes[at + 1..at + 4].eq_ignore_ascii_case(b"and")
                && bytes[at + 4].is_ascii_whitespace() =>
            {
                parts.push(&field[start..at]);
                at += 4;
                start = at;
                continue;
            }
            _ => {}
        }
        at += 1;
    }
    parts.push(&field[start..]);
    parts
}

/// `text` split at each `sep` outside braces.
fn split_outside(text: &str, sep: impl Fn(char) -> bool) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (at, c) in text.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            c if depth == 0 && sep(c) => {
                parts.push(&text[start..at]);
                start = at + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

/// Whether the word `word` starts in lowercase, as BibTeX reads it.
fn lowercase(word: &str) -> bool {
    let mut chars = word.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '{' {
            // A command in braces is a letter with its own case; any other
            // braced group counts as a capital.
            if chars.peek() != Some(&'\\') {
                return false;
            }
            let rest: String = chars.collect();
            let letter = tex::plain(&tex::read(&format!("{{{rest}")));
            return letter.chars().next().is_some_and(char::is_lowercase);
        }
        if c.is_alphabetic() {
            return c.is_lowercase();
        }
    }
    false
}

/// The CSL name BibTeX writes as `name`; `None` if it is empty.
fn one(name: &str) -> Option<Value> {
    if name.is_empty() {
        return None;
    }
    let mut out = Map::new();
    if name == "others" {
        out.insert("literal".into(), Value::String("others".into()));
        return Some(Value::Object(out));
    }
    if whole_braced(name) {
        out.insert("literal".into(), Value::String(text(name)));
        return Some(Value::Object(out));
    }
    let parts: Vec<&str> = split_outside(name, |c| c == ',')
        .into_iter()
        .map(str::trim)
        .collect();
    // A tie, `Donald~E.`, joins words as a space does.
    let words = |part: &str| -> Vec<String> {
        split_outside(part, |c| c.is_whitespace() || c == '~')
            .into_iter()
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let (given, von, family, suffix) = match parts.as_slice() {
        [whole] => {
            let words = words(whole);
            let last = words.len().saturating_sub(1);
            let von_start = words[..last].iter().position(|word| lowercase(word));
            match von_start {
                Some(von_start) => {
                    let von_end = (von_start..last)
                        .rev()
                        .find(|&at| lowercase(&words[at]))
                        .unwrap_or(von_start);
                    (
                        words[..von_start].join(" "),
                        words[von_start..=von_end].join(" "),
                        words[von_end + 1..].join(" "),
                        String::new(),
                    )
                }
                None => (
                    words[..last].join(" "),
                    String::new(),
                    words[last..].join(" "),
                    String::new(),
                ),
            }
        }
        [before, rest @ ..] => {
            let (suffix, given) = match rest {
                [given] => (String::new(), (*given).to_owned()),
                [suffix, given, ..] => ((*suffix).to_owned(), (*given).to_owned()),
                [] => (String::new(), String::new()),
            };
            let words = words(before);
            let last = words.len().saturating_sub(1);
            let von_end = if words.first().is_some_and(|word| lowercase(word)) {
                (0..last).rev().find(|&at| lowercase(&words[at]))
            } else {
                None
            };
            match von_end {
                Some(von_end) => (
                    given,
                    words[..=von_end].join(" "),
                    words[von_end + 1..].join(" "),
                    suffix,
                ),
                None => (given, String::new(), words.join(" "), suffix),
            }
        }
        [] => return None,
    };
    let mut family = text(&family);
    // A family name that starts in lowercase words, `{van} Gogh`, keeps
    // them as a particle that is never dropped.
    let mut particle_end = None;
    let mut start = 0;
    for (at, _) in family.match_indices(' ') {
        if !family[start..at]
            .chars()
            .next()
            .is_some_and(char::is_lowercase)
        {
            break;
        }
        particle_end = Some(at);
        start = at + 1;
    }
    if let Some(at) = particle_end {
        let particle = family[..at].to_owned();
        family = family[at + 1..].to_owned();
        out.insert("non-dropping-particle".into(), Value::String(particle));
    }
    let (given, von, suffix) = (text(&given), text(&von), text(&suffix));
    if [&family, &given, &von, &suffix].iter().all(|part| part.is_empty()) && out.is_empty() {
        return None;
    }
    for (key, value) in [
        ("family", family),
        ("given", given),
        ("dropping-particle", von),
        ("suffix", suffix),
    ] {
        if !value.is_empty() {
            out.insert(key.into(), Value::String(value));
        }
    }
    Some(Value::Object(out))
}

/// Whether `name` is one braced group.
fn whole_braced(name: &str) -> bool {
    if !name.starts_with('{') || !name.ends_with('}') {
        return false;
    }
    let mut depth = 0usize;
    for (at, c) in name.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return at == name.len() - 1;
                }
            }
            _ => {}
        }
    }
    false
}

/// The TeX `tex` as plain text.
fn text(tex: &str) -> String {
    tex::plain(&tex::read(tex))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_three_forms_and_particles() {
        assert_eq!(
            Value::Array(names(
                "Last, First and von Der, Jean and Smith, Jr., John and {Acme Corporation} \
                 and Ludwig van Beethoven and {van} Gogh, Vincent and Charles Louis Xavier \
                 Joseph de la Vall{\\'e}e Poussin and {\\c{C}}elik, Ali and A and others"
            )),
            json!([
                {"family": "Last", "given": "First"},
                {"dropping-particle": "von", "family": "Der", "given": "Jean"},
                {"family": "Smith", "given": "John", "suffix": "Jr."},
                {"literal": "Acme Corporation"},
                {"dropping-particle": "van", "family": "Beethoven", "given": "Ludwig"},
                {"family": "Gogh", "given": "Vincent", "non-dropping-particle": "van"},
                {"dropping-particle": "de la", "family": "Vallée Poussin",
                 "given": "Charles Louis Xavier Joseph"},
                {"family": "Çelik", "given": "Ali"},
                {"family": "A"},
                {"literal": "others"},
            ])
        );
    }

    #[test]
    fn and_splits_only_outside_braces() {
        assert_eq!(
            Value::Array(names("{Barnes and Noble} AND Jane Doe")),
            json!([{"literal": "Barnes and Noble"}, {"family": "Doe", "given": "Jane"}])
        );
    }
}
