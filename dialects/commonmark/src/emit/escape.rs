//! Text written with only the escapes it needs.
//!
//! A character of text is backslash-escaped only where, at that place in
//! the text written, it could open or close something a reader would
//! take it for. Every rule looks at the characters written next to it,
//! as the reader sees them, so `snake_case`, `2 * 3`, `a < b`, `AT&T`,
//! `C:\Users`, `#tag`, `2024. A year` in the middle of a line, and the
//! commas, periods, colons and slashes of prose stay as they are.
//!
//! In any dialect:
//!
//! - `\` before ASCII punctuation, or at the end of a line, where it would
//!   be an escape or a line break;
//! - every `` ` ``, which could open a code span with any later run;
//! - a run of `*` or `_` that could open or close emphasis by the flanking
//!   rules (CommonMark §6.2), so not one inside a word made of `_`, or
//!   between spaces;
//! - `[` and `]` inside a link's text or a bracketed span, where they would
//!   end it; elsewhere `]` before `(`, `[` or (`gfmx@1`) `{`, which could
//!   close a link, and `[` before `//]`, which would use the unused link
//!   reference definition the emitter can write, `[//]: #`;
//! - `!` before `[`, which would open an image;
//! - `<` before what could make a tag or an autolink: a letter, `/`, `!`,
//!   `?`, or the start of an email address (and before `<`);
//! - `&` that starts a character reference, such as `&amp;`.
//!
//! In GFM, and so `gfmx@1`:
//!
//! - a run of one or two `~` that could open or close strike-through;
//! - `[` before `^`, which could make a footnote reference, or in an
//!   unchecked task's first paragraph before `x]`, since a task whose line
//!   holds `[x]` reads as checked;
//! - one character of a URL that GFM would make a link of, where the
//!   graph has text: the `:` of `http://`, `https://` and `ftp://`
//!   (`https\://example.com`), and the first `.` of `www.` where a `www.`
//!   link may start (`www\.example.com`). Either is the only escape that
//!   keeps the text from linking. Inside brackets GFM makes no such links,
//!   so nothing is escaped there. Where the graph has a link whose text is
//!   its destination, the emitter writes it as such a URL instead (see
//!   `Writer::link_form`). Email addresses link whatever is escaped.
//!
//! In `gfmx@1`, `$` that could open or close math, and `{` that could
//! start a run of attributes.
//!
//! At the start of a paragraph's line, the first character is escaped
//! where the line would start a block: a heading, a block quote, a list
//! item, a thematic break, a fence, a link reference or footnote
//! definition, a task box, or in `gfmx@1` a definition, a fenced div or an
//! attribute line. A later line is escaped only where the block would
//! interrupt the paragraph, so `2024. A year` there is left alone, but
//! `1. A list` is not; a setext underline and a GFM table's delimiter row
//! are escaped there too.

use super::{Edge, flanking, is_thematic, push_reference};
use crate::Flavor;
use crate::attrs::Scanner;
use crate::scan::decode_entity;
use crate::table::is_delimiter_row;

/// The longest run of tildes cmark-gfm reads as one; a longer run is read
/// in runs of this length.
const MAX_TILDES: usize = 100;

/// Where a block could start, for text that starts a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Line {
    /// No block starts here: the text does not start a line, or the line
    /// is an ATX heading's or a table cell's.
    Inline,
    /// The text starts a paragraph's (or setext heading's) first line.
    First,
    /// The text starts one of its later lines.
    Next,
}

/// Where a run of text is written.
#[allow(clippy::struct_excessive_bools)] // Each is one independent fact about the place.
#[derive(Debug, Clone, Copy)]
pub(super) struct Around {
    /// The character written just before the text.
    pub(super) before: Edge,
    /// The character written just after it.
    pub(super) after: Edge,
    /// The text starts a line: spaces there would be trimmed.
    pub(super) line_start: bool,
    /// The text ends a line: spaces there would be trimmed, and nothing
    /// else is on the line after it.
    pub(super) line_end: bool,
    /// The block a line the text starts could start.
    pub(super) line: Line,
    /// The text is inside a link's text or a bracketed span.
    pub(super) bracketed: bool,
    /// The text is in the first paragraph of an unchecked GFM task item,
    /// whose line GFM reads as checked if it holds `[x]` anywhere.
    pub(super) task_line: bool,
}

