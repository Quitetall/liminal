//! Pandoc's attribute syntax, `{#id .class key=value}`, as `gfmx@1` reads
//! and writes it.
//!
//! One spec is `{`, optional whitespace, one or more attributes separated
//! by whitespace, optional whitespace and `}`, where whitespace is spaces,
//! tabs and line endings. An attribute is
//!
//! - `#id`: word characters, `-`, `_`, `:` and `.`;
//! - `.class`: word characters, `-` and `_`;
//! - `key=value`: an ASCII key, `[A-Za-z_:][A-Za-z0-9_.:-]*`, then `=` with
//!   no space around it, then a value in double quotes (no escapes; it may
//!   hold `}` and line endings) or a run of characters other than
//!   whitespace and `<>=\`'"}`. Character references are decoded in values.
//!
//! A word character is one that is not whitespace, a control character, or
//! punctuation or a symbol (Unicode categories P and S). Specs written
//! next to each other, with nothing between them, form one run and merge.
//!
//! The attributes of a run, and of the runs that reach one node, fold as
//! pandoc 3.11 folds them ([`Attributes::merge`]): the first id wins,
//! classes keep the order written without repeats, and a key written again
//! replaces the earlier pair and moves to the end.
//!
//! Scanning is linear in the text however many `{` it holds: a
//! [`Scanner`] remembers where the next `"` is, so a run of unclosed
//! quoted values is not searched again from each `{`.

// The block and inline phases read attributes (tracks `blocks` and
// `inlines`) and the gfmx emitter writes them (track `emit`); until then
// only the tests use the scanner.
#![cfg_attr(
    not(test),
    expect(dead_code, reason = "the parser and emitter tracks use these")
)]

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::scan::{decode_entity, is_punct};

/// The attributes an author wrote on a node, `{#id .class key=value}`,
/// folded as pandoc folds them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Attributes {
    /// The first id written, as `#id` or `id="…"`.
    pub id: Option<String>,
    /// The classes in the order written, without repeats. `class="a b"`
    /// adds `a` and `b`.
    pub classes: Vec<String>,
    /// The other key-value pairs. A key written again replaces the earlier
    /// pair and moves to the end.
    pub pairs: Vec<(String, String)>,
    /// The source range of each `{…}` the attributes were read from, in
    /// the order they were read.
    pub specs: Vec<Range<usize>>,
}

/// One attribute of a spec, before folding.
#[derive(Debug, Clone, PartialEq, Eq)]
enum One {
    Id(String),
    Class(String),
    Pair(String, String),
}

impl Attributes {
    /// Whether there is nothing to say: no id, no class and no pair.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.id.is_none() && self.classes.is_empty() && self.pairs.is_empty()
    }

    /// Fold `later`, written after these, into these.
    pub fn merge(&mut self, later: Attributes) {
        let mut fold = Fold::new(std::mem::take(self));
        if let Some(id) = later.id {
            fold.add(One::Id(id));
        }
        for class in later.classes {
            fold.add(One::Class(class));
        }
        for (key, value) in later.pairs {
            fold.add(One::Pair(key, value));
        }
        *self = fold.finish();
        self.specs.extend(later.specs);
    }

    /// Fold `all`, in the order written, into one, as [`Attributes::merge`]
    /// would one after another, but in time linear in their size however
    /// many there are.
    #[must_use]
    pub fn fold(all: impl IntoIterator<Item = Attributes>) -> Attributes {
        let mut fold = Fold::new(Attributes::default());
        let mut specs = Vec::new();
        for later in all {
            if let Some(id) = later.id {
                fold.add(One::Id(id));
            }
            for class in later.classes {
                fold.add(One::Class(class));
            }
            for (key, value) in later.pairs {
                fold.add(One::Pair(key, value));
            }
            specs.extend(later.specs);
        }
        let mut attributes = fold.finish();
        attributes.specs = specs;
        attributes
    }
}

/// Attributes being folded, in time linear in how many are added.
struct Fold {
    attributes: Attributes,
    classes: HashSet<String>,
    /// The pairs so far; a replaced pair leaves `None` behind.
    pairs: Vec<Option<(String, String)>>,
    /// Where each key's pair is in `pairs`.
    keys: HashMap<String, usize>,
}

