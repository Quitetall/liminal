//! Writing a graph as `org@0.1`.
//!
//! The emitter writes for the same HTML on reading back, not for the
//! source's spelling. Blocks are separated by a blank line, except inside
//! the items of a tight list. Two lists in a row are separated by two blank
//! lines, which end a list in Org. Headings are written with their
//! `TODO`/`DONE` keyword and tags; quotes and code blocks as `#+BEGIN_`
//! blocks; thematic breaks as `-----`; list items with their bullet and,
//! for an ordered list that does not count from 1, a `[@N]` counter on the
//! first item.
//!
//! Text is escaped where Org could read it as syntax: markup characters
//! that could open or close markup, `[` that could start a link, `\`, and
//! line-leading characters that could start a heading, list item, table,
//! keyword or rule. The second `@` of `@@` is escaped, so that no export
//! snippet (`@@html:…@@`), which Org exports raw, is written from text. A
//! line-leading `-` is escaped only where it is syntax:
//! a bullet (`-` then whitespace or the line's end) or a rule (five or
//! more `-` alone on the line). Spaces and tabs at the start or end of a
//! line, which reading drops, are escaped too. Escapes are the entities of
//! [`ESCAPES`](crate::ESCAPES) and the subset's own `\x{HH}`.
//!
//! A relative link destination is written as a `file:` link, since Org
//! reads a target with no link type, not starting with `/`, `./`, `../` or
//! `~/`, as a search in the document; the reader reads it back as the
//! path.
//!
//! Each paragraph and heading is read back as it was written, and a loss
//! is reported when its markup reads back differently: Org cannot write
//! every graph, for instance markup inside a word.
//!
//! The Markdown superset's kinds are written as what they hold: a div or
//! alert as its blocks, a definition list as each term's paragraph and
//! then the blocks of its definitions, a span as its text and math as its
//! TeX, in the paragraph it is in. Coverage reports each kind lost, and
//! every author attribute (`id`, `class`, `attr.*`).

mod readable;

use std::fmt::Write as _;

use liminal_dialect::emit::{Coverage, Covered, Emission, Emitter};
use liminal_dialect::view::NodeRef;
use liminal_prose::kinds::{
    BLOCK_QUOTE, CITATION, CODE, CODE_BLOCK, EMPH, FOOTNOTE_REFERENCE, FRONT_MATTER, HARD_BREAK,
    HEADING, HTML_BLOCK, HTML_INLINE, IMAGE, ITEM, LINK, LIST, MATH, PARAGRAPH, SOFT_BREAK, SPAN,
    STRIKE, STRONG, THEMATIC_BREAK, UNDERLINE,
};

use crate::inline::{
    self, Subject, escape, escape_target, file_path, has_scheme, is_post, is_pre, is_space,
};
use crate::parse::{heading, leading_ws, split_heading};
use crate::{KEYWORD, Kind, Node, TAGS, TODO};

/// Writes any graph as `org@0.1`.
#[derive(Debug)]
pub struct OrgEmitter;

/// The `org@0.1` emitter.
pub static ORG_EMITTER: OrgEmitter = OrgEmitter;

/// Writes any graph as `org@0.1` that reads naturally in Emacs: a
/// zero-width space (U+200B) where [`OrgEmitter`] writes an escape such as
/// `\star{}` or `\x{5B}`, and where markup needs a boundary the text does
/// not have. Each paragraph or heading so written is reported as a change.
/// The README's "Org escapes" section has the rules.
#[derive(Debug)]
pub struct ReadableOrgEmitter;

/// The readable `org@0.1` emitter.
pub static READABLE_ORG_EMITTER: ReadableOrgEmitter = ReadableOrgEmitter;

const fn covered(kind: &'static str, attributes: &'static [&'static str]) -> Covered {
    Covered { kind, attributes }
}

static COVERAGE: Coverage = Coverage {
    dialect: "org@0.1",
    kinds: &[
        covered(HEADING, &["level", TODO, TAGS]),
        covered(PARAGRAPH, &[]),
        covered(LIST, &["ordered", "tight", "start", "marker"]),
        covered(ITEM, &[]),
        covered(BLOCK_QUOTE, &[]),
        covered(THEMATIC_BREAK, &[]),
        covered(CODE_BLOCK, &["info", "fenced"]),
        covered(SOFT_BREAK, &[]),
        covered(HARD_BREAK, &[]),
        covered(CODE, &[]),
        covered(EMPH, &[]),
        covered(STRONG, &[]),
        covered(LINK, &["destination"]),
        covered(STRIKE, &[]),
        covered(UNDERLINE, &[]),
        covered(KEYWORD, &["key", "value"]),
        covered("literal", &[]),
    ],
};

/// The largest number an ordered list's bullet or counter may have.
const MAX_NUMBER: i64 = 999_999_999;

impl Emitter for OrgEmitter {
    fn coverage(&self) -> &'static Coverage {
        &COVERAGE
    }

    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>) {
        emit(document, out, false);
    }
}

impl Emitter for ReadableOrgEmitter {
    fn coverage(&self) -> &'static Coverage {
        &COVERAGE
    }

    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>) {
        emit(document, out, true);
    }
}

fn emit(document: NodeRef<'_>, out: &mut Emission<'_>, readable: bool) {
    // Front matter (GFM's) is not Org text; coverage reports it lost.
    let mut children = out.content_children(document);
    children.retain(|node| !node.is(FRONT_MATTER));
    let lines = Writer { out, readable }
        .blocks(&children, Context::Top, 0, false)
        .lines;
    for line in lines {
        if !line.text.is_empty() {
            out.text.extend(std::iter::repeat_n(' ', line.indent));
            out.text.push_str(&line.text);
        }
        out.text.push('\n');
    }
}

/// What a block is, for the blank lines between blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sort {
    Paragraph,
    List,
    Other,
}

/// Where blocks are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Context {
    /// The document itself, the only place a heading can be.
    Top,
    /// Inside a quote.
    Quote,
    /// Inside a list item.
    Item { tight: bool },
}

