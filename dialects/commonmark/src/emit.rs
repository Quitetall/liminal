//! The CommonMark emitter: writes a `prose@1` graph as CommonMark text.
//!
//! The text is written so that it reads back to the same HTML, not to
//! resemble any source it came from. Every ASCII punctuation character in
//! text is backslash-escaped, code blocks are always fenced, headings are
//! ATX unless they hold line breaks, and emphasis falls back to raw `<em>`
//! and `<strong>` tags where no delimiter would read back the same.
//!
//! Text that is lost on the way through the graph (reference definitions,
//! the choice between `*` and `_`, entities and escapes, and the like) is
//! not written back, because the graph never held it.

use liminal_dialect::emit::{Coverage, Covered, Emission, Emitter};
use liminal_dialect::view::NodeRef;
use liminal_prose::kinds::{
    BLOCK_QUOTE, CODE, CODE_BLOCK, EMPH, FRONT_MATTER, HARD_BREAK, HEADING, HTML_BLOCK,
    HTML_INLINE, IMAGE, ITEM, LINK, LIST, PARAGRAPH, SOFT_BREAK, STRIKE, STRONG, THEMATIC_BREAK,
    UNDERLINE,
};

use crate::blocks::{html_block_closes, html_block_opens};
use crate::footnote::FootnoteMap;
use crate::inlines::{self, RefMap, SourceMap};
use crate::scan::{escape_href, escape_html, is_punct, is_unicode_ws, normalize_uri};
use crate::{Flavor, Kind, Node};

/// The text kind of the pipeline.
const LITERAL: &str = "literal";

/// The largest number an ordered list item may start with (nine digits).
const MAX_START: u64 = 999_999_999;

/// Writes `prose@1` documents as `commonmark@0.31.2` text.
#[derive(Debug)]
pub struct CommonMarkEmitter;

/// The CommonMark emitter, as [`liminal_dialect::Dialect::emitter`] returns
/// it.
pub static EMITTER: CommonMarkEmitter = CommonMarkEmitter;

/// Writes `prose@1` documents as `gfm@0.29` text.
///
/// For now it writes what [`CommonMarkEmitter`] writes, which GFM reads
/// back the same in almost every case, and carries no more than it: GFM's
/// tables, task items, footnotes, front matter and tag filter are reported
/// lost. Track `emit` of `docs/build/gfm-plan.md` teaches it GFM.
#[derive(Debug)]
pub struct GfmEmitter;

/// The GFM emitter, as [`liminal_dialect::Dialect::emitter`] returns it.
pub static GFM_EMITTER: GfmEmitter = GfmEmitter;

const LINK_ATTRIBUTES: &[&str] = &["destination", "title"];

static COVERAGE: Coverage = Coverage {
    dialect: "commonmark@0.31.2",
    kinds: COVERED,
};

static GFM_COVERAGE: Coverage = Coverage {
    dialect: "gfm@0.29",
    kinds: COVERED,
};

/// What CommonMark text carries.
const COVERED: &[Covered] = &[
    Covered {
        kind: LITERAL,
        attributes: &[],
    },
    Covered {
        kind: HEADING,
        attributes: &["level"],
    },
    Covered {
        kind: PARAGRAPH,
        attributes: &[],
    },
    Covered {
        kind: LIST,
        attributes: &["ordered", "tight", "start", "marker"],
    },
    Covered {
        kind: ITEM,
        attributes: &[],
    },
    Covered {
        kind: BLOCK_QUOTE,
        attributes: &[],
    },
    Covered {
        kind: THEMATIC_BREAK,
        attributes: &[],
    },
    Covered {
        kind: CODE_BLOCK,
        attributes: &["info", "fenced"],
    },
    Covered {
        kind: HTML_BLOCK,
        attributes: &[],
    },
    Covered {
        kind: SOFT_BREAK,
        attributes: &[],
    },
    Covered {
        kind: HARD_BREAK,
        attributes: &[],
    },
    Covered {
        kind: CODE,
        attributes: &[],
    },
    Covered {
        kind: EMPH,
        attributes: &[],
    },
    Covered {
        kind: STRONG,
        attributes: &[],
    },
    Covered {
        kind: LINK,
        attributes: LINK_ATTRIBUTES,
    },
    Covered {
        kind: IMAGE,
        attributes: LINK_ATTRIBUTES,
    },
    Covered {
        kind: HTML_INLINE,
        attributes: &[],
    },
    // CommonMark has no strike-through or underline. They are written
    // as raw HTML, and the emitter reports each as lost in those words.
    Covered {
        kind: STRIKE,
        attributes: &[],
    },
    Covered {
        kind: UNDERLINE,
        attributes: &[],
    },
];

