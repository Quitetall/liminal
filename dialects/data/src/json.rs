//! A strict JSON parser (RFC 8259) that keeps spans and lexemes, recovers
//! from errors, and caps nesting at [`MAX_NESTING`].
//!
//! Recovery: a closer of the wrong type ends every open container up to
//! one it matches, text that cannot start a value is skipped, and a missing
//! `,` or `:` is reported and assumed. A string ends at the end of its line
//! if it is not closed before. A comment (`//` to the end of the line, or
//! `/*` to the next `*/` or the end of the text) is reported and skipped
//! whole, wherever whitespace may stand. Text after the top-level value is
//! reported and ignored.

use std::ops::Range;

use liminal_dialect::Diagnostic;
use liminal_dialect::limits::{MAX_NESTING, NESTING_MESSAGE};

use crate::{Diagnostics, Kind, Node};

/// Parse a JSON document: at most one top-level value, and diagnostics.
pub(crate) fn parse(source: &str) -> (Vec<Node>, Vec<Diagnostic>) {
    let mut parser = Parser {
        s: source,
        b: source.as_bytes(),
        pos: 0,
        diagnostics: Diagnostics::new(liminal_dialect::Code::Json),
        deep: false,
    };
    if source.starts_with('\u{feff}') {
        parser.pos = '\u{feff}'.len_utf8();
    }
    parser.skip_ws();
    let mut nodes = Vec::new();
    if parser.at_end() {
        let at = parser.pos;
        parser
            .diagnostics
            .push(at..at, "a JSON text holds one value; this one has none");
    } else {
        nodes.extend(parser.value(0));
        parser.skip_ws();
        if !parser.at_end() {
            let range = parser.pos..source.len();
            parser
                .diagnostics
                .push(range, "text after the top-level value is ignored");
        }
    }
    (nodes, parser.diagnostics.finish())
}

struct Parser<'a> {
    s: &'a str,
    b: &'a [u8],
    pos: usize,
    diagnostics: Diagnostics,
    /// Whether the nesting diagnostic has been given.
    deep: bool,
}

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

/// Bytes that end a run of unexpected text.
fn is_structural(b: u8) -> bool {
    matches!(b, b'{' | b'}' | b'[' | b']' | b',' | b':' | b'"') || is_ws(b)
}

/// Whether `lexeme` is a number as RFC 8259 writes them:
/// `-? (0 | [1-9][0-9]*) (. [0-9]+)? ([eE] [+-]? [0-9]+)?`.
pub(crate) fn valid_number(lexeme: &str) -> bool {
    let b = lexeme.as_bytes();
    let mut i = 0;
    let digits = |i: &mut usize| {
        let start = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - start
    };
    if b.get(i) == Some(&b'-') {
        i += 1;
    }
    match b.get(i) {
        Some(b'0') => i += 1,
        Some(b'1'..=b'9') => {
            digits(&mut i);
        }
        _ => return false,
    }
    if b.get(i) == Some(&b'.') {
        i += 1;
        if digits(&mut i) == 0 {
            return false;
        }
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return false;
        }
    }
    i == b.len()
}

