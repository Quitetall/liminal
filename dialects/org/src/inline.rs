//! The inline syntax of `org@0.1`: markup, links, line breaks and escapes.
//!
//! A paragraph's lines, without their leading and trailing spaces and
//! tabs, are joined with line feeds into one subject. Markup follows Org's
//! rules (`org-element--parse-generic-emphasis`), and like Org the subset
//! reads the contents of markup and of a link's description as a region of
//! their own, whose start and end count as the start and end of a line. An
//! opening marker comes at the start of its region or after whitespace or
//! one of `-('"{`, and is followed by a character that is not whitespace.
//! A closing marker follows a character that is not whitespace, and comes
//! at the end of the region or before whitespace or one of `-.,;:!?')}["\`.
//! Whitespace here is what Emacs gives whitespace syntax in an Org buffer
//! (see [`is_space`]), so a zero-width space (U+200B) ends or blocks
//! markup as a space does.
//! Markup ends at the first valid closing marker after its opener, wherever
//! that is, as Org's regular expressions do. Whether a marker can close
//! inside a region depends only on its neighbours, so the closing markers
//! are found once, up front, and each opener finds its closer by binary
//! search.

use std::ops::Range;

use liminal_dialect::limits::MAX_NESTING;

use crate::{ESCAPES, Kind, Node};

/// Whitespace, as Org's `[:space:]` sees ASCII.
pub(crate) fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

/// Whitespace, as Org's `[:space:]` sees it beside markup: ASCII
/// whitespace as [`is_ws`] has it, and the characters Emacs gives
/// whitespace syntax in an Org buffer, U+00A0, U+2000 to U+200B, U+202F,
/// U+205F and U+3000 (listed with Emacs 31.1 and Org 9.8.7). So a
/// zero-width space (U+200B) can end markup, or keep a marker from
/// opening or closing it.
pub(crate) fn is_space(c: char) -> bool {
    match u8::try_from(c).ok().filter(u8::is_ascii) {
        Some(b) => is_ws(b),
        None => matches!(
            c,
            '\u{a0}' | '\u{2000}'..='\u{200b}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
        ),
    }
}

/// Whether a marker after `c` may open markup.
pub(crate) fn is_pre(c: char) -> bool {
    is_space(c) || matches!(c, '-' | '(' | '\'' | '"' | '{')
}

/// Whether a marker before `c` may close markup.
pub(crate) fn is_post(c: char) -> bool {
    is_space(c)
        || matches!(
            c,
            '-' | '.' | ',' | ';' | ':' | '!' | '?' | '\'' | ')' | '}' | '[' | '"' | '\\'
        )
}

/// The markup markers, in the order of [`Inlines::closers`].
pub(crate) const MARKERS: &[u8; 6] = b"*/_+=~";