/// One run of text, as it is read for escaping.
struct Text<'t> {
    source: &'t str,
    /// The characters, NUL read as U+FFFD.
    chars: Vec<char>,
    /// Each character's byte offset in `source`.
    offsets: Vec<usize>,
    /// Which characters are written as character references: line
    /// endings, and whitespace the reader would trim.
    refs: Vec<bool>,
    /// `gfmx@1`: for each character, the index of the first `}` from it
    /// on, if no `"` comes first, found for all in one pass.
    brace_next: Vec<Option<usize>>,
    around: Around,
    flavor: Flavor,
}

/// Write `text` escaped as little as reads back, at `around`.
pub(super) fn minimal(text: &str, around: Around, flavor: Flavor, out: &mut String) {
    let text = Text::new(text, around, flavor);
    let escaped = text.escapes();
    for (index, &c) in text.chars.iter().enumerate() {
        if text.refs[index] {
            push_reference(c, out);
        } else {
            if escaped[index] {
                out.push('\\');
            }
            out.push(c);
        }
    }
}

/// The first character `text` is written with, as far as a neighbour can
/// tell: a character reference's `&`; `\\` before a delimiter character,
/// which is escaped wherever the same character is written next to it, so
/// a delimiter of its kind may go there; or the character, whether or
/// not a backslash comes before it (both are punctuation).
pub(super) fn first_written(text: &str, line_end: bool, flavor: Flavor) -> Option<Edge> {
    let first = text.chars().next()?;
    let reference = matches!(first, '\n' | '\r')
        || (line_end && first.is_whitespace() && text.chars().all(char::is_whitespace));
    Some(match first {
        _ if reference => Edge::Char('&'),
        '\0' => Edge::Char('\u{fffd}'),
        '*' | '_' => Edge::Char('\\'),
        '~' if flavor.gfm() => Edge::Char('\\'),
        c => Edge::Char(c),
    })
}

/// Whether `edge` may be one of `set`: it is, or it is punctuation not yet
/// known. That is a delimiter (`*`, `_` or `~`), never the character
/// written next to it, or a raw tag's `<` or `>`; rules that test for
/// one character compare with it directly. Where a rule differs between
/// a delimiter and a tag, it escapes before `<` and after `>` as it would
/// next to the unknown edge, so text written again is written the same.
fn may_be(edge: Edge, set: &[char]) -> bool {
    match edge {
        Edge::Char(c) => set.contains(&c),
        Edge::Punct => true,
    }
}

/// A character that may be in an email address's local part, which an
/// autolink `<…@…>` starts with.
fn is_email_local(c: char) -> bool {
    c.is_ascii_alphanumeric() || ".!#$%&'*+/=?^_`{|}~-".contains(c)
}

/// cmark-gfm's space characters for its task scanner: space, tab, vertical
/// tab and form feed.
fn is_spacechar(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\u{b}' | '\u{c}')
}

impl<'t> Text<'t> {
    fn new(source: &'t str, around: Around, flavor: Flavor) -> Self {
        let mut chars = Vec::with_capacity(source.len());
        let mut offsets = Vec::with_capacity(source.len());
        for (at, c) in source.char_indices() {
            chars.push(if c == '\0' { '\u{fffd}' } else { c });
            offsets.push(at);
        }
        let n = chars.len();
        let lead = if around.line_start {
            chars.iter().take_while(|c| c.is_whitespace()).count()
        } else {
            0
        };
        let trail = if around.line_end {
            n - chars.iter().rev().take_while(|c| c.is_whitespace()).count()
        } else {
            n
        };
        let refs = chars
            .iter()
            .enumerate()
            .map(|(index, &c)| {
                matches!(c, '\n' | '\r') || (c.is_whitespace() && (index < lead || index >= trail))
            })
            .collect();
        let mut brace_next = Vec::new();
        if flavor.ext() {
            brace_next = vec![None; n];
            let mut brace = None;
            for (index, &c) in chars.iter().enumerate().rev() {
                match c {
                    '}' => brace = Some(index),
                    '"' => brace = None,
                    _ => {}
                }
                brace_next[index] = brace;
            }
        }
        Self {
            source,
            chars,
            offsets,
            refs,
            brace_next,
            around,
            flavor,
        }
    }