/// Write `document` as CommonMark. Front matter, which only GFM reads, is
/// left out; coverage reports it.
fn emit_commonmark(document: NodeRef<'_>, out: &mut Emission<'_>) {
    let mut children = out.content_children(document);
    children.retain(|node| !node.is(FRONT_MATTER));
    let lines = Writer { emission: out }.blocks(&children, false);
    for line in lines {
        out.text.push_str(&line);
        out.text.push('\n');
    }
}

impl Emitter for CommonMarkEmitter {
    fn coverage(&self) -> &'static Coverage {
        &COVERAGE
    }

    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>) {
        emit_commonmark(document, out);
    }
}

impl Emitter for GfmEmitter {
    fn coverage(&self) -> &'static Coverage {
        &GFM_COVERAGE
    }

    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>) {
        emit_commonmark(document, out);
    }
}

/// Whether nodes of `kind` sit inside a paragraph or heading.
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
        )
}

/// One side of an inline construct: a known character, or punctuation that
/// is not yet chosen but is never the delimiter being chosen next to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edge {
    Char(char),
    Punct,
}

impl Edge {
    fn is_ws(self) -> bool {
        matches!(self, Edge::Char(c) if is_unicode_ws(c))
    }

    fn is_punct(self) -> bool {
        match self {
            Edge::Char(c) => is_punct(c),
            Edge::Punct => true,
        }
    }
}

/// The start or end of a line.
const LINE: Edge = Edge::Char('\n');

/// Whether a delimiter run between `before` and `after` is left- and
/// right-flanking (spec §6.2).
fn flanking(before: Edge, after: Edge) -> (bool, bool) {
    let left = !after.is_ws() && (!after.is_punct() || before.is_ws() || before.is_punct());
    let right = !before.is_ws() && (!before.is_punct() || after.is_ws() || after.is_punct());
    (left, right)
}

/// A delimiter character for emphasis around `inner`, between `before` and
/// `after`, `*` before `_`, such that the opener can open and the closer can
/// close. Runs never touch another run of the same character. The first pass
/// also wants an opener that cannot close and a closer that cannot open; only
/// that pass is tried when `strict`.
fn delimiter(before: Edge, inner: &str, after: Edge, strict: bool) -> Option<char> {
    let first = Edge::Char(inner.chars().next()?);
    let last = Edge::Char(inner.chars().next_back()?);
    let passes: &[bool] = if strict { &[true] } else { &[true, false] };
    for &strict in passes {
        for c in ['*', '_'] {
            let same = Edge::Char(c);
            if [before, first, last, after].contains(&same) {
                continue;
            }
            let (open_left, open_right) = flanking(before, first);
            let (close_left, close_right) = flanking(last, after);
            let (can_open, can_close) = if c == '*' {
                (open_left, close_right)
            } else {
                (
                    open_left && (!open_right || before.is_punct()),
                    close_right && (!close_left || after.is_punct()),
                )
            };
            let unambiguous = !open_right && !close_left;
            if can_open && can_close && (unambiguous || !strict) {
                return Some(c);
            }
        }
    }
    None
}

/// How emphasis is written in one attempt at a paragraph or heading.
///
/// Each attempt writes a graph read back from an earlier attempt's text the
/// same way, so emitting twice gives the same text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Style {
    /// `*` where it reads back, else `_`, else raw tags.
    Stars,
    /// As `Stars`, but only delimiters that can do one thing (open or
    /// close); emphasis that would need others is written as raw tags.
    Strict,
    /// Raw `<em>` and `<strong>` tags throughout.
    Raw,
}

/// Where a run of inline nodes sits.
#[derive(Debug, Clone, Copy)]
struct Context {
    /// What comes before the first node.
    before: Edge,
    /// What comes after the last node.
    after: Edge,
    /// The run is a whole paragraph or heading, so it starts and ends lines.
    block: bool,
    /// Line breaks are written as spaces (an ATX heading).
    single_line: bool,
    /// The run is inside a link's text, where links cannot be written.
    in_link: bool,
    style: Style,
}

/// Escape `text` for CommonMark: ASCII punctuation is backslash-escaped,
/// spaces and tabs that would be trimmed at the start or end of a line are
/// written as character references, as are line endings, and NUL becomes
/// U+FFFD.
fn escape_text(text: &str, line_start: bool, line_end: bool, out: &mut String) {
    let lead = if line_start {
        text.len() - text.trim_start_matches(char::is_whitespace).len()
    } else {
        0
    };
    let trail = if line_end {
        text.trim_end_matches(char::is_whitespace).len()
    } else {
        text.len()
    };
    for (at, c) in text.char_indices() {
        match c {
            '\0' => out.push('\u{fffd}'),
            '\n' | '\r' => push_reference(c, out),
            c if c.is_ascii_punctuation() => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_whitespace() && (at < lead || at >= trail) => push_reference(c, out),
            c => out.push(c),
        }
    }
}