/// The escape for `c`: the entity of [`ESCAPES`] for it, or `\x{HH}`. Only
/// ASCII characters are escaped.
pub(crate) fn escape(c: char, out: &mut String) {
    if let Some((name, _)) = ESCAPES.iter().find(|(_, escaped)| *escaped == c) {
        out.push('\\');
        out.push_str(name);
        out.push_str("{}");
    } else {
        use std::fmt::Write as _;
        let _ = write!(out, "\\x{{{:02X}}}", u32::from(c));
    }
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// The escape at the start of `s`, which starts with `\`: the character it
/// stands for and its length.
fn escape_at(s: &str) -> Option<(char, usize)> {
    let b = s.as_bytes();
    if b.len() >= 6 && &b[1..3] == b"x{" && b[5] == b'}' {
        let value = hex(b[3])? * 16 + hex(b[4])?;
        if value < 0x80 {
            let c = if value == 0 {
                '\u{FFFD}'
            } else {
                char::from(value)
            };
            return Some((c, 6));
        }
        return None;
    }
    let rest = &s[1..];
    ESCAPES.iter().find_map(|(name, c)| {
        rest.strip_prefix(name)
            .filter(|after| after.starts_with("{}"))
            .map(|_| (*c, name.len() + 3))
    })
}

/// Text as it reads: escapes decoded and NUL as U+FFFD.
pub(crate) fn decode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some((c, len)) = escape_at(rest) {
            out.push(c);
            rest = &rest[len..];
        } else {
            out.push('\\');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    clean(&out)
}

/// NUL as U+FFFD.
pub(crate) fn clean(text: &str) -> String {
    text.replace('\0', "\u{FFFD}")
}

/// A link target as it reads, as Org's `org-link-unescape` reads it: a run
/// of backslashes before a bracket or at the end of the target is halved,
/// so `\[` and `\]` stand for `[` and `]`. Other backslashes are kept.
pub(crate) fn unescape_target(raw: &str) -> String {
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
    clean(&out)
}

/// A link target as written, as Org's `org-link-escape` writes it: a
/// backslash before each bracket, and backslashes doubled before a bracket
/// or at the end of the target.
pub(crate) fn escape_target(target: &str, out: &mut String) {
    let mut run = 0;
    for c in target.chars() {
        if c == '\\' {
            run += 1;
            continue;
        }
        if matches!(c, '[' | ']') {
            out.extend(std::iter::repeat_n('\\', 2 * run + 1));
        } else {
            out.extend(std::iter::repeat_n('\\', run));
        }
        run = 0;
        out.push(c);
    }
    out.extend(std::iter::repeat_n('\\', 2 * run));
}

/// Whether a link target starts with a URI scheme or Org link type, such
/// as `https:` or `file:`: a letter, then letters, digits, `+`, `-` or
/// `.`, then `:`.
pub(crate) fn has_scheme(target: &str) -> bool {
    let b = target.as_bytes();
    b.first().is_some_and(u8::is_ascii_alphabetic)
        && b.iter()
            .position(|&c| !(c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.')))
            .is_some_and(|end| b[end] == b':')
}

/// The local path that Org's file link `target` names, if the subset
/// reads it as one: `file:PATH`, where `PATH` is not empty, does not start
/// with `/`, `~`, `#` or `*`, has no scheme of its own and holds no `::`
/// search. Any other target, `file:` with an absolute path or a search
/// included, is read as it is written.
pub(crate) fn file_path(target: &str) -> Option<&str> {
    let path = target.strip_prefix("file:")?;
    (!path.is_empty()
        && !path.starts_with(['/', '~', '#', '*'])
        && !has_scheme(path)
        && !path.contains("::"))
    .then_some(path)
}

/// Percent-encode a link destination as CommonMark does. `%` itself is
/// kept, so existing escapes survive, and encoding twice changes nothing.
pub(crate) fn normalize_uri(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for &c in s.as_bytes() {
        if c.is_ascii_alphanumeric() || b";/?:@&=+$,-_.!~*'()#%".contains(&c) {
            out.push(char::from(c));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(c >> 4)]));
            out.push(char::from(HEX[usize::from(c & 15)]));
        }
    }
    out
}

/// One line of a subject.
#[derive(Debug, Clone)]
struct Line {
    /// Where the line starts in the subject.
    at: usize,
    /// Where it starts in the source.
    source: usize,
    /// Its length.
    len: usize,
    /// The source range of the `\\` that ends it, if it ends in a line
    /// break.
    hard: Option<Range<usize>>,
}

/// The text of a paragraph or heading, as markup is read from it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Subject {
    /// The lines, without leading and trailing spaces and tabs or a final
    /// `\\`, joined with line feeds.
    pub(crate) text: String,
    lines: Vec<Line>,
}

impl Subject {
    /// The subject of `lines`, each given as its source offset and its
    /// text.
    pub(crate) fn new<'a>(lines: impl IntoIterator<Item = (usize, &'a str)>) -> Self {
        let mut subject = Self::default();
        for (source, text) in lines {
            let trimmed = text.trim_start_matches([' ', '\t']);
            let source = source + (text.len() - trimmed.len());
            let mut content = trimmed.trim_end_matches([' ', '\t']);
            let mut hard = None;
            if let Some(before) = content.strip_suffix("\\\\")
                && !before.ends_with('\\')
            {
                hard = Some(source + before.len()..source + content.len());
                content = before;
            }
            if !subject.lines.is_empty() {
                subject.text.push('\n');
            }
            subject.lines.push(Line {
                at: subject.text.len(),
                source,
                len: content.len(),
                hard,
            });
            subject.text.push_str(content);
        }
        subject
    }

    /// The source offset of subject offset `at`.
    fn source(&self, at: usize) -> usize {
        let index = self
            .lines
            .partition_point(|line| line.at <= at)
            .saturating_sub(1);
        match self.lines.get(index) {
            Some(line) => line.source + (at - line.at).min(line.len),
            None => 0,
        }
    }

    fn span(&self, range: Range<usize>) -> Range<usize> {
        self.source(range.start)..self.source(range.end)
    }

    /// The break at subject offset `at`, a line feed between two lines.
    fn line_break(&self, at: usize) -> Node {
        let index = self
            .lines
            .partition_point(|line| line.at <= at)
            .saturating_sub(1);
        let line = &self.lines[index];
        let end = self
            .lines
            .get(index + 1)
            .map_or(line.source + line.len, |next| next.source);
        match &line.hard {
            Some(hard) => Node::leaf(Kind::HardBreak, hard.start..end.max(hard.end)),
            None => Node::leaf(Kind::SoftBreak, line.source + line.len..end),
        }
    }
}