    /// The character at `index`, if it is written as itself.
    fn literal(&self, index: usize) -> Option<char> {
        (index < self.chars.len() && !self.refs[index]).then(|| self.chars[index])
    }

    /// What is written just before the character at `index`.
    fn before(&self, index: usize) -> Edge {
        match index.checked_sub(1) {
            None => self.around.before,
            Some(at) if self.refs[at] => Edge::Char(';'),
            Some(at) => Edge::Char(self.chars[at]),
        }
    }

    /// What is written just after the character at `index`.
    fn after(&self, index: usize) -> Edge {
        let at = index + 1;
        if at >= self.chars.len() {
            self.around.after
        } else if self.refs[at] {
            Edge::Char('&')
        } else {
            Edge::Char(self.chars[at])
        }
    }

    /// The source from the character at `index` on.
    fn rest(&self, index: usize) -> &'t str {
        &self.source[self.offsets[index]..]
    }

    /// Which characters are escaped.
    fn escapes(&self) -> Vec<bool> {
        let n = self.chars.len();
        let mut escaped = vec![false; n];
        let mut index = 0;
        while index < n {
            if self.refs[index] {
                index += 1;
                continue;
            }
            let c = self.chars[index];
            if matches!(c, '*' | '_' | '~') {
                let end = self.run_end(index);
                if self.run_escaped(c, index, end) {
                    escaped[index..end].fill(true);
                }
                index = end;
                continue;
            }
            escaped[index] = self.escaped(index);
            index += 1;
        }
        if self.around.line != Line::Inline
            && n > 0
            && !self.refs[0]
            && let Some(range) = self.line_start()
        {
            escaped[range].fill(true);
        }
        escaped
    }

    /// The end of the run of the character at `start`.
    fn run_end(&self, start: usize) -> usize {
        let c = self.chars[start];
        let mut end = start + 1;
        while self.literal(end) == Some(c) {
            end += 1;
        }
        end
    }

    /// Whether the run of `c` from `start` to `end` could open or close
    /// emphasis or (GFM) strike-through.
    fn run_escaped(&self, c: char, start: usize, end: usize) -> bool {
        let gfm = self.flavor.gfm();
        if c == '~' && !gfm {
            return false;
        }
        let before = self.before(start);
        let after = self.after(end - 1);
        // A run that touches more of its character outside the text is
        // read as one with it.
        if before == Edge::Char(c) || after == Edge::Char(c) {
            return true;
        }
        if c == '~' {
            let len = end - start;
            if len > 2 {
                return len > MAX_TILDES;
            }
        } else if gfm && (may_be(before, &['~']) || may_be(after, &['~'])) {
            // cmark-gfm looks past tildes for the characters around `*`
            // and `_`.
            return true;
        }
        let (left, right) = flanking(before, after);
        if c == '_' {
            (left && (!right || before.is_punct())) || (right && (!left || after.is_punct()))
        } else {
            left || right
        }
    }

    /// Whether the character at `index`, not a run of delimiters, is
    /// escaped where it stands.
    fn escaped(&self, index: usize) -> bool {
        let gfm = self.flavor.gfm();
        let ext = self.flavor.ext();
        let bracketed = self.around.bracketed;
        let after = self.after(index);
        match self.chars[index] {
            '\\' => match after {
                Edge::Char(c) => c.is_ascii_punctuation() || c == '\n',
                Edge::Punct => true,
            },
            '`' => true,
            '[' => {
                bracketed
                    || (gfm && self.literal(index + 1) == Some('^'))
                    || (self.around.task_line
                        && matches!(self.literal(index + 1), Some('x' | 'X'))
                        && self.literal(index + 2) == Some(']'))
                    || self.slashes_label(index)
            }
            ']' => {
                bracketed
                    || matches!(after, Edge::Char('(' | '['))
                    || (ext && after == Edge::Char('{'))
            }
            '!' => after == Edge::Char('['),
            '<' => self.opens_angle(index),
            '&' => decode_entity(self.rest(index)).is_some(),
            '$' if ext => self.math_dollar(index),
            '{' if ext => self.opens_attributes(index),
            ':' if gfm && !bracketed => self.url_scheme(index),
            '.' if gfm && !bracketed => self.www(index),
            _ => false,
        }
    }

    /// Whether the `[` at `index` could start `[//]`, the label of the
    /// link reference definition the emitter writes, `[//]: #`.
    fn slashes_label(&self, index: usize) -> bool {
        let rest = self.rest(index)[1..].trim_start_matches([' ', '\t']);
        match rest.strip_prefix("//") {
            Some(after) => {
                let after = after.trim_start_matches([' ', '\t']);
                after.is_empty() || after.starts_with(']')
            }
            // The label may go on past the text.
            None => rest.is_empty() || rest == "/",
        }
    }

    /// Whether the `<` at `index` could start a tag or an autolink.
    fn opens_angle(&self, index: usize) -> bool {
        match self.after(index) {
            Edge::Punct => true,
            // Before a raw tag's `<` too, which an unknown edge may be in
            // one reading and a delimiter in another.
            Edge::Char(c) if c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?' | '<') => true,
            Edge::Char(c) if is_email_local(c) => {
                for at in index + 1..self.chars.len() {
                    match self.literal(at) {
                        None | Some('@') => return true,
                        Some(c) if is_email_local(c) => {}
                        Some(_) => return false,
                    }
                }
                true
            }
            Edge::Char(_) => false,
        }
    }

    /// `gfmx@1`: whether the `$` at `index` could open or close math. It
    /// opens unless whitespace follows, and closes unless whitespace comes
    /// before it or a digit after it.
    fn math_dollar(&self, index: usize) -> bool {
        let space = |edge: Edge| matches!(edge, Edge::Char(' ' | '\t' | '\n' | '\r'));
        let before = self.before(index);
        let after = self.after(index);
        let opens = !space(after);
        let closes = !space(before) && !matches!(after, Edge::Char(c) if c.is_ascii_digit());
        opens || closes
    }

    /// `gfmx@1`: whether the `{` at `index` could start a run of
    /// attributes: it reads as one, or it could and the text ends first.
    fn opens_attributes(&self, index: usize) -> bool {
        let mut first = index + 1;
        while first < self.chars.len() && matches!(self.chars[first], ' ' | '\t' | '\n' | '\r') {
            first += 1;
        }
        match self.chars.get(first) {
            None => true,
            Some(&c) if c.is_ascii_alphabetic() || matches!(c, '#' | '.' | '_' | ':') => {
                // With no `}` before a quote or the end, the run could go
                // on past the text. Otherwise its first spec ends at that
                // `}`, and only so much is scanned.
                self.brace_next[first].is_none_or(|brace| {
                    let end = self.offsets[brace] + 1;
                    Scanner::new(&self.source[self.offsets[index]..end])
                        .run(0)
                        .is_some()
                })
            }
            Some(_) => false,
        }
    }

    /// GFM: whether the `:` at `index` is that of `http://`, `https://` or
    /// `ftp://`, where GFM would start a link.
    fn url_scheme(&self, index: usize) -> bool {
        if self.literal(index + 1) != Some('/') || self.literal(index + 2) != Some('/') {
            return false;
        }
        let mut start = index;
        while start > 0
            && self
                .literal(start - 1)
                .is_some_and(|c| c.is_ascii_alphabetic())
        {
            start -= 1;
        }
        let word: String = self.chars[start..index]
            .iter()
            .map(char::to_ascii_lowercase)
            .collect();
        ["http", "https", "ftp"]
            .iter()
            .any(|scheme| word.ends_with(scheme))
    }

    /// GFM: whether the `.` at `index` ends a `www` where GFM could start a
    /// link: after whitespace, one of `*_~(`, or the start of the line.
    fn www(&self, index: usize) -> bool {
        let Some(start) = index.checked_sub(3) else {
            return false;
        };
        if (start..index).any(|at| self.literal(at) != Some('w')) {
            return false;
        }
        // After a raw tag's `>` too, which an unknown edge may be in one
        // reading and a delimiter in another.
        may_be(
            self.before(start),
            &[' ', '\t', '\n', '\r', '*', '_', '~', '(', '>'],
        )
    }

    /// The characters to escape at the start of a line that would start a
    /// block, or on a later line interrupt the paragraph: the first, or
    /// the run of delimiters it starts.
    fn line_start(&self) -> Option<std::ops::Range<usize>> {
        let first = self.around.line == Line::First;
        let whole = self.around.line_end;
        let gfm = self.flavor.gfm();
        let ext = self.flavor.ext();
        // The line as written, as far as its block structure goes: a
        // character reference starts with `&`.
        let line: Vec<char> = self
            .chars
            .iter()
            .zip(&self.refs)
            .map(|(&c, &reference)| if reference { '&' } else { c })
            .collect();
        let at = |index: usize| line.get(index).copied();
        let blank_or_end =
            |index: usize| matches!(at(index), Some(' ' | '\t')) || (index == line.len() && whole);
        let text: String = line.iter().collect();
        let run = line.iter().take_while(|&&c| c == line[0]).count();
        let only = |c: char| text.trim_end_matches([' ', '\t']).chars().all(|d| d == c);
        let one = Some(0..1);
        match line[0] {
            '#' if run <= 6 && blank_or_end(run) => one,
            '>' => one,
            c @ ('-' | '+' | '*') if blank_or_end(1) => {
                // A list item. One with nothing after its marker cannot
                // interrupt a paragraph, but `-` alone is an underline.
                if c == '-' { one } else { Some(0..run) }
            }
            '-' | '*' | '_' if whole && is_thematic(&text) => Some(0..run),
            '-' | '=' if !first && whole && only(line[0]) => one,
            '0'..='9' => {
                let digits = run_of(&line, |c| c.is_ascii_digit());
                if digits <= 9 && matches!(at(digits), Some('.' | ')')) {
                    let can = first
                        || (text[..digits].parse::<u64>() == Ok(1)
                            && matches!(at(digits + 1), Some(' ' | '\t')));
                    if can && blank_or_end(digits + 1) {
                        return Some(digits..digits + 1);
                    }
                }
                (first && gfm)
                    .then(|| task_box(&line, digits))
                    .flatten()
                    .map(|index| index..index + 1)
            }
            '~' if run >= 3 || (ext && blank_or_end(1)) => {
                if gfm {
                    Some(0..run)
                } else {
                    one
                }
            }
            '[' if first && self.opens_definition(gfm) => one,
            ':' if ext && (blank_or_end(1) || run >= 3) => one,
            '{' if ext => one,
            _ if !first && gfm && whole && is_delimiter_row(&text) => one,
            _ => None,
        }
    }
}