impl Fold {
    fn new(mut attributes: Attributes) -> Self {
        let classes = attributes.classes.iter().cloned().collect();
        let pairs: Vec<Option<(String, String)>> = std::mem::take(&mut attributes.pairs)
            .into_iter()
            .map(Some)
            .collect();
        let keys = pairs
            .iter()
            .enumerate()
            .filter_map(|(at, pair)| Some((pair.as_ref()?.0.clone(), at)))
            .collect();
        Self {
            attributes,
            classes,
            pairs,
            keys,
        }
    }

    fn add(&mut self, one: One) {
        match one {
            One::Id(id) => {
                if self.attributes.id.is_none() && !id.is_empty() {
                    self.attributes.id = Some(id);
                }
            }
            One::Class(class) => {
                if self.classes.insert(class.clone()) {
                    self.attributes.classes.push(class);
                }
            }
            One::Pair(key, value) if key == "id" => self.add(One::Id(value)),
            One::Pair(key, value) if key == "class" => {
                for class in value.split_whitespace() {
                    self.add(One::Class(class.to_owned()));
                }
            }
            One::Pair(key, value) => {
                if let Some(earlier) = self.keys.insert(key.clone(), self.pairs.len()) {
                    self.pairs[earlier] = None;
                }
                self.pairs.push(Some((key, value)));
            }
        }
    }

    fn finish(self) -> Attributes {
        let mut attributes = self.attributes;
        attributes.pairs = self.pairs.into_iter().flatten().collect();
        attributes
    }
}

/// A character of a word: not whitespace, not a control character, and
/// neither punctuation nor a symbol.
fn is_word(c: char) -> bool {
    !c.is_whitespace() && !c.is_control() && !is_punct(c)
}

/// A character an id may hold.
fn is_id_char(c: char) -> bool {
    is_word(c) || matches!(c, '-' | '_' | ':' | '.')
}

/// A character a class may hold.
fn is_class_char(c: char) -> bool {
    is_word(c) || matches!(c, '-' | '_')
}

/// Whitespace inside a spec: spaces, tabs and line endings.
fn is_spec_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

/// Whether `c` may end an unquoted value.
fn ends_unquoted(b: u8) -> bool {
    is_spec_ws(b) || matches!(b, b'<' | b'>' | b'=' | b'`' | b'\'' | b'"' | b'}')
}

/// The text with its character references decoded.
fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(amp) = text[at..].find('&') {
        out.push_str(&text[at..at + amp]);
        at += amp;
        if let Some((decoded, used)) = decode_entity(&text[at..]) {
            out.push_str(&decoded);
            at += used;
        } else {
            out.push('&');
            at += 1;
        }
    }
    out.push_str(&text[at..]);
    out
}

/// Reads specs and runs in one text. Scanning from many `{` of the same
/// text, in either direction, is linear in the text.
#[derive(Debug)]
pub(crate) struct Scanner<'a> {
    text: &'a str,
    /// Where the next `"` is: for every offset in `from..=next` (or from
    /// `from` on, when `next` is `None`), the first `"` at or after it.
    quotes: Option<(usize, Option<usize>)>,
}