/// The markup kind a marker opens.
fn markup(marker: u8) -> Option<Kind> {
    match marker {
        b'*' => Some(Kind::Strong),
        b'/' => Some(Kind::Emph),
        b'_' => Some(Kind::Underline),
        b'+' => Some(Kind::Strike),
        _ => None,
    }
}

/// Reads the inline nodes of one subject.
struct Inlines<'a> {
    subject: &'a Subject,
    bytes: &'a [u8],
    /// For each marker of [`MARKERS`], the offsets where it may close
    /// markup, in order.
    closers: [Vec<usize>; 6],
    /// Offsets of `[` not escaped by a backslash.
    open_brackets: Vec<usize>,
    /// Offsets of `]` not escaped by a backslash.
    close_brackets: Vec<usize>,
    /// Offsets of `]]`.
    double_close: Vec<usize>,
    /// Subject offset of the first opener nested too deeply.
    deep: Option<usize>,
}

/// The character of `text` that ends at byte offset `at`, a character
/// boundary.
fn char_before(text: &str, at: usize) -> Option<char> {
    text[..at].chars().next_back()
}

/// The first offset in `sorted` at or after `from`, if it is before
/// `before`.
fn first(sorted: &[usize], from: usize, before: usize) -> Option<usize> {
    sorted
        .get(sorted.partition_point(|&at| at < from))
        .copied()
        .filter(|&at| at < before)
}

impl<'a> Inlines<'a> {
    fn new(subject: &'a Subject) -> Self {
        let bytes = subject.text.as_bytes();
        let mut closers: [Vec<usize>; 6] = Default::default();
        let mut open_brackets = Vec::new();
        let mut close_brackets = Vec::new();
        let mut double_close = Vec::new();
        let mut backslashes = 0;
        for (at, &b) in bytes.iter().enumerate() {
            if let Some(index) = MARKERS.iter().position(|&marker| marker == b)
                && char_before(&subject.text, at).is_some_and(|c| !is_space(c))
                && subject.text[at + 1..].chars().next().is_none_or(is_post)
            {
                closers[index].push(at);
            }
            let escaped = backslashes % 2 == 1;
            match b {
                b'[' if !escaped => open_brackets.push(at),
                b']' => {
                    if !escaped {
                        close_brackets.push(at);
                    }
                    if bytes.get(at + 1) == Some(&b']') {
                        double_close.push(at);
                    }
                }
                _ => {}
            }
            backslashes = if b == b'\\' { backslashes + 1 } else { 0 };
        }
        Self {
            subject,
            bytes,
            closers,
            open_brackets,
            close_brackets,
            double_close,
            deep: None,
        }
    }

    fn text(&self, range: Range<usize>, out: &mut Vec<Node>) {
        if range.start < range.end {
            let raw = &self.subject.text[range.clone()];
            out.push(Node::leaf(
                Kind::Text(decode(raw)),
                self.subject.span(range),
            ));
        }
    }

    /// The closing offset of markup opened at `at`, in the region
    /// `start..end`.
    fn emphasis(&self, at: usize, start: usize, end: usize) -> Option<usize> {
        let b = self.bytes;
        let text = &self.subject.text;
        let index = MARKERS.iter().position(|&marker| marker == b[at])?;
        if at > start && !char_before(text, at).is_some_and(is_pre) {
            return None;
        }
        if at + 1 >= end || text[at + 1..].chars().next().is_none_or(is_space) {
            return None;
        }
        // The region's last character may close whatever follows it: its
        // end counts as the end of a line.
        let last = end - 1;
        first(&self.closers[index], at + 2, last).or_else(|| {
            (last >= at + 2
                && b[last] == b[at]
                && char_before(text, last).is_some_and(|c| !is_space(c)))
            .then_some(last)
        })
    }

