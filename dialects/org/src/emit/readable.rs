//! Inline tokens written to read naturally in Emacs.
//!
//! Where the exact emitter writes an escape, such as `\star{}` or
//! `\x{5B}`, this writes the character itself, and a zero-width space
//! (U+200B) next to it where Org would otherwise read syntax. That is what
//! the Org manual recommends ("Escape Character"), and it works because
//! Emacs gives U+200B whitespace syntax in an Org buffer: a marker
//! followed by it does not open markup, one after it does not close
//! markup, and a line that starts with it is not a heading, list item,
//! table, keyword or comment. A zero-width space also gives markup the
//! boundary it needs where the text has none, such as between a code span
//! and a following `/`: `~a~` U+200B `/` U+200B `~b~`.
//!
//! A marker gets one only where it could pair: one that could open markup
//! is kept from opening only if a marker that could close it comes later
//! in its region, and one that could close markup only if markup with the
//! same marker is open around it. The other Org syntax kept as text:
//!
//! - at the start of a line: a heading's stars, a bullet (`-`, `+`, `*`,
//!   or digits and `.` or `)`), a rule, `|`, `:`, `#` before a space or
//!   `+`, and a checkbox, counter or priority (`[ ]`, `[@`, `[#`);
//! - `\` before a letter, `(`, `[` or `_` (an entity or LaTeX fragment),
//!   and `\\` at the end of a line (a line break);
//! - `[[` before a later `]` (a link), `[fn:` and `[cite` (a footnote or
//!   citation), `@@` (an export snippet), `<<` (a target) and `{{{` (a
//!   macro);
//! - `]` before `]` in a link's description, which would end it.
//!
//! Spaces at the start or end of a line, which reading drops, get a
//! zero-width space on their outer side, and a line ending in text is
//! written as a line break. A carriage return keeps its `\x{0D}`: Org has
//! no other way to write one.
//!
//! The emitter reads what this writes back and uses it only if it reads
//! back as the graph, but for the zero-width spaces; otherwise it writes
//! the exact text.

use super::{Tok, dash_is_syntax};
use crate::inline::{MARKERS, escape, is_post, is_pre, is_space};

/// The zero-width space.
pub(super) const ZWSP: char = '\u{200B}';

/// Inline tokens written as lines.
pub(super) struct Rendered {
    /// The lines.
    pub(super) lines: Vec<String>,
    /// Whether a zero-width space was written that the text does not have.
    pub(super) spaced: bool,
    /// Whether a line ending in text was written as a line break.
    pub(super) broken: bool,
}

/// The first character a token writes.
fn first_char(tok: Tok) -> char {
    match tok {
        Tok::Text { c, .. } | Tok::Syntax(c) | Tok::Open(c) | Tok::Close(c) | Tok::Verbatim(c) => c,
        Tok::Soft => '\n',
        Tok::Hard => '\\',
        Tok::Describe | Tok::Described => ']',
    }
}

/// The last character a token writes; a line break ends its line.
fn last_char(tok: Tok) -> char {
    match tok {
        Tok::Soft | Tok::Hard => '\n',
        Tok::Describe => '[',
        tok => first_char(tok),
    }
}

/// Whether the character a token writes is, or could come to be after a
/// zero-width space is written before it, one a closing marker may come
/// before. Only punctuation gets a zero-width space before it.
fn may_follow_closer(tok: Option<&Tok>) -> bool {
    match tok {
        None => true,
        Some(Tok::Text { c, .. } | Tok::Syntax(c)) => c.is_ascii_punctuation() || is_post(*c),
        Some(_) => true,
    }
}

/// Where each token's innermost region ends: the index of the token that
/// closes the markup or link description it is in, or the number of
/// tokens. A region's own delimiters belong to the region around it.
fn region_ends(toks: &[Tok]) -> Vec<usize> {
    let mut ends = vec![toks.len(); toks.len()];
    let mut open: Vec<usize> = Vec::new();
    for (at, tok) in toks.iter().enumerate().rev() {
        match tok {
            Tok::Close(_) | Tok::Described => {
                ends[at] = open.last().copied().unwrap_or(toks.len());
                open.push(at);
            }
            Tok::Open(_) | Tok::Describe => {
                open.pop();
                ends[at] = open.last().copied().unwrap_or(toks.len());
            }
            _ => ends[at] = open.last().copied().unwrap_or(toks.len()),
        }
    }
    ends
}

/// For each marker of [`MARKERS`], the indices of the tokens that could
/// close markup it opens: that marker, after a character that is not
/// whitespace and before one a closing marker may come before. A marker
/// that closes markup or code may get a zero-width space after it.
fn closers(toks: &[Tok]) -> [Vec<usize>; 6] {
    let mut out: [Vec<usize>; 6] = Default::default();
    for (at, &tok) in toks.iter().enumerate().skip(1) {
        let c = first_char(tok);
        let Some(index) = MARKERS.iter().position(|&m| char::from(m) == c) else {
            continue;
        };
        let closes = matches!(tok, Tok::Close(_) | Tok::Verbatim(_));
        if !is_space(last_char(toks[at - 1])) && (closes || may_follow_closer(toks.get(at + 1))) {
            out[index].push(at);
        }
    }
    out
}

