//! S-expressions: the shape of the IR's text form.
//!
//! An s-expression is an atom (`add`, `x`, `42`, `-1.5`), a name
//! (`|null|`), a string (`"hello\n"`), or a list of s-expressions in
//! parentheses. A name is what a language's source calls something, kept
//! apart from the IR's own words: `|null|` is a variable called `null`,
//! never the null pointer, and `|i64|` never a type. A `;` starts
//! a comment that runs to the end of the line. Each s-expression keeps the
//! byte range it was read from, so a problem the checker finds points at
//! the text it came from. The reader keeps no recursion of its own: a list
//! nested deeper than [`MAX_DEPTH`] is refused, so no text can make the
//! walks after it run out of stack.

use std::fmt::{self, Write as _};
use std::ops::Range;

use crate::problem::{Kind, Problem};

/// How deep lists may nest.
pub const MAX_DEPTH: usize = 512;

/// One s-expression and where it was read from.
#[derive(Debug, Clone, PartialEq)]
pub struct Sexpr {
    /// What it is.
    pub kind: SexprKind,
    /// The bytes it was read from, or the place it stands for.
    pub span: Range<usize>,
}

/// What an s-expression is.
#[derive(Debug, Clone, PartialEq)]
pub enum SexprKind {
    /// A word, a number or a symbol: any run of characters other than
    /// white space, parentheses, `"` and `;`.
    Atom(String),
    /// A name, written `|text|`: always a name, never a word of the IR.
    /// `\|` and `\\` stand for `|` and `\` in it. A name is never empty:
    /// `||` is an atom, the operator.
    Name(String),
    /// A string, its escapes read: the bytes it stands for.
    Str(Vec<u8>),
    /// A list.
    List(Vec<Sexpr>),
}

impl Sexpr {
    /// An atom.
    #[must_use]
    pub fn atom(text: impl Into<String>, span: Range<usize>) -> Self {
        Self {
            kind: SexprKind::Atom(text.into()),
            span,
        }
    }

    /// A name (see [`SexprKind::Name`]).
    #[must_use]
    pub fn name(text: impl Into<String>, span: Range<usize>) -> Self {
        Self {
            kind: SexprKind::Name(text.into()),
            span,
        }
    }

    /// A list.
    #[must_use]
    pub fn list(items: Vec<Self>, span: Range<usize>) -> Self {
        Self {
            kind: SexprKind::List(items),
            span,
        }
    }

    /// A string.
    #[must_use]
    pub fn string(bytes: impl Into<Vec<u8>>, span: Range<usize>) -> Self {
        Self {
            kind: SexprKind::Str(bytes.into()),
            span,
        }
    }

    /// The atom's text, if it is an atom.
    #[must_use]
    pub fn as_atom(&self) -> Option<&str> {
        match &self.kind {
            SexprKind::Atom(text) => Some(text),
            _ => None,
        }
    }

    /// The text of an atom or a name: what a place that takes a name
    /// reads.
    #[must_use]
    pub fn as_name(&self) -> Option<&str> {
        match &self.kind {
            SexprKind::Atom(text) | SexprKind::Name(text) => Some(text),
            _ => None,
        }
    }

    /// The list's items, if it is a list.
    #[must_use]
    pub fn as_list(&self) -> Option<&[Self]> {
        match &self.kind {
            SexprKind::List(items) => Some(items),
            _ => None,
        }
    }

    /// The atom at the head of a list, if it is a list that starts with
    /// one.
    #[must_use]
    pub fn head(&self) -> Option<&str> {
        self.as_list()?.first()?.as_atom()
    }
}

impl fmt::Display for Sexpr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = String::new();
        write_sexpr(self, &mut out);
        f.write_str(&out)
    }
}

/// Write `sexpr` as text that reads back as it, on one line.
fn write_sexpr(sexpr: &Sexpr, out: &mut String) {
    // Iterative, as the reader is: an explicit stack of the lists open.
    enum Step<'a> {
        Item(&'a Sexpr),
        Close,
        Space,
    }
    let mut stack = vec![Step::Item(sexpr)];
    while let Some(step) = stack.pop() {
        match step {
            Step::Close => out.push(')'),
            Step::Space => out.push(' '),
            Step::Item(item) => match &item.kind {
                SexprKind::Atom(text) => out.push_str(text),
                SexprKind::Name(text) => {
                    out.push('|');
                    for ch in text.chars() {
                        if ch == '|' || ch == '\\' {
                            out.push('\\');
                        }
                        out.push(ch);
                    }
                    out.push('|');
                }
                SexprKind::Str(bytes) => write_string(bytes, out),
                SexprKind::List(items) => {
                    out.push('(');
                    stack.push(Step::Close);
                    for (i, child) in items.iter().enumerate().rev() {
                        stack.push(Step::Item(child));
                        if i > 0 {
                            stack.push(Step::Space);
                        }
                    }
                }
            },
        }
    }
}