    /// A link starting at `at`, which holds `[[`: where it ends, its
    /// target's range and its description's range.
    fn link(&self, at: usize, end: usize) -> Option<(usize, Range<usize>, Option<Range<usize>>)> {
        let b = self.bytes;
        let target = at + 2;
        let close = first(&self.close_brackets, target, end)?;
        if close == target
            || first(&self.open_brackets, target, close).is_some()
            || b[target..close].contains(&b'\n')
        {
            return None;
        }
        match b.get(close + 1) {
            Some(b']') if close + 2 <= end => Some((close + 2, target..close, None)),
            Some(b'[') => {
                let description = close + 2;
                let stop = first(&self.double_close, description + 1, end)?;
                (stop + 2 <= end).then_some((stop + 2, target..close, Some(description..stop)))
            }
            _ => None,
        }
    }

    fn too_deep(&mut self, at: usize) {
        self.deep.get_or_insert(at);
    }

    /// Read `start..end` of the subject into `out`. `depth` is how many
    /// markup and link nodes the range is inside.
    fn run(&mut self, start: usize, end: usize, depth: usize, in_link: bool, out: &mut Vec<Node>) {
        let b = self.bytes;
        let mut text = start;
        let mut at = start;
        while at < end {
            match b[at] {
                b'\n' => {
                    self.text(text..at, out);
                    out.push(self.subject.line_break(at));
                    at += 1;
                    text = at;
                }
                b'[' if !in_link && b.get(at + 1) == Some(&b'[') => {
                    let Some((stop, target, description)) = self.link(at, end) else {
                        at += 1;
                        continue;
                    };
                    if depth >= MAX_NESTING {
                        self.too_deep(at);
                        at += 1;
                        continue;
                    }
                    self.text(text..at, out);
                    let raw = unescape_target(&self.subject.text[target.clone()]);
                    let mut children = Vec::new();
                    match description {
                        Some(range) => {
                            self.run(range.start, range.end, depth + 1, true, &mut children);
                        }
                        None => children.push(Node::leaf(
                            Kind::Text(raw.clone()),
                            self.subject.span(target),
                        )),
                    }
                    let destination = normalize_uri(file_path(&raw).unwrap_or(&raw));
                    out.push(Node {
                        kind: Kind::Link { destination },
                        span: self.subject.span(at..stop),
                        children,
                    });
                    at = stop;
                    text = at;
                }
                marker if MARKERS.contains(&marker) => {
                    let Some(close) = self.emphasis(at, start, end) else {
                        at += 1;
                        continue;
                    };
                    if depth >= MAX_NESTING {
                        self.too_deep(at);
                        at += 1;
                        continue;
                    }
                    self.text(text..at, out);
                    let span = self.subject.span(at..close + 1);
                    let node = match markup(marker) {
                        Some(kind) => {
                            let mut children = Vec::new();
                            self.run(at + 1, close, depth + 1, in_link, &mut children);
                            Node {
                                kind,
                                span,
                                children,
                            }
                        }
                        None => Node::leaf(
                            Kind::Verbatim(clean(&self.subject.text[at + 1..close])),
                            span,
                        ),
                    };
                    out.push(node);
                    at = close + 1;
                    text = at;
                }
                _ => at += 1,
            }
        }
        self.text(text..end, out);
    }
}