impl<'a> Scanner<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self { text, quotes: None }
    }

    /// The offset of the first `"` at or after `at`.
    fn next_quote(&mut self, at: usize) -> Option<usize> {
        let bytes = self.text.as_bytes();
        let find = |range: Range<usize>| {
            bytes[range.clone()]
                .iter()
                .position(|&b| b == b'"')
                .map(|k| range.start + k)
        };
        let next = match self.quotes {
            Some((from, next)) if at >= from && next.is_none_or(|n| at <= n) => return next,
            Some((from, next)) if at < from => find(at..from).or(next),
            _ => find(at..bytes.len()),
        };
        self.quotes = Some((at, next));
        next
    }

    fn skip_ws(&self, mut at: usize) -> usize {
        let bytes = self.text.as_bytes();
        while at < bytes.len() && is_spec_ws(bytes[at]) {
            at += 1;
        }
        at
    }

    /// The characters from `at` that satisfy `keep`, as a range; `None`
    /// if there are none.
    fn word(&self, at: usize, keep: fn(char) -> bool) -> Option<usize> {
        let end = self.text[at..]
            .char_indices()
            .find(|&(_, c)| !keep(c))
            .map_or(self.text.len(), |(k, _)| at + k);
        (end > at).then_some(end)
    }

    /// One attribute at `at`, and where it ends.
    fn one(&mut self, at: usize) -> Option<(One, usize)> {
        let bytes = self.text.as_bytes();
        match *bytes.get(at)? {
            b'#' => {
                let end = self.word(at + 1, is_id_char)?;
                Some((One::Id(self.text[at + 1..end].to_owned()), end))
            }
            b'.' => {
                let end = self.word(at + 1, is_class_char)?;
                Some((One::Class(self.text[at + 1..end].to_owned()), end))
            }
            first if first.is_ascii_alphabetic() || first == b'_' || first == b':' => {
                let mut end = at + 1;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric()
                        || matches!(bytes[end], b'_' | b'.' | b':' | b'-'))
                {
                    end += 1;
                }
                let key = &self.text[at..end];
                if bytes.get(end) != Some(&b'=') {
                    return None;
                }
                let start = end + 1;
                let (value, end) = if bytes.get(start) == Some(&b'"') {
                    let close = self.next_quote(start + 1)?;
                    (&self.text[start + 1..close], close + 1)
                } else {
                    let mut end = start;
                    while end < bytes.len() && !ends_unquoted(bytes[end]) {
                        end += 1;
                    }
                    if end == start {
                        return None;
                    }
                    (&self.text[start..end], end)
                };
                Some((One::Pair(key.to_owned(), decode(value)), end))
            }
            _ => None,
        }
    }

    /// One spec, `{…}`, at `at`: its attributes and the offset after its
    /// `}`.
    fn spec(&mut self, at: usize) -> Option<(Vec<One>, usize)> {
        let bytes = self.text.as_bytes();
        if bytes.get(at) != Some(&b'{') {
            return None;
        }
        let (first, mut at) = self.one(self.skip_ws(at + 1))?;
        let mut all = vec![first];
        loop {
            let after = self.skip_ws(at);
            if after > at
                && let Some((one, end)) = self.one(after)
            {
                all.push(one);
                at = end;
                continue;
            }
            return (bytes.get(after) == Some(&b'}')).then_some((all, after + 1));
        }
    }

    /// The run of specs at `at`, merged, and the offset after its last
    /// `}`.
    pub(crate) fn run(&mut self, at: usize) -> Option<(Attributes, usize)> {
        let (first, mut end) = self.spec(at)?;
        let mut fold = Fold::new(Attributes::default());
        let mut specs = Vec::new();
        let mut start = at;
        let mut ones = first;
        loop {
            for one in ones {
                fold.add(one);
            }
            specs.push(start..end);
            let Some((next, next_end)) = self.spec(end) else {
                let mut attributes = fold.finish();
                attributes.specs = specs;
                return Some((attributes, end));
            };
            start = end;
            end = next_end;
            ones = next;
        }
    }

    /// The run that ends exactly at `end`, starting at the leftmost `{`
    /// it can start at: its start and its attributes. Each `{` before
    /// `end` is tried once.
    pub(crate) fn trailing_run(&mut self, end: usize) -> Option<(usize, Attributes)> {
        let bytes = self.text.as_bytes();
        // reaches[k]: a run starting at the k-th `{` ends exactly at `end`.
        let opens: Vec<usize> = (0..end).filter(|&k| bytes[k] == b'{').collect();
        let mut reaches = vec![false; opens.len()];
        for index in (0..opens.len()).rev() {
            let Some((_, after)) = self.spec(opens[index]) else {
                continue;
            };
            reaches[index] = after == end
                || (after < end && opens.binary_search(&after).is_ok_and(|next| reaches[next]));
        }
        let first = opens
            .iter()
            .zip(&reaches)
            .find_map(|(&at, &reaches)| reaches.then_some(at))?;
        let (attributes, after) = self.run(first)?;
        (after == end).then_some((first, attributes))
    }
}

/// Whether `text` can be written bare after `#` or `.`.
fn bare(text: &str, keep: fn(char) -> bool) -> bool {
    !text.is_empty() && text.chars().all(keep)
}