impl Text<'_> {
    /// Whether the `[` that starts a paragraph could start a link
    /// reference definition, `[label]:` (the first `]` is followed by `:`,
    /// or the text holds none and the label could go on past it), or in
    /// GFM a task's box, `[ ]`, `[x]` or `[X]` and a space or the end.
    fn opens_definition(&self, gfm: bool) -> bool {
        let rest = &self.source[1..];
        let label = match rest.find(']') {
            None => true,
            Some(close) => self.source.contains("]:") || rest[close + 1..].starts_with(':'),
        };
        let task = gfm
            && matches!(self.literal(1), Some(' ' | 'x' | 'X'))
            && self.literal(2) == Some(']')
            && (self.chars.len() == 3 || self.literal(3).is_some_and(is_spacechar));
        label || task
    }
}

/// How many characters at the start of `line` are `keep`.
fn run_of(line: &[char], keep: impl Fn(char) -> bool) -> usize {
    line.iter().take_while(|&&c| keep(c)).count()
}

/// GFM: where the box is in a line that cmark-gfm reads as a task item's
/// when an item is open: `digits` digits, then the last of them or one
/// more character, then space characters, `[ ]`, `[x]` or `[X]` and a
/// space character. Such a line in an item makes it a task wherever the
/// paragraph is in the item.
fn task_box(line: &[char], digits: usize) -> Option<usize> {
    let spaced = |at: usize| {
        let spaces = line[at.min(line.len())..]
            .iter()
            .take_while(|&&c| is_spacechar(c))
            .count();
        let at = at + spaces;
        (spaces > 0
            && line.get(at) == Some(&'[')
            && matches!(line.get(at + 1), Some(' ' | 'x' | 'X'))
            && line.get(at + 2) == Some(&']')
            && line.get(at + 3).is_some_and(|&c| is_spacechar(c)))
        .then_some(at)
    };
    (digits > 1).then(|| spaced(digits)).flatten().or_else(|| {
        line.get(digits)?;
        spaced(digits + 1)
    })
}