fn push_reference(c: char, out: &mut String) {
    use std::fmt::Write as _;
    let _ = write!(out, "&#{};", u32::from(c));
}

/// The text of an image's descendants, as HTML writes its `alt`: literals,
/// with a space for each line break.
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

/// Whether `line`, written as a block's first line, would be a thematic
/// break.
fn is_thematic(line: &str) -> bool {
    let mut marks = line.chars().filter(|c| !matches!(c, ' ' | '\t'));
    let Some(first) = marks.next() else {
        return false;
    };
    matches!(first, '-' | '*' | '_') && marks.clone().all(|c| c == first) && marks.count() >= 2
}

/// Whether a paragraph line that is not its first could start a block, so
/// it must be indented to read as a continuation. Text never can, because
/// its punctuation is escaped; raw HTML and delimiters might.
fn needs_indent(line: &str) -> bool {
    let bytes = line.as_bytes();
    match bytes.first() {
        Some(
            b' ' | b'\t' | b'#' | b'>' | b'`' | b'~' | b'<' | b'=' | b'-' | b'+' | b'*' | b'_',
        ) => true,
        Some(c) if c.is_ascii_digit() => {
            let digits = bytes.iter().take_while(|c| c.is_ascii_digit()).count();
            matches!(bytes.get(digits), Some(b'.' | b')'))
        }
        _ => false,
    }
}