/// One line being written: its indentation, kept as a count so nesting
/// does not copy every line once per level, and its text. A blank line has
/// no text.
struct Line {
    indent: usize,
    text: String,
}

impl Line {
    fn new(text: impl Into<String>) -> Self {
        Self {
            indent: 0,
            text: text.into(),
        }
    }

    fn blank() -> Self {
        Self::new(String::new())
    }
}

fn to_lines(texts: Vec<String>) -> Vec<Line> {
    texts.into_iter().map(Line::new).collect()
}

/// Lines written for a run of blocks.
struct Blocks {
    lines: Vec<Line>,
    /// Whether the first block is a paragraph, whose first line may go on
    /// a list item's bullet line.
    paragraph_first: bool,
}

/// One character of inline text being written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tok {
    /// Text, escaped as needed; `link` inside a link's description.
    Text { c: char, link: bool },
    /// Syntax, written as it is.
    Syntax(char),
    /// A marker that opens markup, whose contents Org reads as a region
    /// of their own.
    Open(char),
    /// A marker that closes markup.
    Close(char),
    /// A `~` or `=` that opens or closes a code span, whose text between
    /// is [`Tok::Syntax`].
    Verbatim(char),
    /// The `][` that opens a link's description, also read as a region.
    Describe,
    /// The `]]` that closes a link's description.
    Described,
    /// A line break.
    Soft,
    /// A `\\` line break.
    Hard,
}

/// What follows a character being written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    /// The end of the line.
    End,
    /// This character.
    Char(char),
    /// Text that may itself be escaped.
    Unknown,
}

fn is_inline(node: NodeRef<'_>) -> bool {
    node.literal().is_some()
        || matches!(
            node.kind(),
            SOFT_BREAK
                | HARD_BREAK
                | CODE
                | EMPH
                | STRONG
                | LINK
                | IMAGE
                | HTML_INLINE
                | STRIKE
                | UNDERLINE
                | FOOTNOTE_REFERENCE
                | SPAN
                | MATH
                | CITATION
        )
}

/// The text a footnote reference is written as: its number in brackets,
/// as HTML shows it. Org's own footnotes are text in this subset, so the
/// coverage check reports the reference lost.
fn footnote_mark(node: NodeRef<'_>) -> String {
    match node.int_attr("number") {
        Some(number) => format!("[{number}]"),
        None => format!("[{}]", node.str_attr("label").unwrap_or("")),
    }
}

/// Whether a marker between `prev` and `next` could open markup.
fn could_open(prev: Option<char>, next: Next) -> bool {
    prev.is_none_or(is_pre)
        && match next {
            Next::End => false,
            Next::Char(n) => !is_space(n),
            Next::Unknown => true,
        }
}

/// Whether a marker between `prev` and `next` could close markup.
fn could_close(prev: Option<char>, next: Next) -> bool {
    prev.is_some_and(|p| !is_space(p))
        && match next {
            Next::End | Next::Unknown => true,
            Next::Char(n) => is_post(n),
        }
}

/// Whether text character `c` must be escaped. `start` says whether it
/// starts a line, and `digits` whether the line so far is a run of digits.
/// `prev` is the character before it as markup sees it: `None` at the
/// start of a line or of a region.
fn needs_escape(
    c: char,
    start: bool,
    digits: bool,
    prev: Option<char>,
    next: Next,
    link: bool,
) -> bool {
    match c {
        '\\' | '\n' | '\r' => true,
        ' ' | '\t' => prev.is_none() || next == Next::End,
        '*' | '/' | '=' | '~' | '+' | '_' => {
            start || could_open(prev, next) || could_close(prev, next)
        }
        '#' | '|' | ':' => start,
        // `@@` could open an export snippet, which Org exports raw.
        '@' => prev == Some('@'),
        '[' => start || link || matches!(next, Next::Char('[') | Next::Unknown),
        ']' => link,
        '.' | ')' => digits && matches!(next, Next::End | Next::Char(' ' | '\t') | Next::Unknown),
        _ => false,
    }
}

/// Whether a `-` that starts a line, followed by `rest`, is syntax: a
/// list item's bullet (`-` then whitespace or the line's end) or a rule
/// (five or more `-` alone on the line).
fn dash_is_syntax(rest: &[Tok]) -> bool {
    let mut dashes = 1;
    for tok in rest {
        let c = match tok {
            Tok::Soft => break,
            Tok::Hard | Tok::Describe | Tok::Described => return false,
            Tok::Text { c, .. }
            | Tok::Syntax(c)
            | Tok::Open(c)
            | Tok::Close(c)
            | Tok::Verbatim(c) => *c,
        };
        if c != '-' {
            return dashes == 1 && matches!(c, ' ' | '\t');
        }
        dashes += 1;
    }
    dashes == 1 || dashes >= 5
}

/// Write inline tokens as lines.
fn render(toks: &[Tok]) -> Vec<String> {
    let mut lines = vec![String::new()];
    // Whether the current line is a non-empty run of digits.
    let mut digits = false;
    for (at, &tok) in toks.iter().enumerate() {
        let line = lines.last_mut().expect("there is always a line");
        match tok {
            Tok::Soft => {
                lines.push(String::new());
                digits = false;
            }
            Tok::Hard => {
                line.push_str("\\\\");
                lines.push(String::new());
                digits = false;
            }
            Tok::Syntax(c) | Tok::Open(c) | Tok::Close(c) | Tok::Verbatim(c) => {
                digits = c.is_ascii_digit() && (digits || line.is_empty());
                line.push(c);
            }
            Tok::Describe => {
                line.push_str("][");
                digits = false;
            }
            Tok::Described => {
                line.push_str("]]");
                digits = false;
            }
            Tok::Text { c, link } => {
                let prev = match at.checked_sub(1).map(|before| toks[before]) {
                    Some(Tok::Open(_) | Tok::Describe) => None,
                    _ => line.chars().next_back(),
                };
                let next = match toks.get(at + 1) {
                    None | Some(Tok::Soft | Tok::Close(_) | Tok::Described) => Next::End,
                    Some(Tok::Hard) => Next::Char('\\'),
                    Some(Tok::Describe) => Next::Char(']'),
                    Some(Tok::Syntax(n) | Tok::Open(n) | Tok::Verbatim(n)) => Next::Char(*n),
                    Some(Tok::Text { c: n, .. }) => {
                        if n.is_ascii_punctuation() || n.is_ascii_whitespace() || n.is_control() {
                            Next::Unknown
                        } else {
                            Next::Char(*n)
                        }
                    }
                };
                let escaped = if c == '-' && line.is_empty() {
                    dash_is_syntax(&toks[at + 1..])
                } else {
                    needs_escape(c, line.is_empty(), digits, prev, next, link)
                };
                if escaped {
                    escape(c, line);
                    digits = false;
                } else {
                    digits = c.is_ascii_digit() && (digits || line.is_empty());
                    line.push(c);
                }
            }
        }
    }
    if toks.last() == Some(&Tok::Hard) {
        lines.pop();
    }
    lines
}