/// `value` in double quotes, with `&`, `"` and line endings written as
/// character references, so that it reads back as it is.
fn quoted(value: &str, out: &mut String) {
    out.push('"');
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            _ => out.push(c),
        }
    }
    out.push('"');
}

/// Write `attributes` as one spec, `{#id .class key="value"}`, or nothing
/// if they are empty. An id or class that cannot be written bare is
/// written as `id="…"` or `class="…"`. Keys are written as they are; a
/// key the syntax cannot carry, or a class holding whitespace, does not
/// read back, which the emitter reports.
pub(crate) fn write(attributes: &Attributes, out: &mut String) {
    if attributes.is_empty() {
        return;
    }
    let mut parts: Vec<String> = Vec::new();
    if let Some(id) = &attributes.id {
        if bare(id, is_id_char) {
            parts.push(format!("#{id}"));
        } else {
            let mut part = String::from("id=");
            quoted(id, &mut part);
            parts.push(part);
        }
    }
    for class in &attributes.classes {
        if bare(class, is_class_char) {
            parts.push(format!(".{class}"));
        } else {
            let mut part = String::from("class=");
            quoted(class, &mut part);
            parts.push(part);
        }
    }
    for (key, value) in &attributes.pairs {
        let mut part = format!("{key}=");
        quoted(value, &mut part);
        parts.push(part);
    }
    out.push('{');
    out.push_str(&parts.join(" "));
    out.push('}');
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The attributes of the run at the start of `text`, which must reach
    /// its end, without their spec ranges.
    fn read(text: &str) -> Option<Attributes> {
        let (mut attributes, end) = Scanner::new(text).run(0)?;
        assert_eq!(end, text.len(), "{text:?} reads to its end");
        attributes.specs.clear();
        Some(attributes)
    }

    fn attributes(id: Option<&str>, classes: &[&str], pairs: &[(&str, &str)]) -> Attributes {
        Attributes {
            id: id.map(str::to_owned),
            classes: classes.iter().map(|s| (*s).to_owned()).collect(),
            pairs: pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            specs: Vec::new(),
        }
    }

    /// Each case was read by pandoc 3.11 (`commonmark_x`) after a code
    /// span, `` `c`{…} ``, where the code takes the attributes.
    #[test]
    fn specs_read_as_pandoc_reads_them() {
        let read_as = [
            ("{#a}", attributes(Some("a"), &[], &[])),
            ("{#é}", attributes(Some("é"), &[], &[])),
            ("{#1a}", attributes(Some("1a"), &[], &[])),
            ("{#-a}", attributes(Some("-a"), &[], &[])),
            ("{#a:b.c}", attributes(Some("a:b.c"), &[], &[])),
            ("{.-a}", attributes(None, &["-a"], &[])),
            ("{ #a  .b }", attributes(Some("a"), &["b"], &[])),
            ("{\t.a\n.b\t}", attributes(None, &["a", "b"], &[])),
            ("{#a #b}", attributes(Some("a"), &[], &[])),
            ("{id=x #y}", attributes(Some("x"), &[], &[])),
            (
                "{class=\"a b\" .c .a}",
                attributes(None, &["a", "b", "c"], &[]),
            ),
            (
                "{a=1 b=2 a=3}",
                attributes(None, &[], &[("b", "2"), ("a", "3")]),
            ),
            (
                "{k=\"a b\" k2=c}",
                attributes(None, &[], &[("k", "a b"), ("k2", "c")]),
            ),
            ("{k=a&quot;b}", attributes(None, &[], &[("k", "a\"b")])),
            ("{k=&#x7b;}", attributes(None, &[], &[("k", "{")])),
            ("{k=\"{x}\"}", attributes(None, &[], &[("k", "{x}")])),
            ("{k=\"a\nb\"}", attributes(None, &[], &[("k", "a\nb")])),
            ("{k=a{b}", attributes(None, &[], &[("k", "a{b")])),
            ("{k=a\\b}", attributes(None, &[], &[("k", "a\\b")])),
            (
                "{:k=1 _k=2 a.b=3 x-y=4}",
                attributes(
                    None,
                    &[],
                    &[(":k", "1"), ("_k", "2"), ("a.b", "3"), ("x-y", "4")],
                ),
            ),
            ("{.a}{.b}{#c}", attributes(Some("c"), &["a", "b"], &[])),
        ];
        for (text, expected) in read_as {
            assert_eq!(read(text), Some(expected), "{text:?}");
        }
        let text = [
            "{.a.b}",
            "{.😀}",
            "{k='v'}",
            "{é=1}",
            "{k=}",
            "{}",
            "{ }",
            "{k = v}",
            "{.a,.b}",
            "{#a&amp;}",
            "{k=\"a\"b}",
            "{k=a\"b}",
            "{k=a<b}",
            "{#}",
            "{.}",
            "{k=\"a}",
            "{.a",
        ];
        for text in text {
            assert_eq!(Scanner::new(text).run(0), None, "{text:?}");
        }
    }

    #[test]
    fn a_run_records_each_spec() {
        let (attributes, end) = Scanner::new("{.a} {.b}{#c}").run(5).unwrap();
        assert_eq!(end, 13);
        assert_eq!(attributes.specs, vec![5..9, 9..13]);
        assert_eq!(attributes.classes, ["b"]);
        assert_eq!(attributes.id.as_deref(), Some("c"));
    }

    #[test]
    fn the_trailing_run_starts_at_the_leftmost_brace_that_reaches_the_end() {
        let text = "py {.a} {.b}{#c}";
        let (start, attributes) = Scanner::new(text).trailing_run(text.len()).unwrap();
        assert_eq!(start, 8);
        assert_eq!(attributes.classes, ["b"]);
        let text = "x {k=\"}{.a}\"}";
        let (start, attributes) = Scanner::new(text).trailing_run(text.len()).unwrap();
        assert_eq!(start, 2);
        assert_eq!(attributes.pairs, [("k".to_owned(), "}{.a}".to_owned())]);
        assert!(Scanner::new("{.a} b").trailing_run(6).is_none());
        assert!(Scanner::new("a {.b").trailing_run(5).is_none());
    }

    #[test]
    fn folding_many_is_merging_one_after_another() {
        let texts = ["{#a .x k=1}", "{#b .y .x k=2 j=3}", "{class=\"z x\" k=4}"];
        let all: Vec<Attributes> = texts
            .iter()
            .map(|text| Scanner::new(text).run(0).unwrap().0)
            .collect();
        let mut merged = Attributes::default();
        for one in all.clone() {
            merged.merge(one);
        }
        assert_eq!(Attributes::fold(all), merged);
        assert_eq!(Attributes::fold([]), Attributes::default());
    }

    #[test]
    fn merging_keeps_the_first_id_and_the_last_value() {
        let mut first = Scanner::new("{#a .x k=1}").run(0).unwrap().0;
        let second = Scanner::new("{#b .y .x k=2 j=3}").run(0).unwrap().0;
        first.merge(second);
        first.specs.clear();
        assert_eq!(
            first,
            attributes(Some("a"), &["x", "y"], &[("k", "2"), ("j", "3")])
        );
    }

    #[test]
    fn written_attributes_read_back() {
        let cases = [
            "{#a .b k=\"v\"}",
            "{id=\"a b\" class=\"c d\" k=\"&quot;&amp;&#10;&#13;}\"}",
            "{#é .-x :k=\"{\" k.2=\"a b\"}",
        ];
        for text in cases {
            let attributes = read(text).unwrap();
            let mut written = String::new();
            write(&attributes, &mut written);
            assert_eq!(
                read(&written),
                Some(attributes),
                "{text:?} written as {written:?}"
            );
        }
        let mut written = String::new();
        write(&Attributes::default(), &mut written);
        assert_eq!(written, "");
    }

    /// Hostile text read as the inline phase reads it, a run at each `{`
    /// not inside an earlier run, and as a trailing run. A quadratic
    /// scanner would not finish these.
    #[test]
    fn hostile_text_reads_in_linear_time() {
        for unit in ["{k=\"", "{k=\"{", "{.a}", "{ ", "{k=a{", "{#", "{k=\"\"{"] {
            let text = unit.repeat(100_000);
            let mut scanner = Scanner::new(&text);
            let mut at = 0;
            while let Some(found) = text[at..].find('{') {
                at = match scanner.run(at + found) {
                    Some((_, end)) => end,
                    None => at + found + 1,
                };
            }
            let _ = Scanner::new(&text).trailing_run(text.len());
        }
    }
}