/// The longest run of `c` in `text`.
fn longest_run(text: &str, c: char) -> usize {
    let mut longest = 0;
    let mut run = 0;
    for ch in text.chars() {
        if ch == c {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    longest
}

/// A graph's inline nodes as a syntax tree, so that the HTML they render to
/// can be compared with that of the text written for them.
fn tree(nodes: &[NodeRef<'_>], out: &mut Vec<Node>) {
    let leaf = |kind: Kind| Node {
        kind,
        span: 0..0,
        children: Vec::new(),
    };
    for &node in nodes {
        if let Some(text) = node.literal() {
            if let Some(Node {
                kind: Kind::Text(previous),
                ..
            }) = out.last_mut()
            {
                previous.push_str(text);
            } else {
                out.push(leaf(Kind::Text(text.to_owned())));
            }
            continue;
        }
        let children: Vec<NodeRef<'_>> = node.children().collect();
        let literal = || node.own_literal().unwrap_or("").to_owned();
        let link = |name: &str| node.str_attr(name).unwrap_or("").to_owned();
        let kind = match node.kind() {
            SOFT_BREAK => Kind::SoftBreak,
            HARD_BREAK => Kind::HardBreak,
            CODE => Kind::Code(literal()),
            HTML_INLINE => Kind::HtmlInline(literal()),
            EMPH => Kind::Emph,
            STRONG => Kind::Strong,
            LINK => Kind::Link {
                destination: link("destination"),
                title: link("title"),
            },
            IMAGE => Kind::Image {
                destination: link("destination"),
                title: link("title"),
            },
            STRIKE | UNDERLINE => {
                let tag = if node.is(STRIKE) { "del" } else { "u" };
                out.push(leaf(Kind::HtmlInline(format!("<{tag}>"))));
                tree(&children, out);
                out.push(leaf(Kind::HtmlInline(format!("</{tag}>"))));
                continue;
            }
            _ => {
                tree(&children, out);
                continue;
            }
        };
        let mut inner = Vec::new();
        if !matches!(kind, Kind::Code(_) | Kind::HtmlInline(_)) {
            tree(&children, &mut inner);
        }
        out.push(Node {
            kind,
            span: 0..0,
            children: inner,
        });
    }
}

/// The HTML of a paragraph holding `inlines`.
fn paragraph_html(inlines: Vec<Node>) -> String {
    let paragraph = Node {
        kind: Kind::Paragraph,
        span: 0..0,
        children: inlines,
    };
    crate::to_html(&Node {
        kind: Kind::Document,
        span: 0..0,
        children: vec![paragraph],
    })
}

/// Whether `written`, read back as a paragraph's text, renders as `nodes`
/// do. The block phase strips each line's leading spaces and tabs and the
/// ends of the whole text before the inline phase sees it.
fn reads_back(nodes: &[NodeRef<'_>], written: &str) -> bool {
    let mut expected = Vec::new();
    tree(nodes, &mut expected);
    let subject: Vec<&str> = written
        .split('\n')
        .map(|line| line.trim_start_matches([' ', '\t']))
        .collect();
    let subject = subject.join("\n");
    let subject = subject.trim_matches([' ', '\t', '\n', '\x0b', '\x0c', '\r']);
    let map = SourceMap {
        segs: &[(0, 0)],
        base: 0,
    };
    let cx = inlines::Context {
        refmap: &RefMap::new(),
        footnotes: &FootnoteMap::new(),
        flavor: Flavor::CommonMark,
    };
    let parsed = inlines::parse(subject, &map, &cx, &mut None);
    paragraph_html(expected) == paragraph_html(parsed)
}

struct Writer<'e, 'a> {
    emission: &'e mut Emission<'a>,
}

impl Writer<'_, '_> {
    /// Write a sequence of blocks as lines. Blocks are separated by a blank
    /// line unless `tight` (the blocks of an item in a tight list). Runs of
    /// inline nodes among them are written as paragraphs.
    ///
    /// A block whose first line is indented (raw HTML can be) must not be
    /// read as a continuation of a list just before it, so that list's items
    /// are indented further than the block.
    fn blocks(&mut self, nodes: &[NodeRef<'_>], tight: bool) -> Vec<String> {
        // Each block, or run of inline nodes, as a range of `nodes`.
        let mut groups: Vec<std::ops::Range<usize>> = Vec::new();
        let mut at = 0;
        while at < nodes.len() {
            let run = if is_inline(nodes[at]) {
                nodes[at..].iter().take_while(|n| is_inline(**n)).count()
            } else {
                1
            };
            groups.push(at..at + run);
            at += run;
        }
        let is_list = |group: &std::ops::Range<usize>| {
            group.len() == 1 && !is_inline(nodes[group.start]) && nodes[group.start].is(LIST)
        };
        let mut written: Vec<Option<Vec<String>>> = vec![None; groups.len()];
        let mut out: Vec<String> = Vec::new();
        let mut previous_list = None;
        let mut previous_open = false;
        let mut previous_paragraph = false;
        for index in 0..groups.len() {
            let group = groups[index].clone();
            let lines = if is_list(&group) {
                let indent = match groups.get(index + 1) {
                    Some(next) if !is_list(next) => {
                        let next_lines = self.group(nodes, next.clone(), tight);
                        let indent = next_lines.first().map_or(0, |line| {
                            line.chars()
                                .take_while(|c| matches!(c, ' ' | '\t'))
                                .map(|c| if c == '\t' { 4 } else { 1 })
                                .sum()
                        });
                        written[index + 1] = Some(next_lines);
                        indent
                    }
                    _ => 0,
                };
                let interrupts = tight && previous_paragraph;
                let (lines, list) =
                    self.list(nodes[group.start], previous_list, indent + 1, interrupts);
                previous_list = list;
                lines
            } else {
                previous_list = None;
                match written[index].take() {
                    Some(lines) => lines,
                    None => self.group(nodes, group.clone(), tight),
                }
            };
            if lines.is_empty() {
                continue;
            }
            if !out.is_empty() && !tight && !previous_open {
                out.push(String::new());
            }
            out.extend(lines);
            previous_open = group.len() == 1 && self.ends_open(nodes[group.start]);
            previous_paragraph = is_inline(nodes[group.start]) || nodes[group.start].is(PARAGRAPH);
        }
        out
    }

    /// Whether `node` ends inside an HTML block that only its container's
    /// end closes (kinds 1 to 5 without their end condition), in a list
    /// item, where it would take in the blank line written after it.
    fn ends_open(&self, node: NodeRef<'_>) -> bool {
        if node.is(LIST) || node.is(ITEM) {
            return self
                .emission
                .content_children(node)
                .last()
                .is_some_and(|last| self.ends_open(*last));
        }
        if !node.is(HTML_BLOCK) {
            return false;
        }
        let html = node.own_literal().unwrap_or("");
        let first = html.split('\n').next().unwrap_or("");
        let first = first.trim_start_matches(' ');
        if !first.starts_with('<') {
            return false;
        }
        (1..=5)
            .find(|&kind| html_block_opens(first, kind))
            .is_some_and(|kind| !html.split('\n').any(|line| html_block_closes(line, kind)))
    }

    /// Write one block, or one run of inline nodes as a paragraph, other
    /// than a list.
    fn group(
        &mut self,
        nodes: &[NodeRef<'_>],
        group: std::ops::Range<usize>,
        tight: bool,
    ) -> Vec<String> {
        let node = nodes[group.start];
        if is_inline(node) {
            return self.paragraph(node, &nodes[group]);
        }
        match node.kind() {
            PARAGRAPH => {
                let children = self.emission.content_children(node);
                self.paragraph(node, &children)
            }
            HEADING => self.heading(node),
            THEMATIC_BREAK => vec!["___".to_owned()],
            CODE_BLOCK => self.code_block(node),
            HTML_BLOCK => self.html_block(node),
            BLOCK_QUOTE => {
                let children = self.emission.content_children(node);
                let inner = self.blocks(&children, false);
                if inner.is_empty() {
                    vec![">".to_owned()]
                } else {
                    inner
                        .into_iter()
                        .map(|line| {
                            if line.is_empty() {
                                ">".to_owned()
                            } else {
                                format!("> {line}")
                            }
                        })
                        .collect()
                }
            }
            LIST => self.list(node, None, 0, false).0,
            _ => {
                let children = self.emission.content_children(node);
                self.blocks(&children, tight)
            }
        }
    }

    /// Write inline nodes as a paragraph.
    fn paragraph(&mut self, owner: NodeRef<'_>, nodes: &[NodeRef<'_>]) -> Vec<String> {
        let text = self.inline_text(owner, nodes, false);
        if text.is_empty() {
            // A paragraph with no text: a line holding only a form feed is
            // not blank, so it opens a paragraph, and the reader trims the
            // form feed away.
            return vec!["\u{c}".to_owned()];
        }
        Self::continuation_lines(&text)
    }

    /// Split a paragraph's inline text into lines, indenting continuation
    /// lines that could otherwise start a block.
    ///
    /// A first line that starts with raw HTML that would open an HTML block
    /// is put after an unused link reference definition, `[//]: #`, so that
    /// it is a paragraph continuation instead. Every link is written inline
    /// and every bracket in text is escaped, so the definition is never
    /// used.
    fn continuation_lines(text: &str) -> Vec<String> {
        let mut lines = Vec::new();
        if text.starts_with('<') {
            let first = text.split('\n').next().unwrap_or("");
            if (1..=7).any(|kind| html_block_opens(first, kind)) {
                lines.push("[//]: #".to_owned());
            }
        }
        let after_definition = !lines.is_empty();
        lines.extend(text.split('\n').enumerate().map(|(index, line)| {
            if (index > 0 || after_definition) && needs_indent(line) {
                format!("    {line}")
            } else {
                line.to_owned()
            }
        }));
        lines
    }

    fn heading(&mut self, node: NodeRef<'_>) -> Vec<String> {
        let level = node.int_attr("level").unwrap_or(1);
        let clamped = level.clamp(1, 6);
        if clamped != level {
            self.emission.lose(
                node,
                format!("heading level {level} is written as {clamped}"),
            );
        }
        let children = self.emission.content_children(node);
        let text = self.inline_text(node, &children, false);
        if !text.contains('\n') {
            let hashes = "#".repeat(usize::try_from(clamped).unwrap_or(1));
            return if text.is_empty() {
                vec![hashes]
            } else {
                vec![format!("{hashes} {text}")]
            };
        }
        if clamped <= 2 {
            let mut lines = Self::continuation_lines(&text);
            lines.push(if clamped == 1 { "===" } else { "---" }.to_owned());
            return lines;
        }
        self.emission.lose(
            node,
            "a line break in a heading of level 3 to 6 is written as a space",
        );
        let text = self.inline_text(node, &children, true);
        let hashes = "#".repeat(usize::try_from(clamped).unwrap_or(1));
        vec![format!("{hashes} {}", text.replace('\n', " "))]
    }

    fn code_block(&mut self, node: NodeRef<'_>) -> Vec<String> {
        let info = node.str_attr("info").unwrap_or("");
        let code = node.own_literal().unwrap_or("");
        let fence_char = if info.contains('`') { '~' } else { '`' };
        let fence = fence_char
            .to_string()
            .repeat((longest_run(code, fence_char) + 1).max(3));
        // Spaces at either end of the info string, which the reader would
        // trim, are written as character references, like text at a line's
        // ends.
        let mut opening = fence.clone();
        escape_text(info, true, true, &mut opening);
        let mut lines = vec![opening];
        if code.contains('\r') {
            self.emission
                .lose(node, "a carriage return in a code block ends a line");
        }
        if !code.is_empty() {
            let body = code.strip_suffix('\n').unwrap_or_else(|| {
                self.emission.lose(
                    node,
                    "a code block that does not end a line gains a line end",
                );
                code
            });
            lines.extend(body.split('\n').map(str::to_owned));
        }
        lines.push(fence);
        lines
    }

    fn html_block(&mut self, node: NodeRef<'_>) -> Vec<String> {
        let html = node.own_literal().unwrap_or("");
        if html.is_empty() {
            self.emission
                .lose(node, "an empty HTML block cannot be written");
            return Vec::new();
        }
        if html.trim_start_matches(' ').starts_with('\t') {
            // A tab's width depends on its column, which the containers
            // written before it need not keep.
            self.emission.lose(
                node,
                "an HTML block whose first line starts with a tab may read back as code",
            );
        }
        html.split('\n').map(str::to_owned).collect()
    }

    /// Write a list. `previous` is the kind and marker of a list written
    /// just before it, which this one must not continue. Item content is
    /// indented at least `width` columns where the marker allows. When the
    /// list `interrupts` a paragraph, an empty first item holds an unused
    /// reference definition, because an empty item cannot interrupt one.
    fn list(
        &mut self,
        node: NodeRef<'_>,
        previous: Option<(bool, char)>,
        width: usize,
        interrupts: bool,
    ) -> (Vec<String>, Option<(bool, char)>) {
        let ordered = node.bool_attr("ordered") == Some(true);
        let tight = node.bool_attr("tight") != Some(false);
        let stored = node
            .str_attr("marker")
            .and_then(|marker| marker.chars().next());
        let items = self.emission.content_children(node);
        let bodies: Vec<Vec<String>> = items
            .iter()
            .map(|item| {
                if item.is(ITEM) {
                    let children = self.emission.content_children(*item);
                    self.blocks(&children, tight)
                } else {
                    self.blocks(&[*item], tight)
                }
            })
            .collect();
        let starts_with_space = |body: &Vec<String>| {
            body.first()
                .is_some_and(|line| line.starts_with([' ', '\t']))
        };
        let marker = if ordered {
            let mut delimiter = stored.filter(|c| matches!(c, '.' | ')')).unwrap_or('.');
            if previous == Some((true, delimiter)) {
                delimiter = if delimiter == '.' { ')' } else { '.' };
            }
            delimiter
        } else {
            let candidates = [stored.unwrap_or('-'), '-', '*', '+'];
            candidates
                .into_iter()
                .filter(|c| matches!(c, '-' | '*' | '+'))
                .find(|&c| {
                    previous != Some((false, c))
                        && bodies.iter().all(|body| match body.first() {
                            Some(first) if !starts_with_space(body) => {
                                !is_thematic(&format!("{c}{first}"))
                            }
                            _ => true,
                        })
                })
                .unwrap_or('-')
        };
        let start = if ordered {
            let start = node.int_attr("start").unwrap_or(1);
            let clamped = u64::try_from(start).unwrap_or(0).min(MAX_START);
            if i64::try_from(clamped).ok() != Some(start) {
                self.emission.lose(
                    node,
                    format!("an ordered list starting at {start} starts at {clamped}"),
                );
            }
            clamped
        } else {
            0
        };
        let mut out = Vec::new();
        for (index, body) in bodies.into_iter().enumerate() {
            let label = if ordered {
                let number = start + u64::try_from(index).unwrap_or(MAX_START);
                let number = if number > MAX_START { start } else { number };
                format!("{number}{marker}")
            } else {
                marker.to_string()
            };
            if index > 0 && !tight && !self.ends_open(items[index - 1]) {
                out.push(String::new());
            }
            let mut lines = body.into_iter();
            // One to four spaces after the marker; an item whose first line
            // is indented starts on the next line, one column past it.
            let spaces = width.saturating_sub(label.len()).clamp(1, 4);
            let mut indent = " ".repeat(label.len() + spaces);
            match lines.as_slice().first() {
                None if index == 0 && interrupts => {
                    out.push(format!("{label} [//]: #"));
                    continue;
                }
                None => {
                    out.push(label);
                    continue;
                }
                Some(first) if first.starts_with([' ', '\t']) || first.is_empty() => {
                    out.push(label.clone());
                    indent = " ".repeat(label.len() + 1);
                }
                Some(_) => {
                    if let Some(first) = lines.next() {
                        out.push(format!("{label}{}{first}", " ".repeat(spaces)));
                    }
                }
            }
            for line in lines {
                if line.is_empty() {
                    out.push(line);
                } else {
                    out.push(format!("{indent}{line}"));
                }
            }
        }
        (out, Some((ordered, marker)))
    }

    /// Write the inline nodes of a paragraph or heading, trying each
    /// emphasis style until the text reads back to the same HTML.
    fn inline_text(
        &mut self,
        owner: NodeRef<'_>,
        nodes: &[NodeRef<'_>],
        single_line: bool,
    ) -> String {
        let mut last = String::new();
        for style in [Style::Stars, Style::Strict, Style::Raw] {
            let context = Context {
                before: LINE,
                after: LINE,
                block: true,
                single_line,
                in_link: false,
                style,
            };
            let mut text = String::new();
            self.inlines(nodes, context, &mut text);
            if single_line || reads_back(nodes, &text) {
                return text;
            }
            last = text;
        }
        self.emission.lose(
            owner,
            "this text may not read back as the same inline content",
        );
        last
    }

    /// What the node after `nodes[index]` starts with, or `after` at the end.
    fn next_edge(nodes: &[NodeRef<'_>], index: usize, context: Context) -> Edge {
        let Some(&next) = nodes.get(index + 1) else {
            return context.after;
        };
        if let Some(text) = next.literal() {
            if text.is_empty() {
                return Self::next_edge(nodes, index + 1, context);
            }
            let line_end = Self::ends_line(nodes, index + 1, context);
            let mut written = String::new();
            escape_text(text, false, line_end, &mut written);
            return written.chars().next().map_or(Edge::Punct, Edge::Char);
        }
        match next.kind() {
            SOFT_BREAK | HARD_BREAK if context.single_line => Edge::Char(' '),
            SOFT_BREAK => LINE,
            HARD_BREAK => Edge::Char('\\'),
            CODE => Edge::Char('`'),
            LINK => Edge::Char('['),
            IMAGE => Edge::Char('!'),
            HTML_INLINE => next
                .own_literal()
                .and_then(|html| html.chars().next())
                .map_or(Edge::Punct, Edge::Char),
            _ => Edge::Punct,
        }
    }

    /// Whether `nodes[index]` ends a line.
    fn ends_line(nodes: &[NodeRef<'_>], index: usize, context: Context) -> bool {
        if context.single_line {
            return index + 1 == nodes.len() && context.block;
        }
        match nodes.get(index + 1) {
            None => context.block,
            Some(next) => next.is(SOFT_BREAK),
        }
    }

    /// Whether `nodes[index]` starts a line.
    fn starts_line(nodes: &[NodeRef<'_>], index: usize, context: Context) -> bool {
        match index.checked_sub(1).map(|before| nodes[before]) {
            None => context.block,
            Some(_) if context.single_line => false,
            Some(before) => before.is(SOFT_BREAK) || before.is(HARD_BREAK),
        }
    }

    fn inlines(&mut self, nodes: &[NodeRef<'_>], context: Context, out: &mut String) {
        let start = out.len();
        for (index, &node) in nodes.iter().enumerate() {
            let before = out[start..]
                .chars()
                .next_back()
                .map_or(context.before, Edge::Char);
            if let Some(text) = node.literal() {
                let line_start = Self::starts_line(nodes, index, context);
                let line_end = Self::ends_line(nodes, index, context);
                escape_text(text, line_start, line_end, out);
                // Before a line break, the reader trims the spaces of the
                // last text, character references included; one more space
                // is written for it to trim.
                if line_end
                    && text.ends_with(' ')
                    && !context.single_line
                    && nodes.get(index + 1).is_some_and(|next| next.is(SOFT_BREAK))
                {
                    out.push_str("&#32;");
                }
                continue;
            }
            match node.kind() {
                SOFT_BREAK if context.single_line => out.push(' '),
                SOFT_BREAK => {
                    // A line holding nothing else would be blank and end
                    // the paragraph; a space reference keeps it, and the
                    // reader trims it before the break.
                    if Self::starts_line(nodes, index, context) {
                        out.push_str("&#32;");
                    }
                    out.push('\n');
                }
                HARD_BREAK => {
                    if context.single_line {
                        out.push(' ');
                    } else if index + 1 == nodes.len() && context.block {
                        self.emission
                            .lose(node, "a line break at the end of a paragraph is dropped");
                    } else {
                        out.push_str("\\\n");
                    }
                }
                CODE => Self::code_span(node.own_literal().unwrap_or(""), before, out),
                HTML_INLINE => out.push_str(node.own_literal().unwrap_or("")),
                EMPH | STRONG | STRIKE | UNDERLINE => {
                    let after = Self::next_edge(nodes, index, context);
                    self.emphasis(node, before, after, context, out);
                }
                LINK => self.link(node, context, out),
                IMAGE => {
                    self.lose_marks_in_alt(node);
                    out.push_str("![");
                    escape_text(&alt_text(node), false, false, out);
                    out.push(']');
                    self.destination(node, out);
                }
                _ => {
                    if !is_inline(node) && node.kind() != ITEM {
                        self.emission
                            .lose(node, "a block inside a paragraph is written as its text");
                    }
                    let children = self.emission.content_children(node);
                    let inner = Context {
                        before,
                        after: Self::next_edge(nodes, index, context),
                        block: false,
                        ..context
                    };
                    self.inlines(&children, inner, out);
                }
            }
        }
    }

    /// Report the strike-through and underline in an image's description,
    /// which is written as plain text, as lost.
    fn lose_marks_in_alt(&mut self, image: NodeRef<'_>) {
        let mut stack: Vec<NodeRef<'_>> = image.children().collect();
        while let Some(node) = stack.pop() {
            if node.is(STRIKE) || node.is(UNDERLINE) {
                self.emission
                    .lose(node, "written as plain text in an image's description");
            }
            stack.extend(node.children());
        }
    }

    /// Write a link inline. A link in a link's text (an autolink can be)
    /// would end the outer one, so it is written as raw tags.
    fn link(&mut self, node: NodeRef<'_>, context: Context, out: &mut String) {
        let children = self.emission.content_children(node);
        if context.in_link {
            let destination = node.str_attr("destination").unwrap_or("");
            out.push_str("<a href=\"");
            escape_href(destination, out);
            let title = node.str_attr("title").unwrap_or("");
            if !title.is_empty() {
                out.push_str("\" title=\"");
                escape_html(title, out);
            }
            out.push_str("\">");
            let inner = Context {
                before: Edge::Char('>'),
                after: Edge::Char('<'),
                block: false,
                ..context
            };
            self.inlines(&children, inner, out);
            out.push_str("</a>");
            return;
        }
        out.push('[');
        let inner = Context {
            before: Edge::Char('['),
            after: Edge::Char(']'),
            block: false,
            in_link: true,
            ..context
        };
        self.inlines(&children, inner, out);
        out.push(']');
        self.destination(node, out);
    }

    /// Write emphasis with delimiters if they read back, else as raw tags.
    fn emphasis(
        &mut self,
        node: NodeRef<'_>,
        before: Edge,
        after: Edge,
        context: Context,
        out: &mut String,
    ) {
        let (run, open, close) = match node.kind() {
            EMPH => (1, "<em>", "</em>"),
            STRONG => (2, "<strong>", "</strong>"),
            STRIKE => (0, "<del>", "</del>"),
            _ => (0, "<u>", "</u>"),
        };
        if run == 0 {
            self.emission.lose(
                node,
                format!("written as raw HTML {open}…{close}, which reads back as html-inline"),
            );
        }
        let children = self.emission.content_children(node);
        let inner_context = Context {
            before: Edge::Punct,
            after: Edge::Punct,
            block: false,
            ..context
        };
        let mut inner = String::new();
        self.inlines(&children, inner_context, &mut inner);
        let chosen = match context.style {
            _ if run == 0 => None,
            Style::Stars => delimiter(before, &inner, after, false),
            Style::Strict => delimiter(before, &inner, after, true),
            Style::Raw => None,
        };
        if let Some(c) = chosen {
            let delimiters = c.to_string().repeat(run);
            out.push_str(&delimiters);
            out.push_str(&inner);
            out.push_str(&delimiters);
        } else {
            out.push_str(open);
            out.push_str(&inner);
            out.push_str(close);
        }
    }

    /// Write a code span. A span right after another span's closing
    /// backtick would merge with it, and an empty span or one with a line
    /// ending cannot be written as one, so those are written as raw
    /// `<code>` tags around escaped text.
    fn code_span(code: &str, before: Edge, out: &mut String) {
        if code.is_empty() || code.contains(['\n', '\r']) || before == Edge::Char('`') {
            out.push_str("<code>");
            escape_text(code, false, false, out);
            out.push_str("</code>");
            return;
        }
        let fence = "`".repeat(longest_run(code, '`') + 1);
        let all_spaces = code.bytes().all(|b| b == b' ');
        let pad = code.starts_with('`')
            || code.ends_with('`')
            || (code.starts_with(' ') && code.ends_with(' ') && !all_spaces);
        out.push_str(&fence);
        if pad {
            out.push(' ');
        }
        out.push_str(code);
        if pad {
            out.push(' ');
        }
        out.push_str(&fence);
    }

    /// Write `(<destination> "title")` for a link or image.
    fn destination(&mut self, node: NodeRef<'_>, out: &mut String) {
        let destination = node.str_attr("destination").unwrap_or("");
        let normalized = normalize_uri(destination);
        if normalized != destination {
            self.emission
                .lose(node, "the link destination is written percent-encoded");
        }
        out.push_str("(<");
        for c in normalized.chars() {
            if c.is_ascii_punctuation() {
                out.push('\\');
            }
            out.push(c);
        }
        out.push('>');
        let title = node.str_attr("title").unwrap_or("");
        if !title.is_empty() {
            out.push_str(" \"");
            for c in title.chars() {
                match c {
                    '\n' | '\r' => push_reference(c, out),
                    '\0' => out.push('\u{fffd}'),
                    c if c.is_ascii_punctuation() => {
                        out.push('\\');
                        out.push(c);
                    }
                    c => out.push(c),
                }
            }
            out.push('"');
        }
        out.push(')');
    }
}