/// One event of inline content, for comparing what was meant with what
/// reads back.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    Text(String),
    Soft,
    Hard,
    Code(String),
    Open(&'static str),
    Link(String),
    Close,
}

fn push_text(out: &mut Vec<Event>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(Event::Text(previous)) = out.last_mut() {
        previous.push_str(text);
    } else {
        out.push(Event::Text(text.to_owned()));
    }
}

/// The events of inline nodes as read back.
fn read_events(nodes: &[Node], out: &mut Vec<Event>) {
    for node in nodes {
        match &node.kind {
            Kind::Text(text) => push_text(out, text),
            Kind::SoftBreak => out.push(Event::Soft),
            Kind::HardBreak => out.push(Event::Hard),
            Kind::Verbatim(code) => out.push(Event::Code(code.clone())),
            Kind::Link { destination } => {
                out.push(Event::Link(destination.clone()));
                read_events(&node.children, out);
                out.push(Event::Close);
            }
            kind => {
                out.push(Event::Open(kind.name()));
                read_events(&node.children, out);
                out.push(Event::Close);
            }
        }
    }
}

/// The text of an image's description, as the emitter writes it.
fn alt_text(image: NodeRef<'_>) -> String {
    let mut out = String::new();
    let mut stack: Vec<NodeRef<'_>> = image.children().rev().collect();
    while let Some(node) = stack.pop() {
        if let Some(text) = node.literal() {
            out.push_str(text);
        } else if node.is(SOFT_BREAK) || node.is(HARD_BREAK) {
            out.push(' ');
        } else {
            stack.extend(node.children().rev());
        }
    }
    out
}

/// What a code span's text may be delimited by: `~` or `=`, if either
/// does not close early inside it.
fn verbatim_marker(code: &str) -> Option<char> {
    ['~', '='].into_iter().find(|&marker| {
        let mut prev = None;
        let mut chars = code.chars().peekable();
        while let Some(c) = chars.next() {
            if c == marker
                && prev.is_some_and(|p| !is_space(p))
                && chars.peek().is_some_and(|&next| is_post(next))
            {
                return false;
            }
            prev = Some(c);
        }
        true
    })
}

/// Write code span text `code` as tokens, if Org can write it: delimited by
/// `~` or `=`, not starting or ending with whitespace, and with no line
/// ending Org would not read in it. Returns whether it was written.
fn code_span(code: &str, heading: bool, toks: &mut Vec<Tok>) -> bool {
    let Some(marker) = verbatim_marker(code) else {
        return false;
    };
    let (Some(first), Some(last)) = (code.chars().next(), code.chars().next_back()) else {
        return false;
    };
    if is_space(first) || is_space(last) || !line_ending_fits(code, heading) {
        return false;
    }
    toks.push(Tok::Verbatim(marker));
    toks.extend(code.chars().map(|c| match c {
        '\n' => Tok::Soft,
        c => Tok::Syntax(c),
    }));
    toks.push(Tok::Verbatim(marker));
    true
}

/// Whether code span text `code` holds no line ending Org would not read
/// in it. Org allows one line ending inside markup, so the text may hold
/// one, outside a heading, if the line before it does not end in
/// whitespace or `\` and the line after it does not start with whitespace
/// or with a character that could start a block, a list item or a link.
fn line_ending_fits(code: &str, heading: bool) -> bool {
    if code.contains('\r') {
        return false;
    }
    let mut lines = code.split('\n');
    let (Some(before), Some(after), None) = (lines.next(), lines.next(), lines.next()) else {
        return !code.contains('\n');
    };
    !heading
        && !before.ends_with(|c: char| c == '\\' || is_space(c))
        && !after.starts_with(|c: char| {
            is_space(c)
                || c.is_ascii_digit()
                || matches!(c, '*' | '-' | '+' | '#' | '|' | ':' | '[')
        })
}

/// The target written for link destination `destination`. Org reads a
/// target with no link type that does not start with `/`, `./`, `../` or
/// `~/` as a search for a heading or target in the document, not as a
/// file, so such a relative destination is written as a `file:` link,
/// which the reader reads back as the path. A destination starting with
/// `#` or `*`, which Org reads as a custom ID or a heading, is written as
/// it is.
fn link_target(destination: &str) -> std::borrow::Cow<'_, str> {
    let as_is = ["/", "./", "../", "~/", "#", "*"];
    if has_scheme(destination) || as_is.iter().any(|start| destination.starts_with(start)) {
        destination.into()
    } else {
        format!("file:{destination}").into()
    }
}

/// Why link destination `destination`, written as `target`, reads back
/// differently, if it does.
fn link_loss(destination: &str, target: &str) -> Option<&'static str> {
    if file_path(target).unwrap_or(target) == destination {
        None
    } else if target == destination {
        Some(
            "Org reads a `file:` link to a relative path as that path, so this destination reads back without `file:`",
        )
    } else if destination.starts_with('~') {
        Some(
            "Org reads a relative destination as a search unless it is written as a `file:` link, where a leading `~` names a home directory, so this destination does not read back",
        )
    } else {
        Some(
            "Org reads a relative destination as a search unless it is written as a `file:` link, where `::` starts a search, so this destination does not read back",
        )
    }
}