/// The characters the tokens after `at` write, one per token, up to the
/// end of the line.
fn ahead(toks: &[Tok], at: usize) -> impl Iterator<Item = char> + '_ {
    toks[at + 1..]
        .iter()
        .take_while(|tok| !matches!(tok, Tok::Soft | Tok::Hard))
        .map(|&tok| first_char(tok))
}

/// Whether a `*` or `+` that starts a line, followed by `toks[at + 1..]`,
/// is a heading's stars or a bullet: more `*` for a `*`, then whitespace
/// or the line's end.
fn star_is_syntax(c: char, toks: &[Tok], at: usize) -> bool {
    let mut rest = ahead(toks, at).skip_while(|&next| c == '*' && next == '*');
    rest.next().is_none_or(|next| matches!(next, ' ' | '\t'))
}

/// Whether a `[` that starts a line, followed by `toks[at + 1..]`, starts
/// a checkbox (`[ ]`, `[X]`, `[-]`), a counter (`[@`) or a priority
/// (`[#`).
fn bracket_is_syntax(toks: &[Tok], at: usize) -> bool {
    let mut rest = ahead(toks, at);
    match rest.next() {
        Some('@' | '#') => true,
        Some(' ' | 'X' | '-') => rest.next() == Some(']'),
        _ => false,
    }
}

/// Whether `toks[at + 1..]` starts with the characters of `word`.
fn followed_by(toks: &[Tok], at: usize, word: &str) -> bool {
    let mut rest = ahead(toks, at);
    word.chars().all(|c| rest.next() == Some(c))
}

/// Whether a `\` at `at` would start an entity, a LaTeX fragment or a
/// line break.
fn backslash_is_syntax(toks: &[Tok], at: usize) -> bool {
    match toks.get(at + 1) {
        Some(Tok::Hard) => true,
        Some(&tok @ (Tok::Text { .. } | Tok::Syntax(_) | Tok::Open(_) | Tok::Verbatim(_))) => {
            match first_char(tok) {
                c if c.is_ascii_alphabetic() => true,
                '(' | '[' | '_' => true,
                '\\' => matches!(toks.get(at + 2), None | Some(Tok::Soft)),
                _ => false,
            }
        }
        _ => false,
    }
}

/// The writer's state.
struct Writer<'t> {
    toks: &'t [Tok],
    ends: Vec<usize>,
    closers: [Vec<usize>; 6],
    /// The index of the last token that writes a `]`, for `[[`.
    last_bracket: Option<usize>,
    lines: Vec<String>,
    /// Whether the current line is a non-empty run of digits.
    digits: bool,
    /// The markers of the markup open around the current token.
    open: Vec<char>,
    /// Whether a code span is open.
    code: bool,
    /// Whether the tokens are a heading's title, whose start is not the
    /// start of a line: only a priority (`[#`) is syntax there.
    heading: bool,
    spaced: bool,
    broken: bool,
}