/// `bytes` as a string of the text form, escaped where needed.
pub fn write_string(bytes: &[u8], out: &mut String) {
    out.push('"');
    for chunk in bytes.utf8_chunks() {
        for ch in chunk.valid().chars() {
            match ch {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\t' => out.push_str("\\t"),
                '\r' => out.push_str("\\r"),
                c if c.is_control() => {
                    let _ = write!(out, "\\u{{{:x}}}", u32::from(c));
                }
                c => out.push(c),
            }
        }
        for b in chunk.invalid() {
            let _ = write!(out, "\\x{b:02x}");
        }
    }
    out.push('"');
}

/// Read every s-expression in `text`, whose first byte is at offset `base`
/// of the file it came from: spans are offsets into that file.
#[must_use]
pub fn read(text: &str, base: usize) -> (Vec<Sexpr>, Vec<Problem>) {
    Reader {
        text,
        bytes: text.as_bytes(),
        at: 0,
        base,
        problems: Vec::new(),
    }
    .read_all()
}

struct Reader<'t> {
    text: &'t str,
    bytes: &'t [u8],
    at: usize,
    base: usize,
    problems: Vec<Problem>,
}

impl Reader<'_> {
    fn span(&self, start: usize, end: usize) -> Range<usize> {
        self.base + start..self.base + end
    }

    fn problem(&mut self, start: usize, end: usize, key: &'static str, message: String) {
        let span = self.span(start, end);
        self.problems
            .push(Problem::new(Kind::Syntax, span, key, message));
    }

    fn skip_space(&mut self) {
        while self.at < self.bytes.len() {
            match self.bytes[self.at] {
                b' ' | b'\t' | b'\r' | b'\n' => self.at += 1,
                b';' => {
                    while self.at < self.bytes.len() && self.bytes[self.at] != b'\n' {
                        self.at += 1;
                    }
                }
                _ => break,
            }
        }
    }

    fn read_all(mut self) -> (Vec<Sexpr>, Vec<Problem>) {
        // Open lists: where each started, and what it holds so far.
        let mut open: Vec<(usize, Vec<Sexpr>)> = Vec::new();
        let mut top = Vec::new();
        loop {
            self.skip_space();
            let Some(&b) = self.bytes.get(self.at) else {
                break;
            };
            let start = self.at;
            let item = match b {
                b'(' => {
                    self.at += 1;
                    if open.len() >= MAX_DEPTH {
                        self.problem(
                            start,
                            start + 1,
                            "too-deep",
                            format!("lists nested deeper than {MAX_DEPTH} levels are not read"),
                        );
                        // Skip to the end of the text: nothing after this
                        // can be placed safely.
                        self.at = self.bytes.len();
                        break;
                    }
                    open.push((start, Vec::new()));
                    continue;
                }
                b')' => {
                    self.at += 1;
                    let Some((begin, items)) = open.pop() else {
                        self.problem(
                            start,
                            start + 1,
                            "unbalanced",
                            "this `)` closes no list".to_owned(),
                        );
                        continue;
                    };
                    Sexpr::list(items, self.span(begin, self.at))
                }
                b'"' => self.string(),
                // `||` is the operator; a name is never empty.
                b'|' if self.bytes.get(self.at + 1) != Some(&b'|') => self.name(),
                _ => self.atom(),
            };
            match open.last_mut() {
                Some((_, items)) => items.push(item),
                None => top.push(item),
            }
        }
        // Close what is still open, so the rest is still read.
        while let Some((begin, items)) = open.pop() {
            self.problem(
                begin,
                begin + 1,
                "unbalanced",
                "this `(` is never closed".to_owned(),
            );
            let item = Sexpr::list(items, self.span(begin, self.bytes.len()));
            match open.last_mut() {
                Some((_, outer)) => outer.push(item),
                None => top.push(item),
            }
        }
        (top, self.problems)
    }

    fn atom(&mut self) -> Sexpr {
        let start = self.at;
        while self.at < self.bytes.len()
            && !matches!(
                self.bytes[self.at],
                b' ' | b'\t' | b'\r' | b'\n' | b'(' | b')' | b'"' | b';'
            )
        {
            self.at += 1;
        }
        Sexpr::atom(&self.text[start..self.at], self.span(start, self.at))
    }

    fn name(&mut self) -> Sexpr {
        let start = self.at;
        self.at += 1;
        let mut text = String::new();
        loop {
            let Some(ch) = self.text[self.at..].chars().next() else {
                self.problem(
                    start,
                    self.at,
                    "unbalanced",
                    "this name is never closed with `|`".to_owned(),
                );
                break;
            };
            self.at += ch.len_utf8();
            match ch {
                '|' => break,
                '\\' => {
                    if let Some(next) = self.text[self.at..].chars().next() {
                        self.at += next.len_utf8();
                        text.push(next);
                    }
                }
                _ => text.push(ch),
            }
        }
        Sexpr::name(text, self.span(start, self.at))
    }

    fn string(&mut self) -> Sexpr {
        let start = self.at;
        self.at += 1;
        let mut bytes = Vec::new();
        loop {
            let Some(&b) = self.bytes.get(self.at) else {
                self.problem(
                    start,
                    self.at,
                    "unbalanced",
                    "this string is never closed".to_owned(),
                );
                break;
            };
            match b {
                b'"' => {
                    self.at += 1;
                    break;
                }
                b'\\' => self.escape(&mut bytes),
                _ => {
                    bytes.push(b);
                    self.at += 1;
                }
            }
        }
        Sexpr::string(bytes, self.span(start, self.at))
    }

    /// Read the escape at `self.at`, a `\`, into `bytes`.
    fn escape(&mut self, bytes: &mut Vec<u8>) {
        let start = self.at;
        self.at += 1;
        let Some(&c) = self.bytes.get(self.at) else {
            return;
        };
        self.at += 1;
        match c {
            b'n' => bytes.push(b'\n'),
            b't' => bytes.push(b'\t'),
            b'r' => bytes.push(b'\r'),
            b'0' => bytes.push(0),
            b'\\' => bytes.push(b'\\'),
            b'"' => bytes.push(b'"'),
            b'x' => {
                let hex = self.text.get(self.at..self.at + 2);
                match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(byte) => {
                        bytes.push(byte);
                        self.at += 2;
                    }
                    None => self.problem(
                        start,
                        self.at,
                        "bad-escape",
                        "`\\x` needs two hex digits".to_owned(),
                    ),
                }
            }
            b'u' => {
                let rest = &self.text[self.at..];
                let parsed = rest
                    .strip_prefix('{')
                    .and_then(|r| r.split_once('}'))
                    .and_then(|(hex, _)| {
                        let ch = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)?;
                        Some((ch, hex.len() + 2))
                    });
                match parsed {
                    Some((ch, len)) => {
                        let mut buf = [0; 4];
                        bytes.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        self.at += len;
                    }
                    None => self.problem(
                        start,
                        self.at,
                        "bad-escape",
                        "`\\u` needs a character's hex number in braces, such as `\\u{e9}`"
                            .to_owned(),
                    ),
                }
            }
            _ => {
                // Back up to the character after `\`, which may be longer
                // than one byte.
                self.at -= 1;
                let ch = self.text[self.at..].chars().next().unwrap_or('?');
                self.at += ch.len_utf8();
                self.problem(
                    start,
                    self.at,
                    "bad-escape",
                    format!("`\\{ch}` is not an escape the IR knows"),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str) -> Sexpr {
        let (items, problems) = read(text, 0);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(items.len(), 1);
        items.into_iter().next().unwrap()
    }

    #[test]
    fn reads_and_writes_back() {
        let text = "(func f ((x i64)) i64 (add x \"a\\n\\\"\")) ; done";
        let sexpr = one(text);
        assert_eq!(
            sexpr.to_string(),
            "(func f ((x i64)) i64 (add x \"a\\n\\\"\"))"
        );
        assert_eq!(sexpr.span, 0..text.find(" ;").unwrap());
        assert_eq!(sexpr.head(), Some("func"));
    }

    #[test]
    fn spans_count_from_the_base() {
        let (items, _) = read("  x", 10);
        assert_eq!(items[0].span, 12..13);
    }

    #[test]
    fn escapes() {
        let s = one(r#""\x41\u{e9}\0""#);
        assert_eq!(s.kind, SexprKind::Str(vec![b'A', 0xc3, 0xa9, 0]));
        let (_, problems) = read(r#""\q""#, 0);
        assert_eq!(problems.len(), 1);
    }

    #[test]
    fn unbalanced_text_is_still_read() {
        let (items, problems) = read("(a (b) ) )(c", 0);
        assert_eq!(items.len(), 2);
        assert_eq!(problems.len(), 2);
    }

    #[test]
    fn deep_nesting_is_refused_without_recursion() {
        let deep = format!("{}x{}", "(".repeat(100_000), ")".repeat(100_000));
        let (_, problems) = std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn(move || {
                let read = read(&deep, 0);
                // Writing and dropping a tree of the deepest allowed
                // nesting stays within the stack too.
                let text = read.0.first().map(ToString::to_string);
                (text, read.1)
            })
            .unwrap()
            .join()
            .unwrap();
        assert!(problems.iter().any(|p| p.key == "too-deep"));
    }
}