/// A code block's literal as Org reads it back: the lines, and whether
/// they have indentation in common, which reading removes.
fn code_lines(literal: &str) -> (Vec<&str>, bool) {
    if literal.is_empty() {
        return (Vec::new(), false);
    }
    let body = literal.strip_suffix('\n').unwrap_or(literal);
    let lines: Vec<&str> = body.split('\n').collect();
    let common = lines
        .iter()
        .filter(|line| !line.bytes().all(|b| matches!(b, b' ' | b'\t')))
        .map(|line| leading_ws(line))
        .min()
        .unwrap_or(0);
    (lines, common > 0)
}

struct Writer<'e, 'a> {
    out: &'e mut Emission<'a>,
    /// Whether to write text to read naturally (see [`readable`]).
    readable: bool,
}

/// What a heading line holds besides its title.
struct Head<'t> {
    level: usize,
    todo: Option<&'t str>,
    tags: &'t [String],
}

impl Head<'_> {
    /// The heading line with `title`.
    fn line(&self, title: &str) -> String {
        let mut line = "*".repeat(self.level);
        if let Some(keyword) = self.todo {
            line.push(' ');
            line.push_str(keyword);
        }
        if !title.is_empty() {
            line.push(' ');
            line.push_str(title);
        }
        if !self.tags.is_empty() {
            line.push_str(" :");
            for tag in self.tags {
                line.push_str(tag);
                line.push(':');
            }
        }
        line
    }
}

/// What a change made by writing zero-width spaces says.
const SPACED: &str = "written with zero-width spaces (U+200B) that keep Org from reading syntax here; they read back as part of the text";

/// `events` without zero-width spaces in their text, a line ending in
/// text read as a line break, and text that is left empty dropped.
fn without_spaces(events: Vec<Event>) -> Vec<Event> {
    let mut out = Vec::with_capacity(events.len());
    for event in events {
        match event {
            Event::Text(text) => {
                let text = text.replace(readable::ZWSP, "");
                for (index, piece) in text.split('\n').enumerate() {
                    if index > 0 {
                        out.push(Event::Soft);
                    }
                    push_text(&mut out, piece);
                }
            }
            event => out.push(event),
        }
    }
    out
}

/// What readable text must read back as, but for zero-width spaces.
#[derive(Clone, Copy)]
enum Like<'s> {
    /// The graph's inline nodes.
    Graph,
    /// What the exact text reads back as, when that is not the graph:
    /// readable text is never less faithful than exact text, and the
    /// losses the exact text reports stay true of it. Or else the graph
    /// with the `lost` nodes as they were written (see
    /// [`Writer::written_events`]), which loses only what the exact text
    /// reports.
    Exact {
        /// The exact text.
        exact: &'s Subject,
        /// The nodes the exact text reports lost.
        lost: &'s [NodeRef<'s>],
        /// Whether the text is a heading's title.
        heading: bool,
    },
}

/// The events `subject` reads back as, without zero-width spaces, or
/// `None` if it nests too deeply.
fn read_without_spaces(subject: &Subject) -> Option<Vec<Event>> {
    let (read, deep) = inline::parse(subject);
    let mut events = Vec::new();
    read_events(&read, &mut events);
    deep.is_none().then(|| without_spaces(events))
}