impl Writer<'_> {
    fn line(&mut self) -> &mut String {
        self.lines.last_mut().expect("there is always a line")
    }

    fn space(&mut self) {
        self.line().push(ZWSP);
        self.spaced = true;
    }

    fn push(&mut self, c: char) {
        let line = self.lines.last_mut().expect("there is always a line");
        self.digits = c.is_ascii_digit() && (self.digits || line.is_empty());
        line.push(c);
    }

    /// Whether markup may open at the current position: at the start of
    /// a line or region, or after whitespace or one of `-('"{`.
    fn may_open(&self, at: usize) -> bool {
        let region_start = at
            .checked_sub(1)
            .is_some_and(|before| matches!(self.toks[before], Tok::Open(_) | Tok::Describe));
        region_start
            || self
                .lines
                .last()
                .and_then(|line| line.chars().next_back())
                .is_none_or(is_pre)
    }

    /// After a closing marker at `at`: a zero-width space if what follows
    /// would keep it from closing.
    fn after_close(&mut self, at: usize) {
        let blocked = match self.toks.get(at + 1) {
            None | Some(Tok::Soft | Tok::Hard | Tok::Close(_) | Tok::Described) => false,
            Some(&tok) => !is_post(first_char(tok)),
        };
        if blocked {
            self.space();
        }
    }

    /// Whether a marker at `at` could find a closing marker later in its
    /// region.
    fn could_pair(&self, c: char, at: usize) -> bool {
        let Some(index) = MARKERS.iter().position(|&m| char::from(m) == c) else {
            return false;
        };
        let list = &self.closers[index];
        list.get(list.partition_point(|&j| j < at + 2))
            .is_some_and(|&j| j < self.ends[at])
    }

    /// Whether the next character starts a line, where block syntax is
    /// read.
    fn at_line_start(&mut self) -> bool {
        !self.heading && self.line().is_empty()
    }

    fn marker(&mut self, c: char, at: usize) {
        let start = self.at_line_start();
        if start && matches!(c, '*' | '+') && star_is_syntax(c, self.toks, at) {
            self.space();
        }
        let prev = self.line().chars().next_back();
        if prev.is_some_and(|p| !is_space(p))
            && may_follow_closer(self.toks.get(at + 1))
            && self.open.contains(&c)
        {
            self.space();
        }
        let opens = self.may_open(at)
            && match self.toks.get(at + 1) {
                None | Some(Tok::Soft | Tok::Close(_) | Tok::Described) => false,
                Some(&tok) => !is_space(first_char(tok)),
            }
            && self.could_pair(c, at);
        self.push(c);
        if opens {
            self.space();
        }
    }

    fn text(&mut self, c: char, link: bool, at: usize) {
        let toks = self.toks;
        let next = toks.get(at + 1);
        let next_char = next.map(|&tok| first_char(tok));
        let start = self.at_line_start();
        match c {
            '\n' => {
                self.lines.push(String::new());
                self.digits = false;
                self.broken = true;
            }
            '\r' => {
                escape(c, self.line());
                self.digits = false;
            }
            ' ' | '\t' => {
                if self.line().is_empty() {
                    self.space();
                }
                self.push(c);
                if matches!(next, None | Some(Tok::Soft)) {
                    self.space();
                }
            }
            '\\' => {
                self.push(c);
                if backslash_is_syntax(toks, at) {
                    self.space();
                }
            }
            '*' | '/' | '=' | '~' | '+' | '_' => self.marker(c, at),
            '-' if start && dash_is_syntax(&toks[at + 1..]) => {
                self.space();
                self.push(c);
            }
            '#' if start
                && (matches!(next, None | Some(Tok::Soft))
                    || matches!(next_char, Some(' ' | '\t' | '+'))) =>
            {
                self.space();
                self.push(c);
            }
            '|' | ':' if start => {
                self.space();
                self.push(c);
            }
            '[' => {
                let line_start = self.line().is_empty();
                if (start && bracket_is_syntax(toks, at))
                    || (line_start && self.heading && next_char == Some('#'))
                {
                    self.space();
                }
                self.push(c);
                let link_ahead =
                    next_char == Some('[') && self.last_bracket.is_some_and(|last| last > at);
                if link_ahead
                    || followed_by(toks, at, "fn:")
                    || followed_by(toks, at, "cite:")
                    || followed_by(toks, at, "cite/")
                {
                    self.space();
                }
            }
            ']' if link => {
                self.push(c);
                if matches!(next, Some(Tok::Described)) || next_char == Some(']') {
                    self.space();
                }
            }
            '@' => {
                if self.line().ends_with('@') {
                    self.space();
                }
                self.push(c);
            }
            '<' => {
                self.push(c);
                let third = toks.get(at + 2).map(|&tok| first_char(tok));
                if next_char == Some('<') && third.is_some_and(|third| !is_space(third)) {
                    self.space();
                }
            }
            '{' => {
                self.push(c);
                if followed_by(toks, at, "{{") {
                    self.space();
                }
            }
            '.' | ')'
                if self.digits
                    && !self.heading
                    && (matches!(next, None | Some(Tok::Soft))
                        || matches!(next_char, Some(' ' | '\t'))) =>
            {
                self.line().insert(0, ZWSP);
                self.spaced = true;
                self.push(c);
            }
            _ => self.push(c),
        }
    }
}

/// Write inline tokens as lines that read naturally in Emacs; `heading`
/// says whether they are a heading's title.
pub(super) fn render(toks: &[Tok], heading: bool) -> Rendered {
    let mut writer = Writer {
        toks,
        ends: region_ends(toks),
        closers: closers(toks),
        last_bracket: toks.iter().rposition(|&tok| first_char(tok) == ']'),
        lines: vec![String::new()],
        digits: false,
        open: Vec::new(),
        code: false,
        heading,
        spaced: false,
        broken: false,
    };
    for (at, &tok) in toks.iter().enumerate() {
        match tok {
            Tok::Soft => {
                writer.lines.push(String::new());
                writer.digits = false;
            }
            Tok::Hard => {
                writer.line().push_str("\\\\");
                writer.lines.push(String::new());
                writer.digits = false;
            }
            Tok::Open(c) => {
                if !writer.may_open(at) {
                    writer.space();
                }
                writer.push(c);
                writer.open.push(c);
            }
            Tok::Close(c) => {
                writer.push(c);
                writer.open.pop();
                writer.after_close(at);
            }
            Tok::Verbatim(c) => {
                if writer.code {
                    writer.push(c);
                    writer.after_close(at);
                } else {
                    if !writer.may_open(at) {
                        writer.space();
                    }
                    writer.push(c);
                }
                writer.code = !writer.code;
            }
            Tok::Syntax(c) => writer.push(c),
            Tok::Describe => {
                writer.line().push_str("][");
                writer.digits = false;
            }
            Tok::Described => {
                writer.line().push_str("]]");
                writer.digits = false;
            }
            Tok::Text { c, link } => writer.text(c, link, at),
        }
    }
    if toks.last() == Some(&Tok::Hard) {
        writer.lines.pop();
    }
    Rendered {
        lines: writer.lines,
        spaced: writer.spaced,
        broken: writer.broken,
    }
}