impl Parser<'_> {
    fn at_end(&self) -> bool {
        self.pos >= self.b.len()
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.pos).copied()
    }

    /// Skip whitespace and comments; each comment is reported.
    fn skip_ws(&mut self) {
        loop {
            while self.peek().is_some_and(is_ws) {
                self.pos += 1;
            }
            if !self.comment() {
                return;
            }
        }
    }

    /// Whether a comment starts at `pos`.
    fn at_comment(&self) -> bool {
        self.peek() == Some(b'/') && matches!(self.b.get(self.pos + 1), Some(b'/' | b'*'))
    }

    /// Skip a comment at `pos` and report it. Whether there was one.
    fn comment(&mut self) -> bool {
        if !self.at_comment() {
            return false;
        }
        let start = self.pos;
        let closed = if self.b[start + 1] == b'/' {
            let end = self.s[start..]
                .find(['\n', '\r'])
                .map_or(self.b.len(), |at| start + at);
            self.pos = end;
            true
        } else if let Some(at) = self.s[start + 2..].find("*/") {
            self.pos = start + 2 + at + 2;
            true
        } else {
            self.pos = self.b.len();
            false
        };
        self.report(
            start..self.pos,
            if closed {
                "comments are not JSON; this comment is skipped"
            } else {
                "comments are not JSON; this comment is not closed, so the rest of the text is skipped"
            },
        );
        true
    }

    fn report(&mut self, range: Range<usize>, message: &str) {
        self.diagnostics.push(range, message);
    }

    /// The byte length of the character at `pos`.
    fn char_len(&self) -> usize {
        self.s[self.pos..].chars().next().map_or(1, char::len_utf8)
    }

    /// One value. Consumes nothing only at the end of the text or at `,`,
    /// `]` or `}`, which the caller handles. `open` is how many containers
    /// are open around the value.
    fn value(&mut self, open: usize) -> Option<Node> {
        let start = self.pos;
        match self.peek()? {
            b'{' | b'[' if open >= MAX_NESTING => Some(self.deep_text()),
            b'{' => Some(self.object(open + 1)),
            b'[' => Some(self.array(open + 1)),
            b'"' => {
                let text = self.string();
                Some(Node::leaf(Kind::String(text), start..self.pos))
            }
            b'-' | b'0'..=b'9' => Some(self.number()),
            b'a'..=b'z' | b'A'..=b'Z' => self.word(),
            b',' | b']' | b'}' => None,
            _ => {
                self.junk();
                None
            }
        }
    }

    /// Skip a run of text that cannot start a value. The run stops before
    /// a comment, which is skipped on its own.
    fn junk(&mut self) {
        let start = self.pos;
        if self.peek() == Some(b':') {
            self.pos += 1;
        } else {
            while !self.at_end() && !is_structural(self.b[self.pos]) && !self.at_comment() {
                self.pos += self.char_len();
            }
            if self.pos == start {
                self.pos += self.char_len();
            }
        }
        self.report(start..self.pos, "unexpected text is skipped");
    }

    /// A container nested deeper than [`MAX_NESTING`]: its whole source
    /// text, read as a string.
    fn deep_text(&mut self) -> Node {
        let start = self.pos;
        let mut depth = 0usize;
        while let Some(b) = self.peek() {
            if self.at_comment() {
                // Brackets in a comment do not count; the comment stays in
                // the text.
                let end = if self.b[self.pos + 1] == b'/' {
                    self.s[self.pos..].find(['\n', '\r'])
                } else {
                    self.s[self.pos + 2..].find("*/").map(|at| at + 4)
                };
                self.pos = end.map_or(self.b.len(), |at| self.pos + at);
                continue;
            }
            match b {
                b'"' => {
                    self.pos += 1;
                    while let Some(b) = self.peek() {
                        match b {
                            b'"' => {
                                self.pos += 1;
                                break;
                            }
                            b'\\' => self.pos = (self.pos + 2).min(self.b.len()),
                            b'\n' | b'\r' => break,
                            _ => self.pos += 1,
                        }
                    }
                    continue;
                }
                b'[' | b'{' => depth += 1,
                b']' | b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        self.pos += 1;
                        break;
                    }
                }
                _ => {}
            }
            self.pos += 1;
        }
        // A backslash at the very end may have stepped into a character.
        while !self.s.is_char_boundary(self.pos) {
            self.pos += 1;
        }
        if !self.deep {
            self.deep = true;
            self.diagnostics.push_as(
                liminal_dialect::Code::TooDeep,
                start..start + 1,
                NESTING_MESSAGE,
            );
        }
        Node::leaf(
            Kind::String(self.s[start..self.pos].to_owned()),
            start..self.pos,
        )
    }

    fn word(&mut self) -> Option<Node> {
        let start = self.pos;
        while self
            .peek()
            .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            self.pos += 1;
        }
        let span = start..self.pos;
        match &self.s[span.clone()] {
            "true" => Some(Node::leaf(Kind::Bool(true), span)),
            "false" => Some(Node::leaf(Kind::Bool(false), span)),
            "null" => Some(Node::leaf(Kind::Null, span)),
            _ => {
                self.report(
                    span,
                    "unknown word is skipped; a value is true, false, null, a number, a string, an array or an object",
                );
                None
            }
        }
    }

    fn number(&mut self) -> Node {
        let start = self.pos;
        while self
            .peek()
            .is_some_and(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'))
        {
            self.pos += 1;
        }
        let span = start..self.pos;
        let lexeme = &self.s[span.clone()];
        if !valid_number(lexeme) {
            self.report(span.clone(), "this is not a number as JSON writes them");
        }
        Node::leaf(Kind::Number(lexeme.to_owned()), span)
    }

    /// Four hex digits at `pos`, if there are.
    fn hex4(&self, at: usize) -> Option<u32> {
        let digits = self.b.get(at..at + 4)?;
        let mut value = 0;
        for &digit in digits {
            value = value * 16 + char::from(digit).to_digit(16)?;
        }
        Some(value)
    }

    /// A string starting at the `"` at `pos`, decoded.
    fn string(&mut self) -> String {
        let start = self.pos;
        self.pos += 1;
        let mut text = String::new();
        let mut control = false;
        loop {
            let run = self.pos;
            while self
                .peek()
                .is_some_and(|b| b != b'"' && b != b'\\' && b >= 0x20)
            {
                self.pos += 1;
            }
            text.push_str(&self.s[run..self.pos]);
            match self.peek() {
                None | Some(b'\n' | b'\r') => {
                    self.report(
                        start..start + 1,
                        "string is not closed before the line ends",
                    );
                    return text;
                }
                Some(b'"') => {
                    self.pos += 1;
                    return text;
                }
                Some(b'\\') => self.escape(&mut text),
                Some(b) => {
                    if !control {
                        control = true;
                        self.report(
                            self.pos..self.pos + 1,
                            "control character in a string is kept; JSON writes it escaped",
                        );
                    }
                    text.push(char::from(b));
                    self.pos += 1;
                }
            }
        }
    }

    /// One escape starting at the `\` at `pos`.
    fn escape(&mut self, text: &mut String) {
        let at = self.pos;
        self.pos += 1;
        let Some(b) = self.peek() else {
            return;
        };
        let simple = match b {
            b'"' => Some('"'),
            b'\\' => Some('\\'),
            b'/' => Some('/'),
            b'b' => Some('\u{8}'),
            b'f' => Some('\u{c}'),
            b'n' => Some('\n'),
            b'r' => Some('\r'),
            b't' => Some('\t'),
            _ => None,
        };
        if let Some(c) = simple {
            text.push(c);
            self.pos += 1;
            return;
        }
        if b != b'u' {
            if b == b'\n' || b == b'\r' {
                // The line ends; the caller reports the open string.
                return;
            }
            let len = self.char_len();
            self.report(at..self.pos + len, "unknown escape is kept as written");
            text.push_str(&self.s[at..self.pos + len]);
            self.pos += len;
            return;
        }
        let Some(unit) = self.hex4(self.pos + 1) else {
            self.report(
                at..self.pos + 1,
                "\\u is not followed by four hex digits; it is kept as written",
            );
            text.push_str("\\u");
            self.pos += 1;
            return;
        };
        self.pos += 5;
        if (0xD800..0xDC00).contains(&unit)
            && self.b.get(self.pos) == Some(&b'\\')
            && self.b.get(self.pos + 1) == Some(&b'u')
            && let Some(low) = self.hex4(self.pos + 2)
            && (0xDC00..0xE000).contains(&low)
        {
            self.pos += 6;
            let c = 0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00);
            text.push(char::from_u32(c).unwrap_or('\u{fffd}'));
            return;
        }
        if let Some(c) = char::from_u32(unit) {
            text.push(c);
        } else {
            self.report(at..self.pos, "a lone surrogate escape is read as U+FFFD");
            text.push('\u{fffd}');
        }
    }

    /// An array starting at the `[` at `pos`; `open` counts it.
    fn array(&mut self, open: usize) -> Node {
        let start = self.pos;
        self.pos += 1;
        let mut children = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                None | Some(b'}') => {
                    self.report(start..start + 1, "array is not closed");
                    break;
                }
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                Some(b',') => {
                    self.report(
                        self.pos..self.pos + 1,
                        "a value is missing before this comma",
                    );
                    self.pos += 1;
                    continue;
                }
                Some(_) => {}
            }
            // Skipped text is not a value, so no comma is owed after it.
            let Some(value) = self.value(open) else {
                continue;
            };
            children.push(value);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    let comma = self.pos;
                    self.pos += 1;
                    self.skip_ws();
                    if self.peek() == Some(b']') {
                        self.report(comma..comma + 1, "trailing comma is ignored");
                    }
                }
                Some(b']' | b'}') | None => {}
                Some(_) => {
                    let at = self.pos;
                    self.report(at..at, "a comma is missing between array values");
                }
            }
        }
        Node {
            kind: Kind::Array {
                columns: Vec::new(),
            },
            span: start..self.pos,
            children,
        }
    }

    /// An object starting at the `{` at `pos`; `open` counts it.
    fn object(&mut self, open: usize) -> Node {
        let start = self.pos;
        self.pos += 1;
        let mut children = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                None | Some(b']') => {
                    self.report(start..start + 1, "object is not closed");
                    break;
                }
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                Some(b',') => {
                    self.report(
                        self.pos..self.pos + 1,
                        "a member is missing before this comma",
                    );
                    self.pos += 1;
                    continue;
                }
                Some(b'"') => children.push(self.member(open)),
                Some(_) => {
                    // Skipped text is not a member, so no comma is owed
                    // after it.
                    if !self.bad_member(open) {
                        continue;
                    }
                }
            }
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    let comma = self.pos;
                    self.pos += 1;
                    self.skip_ws();
                    if self.peek() == Some(b'}') {
                        self.report(comma..comma + 1, "trailing comma is ignored");
                    }
                }
                Some(b'}' | b']') | None => {}
                Some(_) => {
                    let at = self.pos;
                    self.report(at..at, "a comma is missing between object members");
                }
            }
        }
        Node {
            kind: Kind::Object,
            span: start..self.pos,
            children,
        }
    }

    /// Text in an object where a member name should be, which is not a
    /// string. If a colon follows, it was a member with a name that is not
    /// a string: the name, colon and value are skipped and reported, and
    /// this returns true. Otherwise only the text is skipped, reported as
    /// what it is, and this returns false.
    fn bad_member(&mut self, open: usize) -> bool {
        let at = self.pos;
        let name = self.value(open);
        if name.is_none() && self.pos == at {
            self.junk();
        }
        let end = self.pos;
        self.skip_ws();
        if self.peek() != Some(b':') {
            if name.is_some() {
                self.report(at..end, "a value without a member name is skipped");
            }
            return false;
        }
        self.pos += 1;
        self.skip_ws();
        if !matches!(self.peek(), None | Some(b',' | b'}' | b']')) {
            let _ = self.value(open);
        }
        self.report(
            at..self.pos,
            "a member name must be a string; this member is skipped",
        );
        true
    }

    /// A member starting at the `"` of its key.
    fn member(&mut self, open: usize) -> Node {
        let start = self.pos;
        let key = self.string();
        self.skip_ws();
        if self.peek() == Some(b':') {
            self.pos += 1;
        } else {
            let at = self.pos;
            self.report(at..at, "a colon is missing after the member name");
        }
        self.skip_ws();
        let value = match self.peek() {
            None | Some(b',' | b'}' | b']') => {
                let at = self.pos;
                self.report(at..at, "the member has no value");
                None
            }
            Some(_) => self.value(open),
        };
        Node {
            kind: Kind::Member { key },
            span: start..self.pos,
            children: value.into_iter().collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn messages(source: &str) -> Vec<String> {
        parse(source).1.into_iter().map(|d| d.message).collect()
    }

    #[test]
    fn numbers_follow_the_grammar() {
        for good in ["0", "-0", "12", "1.5", "-1.5e10", "1E+2", "0.0e-0"] {
            assert!(valid_number(good), "{good}");
        }
        for bad in ["", "-", "01", "1.", ".5", "1e", "1e+", "+1", "1-2", "--1"] {
            assert!(!valid_number(bad), "{bad}");
        }
    }

    #[test]
    fn a_valid_document_has_no_diagnostics() {
        let (nodes, diagnostics) = parse(
            " {\"a\": [1, -2.5e3, true, false, null, \"x\\n\\u00e9\\ud83d\\ude00\"], \"a\": {}} ",
        );
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(nodes.len(), 1);
        let object = &nodes[0];
        assert_eq!(object.kind, Kind::Object);
        assert_eq!(object.children.len(), 2, "duplicate keys are kept");
        let array = &object.children[0].children[0];
        assert_eq!(array.children.len(), 6);
        assert_eq!(
            array.children[5].kind,
            Kind::String("x\n\u{e9}\u{1f600}".to_owned())
        );
        assert_eq!(array.children[1].kind, Kind::Number("-2.5e3".to_owned()));
    }

    #[test]
    fn errors_are_reported_and_recovered_from() {
        assert_eq!(
            messages(""),
            ["a JSON text holds one value; this one has none"]
        );
        assert_eq!(messages("[1,]"), ["trailing comma is ignored"]);
        assert_eq!(
            messages("[1 2]"),
            ["a comma is missing between array values"]
        );
        assert_eq!(
            messages("{\"a\" 1}"),
            ["a colon is missing after the member name"]
        );
        assert_eq!(
            messages("[1} "),
            [
                "array is not closed",
                "text after the top-level value is ignored"
            ]
        );
        assert_eq!(
            messages("\"abc"),
            ["string is not closed before the line ends"]
        );
        assert_eq!(messages("[nope]").len(), 1);
        assert_eq!(messages("[@@ 1]"), ["unexpected text is skipped"]);
        assert_eq!(messages("01"), ["this is not a number as JSON writes them"]);
        assert_eq!(
            messages("\"\\ud800\""),
            ["a lone surrogate escape is read as U+FFFD"]
        );
        assert_eq!(
            messages("{1: 2, \"a\": 3}"),
            ["a member name must be a string; this member is skipped"]
        );
        assert_eq!(
            messages("1 2"),
            ["text after the top-level value is ignored"]
        );
    }

    #[test]
    fn deep_containers_are_read_as_text() {
        let deep = "[".repeat(200) + &"]".repeat(200);
        let (nodes, diagnostics) = parse(&deep);
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].message, NESTING_MESSAGE);
        let mut node = &nodes[0];
        let mut depth = 1;
        while let Some(child) = node.children.first() {
            node = child;
            depth += 1;
        }
        assert_eq!(depth, MAX_NESTING + 1);
        let tail = "[".repeat(72) + &"]".repeat(72);
        assert_eq!(node.kind, Kind::String(tail));
    }

    #[test]
    fn diagnostics_are_capped() {
        let (_, diagnostics) = parse(&format!("[{}", ",".repeat(1000)));
        assert_eq!(diagnostics.len(), crate::MAX_DIAGNOSTICS + 1);
        assert_eq!(
            diagnostics.last().map(|d| d.message.as_str()),
            Some("more problems follow; they are not reported")
        );
    }

    #[test]
    fn diagnostics_are_in_source_order() {
        let (_, diagnostics) = parse(&"[".repeat(5));
        let starts: Vec<usize> = diagnostics.iter().map(|d| d.range.start).collect();
        assert_eq!(starts, [0, 1, 2, 3, 4]);
    }
}