impl<'v> Writer<'_, '_> {
    /// Write `nodes` as blocks in `context`, at `column`. `quoted` says
    /// whether they are inside a quote, where another quote cannot be.
    fn blocks(
        &mut self,
        nodes: &[NodeRef<'v>],
        context: Context,
        column: usize,
        quoted: bool,
    ) -> Blocks {
        let mut lines = Vec::new();
        let mut previous: Option<Sort> = None;
        let mut paragraph_first = false;
        let mut at = 0;
        while at < nodes.len() {
            let owner = nodes[at];
            let (sort, block) = if is_inline(owner) {
                let start = at;
                while at < nodes.len() && is_inline(nodes[at]) {
                    at += 1;
                }
                (
                    Sort::Paragraph,
                    to_lines(self.paragraph(owner, &nodes[start..at])),
                )
            } else {
                at += 1;
                self.block(owner, context, column, quoted)
            };
            if block.is_empty() {
                continue;
            }
            match previous {
                None => paragraph_first = sort == Sort::Paragraph,
                Some(before) => {
                    match context {
                        Context::Item { tight: true } => {
                            if before == Sort::Paragraph && sort == Sort::Paragraph {
                                self.out.lose(
                                    owner,
                                    "two paragraphs in a row in a tight list item are written with a blank line between them, which makes the list loose",
                                );
                                lines.push(Line::blank());
                            }
                        }
                        _ => lines.push(Line::blank()),
                    }
                    if before == Sort::List && sort == Sort::List {
                        match context {
                            Context::Item { .. } => self.out.lose(
                                owner,
                                "two lists in a row in a list item read back as one list",
                            ),
                            _ => lines.push(Line::blank()),
                        }
                    }
                }
            }
            lines.extend(block);
            previous = Some(sort);
        }
        Blocks {
            lines,
            paragraph_first,
        }
    }

    /// Write one block that is not a run of inline nodes.
    fn block(
        &mut self,
        node: NodeRef<'v>,
        context: Context,
        column: usize,
        quoted: bool,
    ) -> (Sort, Vec<Line>) {
        match node.kind() {
            HEADING if context == Context::Top => (Sort::Other, to_lines(self.heading(node))),
            HEADING | PARAGRAPH => {
                if node.is(HEADING) {
                    self.out.lose(
                        node,
                        "a heading inside a list or quote cannot be written in Org; it is written as a paragraph",
                    );
                }
                let children = self.out.content_children(node);
                (Sort::Paragraph, to_lines(self.paragraph(node, &children)))
            }
            LIST => (Sort::List, self.list(node, column, quoted)),
            BLOCK_QUOTE => {
                let children = self.out.content_children(node);
                if quoted {
                    self.out.lose(
                        node,
                        "a quote inside a quote cannot be written in Org; its blocks are written in the outer quote",
                    );
                    let inner = self.blocks(&children, Context::Quote, column, true);
                    return (Sort::Other, inner.lines);
                }
                let inner = self.blocks(&children, Context::Quote, column, true);
                let mut lines = Vec::with_capacity(inner.lines.len() + 2);
                lines.push(Line::new("#+BEGIN_QUOTE"));
                lines.extend(inner.lines);
                lines.push(Line::new("#+END_QUOTE"));
                (Sort::Other, lines)
            }
            THEMATIC_BREAK => (Sort::Other, vec![Line::new("-----")]),
            KEYWORD => (Sort::Other, self.keyword(node, context)),
            CODE_BLOCK | HTML_BLOCK => (Sort::Other, to_lines(self.code_block(node, column))),
            _ => {
                let children = self.out.content_children(node);
                let inner = self.blocks(&children, context, column, quoted);
                let sort = if inner.paragraph_first && inner.lines.len() == 1 {
                    Sort::Paragraph
                } else {
                    Sort::Other
                };
                (sort, inner.lines)
            }
        }
    }

    /// Write a keyword line, `#+TITLE: value`. Org reads one only outside
    /// lists and quotes, and only `TITLE`, on one line: any other is lost.
    fn keyword(&mut self, node: NodeRef<'v>, context: Context) -> Vec<Line> {
        let key = node.str_attr("key").unwrap_or("");
        let value = node.str_attr("value").unwrap_or("");
        if context != Context::Top || key != "TITLE" {
            self.out.lose(
                node,
                format!("a #+{key} line can be written in Org only as a title outside lists and quotes; it is left out"),
            );
            return Vec::new();
        }
        let line = value.replace(['\n', '\r'], " ");
        let line = line.trim_matches([' ', '\t']);
        if line != value {
            self.out.lose(
                node,
                "a title is written on one line, without white space at either end",
            );
        }
        let mut text = String::from("#+TITLE:");
        if !line.is_empty() {
            text.push(' ');
            text.push_str(line);
        }
        vec![Line::new(text)]
    }

    /// Write a code block, or an HTML block as an example block. An HTML
    /// block is reported as lost as a kind, so nothing more is said of it.
    fn code_block(&mut self, node: NodeRef<'v>, column: usize) -> Vec<String> {
        let info = node.str_attr("info").unwrap_or("");
        let literal = node.own_literal().unwrap_or("");
        let (lines, indented) = code_lines(literal);
        if !node.is(HTML_BLOCK) {
            self.code_block_losses(node, (info, literal), (&lines, indented), column);
        }
        let mut out = Vec::with_capacity(lines.len() + 2);
        let close = if info.is_empty() {
            out.push("#+BEGIN_EXAMPLE".to_owned());
            "#+END_EXAMPLE"
        } else {
            out.push(format!("#+BEGIN_SRC {info}"));
            "#+END_SRC"
        };
        for line in lines {
            let indent = leading_ws(line);
            let after = &line[indent..];
            let rest = after.trim_start_matches(',');
            if rest.starts_with('*') || rest.starts_with("#+") {
                out.push(format!("{},{after}", &line[..indent]));
            } else {
                out.push(line.to_owned());
            }
        }
        out.push(close.to_owned());
        out
    }

    /// Report what of a code block, its info string and literal, written
    /// as `lines` at `column`, does not read back as written.
    fn code_block_losses(
        &mut self,
        node: NodeRef<'v>,
        (info, literal): (&str, &str),
        (lines, indented): (&[&str], bool),
        column: usize,
    ) {
        if info.contains(['\n', '\r', '\0']) || info.trim_matches([' ', '\t']) != info {
            self.out.lose(
                node,
                "a code block's info string with a line ending, NUL or surrounding spaces does not read back as written",
            );
        }
        if !literal.is_empty() && !literal.ends_with('\n') {
            self.out.lose(
                node,
                "a code block's text that does not end with a line ending reads back with one",
            );
        }
        if literal.contains(['\r', '\0']) {
            self.out.lose(
                node,
                "a code block's text with a carriage return or NUL does not read back as written",
            );
        }
        if indented {
            self.out.lose(
                node,
                "indentation common to every line of a code block is removed when Org reads it",
            );
        }
        if column > 0
            && !lines.is_empty()
            && lines
                .iter()
                .all(|line| line.bytes().all(|b| matches!(b, b' ' | b'\t')))
            && lines.iter().any(|line| !line.is_empty())
        {
            self.out.lose(
                node,
                "a code block of only spaces inside a list item reads back with the item's indentation",
            );
        }
    }

    fn list(&mut self, node: NodeRef<'v>, column: usize, quoted: bool) -> Vec<Line> {
        let ordered = node.bool_attr("ordered") == Some(true);
        let tight = node.bool_attr("tight") == Some(true);
        let marker = node.str_attr("marker");
        let items = self.out.content_children(node);
        if items.is_empty() {
            self.out
                .lose(node, "an empty list cannot be written in Org");
            return Vec::new();
        }
        // A `*` bullet at the start of a line is a heading; indented by one
        // column it is a bullet, so a `*` list at column 0 is written so.
        let mut shift = 0;
        let bullet = if ordered {
            match marker {
                None | Some(".") => '.',
                Some(")") => ')',
                Some(_) => {
                    self.out
                        .lose(node, "Org numbers items with `.` or `)` only");
                    '.'
                }
            }
        } else {
            match marker {
                None | Some("-") => '-',
                Some("+") => '+',
                Some("*") => {
                    if column == 0 {
                        shift = 1;
                    }
                    '*'
                }
                Some(_) => {
                    self.out
                        .lose(node, "Org writes bullets as `-`, `+` or `*` only");
                    '-'
                }
            }
        };
        let mut start = node.int_attr("start").unwrap_or(1);
        if ordered && !(0..=MAX_NUMBER).contains(&start) {
            self.out.lose(
                node,
                "Org counts lists from a number between 0 and 999999999 only",
            );
            start = 1;
        }
        let mut lines = Vec::new();
        for (index, item) in items.into_iter().enumerate() {
            let mut head = if ordered {
                let number = i64::try_from(index)
                    .ok()
                    .and_then(|index| start.checked_add(index))
                    .filter(|number| *number <= MAX_NUMBER)
                    .unwrap_or(MAX_NUMBER);
                format!("{number}{bullet}")
            } else {
                bullet.to_string()
            };
            let width = head.len() + 1;
            if ordered && index == 0 && start != 1 {
                let _ = write!(head, " [@{start}]");
            }
            let children = if item.is(ITEM) {
                self.out.content_children(item)
            } else {
                self.out
                    .lose(item, "a list holds something other than items");
                vec![item]
            };
            let content = self.blocks(
                &children,
                Context::Item { tight },
                column + shift + width,
                quoted,
            );
            if index > 0 && !tight {
                lines.push(Line::blank());
            }
            let mut rest = content.lines.into_iter();
            let mut first = Line::new(head);
            first.indent = shift;
            if content.paragraph_first
                && let Some(line) = rest.next()
                && !line.text.is_empty()
            {
                first.text.push(' ');
                first.text.push_str(&line.text);
            }
            lines.push(first);
            for mut line in rest {
                line.indent += shift + width;
                lines.push(line);
            }
        }
        lines
    }

    /// The tokens of inline `nodes`. `link` says whether they are a link's
    /// description; `heading` whether they are a heading's title, which
    /// has no line breaks. Notes for what cannot be written go to `lost`.
    fn inline(
        &mut self,
        nodes: &[NodeRef<'v>],
        link: bool,
        heading: bool,
        toks: &mut Vec<Tok>,
        lost: &mut Vec<(NodeRef<'v>, &'static str)>,
    ) {
        let text = |toks: &mut Vec<Tok>, text: &str| {
            toks.extend(text.chars().map(|c| Tok::Text { c, link }));
        };
        for &node in nodes {
            if let Some(literal) = node.literal() {
                text(toks, literal);
                continue;
            }
            match node.kind() {
                SOFT_BREAK | HARD_BREAK if heading => {
                    lost.push((node, "a line break in a heading is written as a space"));
                    text(toks, " ");
                }
                SOFT_BREAK => toks.push(Tok::Soft),
                HARD_BREAK => toks.push(Tok::Hard),
                CODE => {
                    let code = node.own_literal().unwrap_or("");
                    if !code_span(code, heading, toks) {
                        lost.push((
                            node,
                            "Org cannot write this code span: it is empty, starts or ends with whitespace, holds a carriage return or a line ending Org would not read in it, or holds both `~` and `=` where they would end it",
                        ));
                        text(toks, code);
                    }
                }
                EMPH | STRONG | STRIKE | UNDERLINE => {
                    let marker = match node.kind() {
                        EMPH => '/',
                        STRONG => '*',
                        STRIKE => '+',
                        _ => '_',
                    };
                    let children = self.out.content_children(node);
                    if children.is_empty() {
                        lost.push((node, "empty markup cannot be written in Org"));
                        continue;
                    }
                    toks.push(Tok::Open(marker));
                    self.inline(&children, link, heading, toks, lost);
                    toks.push(Tok::Close(marker));
                }
                LINK => {
                    let children = self.out.content_children(node);
                    let destination = node.str_attr("destination").unwrap_or("");
                    if link {
                        lost.push((node, "a link inside a link's text cannot be written in Org"));
                        self.inline(&children, link, heading, toks, lost);
                    } else if destination.is_empty() {
                        lost.push((node, "a link with no destination cannot be written in Org"));
                        self.inline(&children, link, heading, toks, lost);
                    } else {
                        let written = link_target(destination);
                        if let Some(note) = link_loss(destination, &written) {
                            lost.push((node, note));
                        }
                        let mut target = String::new();
                        escape_target(&written, &mut target);
                        toks.extend("[[".chars().map(Tok::Syntax));
                        toks.extend(target.chars().map(Tok::Syntax));
                        if children.is_empty() {
                            lost.push((
                                node,
                                "a link with no text reads back with its destination as its text",
                            ));
                            toks.extend("]]".chars().map(Tok::Syntax));
                        } else {
                            toks.push(Tok::Describe);
                            self.inline(&children, true, heading, toks, lost);
                            toks.push(Tok::Described);
                        }
                    }
                }
                IMAGE => text(toks, &alt_text(node)),
                HTML_INLINE | CITATION => text(toks, node.own_literal().unwrap_or("")),
                FOOTNOTE_REFERENCE => text(toks, &footnote_mark(node)),
                _ => {
                    let children = self.out.content_children(node);
                    self.inline(&children, link, heading, toks, lost);
                }
            }
        }
    }

    /// The events of inline graph nodes, as they should read back.
    fn events(&self, nodes: &[NodeRef<'_>], out: &mut Vec<Event>) {
        for &node in nodes {
            if let Some(text) = node.literal() {
                push_text(out, text);
                continue;
            }
            let children = || self.out.content_children(node);
            match node.kind() {
                SOFT_BREAK => out.push(Event::Soft),
                HARD_BREAK => out.push(Event::Hard),
                CODE => out.push(Event::Code(node.own_literal().unwrap_or("").to_owned())),
                EMPH | STRONG | STRIKE | UNDERLINE => {
                    let kind = match node.kind() {
                        EMPH => Kind::Emph,
                        STRONG => Kind::Strong,
                        STRIKE => Kind::Strike,
                        _ => Kind::Underline,
                    };
                    out.push(Event::Open(kind.name()));
                    self.events(&children(), out);
                    out.push(Event::Close);
                }
                LINK => {
                    let destination = node.str_attr("destination").unwrap_or("");
                    out.push(Event::Link(destination.to_owned()));
                    self.events(&children(), out);
                    out.push(Event::Close);
                }
                IMAGE => push_text(out, &alt_text(node)),
                HTML_INLINE | CITATION => push_text(out, node.own_literal().unwrap_or("")),
                FOOTNOTE_REFERENCE => push_text(out, &footnote_mark(node)),
                _ => self.events(&children(), out),
            }
        }
    }

    /// Whether inline `nodes`, written as `subject`, read back as they
    /// are; `readable` compares them without zero-width spaces, and reads
    /// a line ending in their text as a line break.
    fn reads_back(&self, nodes: &[NodeRef<'_>], subject: &Subject, readable: bool) -> bool {
        let mut expected = Vec::new();
        self.events(nodes, &mut expected);
        let (read, deep) = inline::parse(subject);
        let mut actual = Vec::new();
        read_events(&read, &mut actual);
        if readable {
            expected = without_spaces(expected);
            actual = without_spaces(actual);
        }
        expected == actual && deep.is_none()
    }

    /// Report what of inline `nodes`, written as `lines`, does not read
    /// back: the lost taken while writing, or else one note on `owner`.
    fn check(
        &mut self,
        owner: NodeRef<'v>,
        nodes: &[NodeRef<'v>],
        subject: &Subject,
        lost: Vec<(NodeRef<'v>, &'static str)>,
    ) {
        if self.reads_back(nodes, subject, false) {
            return;
        }
        if lost.is_empty() {
            self.out.lose(
                owner,
                "this text's markup reads back differently in Org, for instance markup inside a word",
            );
        }
        for (node, note) in lost {
            self.out.lose(node, note);
        }
    }

    /// Report the changes of text written to read naturally.
    fn changed(&mut self, owner: NodeRef<'v>, spaced: bool, broken: bool) {
        if spaced {
            self.out.change(owner, SPACED);
        }
        if broken {
            self.out.change(
                owner,
                "a line ending in the text is written as a line break",
            );
        }
    }

    /// Whether `subject`, written to read naturally, reads back as
    /// `like` says, but for zero-width spaces.
    fn reads_like(&self, nodes: &[NodeRef<'_>], subject: &Subject, like: Like<'_>) -> bool {
        match like {
            Like::Graph => self.reads_back(nodes, subject, true),
            Like::Exact {
                exact,
                lost,
                heading,
            } => {
                let Some(read) = read_without_spaces(subject) else {
                    return false;
                };
                read_without_spaces(exact).is_some_and(|exact| exact == read) || {
                    let mut written = Vec::new();
                    self.written_events(nodes, lost, false, heading, &mut written)
                        && without_spaces(written) == read
                }
            }
        }
    }

    /// The events of inline graph nodes as [`Writer::inline`] writes them
    /// when `lost` are the nodes it could not write: a code span as its
    /// text, empty markup as nothing, a link inside a link's text or with
    /// no destination as its text, and in a `heading` a line break as a
    /// space. `link` says whether they are a link's text. `false` if a lost node is written in a way that cannot be
    /// told without reading it back (a link whose destination or text
    /// reads back differently).
    fn written_events(
        &self,
        nodes: &[NodeRef<'_>],
        lost: &[NodeRef<'_>],
        link: bool,
        heading: bool,
        out: &mut Vec<Event>,
    ) -> bool {
        for &node in nodes {
            if let Some(text) = node.literal() {
                push_text(out, text);
                continue;
            }
            let is_lost = lost.contains(&node);
            let children = || self.out.content_children(node);
            match node.kind() {
                SOFT_BREAK | HARD_BREAK if heading => push_text(out, " "),
                SOFT_BREAK => out.push(Event::Soft),
                HARD_BREAK => out.push(Event::Hard),
                CODE if is_lost => push_text(out, node.own_literal().unwrap_or("")),
                CODE => out.push(Event::Code(node.own_literal().unwrap_or("").to_owned())),
                EMPH | STRONG | STRIKE | UNDERLINE if is_lost => {}
                EMPH | STRONG | STRIKE | UNDERLINE => {
                    let kind = match node.kind() {
                        EMPH => Kind::Emph,
                        STRONG => Kind::Strong,
                        STRIKE => Kind::Strike,
                        _ => Kind::Underline,
                    };
                    out.push(Event::Open(kind.name()));
                    if !self.written_events(&children(), lost, link, heading, out) {
                        return false;
                    }
                    out.push(Event::Close);
                }
                LINK if is_lost => {
                    let destination = node.str_attr("destination").unwrap_or("");
                    if !(link || destination.is_empty())
                        || !self.written_events(&children(), lost, link, heading, out)
                    {
                        return false;
                    }
                }
                LINK => {
                    let destination = node.str_attr("destination").unwrap_or("");
                    out.push(Event::Link(destination.to_owned()));
                    if !self.written_events(&children(), lost, true, heading, out) {
                        return false;
                    }
                    out.push(Event::Close);
                }
                IMAGE => push_text(out, &alt_text(node)),
                HTML_INLINE | CITATION => push_text(out, node.own_literal().unwrap_or("")),
                FOOTNOTE_REFERENCE => push_text(out, &footnote_mark(node)),
                _ => {
                    if !self.written_events(&children(), lost, link, heading, out) {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// A paragraph's tokens written to read naturally, if they read back
    /// as `like` says but for zero-width spaces.
    fn readable_paragraph(
        &mut self,
        owner: NodeRef<'v>,
        nodes: &[NodeRef<'v>],
        toks: &[Tok],
        like: Like<'_>,
    ) -> Option<Vec<String>> {
        let rendered = readable::render(toks, false);
        if rendered.lines.iter().any(String::is_empty) {
            return None;
        }
        let subject = Subject::new(rendered.lines.iter().map(|line| (0, line.as_str())));
        if !self.reads_like(nodes, &subject, like) {
            return None;
        }
        self.changed(owner, rendered.spaced, rendered.broken);
        Some(rendered.lines)
    }

    fn paragraph(&mut self, owner: NodeRef<'v>, nodes: &[NodeRef<'v>]) -> Vec<String> {
        let mut toks = Vec::new();
        let mut lost = Vec::new();
        self.inline(nodes, false, false, &mut toks, &mut lost);
        if self.readable
            && lost.is_empty()
            && let Some(lines) = self.readable_paragraph(owner, nodes, &toks, Like::Graph)
        {
            return lines;
        }
        let mut lines = render(&toks);
        if lines.iter().any(String::is_empty) {
            lost.push((
                owner,
                "a line with no text would end the paragraph in Org; it is left out",
            ));
            lines.retain(|line| !line.is_empty());
        }
        if lines.is_empty() {
            self.out
                .lose(owner, "an empty paragraph cannot be written in Org");
            return lines;
        }
        let subject = Subject::new(lines.iter().map(|line| (0, line.as_str())));
        let readable = if self.readable {
            let lost: Vec<NodeRef<'_>> = lost.iter().map(|&(node, _)| node).collect();
            let target = Like::Exact {
                exact: &subject,
                lost: &lost,
                heading: false,
            };
            self.readable_paragraph(owner, nodes, &toks, target)
        } else {
            None
        };
        self.check(owner, nodes, &subject, lost);
        readable.unwrap_or(lines)
    }

    /// A heading written to read naturally, if it reads back as `like`
    /// says but for zero-width spaces: a title that starts with a keyword
    /// (`TODO`, `DONE` or `COMMENT`) gets one before it, and one that ends
    /// like tags one after it. With [`Like::Exact`], the keyword and tags
    /// must read back as those of `exact`, the exact heading line.
    fn readable_heading(
        &mut self,
        node: NodeRef<'v>,
        children: &[NodeRef<'v>],
        toks: &[Tok],
        head: &Head<'_>,
        target: Like<'_>,
        exact: &str,
    ) -> Option<String> {
        let rendered = readable::render(toks, true);
        if rendered.lines.len() > 1 {
            return None;
        }
        let mut title = rendered.lines.concat();
        let mut spaced = rendered.spaced;
        let parts = split_heading(&format!(" {title}"));
        let comment = title
            .strip_prefix("COMMENT")
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t']));
        if parts.todo.is_some() || comment {
            title.insert(0, readable::ZWSP);
            spaced = true;
        }
        if !parts.tags.is_empty() && title.ends_with(':') {
            title.push(readable::ZWSP);
            spaced = true;
        }
        let line = head.line(&title);
        let stars = heading(&line).unwrap_or(0);
        let parts = split_heading(&line[stars..]);
        let (todo, tags) = match target {
            Like::Graph => (head.todo, head.tags.to_vec()),
            Like::Exact { .. } => {
                let parts = split_heading(&exact[heading(exact).unwrap_or(0)..]);
                (parts.todo, parts.tags)
            }
        };
        if parts.todo != todo || parts.tags != tags {
            return None;
        }
        let written = &line[stars + parts.title.start..stars + parts.title.end];
        if !self.reads_like(children, &Subject::new([(0, written)]), target) {
            return None;
        }
        self.changed(node, spaced, false);
        Some(line)
    }

    fn heading(&mut self, node: NodeRef<'v>) -> Vec<String> {
        let mut level = node.int_attr("level").unwrap_or(1);
        if !(1..=6).contains(&level) {
            self.out
                .lose(node, "Org headings are read at levels 1 to 6 only");
            level = level.clamp(1, 6);
        }
        let todo = match node.str_attr(TODO) {
            None | Some("") => None,
            Some(keyword @ ("TODO" | "DONE")) => Some(keyword),
            Some(_) => {
                self.out
                    .lose(node, "only TODO and DONE are read as heading keywords");
                None
            }
        };
        let mut tags = Vec::new();
        if let Some(value) = node.attr(TAGS) {
            let valid = match value {
                liminal_dialect::HirValue::List(values) => values.iter().all(|value| {
                    matches!(value, liminal_dialect::HirValue::String(tag)
                        if !tag.is_empty() && tag.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '@' | '#' | '%')))
                }),
                _ => false,
            };
            if valid && let liminal_dialect::HirValue::List(values) = value {
                for value in values {
                    if let liminal_dialect::HirValue::String(tag) = value {
                        tags.push(tag.clone());
                    }
                }
            } else {
                self.out.lose(
                    node,
                    "Org tags are words of letters, digits, `_`, `@`, `#` and `%`",
                );
            }
        }
        let children = self.out.content_children(node);
        let mut toks = Vec::new();
        let mut lost = Vec::new();
        self.inline(&children, false, true, &mut toks, &mut lost);
        let head = Head {
            level: usize::try_from(level).unwrap_or(1),
            todo,
            tags: &tags,
        };
        if self.readable
            && lost.is_empty()
            && let Some(line) =
                self.readable_heading(node, &children, &toks, &head, Like::Graph, "")
        {
            return vec![line];
        }
        let mut title = render(&toks).concat();
        // A title that starts like a keyword or ends like tags would be
        // read as one: escape the character that makes it so.
        let parts = split_heading(&format!(" {title}"));
        if parts.todo.is_some()
            && let Some(first) = title.chars().next()
        {
            let mut escaped = String::new();
            escape(first, &mut escaped);
            title.replace_range(..first.len_utf8(), &escaped);
        }
        if !parts.tags.is_empty() && title.ends_with(':') {
            title.pop();
            escape(':', &mut title);
        }
        let line = head.line(&title);
        let stars = heading(&line).unwrap_or(0);
        let parts = split_heading(&line[stars..]);
        if parts.todo != todo || parts.tags != tags {
            lost.push((
                node,
                "this heading's keyword or tags read back differently in Org",
            ));
        }
        let title = &line[stars + parts.title.start..stars + parts.title.end];
        let subject = Subject::new([(0, title)]);
        let readable = if self.readable {
            let lost: Vec<NodeRef<'_>> = lost.iter().map(|&(node, _)| node).collect();
            let target = Like::Exact {
                exact: &subject,
                lost: &lost,
                heading: true,
            };
            self.readable_heading(node, &children, &toks, &head, target, &line)
        } else {
            None
        };
        self.check(node, &children, &subject, lost);
        vec![readable.unwrap_or(line)]
    }
}