/// The inline nodes of `subject`, and the source offset of the first
/// opener nested too deeply to be read, if any.
pub(crate) fn parse(subject: &Subject) -> (Vec<Node>, Option<usize>) {
    let mut inlines = Inlines::new(subject);
    let mut out = Vec::new();
    inlines.run(0, subject.text.len(), 0, false, &mut out);
    if let Some(hard) = subject.lines.last().and_then(|line| line.hard.clone()) {
        out.push(Node::leaf(Kind::HardBreak, hard));
    }
    let deep = inlines.deep.map(|at| subject.source(at));
    (out, deep)
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;

    fn read(text: &str) -> Vec<Node> {
        parse(&Subject::new(text.split('\n').scan(0, |at, line| {
            let start = *at;
            *at += line.len() + 1;
            Some((start, line))
        })))
        .0
    }

    fn shape(nodes: &[Node]) -> String {
        let mut out = String::new();
        for node in nodes {
            match &node.kind {
                Kind::Text(text) => out.push_str(text),
                Kind::SoftBreak => out.push('|'),
                Kind::HardBreak => out.push_str("<br>"),
                Kind::Verbatim(code) => {
                    out.push_str("<code>");
                    out.push_str(code);
                    out.push_str("</code>");
                }
                Kind::Link { destination } => {
                    let _ = write!(out, "<a {destination}>");
                    out.push_str(&shape(&node.children));
                    out.push_str("</a>");
                }
                kind => {
                    let name = kind.name();
                    let _ = write!(out, "<{name}>");
                    out.push_str(&shape(&node.children));
                    let _ = write!(out, "</{name}>");
                }
            }
        }
        out
    }

    #[test]
    fn markup_follows_orgs_neighbour_rules() {
        assert_eq!(
            shape(&read("*a* /b/ _c_ +d+")),
            "<strong>a</strong> <emph>b</emph> <underline>c</underline> <strike>d</strike>"
        );
        assert_eq!(shape(&read("x*a*")), "x*a*");
        assert_eq!(shape(&read("*a*x")), "*a*x");
        assert_eq!(shape(&read("* a*")), "* a*");
        assert_eq!(shape(&read("*a *")), "*a *");
        assert_eq!(shape(&read("(*a*).")), "(<strong>a</strong>).");
        assert_eq!(shape(&read("*a*b*")), "<strong>a*b</strong>");
        assert_eq!(shape(&read("=*a*= ~b~")), "<code>*a*</code> <code>b</code>");
        assert_eq!(shape(&read("*a\nb*")), "<strong>a|b</strong>");
        assert_eq!(shape(&read("/*a*/")), "<emph><strong>a</strong></emph>");
        assert_eq!(shape(&read("*a *")), "*a *");
    }

    #[test]
    fn links_and_escapes() {
        assert_eq!(
            shape(&read("[[http://a b][x *y*]]")),
            "<a http://a%20b>x <strong>y</strong></a>"
        );
        assert_eq!(shape(&read("[[x]]")), "<a x>x</a>");
        assert_eq!(shape(&read("[[a\\]b]]")), "<a a%5Db>a]b</a>");
        assert_eq!(shape(&read("[[a]")), "[[a]");
        assert_eq!(
            shape(&read("[[file:a b.org]]")),
            "<a a%20b.org>file:a b.org</a>"
        );
        assert_eq!(
            shape(&read("[[file:a.org::x][y]] [[file:/a]] [[file:http://a]]")),
            "<a file:a.org::x>y</a> <a file:/a>file:/a</a> <a file:http://a>file:http://a</a>"
        );
        assert_eq!(
            shape(&read("\\star{}a\\star{} \\x{5B}\\x{5b}\\x{80} \\alpha")),
            "*a* [[\\x{80} \\alpha"
        );
        assert_eq!(shape(&read("a\\\\\nb \\\\")), "a<br>b <br>");
        assert_eq!(shape(&read("a\\\\\\")), "a\\\\\\");
    }

    /// Emacs gives the zero-width space, the no-break space and the other
    /// Unicode spaces whitespace syntax in an Org buffer, so they count as
    /// whitespace beside a marker. Checked with Emacs 31.1 and Org 9.8.7.
    #[test]
    fn unicode_spaces_are_whitespace_beside_markers() {
        let zw = '\u{200B}';
        assert_eq!(
            shape(&read(&format!("~a~{zw}/{zw}~b~"))),
            format!("<code>a</code>{zw}/{zw}<code>b</code>")
        );
        assert_eq!(shape(&read("~a~/~b~")), "<code>a~/~b</code>");
        assert_eq!(
            shape(&read(&format!("*a*{zw}x x{zw}*b*"))),
            format!("<strong>a</strong>{zw}x x{zw}<strong>b</strong>")
        );
        assert_eq!(
            shape(&read(&format!("/{zw}a/ *{zw}b* *a{zw}*"))),
            format!("/{zw}a/ *{zw}b* *a{zw}*")
        );
        assert_eq!(
            shape(&read("x\u{a0}*a*\u{3000}y")),
            "x\u{a0}<strong>a</strong>\u{3000}y"
        );
        assert_eq!(
            shape(&read(&format!("*a{zw}*b*"))),
            format!("<strong>a{zw}*b</strong>")
        );
    }
}
