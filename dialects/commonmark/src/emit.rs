//! The CommonMark and GFM emitters: write a `prose@1` graph as
//! `commonmark@0.31.2` or `gfm@0.29` text.
//!
//! The text is written so that it reads back to the same HTML, not to
//! resemble any source it came from. Text is backslash-escaped only where
//! a character could open or close something there (see the `escape`
//! module for the rules), and each paragraph, heading and cell written so
//! is read back; if it reads differently, every ASCII punctuation
//! character in its text is escaped instead. A link is written inline,
//! with its destination bare where that reads back, or as its URL or an
//! autolink where its text is its destination. Code blocks are always
//! fenced, headings are ATX unless they hold line breaks, and emphasis
//! falls back to raw `<em>` and `<strong>` tags where no delimiter would
//! read back the same.
//!
//! Text that is lost on the way through the graph (reference definitions,
//! the choice between `*` and `_`, entities and escapes, and the like) is
//! not written back, because the graph never held it.
//!
//! GFM text also carries GFM's kinds. Front matter comes first. A table is
//! written with a pipe at each end of every row and a delimiter row after
//! the header; a `|` in a cell is written `\|`. A task item has `[ ]` or
//! `[x]` after its marker, strike-through is `~~`, a footnote reference is
//! `[^label]`, and the footnote definitions come at the end, where the
//! graph has them. Each paragraph, heading and table cell is read back as
//! GFM. One escaped character keeps text from reading as a `www.` or URL
//! autolink, but GFM finds email addresses in text whatever is escaped, so
//! such text is reported. So is raw HTML that GFM's tag filter would
//! change, and footnotes that would read back with other numbers.
//!
//! The superset's emitter, `gfmx@1`, writes as the GFM emitter does, and
//! also writes what an author wrote about a node, its `id`, `class` and
//! `attr.KEY`, as one spec, `{#id .class key="value"}`: after a heading's
//! text, in a code block's opening fence, after a code span, link, image
//! or bracketed span, and on a line of its own before a table, an alert,
//! or a heading that has no text or is written over two lines. A div is
//! a fenced div, `::: {…}`, whose fence is longer than any run of colons
//! inside it; a span is `[…]{…}`, underline `[…]{.underline}`; math is
//! `$…$` or `$$…$$`; an alert is `> [!NOTE]` and its blocks; a definition
//! list is each term's paragraph followed by its definitions, `: …`. Each
//! paragraph, heading and cell is read back as `gfmx@1`. A div or span
//! with no attributes is written with `{class=""}`, which reads back as
//! none. TeX that would not read back between dollars as the math it
//! renders to is written as raw HTML and reported.
//!
//! GFM and CommonMark have none of the superset's kinds. Their emitters
//! write a div as raw `<div>` and `</div>` around its blocks, a span as
//! raw `<span>` and `</span>`, an alert as GitHub writes it, `> [!NOTE]`
//! starting a block quote, math as GitHub's `` $`…`$ ``, or a fenced
//! `math` code block for display math alone in a paragraph, and a
//! definition list as the raw HTML it renders to, and report each in
//! those words. Coverage reports the author's attributes lost.
//!
//! CommonMark has none of GFM's kinds. Its emitter writes a table, the
//! footnotes and each footnote reference as the raw HTML the prose backend
//! renders, and a task item's box as a raw `<input>` tag, and reports each
//! as lost in those words, as it does strike-through. Raw HTML that GFM's
//! tag filter disables is never written live: an HTML block keeps the
//! filter's `&lt;`, or is written as text, and inline HTML is written as
//! text.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};

use liminal_dialect::emit::{Coverage, Covered, Emission, Emitter};
use liminal_dialect::view::NodeRef;
use liminal_dialect::{HirValue, author};
use liminal_prose::kinds::{
    ALERT, BLOCK_QUOTE, CODE, CODE_BLOCK, DEFINITION, DEFINITION_ITEM, DEFINITION_LIST, DIV, EMPH,
    FOOTNOTE_DEFINITION, FOOTNOTE_REFERENCE, FOOTNOTES, FRONT_MATTER, HARD_BREAK, HEADING,
    HTML_BLOCK, HTML_INLINE, IMAGE, ITEM, LINK, LIST, MATH, PARAGRAPH, SOFT_BREAK, SPAN, STRIKE,
    STRONG, TABLE, TABLE_CELL, TABLE_ROW, TERM, THEMATIC_BREAK, UNDERLINE,
};
use liminal_prose::{tagfilter_block, tagfilter_inline};

use crate::attrs::{Attributes, Scanner};
use crate::blocks::{html_block_closes, html_block_opens};
use crate::footnote::{FootnoteMap, footnote_key};
use crate::inlines::{self, RefMap, SourceMap};
use crate::math::MathScanner;
use crate::scan::{escape_href, escape_html, is_punct, is_unicode_ws, normalize_uri};
use crate::{AlertKind, Flavor, Kind, Node};

mod escape;

use escape::{Around, Line};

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

/// Writes `prose@1` documents as `gfm@0.29` text: CommonMark, with GFM's
/// tables, task items, strike-through, footnotes and front matter.
#[derive(Debug)]
pub struct GfmEmitter;

/// The GFM emitter, as [`liminal_dialect::Dialect::emitter`] returns it.
pub static GFM_EMITTER: GfmEmitter = GfmEmitter;

/// Writes `prose@1` documents as `gfmx@1` text, the Markdown superset:
/// GFM, with the author's attributes, fenced divs, bracketed spans,
/// definition lists, math and alerts.
#[derive(Debug)]
pub struct GfmxEmitter;

/// The superset's emitter, as [`liminal_dialect::Dialect::emitter`]
/// returns it.
pub static GFMX_EMITTER: GfmxEmitter = GfmxEmitter;

const LINK_ATTRIBUTES: &[&str] = &["destination", "title"];

static COVERAGE: Coverage = Coverage {
    dialect: "commonmark@0.31.2",
    kinds: COVERED,
};

static GFM_COVERAGE: Coverage = Coverage {
    dialect: "gfm@0.29",
    kinds: GFM_COVERED,
};

static GFMX_COVERAGE: Coverage = Coverage {
    dialect: "gfmx@1",
    kinds: GFMX_COVERED,
};

/// The attributes an author writes, `{#id .class key=value}`: `id`,
/// `class` and every `attr.KEY`.
const AUTHOR: &[&str] = &[author::ID, author::CLASS, "attr.*"];

const fn covered(kind: &'static str, attributes: &'static [&'static str]) -> Covered {
    Covered { kind, attributes }
}

/// What GFM text carries. Front matter is last, so that [`COVERED`] can
/// leave it out.
const GFM_COVERED: &[Covered] = &[
    covered(LITERAL, &[]),
    covered(HEADING, &["level"]),
    covered(PARAGRAPH, &[]),
    covered(LIST, &["ordered", "tight", "start", "marker"]),
    covered(ITEM, &["task"]),
    covered(BLOCK_QUOTE, &[]),
    covered(THEMATIC_BREAK, &[]),
    covered(CODE_BLOCK, &["info", "fenced"]),
    covered(HTML_BLOCK, &["tagfilter"]),
    covered(SOFT_BREAK, &[]),
    covered(HARD_BREAK, &[]),
    covered(CODE, &[]),
    covered(EMPH, &[]),
    covered(STRONG, &[]),
    covered(LINK, LINK_ATTRIBUTES),
    covered(IMAGE, LINK_ATTRIBUTES),
    covered(HTML_INLINE, &["tagfilter"]),
    covered(STRIKE, &[]),
    // Neither dialect has underline, and CommonMark has none of the kinds
    // after it. The emitters write them as raw HTML and report each as
    // lost in those words; CommonMark does so for strike-through, a task
    // item's box and GFM's tag filter too.
    covered(UNDERLINE, &[]),
    covered(TABLE, &["align"]),
    covered(TABLE_ROW, &["header"]),
    covered(TABLE_CELL, &[]),
    covered(FOOTNOTE_REFERENCE, &["label", "number", "occurrence"]),
    covered(FOOTNOTE_DEFINITION, &["label", "number", "references"]),
    covered(FOOTNOTES, &[]),
    // The superset's kinds, which both write as raw HTML or as GitHub
    // writes them, and report as lost in those words.
    covered(DIV, &[]),
    covered(SPAN, &[]),
    covered(MATH, &["display"]),
    covered(ALERT, &["type"]),
    covered(DEFINITION_LIST, &[]),
    covered(DEFINITION_ITEM, &["tight"]),
    covered(TERM, &[]),
    covered(DEFINITION, &[]),
    covered(FRONT_MATTER, &["format"]),
];

/// What `gfmx@1` text carries: GFM's kinds, the superset's, and the
/// author's attributes on the kinds that take them.
const GFMX_COVERED: &[Covered] = &[
    covered(LITERAL, &[]),
    covered(HEADING, &["level", author::ID, author::CLASS, "attr.*"]),
    covered(PARAGRAPH, &[]),
    covered(LIST, &["ordered", "tight", "start", "marker"]),
    covered(ITEM, &["task"]),
    covered(BLOCK_QUOTE, &[]),
    covered(THEMATIC_BREAK, &[]),
    covered(
        CODE_BLOCK,
        &["info", "fenced", author::ID, author::CLASS, "attr.*"],
    ),
    covered(HTML_BLOCK, &["tagfilter"]),
    covered(SOFT_BREAK, &[]),
    covered(HARD_BREAK, &[]),
    covered(CODE, AUTHOR),
    covered(EMPH, &[]),
    covered(STRONG, &[]),
    covered(
        LINK,
        &["destination", "title", author::ID, author::CLASS, "attr.*"],
    ),
    covered(
        IMAGE,
        &["destination", "title", author::ID, author::CLASS, "attr.*"],
    ),
    covered(HTML_INLINE, &["tagfilter"]),
    covered(STRIKE, &[]),
    covered(UNDERLINE, &[]),
    covered(TABLE, &["align", author::ID, author::CLASS, "attr.*"]),
    covered(TABLE_ROW, &["header"]),
    covered(TABLE_CELL, &[]),
    covered(FOOTNOTE_REFERENCE, &["label", "number", "occurrence"]),
    covered(FOOTNOTE_DEFINITION, &["label", "number", "references"]),
    covered(FOOTNOTES, &[]),
    covered(DIV, AUTHOR),
    covered(SPAN, AUTHOR),
    covered(MATH, &["display"]),
    covered(ALERT, &["type", author::ID, author::CLASS, "attr.*"]),
    covered(DEFINITION_LIST, &[]),
    covered(DEFINITION_ITEM, &["tight"]),
    covered(TERM, &[]),
    covered(DEFINITION, &[]),
    covered(FRONT_MATTER, &["format"]),
];

/// What CommonMark text carries: as GFM, less front matter, which it
/// leaves out.
const COVERED: &[Covered] = match GFM_COVERED.split_last() {
    Some((_, rest)) => rest,
    None => &[],
};

/// A task item's box as cmark-gfm renders it, for CommonMark.
const UNCHECKED_BOX: &str = "<input type=\"checkbox\" disabled=\"\" />";
const CHECKED_BOX: &str = "<input type=\"checkbox\" checked=\"\" disabled=\"\" />";

const TAG_FILTER_NOTE: &str =
    "GFM's tag filter disables a tag in this HTML, so it reads back shown as text";

const EMAIL_NOTE: &str = "GFM reads an email address in this text as a link, \
                          whatever is escaped, so it reads back as one";

const LABEL_NOTE: &str = "GFM cannot write this footnote label: it must not be empty, \
                          hold spaces, controls or brackets, or end with `\\`";

/// Write `document` as CommonMark or GFM. CommonMark leaves front matter
/// out; coverage reports it. GFM writes the first front matter first.
fn emit_markdown(document: NodeRef<'_>, out: &mut Emission<'_>, flavor: Flavor) {
    let mut children = out.content_children(document);
    let mut writer = Writer {
        emission: &mut *out,
        flavor,
        task_box: None,
        task_line: false,
    };
    let mut lines = Vec::new();
    if flavor.gfm() {
        let mut front = children.iter().filter(|node| node.is(FRONT_MATTER));
        if let Some(first) = front.next() {
            lines = writer.front_matter(*first);
        }
        for extra in front {
            writer.emission.lose(
                *extra,
                "GFM reads front matter only at the start of the text; only the first is written",
            );
        }
    }
    children.retain(|node| !node.is(FRONT_MATTER));
    // GFM numbers footnotes by their references and renders them at the
    // end wherever they are defined. So the definitions, written at the
    // end, can go before an HTML block that has no end and would read
    // them in.
    if flavor.gfm()
        && let [.., html, footnotes] = children.as_mut_slice()
        && footnotes.is(FOOTNOTES)
        && html.is(HTML_BLOCK)
        && writer.ends_open(*html)
    {
        std::mem::swap(html, footnotes);
    }
    let body = writer.blocks(&children, false);
    if flavor.gfm() {
        writer.check_footnotes(&children);
    }
    if !lines.is_empty() && !body.is_empty() {
        lines.push(String::new());
    }
    lines.extend(body);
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
        emit_markdown(document, out, Flavor::CommonMark);
    }
}

impl Emitter for GfmEmitter {
    fn coverage(&self) -> &'static Coverage {
        &GFM_COVERAGE
    }

    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>) {
        emit_markdown(document, out, Flavor::Gfm);
    }
}

impl Emitter for GfmxEmitter {
    fn coverage(&self) -> &'static Coverage {
        &GFMX_COVERAGE
    }

    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>) {
        emit_markdown(document, out, Flavor::Gfmx);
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
                | FOOTNOTE_REFERENCE
                | SPAN
                | MATH
        )
}

/// Whether `node` starts with a paragraph: it is inline, or a paragraph.
fn is_paragraph(node: NodeRef<'_>) -> bool {
    is_inline(node) || node.is(PARAGRAPH)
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

/// A delimiter character from `chars` for emphasis or strike-through
/// around `inner`, between `before` and `after`, in that order of
/// preference, such that the opener can open and the closer can close.
/// `_` has its own rule; `*` and GFM's `~` open when left-flanking and
/// close when right-flanking. Runs never touch another run of the same
/// character. The first pass also wants an opener that cannot close and a
/// closer that cannot open; only that pass is tried when `strict`.
fn delimiter(chars: &[char], before: Edge, inner: &str, after: Edge, strict: bool) -> Option<char> {
    let first = Edge::Char(inner.chars().next()?);
    let last = Edge::Char(inner.chars().next_back()?);
    let passes: &[bool] = if strict { &[true] } else { &[true, false] };
    for &strict in passes {
        for &c in chars {
            let same = Edge::Char(c);
            if [before, first, last, after].contains(&same) {
                continue;
            }
            let (open_left, open_right) = flanking(before, first);
            let (close_left, close_right) = flanking(last, after);
            let (can_open, can_close) = if c == '_' {
                (
                    open_left && (!open_right || before.is_punct()),
                    close_right && (!close_left || after.is_punct()),
                )
            } else {
                (open_left, close_right)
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
    /// Raw `<em>` and `<strong>` tags throughout. GFM's strike-through
    /// keeps `~~` where it can do one thing.
    Raw,
}

/// Where a run of inline nodes sits.
#[allow(clippy::struct_excessive_bools)] // Each is one independent fact about the place.
#[derive(Debug, Clone, Copy)]
struct Context {
    /// What comes before the first node.
    before: Edge,
    /// What comes after the last node.
    after: Edge,
    /// The run is a whole paragraph or heading, so it starts and ends lines.
    block: bool,
    /// Line breaks are written as spaces (an ATX heading, a table cell).
    single_line: bool,
    /// The run is inside a link's text, where links cannot be written.
    in_link: bool,
    /// The run is inside brackets, a link's text or a bracketed span,
    /// where a bracket in text would end them.
    bracketed: bool,
    /// A line the run starts could start a block: the run is a
    /// paragraph's or a setext heading's, not an ATX heading's or a table
    /// cell's.
    opens: bool,
    /// The run is the first paragraph of an unchecked GFM task item.
    task_line: bool,
    /// How many tildes GFM strike-through in the run is written with: 2,
    /// or 1 inside strike-through written with 2 (and 2 again inside
    /// that), since a closer matches the nearest opener of its own length.
    tildes: usize,
    style: Style,
    escapes: Escapes,
}

/// How text is escaped in one attempt at a paragraph, heading or cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Escapes {
    /// Only what must be, where it stands (see [`escape`]). A link whose
    /// text is its destination is written as an autolink.
    Minimal,
    /// Every ASCII punctuation character, and every link inline: the
    /// fallback for text the minimal escapes would not read back.
    Full,
}

/// What a run of inline nodes is written as, for the checks on its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Block {
    /// A paragraph, or a setext heading's text: its lines must not start
    /// other blocks, and it is read back as a block too.
    Paragraph,
    /// An ATX heading's text, on one line.
    Heading,
    /// A table cell's text.
    Cell,
}

/// How a link is written.
#[derive(Debug, Clone, PartialEq, Eq)]
enum LinkForm {
    /// As its text, a URL or an email address GFM makes a link of.
    Bare(String),
    /// As an autolink, `<…>`.
    Angle,
    /// Inline, `[text](destination "title")`.
    Inline,
    /// As raw HTML `<a>`, inside another link's text.
    Raw,
}

/// How text written for a paragraph reads back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadBack {
    /// As the same inline content.
    Same,
    /// The same but for email addresses GFM makes links of.
    Emails,
    /// Otherwise.
    Different,
}

/// Escape `text` fully, for [`Escapes::Full`]: every ASCII punctuation
/// character is backslash-escaped, spaces and tabs that would be trimmed
/// at the start or end of a line are written as character references, as
/// are line endings, and NUL becomes U+FFFD.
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

/// Escape a code block's info string, which the reader unescapes and
/// decodes: `\\` before ASCII punctuation or at the end, `&` that starts a
/// character reference, and in `gfmx@1` `{`, which could start
/// attributes. Spaces and tabs at either end, which the reader would trim,
/// and line endings are written as character references; NUL becomes
/// U+FFFD. A backtick fence's info string holds no backtick.
fn escape_info(info: &str, flavor: Flavor, out: &mut String) {
    let lead = info.len() - info.trim_start_matches(char::is_whitespace).len();
    let trail = info.trim_end_matches(char::is_whitespace).len();
    let reference = |at: usize, c: char| {
        matches!(c, '\n' | '\r') || (c.is_whitespace() && (at < lead || at >= trail))
    };
    for (at, c) in info.char_indices() {
        let next = info[at + c.len_utf8()..].chars().next();
        match c {
            '\0' => out.push('\u{fffd}'),
            c if reference(at, c) => push_reference(c, out),
            // Before punctuation, or a reference's `&`.
            '\\' if next.is_none_or(|d| d.is_ascii_punctuation() || reference(at + 1, d)) => {
                out.push_str("\\\\");
            }
            '&' if crate::scan::decode_entity(&info[at..]).is_some() => out.push_str("\\&"),
            '{' if flavor.ext() => out.push_str("\\{"),
            c => out.push(c),
        }
    }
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
/// it must be indented to read as a continuation. Text is escaped where
/// its line would start one; raw HTML and delimiters might. A line that
/// starts with a space or a tab, or one that read after a line of text
/// starts a block, does; so do, in GFM, a table's delimiter row, which
/// would make the line before it a header, and a line starting with `[^`,
/// which may be a footnote definition (one nothing refers to reads as
/// nothing). An indented line is none of these.
fn needs_indent(line: &str, flavor: Flavor) -> bool {
    match line.chars().next() {
        None => false,
        Some(' ' | '\t') => true,
        // No block starts with a letter, a backslash or a reference.
        Some(c) if c.is_alphabetic() || c == '\\' || c == '&' => false,
        Some(_) => {
            let probe = crate::blocks::parse(&format!("p\n{line}\n"), flavor).0;
            !matches!(probe.children.as_slice(), [paragraph] if paragraph.kind == Kind::Paragraph)
                || (flavor.gfm()
                    && (line.starts_with("[^") || crate::table::is_delimiter_row(line)))
        }
    }
}

/// Whether `lines`, a paragraph's, read back as one paragraph and nothing
/// else.
fn one_paragraph(lines: &[String], flavor: Flavor) -> bool {
    let probe = crate::blocks::parse(&lines.join("\n"), flavor).0;
    matches!(probe.children.as_slice(), [paragraph] if paragraph.kind == Kind::Paragraph)
}

/// Write `\\` before the closing sequence an ATX heading's `text` would
/// end with: a run of `#` after a space or a tab, or alone.
fn keep_hashes(text: &mut String) {
    let kept = text.trim_end_matches('#').len();
    if kept < text.len() && (kept == 0 || text[..kept].ends_with([' ', '\t'])) {
        text.insert(kept, '\\');
    }
}

/// Whether `line`, written as the first line of a list item's content,
/// starts a GFM task item of a list nested in it. Text that would start a
/// list item is escaped, so a box after a list marker is one the emitter
/// wrote.
fn starts_task(line: &str) -> bool {
    let bytes = line.as_bytes();
    let marker = match bytes.first() {
        Some(b'-' | b'+' | b'*') => 1,
        Some(c) if c.is_ascii_digit() => {
            let digits = bytes.iter().take_while(|c| c.is_ascii_digit()).count();
            if !matches!(bytes.get(digits), Some(b'.' | b')')) {
                return false;
            }
            digits + 1
        }
        _ => return false,
    };
    let rest = &line[marker..];
    let after = rest.trim_start_matches([' ', '\t']);
    after.len() < rest.len() && ["[ ]", "[x]", "[X]"].iter().any(|b| after.starts_with(b))
}

/// Whether `line`, written right after a GFM table in a tight list item,
/// starts a block of its own. Any other line is read as a row of the
/// table.
fn starts_block(line: &str) -> bool {
    crate::parse(line)
        .children
        .first()
        .is_some_and(|block| block.kind != Kind::Paragraph)
}

/// Whether GFM can write `label` as a footnote's: written raw between `[^`
/// and `]`, it must not be empty, hold whitespace, controls or brackets, or
/// end with a backslash that would escape the closing bracket.
fn footnote_label_ok(label: &str) -> bool {
    !label.is_empty()
        && label.len() < 1000
        && !label.ends_with('\\')
        && !label
            .chars()
            .any(|c| c.is_ascii_whitespace() || c.is_control() || matches!(c, '[' | ']'))
}

/// Whether the last character of `text` is backslash-escaped: an odd
/// number of backslashes stands before it.
fn ends_escaped(text: &str) -> bool {
    let mut chars = text.chars().rev();
    chars.next();
    chars.take_while(|&c| c == '\\').count() % 2 == 1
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

/// The lines of raw HTML written as one HTML block. A blank line would end
/// the block, so a blank line's line ending is written into the next line
/// as `&#10;`, and a carriage return, which would end a line, as `&#13;`;
/// a browser shows both as before. Returns whether either was needed.
fn raw_lines(html: &str) -> (Vec<String>, bool) {
    let mut lines = Vec::new();
    let mut changed = false;
    let mut pending = String::new();
    let html = html.trim_end_matches('\n');
    let html = if html.contains('\r') {
        changed = true;
        Cow::Owned(html.replace('\r', "&#13;"))
    } else {
        Cow::Borrowed(html)
    };
    for line in html.split('\n') {
        if line.trim_matches([' ', '\t']).is_empty() {
            pending.push_str(line);
            pending.push_str("&#10;");
            changed = true;
        } else {
            lines.push(format!("{pending}{line}"));
            pending.clear();
        }
    }
    if !pending.is_empty() {
        lines.push(pending);
    }
    (lines, changed)
}

/// Set the numbers of footnote references to 0: the inline phase does not
/// number them, so text read back is compared without them.
fn unnumber(nodes: &mut [Node]) {
    for node in nodes {
        if let Kind::FootnoteReference {
            number, occurrence, ..
        } = &mut node.kind
        {
            *number = 0;
            *occurrence = 0;
        }
        unnumber(&mut node.children);
    }
}

/// The labels of the footnote references in `nodes`, in a map for the
/// inline phase.
fn footnote_labels(nodes: &[Node], map: &mut FootnoteMap) {
    for node in nodes {
        if let Kind::FootnoteReference { label, .. } = &node.kind
            && let Some(key) = footnote_key(label)
        {
            map.insert(key, label.clone());
        }
        footnote_labels(&node.children, map);
    }
}

/// `nodes` with every `mailto:` link replaced by its text.
fn without_mailto(nodes: Vec<Node>) -> Vec<Node> {
    let mut out = Vec::with_capacity(nodes.len());
    for mut node in nodes {
        node.children = without_mailto(std::mem::take(&mut node.children));
        if matches!(&node.kind, Kind::Link { destination, .. } if destination.starts_with("mailto:"))
        {
            out.extend(node.children);
        } else {
            out.push(node);
        }
    }
    out
}

/// The HTML of a paragraph holding `inlines`, as `flavor` renders it.
fn paragraph_html(inlines: Vec<Node>, flavor: Flavor) -> String {
    let paragraph = Node {
        kind: Kind::Paragraph,
        span: 0..0,
        children: inlines,
        attrs: None,
    };
    let document = Node {
        kind: Kind::Document,
        span: 0..0,
        children: vec![paragraph],
        attrs: None,
    };
    if flavor.gfm() {
        crate::to_html_gfm(&document)
    } else {
        crate::to_html(&document)
    }
}

/// The values of a table's `align` attribute, `none` where a value is not
/// a string.
fn alignments(table: NodeRef<'_>) -> Vec<&str> {
    match table.attr("align") {
        Some(HirValue::List(values)) => values
            .iter()
            .map(|value| match value {
                HirValue::String(name) => name.as_str(),
                _ => "none",
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether `node` or anything in it is a line break.
fn has_break(node: NodeRef<'_>) -> bool {
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        if node.is(SOFT_BREAK) || node.is(HARD_BREAK) {
            return true;
        }
        stack.extend(node.children());
    }
    false
}

/// Whether `key` can be written as an attribute's key, `key="…"`, and
/// read back as a pair: pandoc's grammar for keys, other than `id` and
/// `class`, which would read back as the id or classes.
fn key_ok(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '_' | ':'))
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-'))
        && key != "id"
        && key != "class"
}

/// Whether `attributes`, written as one spec, read back as themselves.
fn reads_back_as(attributes: &Attributes) -> bool {
    let mut written = String::new();
    crate::attrs::write(attributes, &mut written);
    Scanner::new(&written)
        .run(0)
        .is_some_and(|(mut read, end)| {
            read.specs.clear();
            end == written.len() && read == *attributes
        })
}

/// What an author wrote about `node` (its `id`, `class` and `attr.KEY`)
/// that a spec can carry so that it reads back, and the names of what it
/// cannot.
fn author_attributes(node: NodeRef<'_>) -> (Attributes, Vec<String>) {
    let mut kept = Attributes::default();
    let mut dropped = Vec::new();
    let mut seen = BTreeSet::new();
    for (name, value) in node.attributes() {
        if name == author::ID {
            match value {
                HirValue::String(id) if !id.is_empty() => {
                    let one = Attributes {
                        id: Some(id.clone()),
                        ..Attributes::default()
                    };
                    if reads_back_as(&one) {
                        kept.id = Some(id.clone());
                    } else {
                        dropped.push(name.to_owned());
                    }
                }
                _ => dropped.push(name.to_owned()),
            }
        } else if name == author::CLASS {
            let HirValue::List(items) = value else {
                dropped.push(name.to_owned());
                continue;
            };
            for item in items {
                match item {
                    HirValue::String(class) if seen.insert(class.as_str()) => {
                        let one = Attributes {
                            classes: vec![class.clone()],
                            ..Attributes::default()
                        };
                        if reads_back_as(&one) {
                            kept.classes.push(class.clone());
                        } else {
                            dropped.push(format!("{name} {class:?}"));
                        }
                    }
                    HirValue::String(_) => {}
                    _ => dropped.push(name.to_owned()),
                }
            }
        } else if let Some(key) = name.strip_prefix(author::PREFIX) {
            match value {
                HirValue::String(text) if key_ok(key) => {
                    kept.pairs.push((key.to_owned(), text.clone()));
                }
                _ => dropped.push(name.to_owned()),
            }
        }
    }
    (kept, dropped)
}

/// The longest run of `:` at the start of any of `lines`, after the
/// spaces, tabs and `>` of the containers they are in: the colons a fenced
/// div around them must outnumber. A run anywhere else in a line is
/// counted too, which is never too few.
fn colon_runs(lines: &[String]) -> usize {
    lines
        .iter()
        .map(|line| longest_run(line, ':'))
        .max()
        .unwrap_or(0)
}

/// Whether `tex` can be written between dollars, `$…$` or `$$…$$`, and
/// read back as the same math: the reader finds exactly that span, and
/// the lines it is written over are neither blank nor start with
/// whitespace, which the block phase would strip.
fn math_writable(tex: &str, display: bool) -> bool {
    let dollars = if display { "$$" } else { "$" };
    let written = format!("{dollars}{tex}{dollars}");
    if tex.contains('\r')
        || written
            .split('\n')
            .skip(1)
            .any(|line| line.trim_matches([' ', '\t']).is_empty() || line.starts_with([' ', '\t']))
    {
        return false;
    }
    MathScanner::new(&written)
        .at(&written, 0)
        .is_some_and(|found| {
            found.display == display
                && found.tex == (dollars.len()..written.len() - dollars.len())
                && found.end == written.len()
        })
}

/// The raw HTML around math's text, as [`liminal_prose::math_html`]
/// writes it.
fn math_html_parts(display: bool) -> (&'static str, &'static str) {
    if display {
        ("<span class=\"math display\">", "</span>")
    } else {
        ("<span class=\"math inline\">", "</span>")
    }
}

/// The text inside the raw HTML of math: its TeX between `\(` and `\)`,
/// or `\[` and `\]`.
fn math_text(tex: &str, display: bool) -> String {
    if display {
        format!("\\[{tex}\\]")
    } else {
        format!("\\({tex}\\)")
    }
}

/// A tree node with no children or attributes, for reading back.
fn leaf(kind: Kind) -> Node {
    Node::new(kind, 0..0, Vec::new())
}

/// Add `text` to the end of `out`, merged with text already there.
fn push_text(out: &mut Vec<Node>, text: &str) {
    if let Some(Node {
        kind: Kind::Text(previous),
        ..
    }) = out.last_mut()
    {
        previous.push_str(text);
    } else {
        out.push(leaf(Kind::Text(text.to_owned())));
    }
}

/// The alert type `name` is, if it is one.
fn alert_kind(name: &str) -> Option<AlertKind> {
    AlertKind::ALL.into_iter().find(|kind| kind.name() == name)
}

/// Write a link's destination, percent-encoded, bare: `&` that starts a
/// character reference is escaped, and every parenthesis unless they
/// balance (no deeper than the reader follows). An empty one is `<>`
/// before a title, which would otherwise be read as the destination.
fn write_destination(destination: &str, titled: bool, out: &mut String) {
    if destination.is_empty() {
        if titled {
            out.push_str("<>");
        }
        return;
    }
    let mut depth = 0u32;
    let mut balanced = true;
    for c in destination.chars() {
        match c {
            '(' => {
                depth += 1;
                balanced &= depth <= 32;
            }
            ')' if depth == 0 => balanced = false,
            ')' => depth -= 1,
            _ => {}
        }
    }
    balanced &= depth == 0;
    for (at, c) in destination.char_indices() {
        let escaped = match c {
            '(' | ')' => !balanced,
            '\\' => true,
            '&' => crate::scan::decode_entity(&destination[at..]).is_some(),
            _ => false,
        };
        if escaped {
            out.push('\\');
        }
        out.push(c);
    }
}

/// Write a link's title in quotes: `"`, or `'` if it holds `"` and no
/// `'`. The quote is escaped, `\\` before ASCII punctuation or the closing
/// quote, and `&` that starts a character reference; line endings are
/// written as character references, and NUL as U+FFFD.
fn write_title(title: &str, out: &mut String) {
    let quote = if title.contains('"') && !title.contains('\'') {
        '\''
    } else {
        '"'
    };
    out.push(quote);
    for (at, c) in title.char_indices() {
        let next = title[at + c.len_utf8()..].chars().next();
        match c {
            '\n' | '\r' => push_reference(c, out),
            '\0' => out.push('\u{fffd}'),
            '\\' if next.is_none_or(|d| d.is_ascii_punctuation() || matches!(d, '\n' | '\r')) => {
                out.push_str("\\\\");
            }
            '&' if crate::scan::decode_entity(&title[at..]).is_some() => out.push_str("\\&"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(quote);
}

struct Writer<'e, 'a> {
    emission: &'e mut Emission<'a>,
    flavor: Flavor,
    /// A task item's box, written by CommonMark as raw HTML at the start of
    /// the next paragraph: the item's first.
    task_box: Option<&'static str>,
    /// GFM: the next paragraph starts an unchecked task item, whose line
    /// reads as checked if it holds `[x]`.
    task_line: bool,
}

/// `gfmx@1`: a link reference definition no link uses (the emitter
/// writes every link inline), written between two definition lists so
/// that the second does not join the first.
const LIST_BREAK: &str = "[//]: #";

/// `gfmx@1`: the attributes of a div or span that has none, since the
/// syntax needs some.
const BARE_SPEC: &str = "{class=\"\"}";

/// Write [`LIST_BREAK`] between a definition list in `out` and the one
/// about to follow: a term right after a definition list joins it, and a
/// link reference definition between them ends the first and reads as
/// nothing.
fn break_definition_lists(out: &mut Vec<String>) {
    if out.last().is_some_and(|line| !line.is_empty()) {
        out.push(String::new());
    }
    out.push(LIST_BREAK.to_owned());
    out.push(String::new());
}

impl Writer<'_, '_> {
    /// Write a sequence of blocks as lines. Blocks are separated by a blank
    /// line unless `tight` (the blocks of an item in a tight list). Runs of
    /// inline nodes among them are written as paragraphs.
    ///
    /// A block whose first line is indented (raw HTML can be) must not be
    /// read as a continuation of a list just before it, so that list's items
    /// are indented further than the block.
    ///
    /// In a tight list, a block right after a GFM table that would be read
    /// as a row of it, or anything right after raw HTML written for a
    /// table or footnotes, has a blank line before it.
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
        let mut previous_absorbs = None;
        let mut previous_unclosed = None;
        let mut previous_definitions = false;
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
            if let Some(html) = previous_unclosed.take() {
                self.emission.lose(
                    html,
                    "this HTML block has no end, so what is written after it reads back inside it",
                );
            }
            if !out.is_empty() && !tight && !previous_open {
                out.push(String::new());
            } else if let Some(absorber) = previous_absorbs
                && !(self.flavor.gfm() && starts_block(&lines[0]))
            {
                self.emission.lose(
                    absorber,
                    "a blank line is written after this in its tight list item, \
                     so that what follows is not read into it, which makes the list loose",
                );
                out.push(String::new());
            } else if tight
                && self.flavor.ext()
                && out.last().is_some_and(|line| !line.is_empty())
                && (lines[0].starts_with('{')
                    || (group.len() == 1 && nodes[group.start].is(DEFINITION_LIST)))
            {
                // An attribute line, or a definition list's term, right
                // after a line of text would be read into its paragraph.
                self.emission.lose(
                    nodes[group.start],
                    "a blank line is written before this in its tight list item, \
                     so that the line before does not take it in, which makes the list loose",
                );
                out.push(String::new());
            }
            let definitions =
                self.flavor.ext() && group.len() == 1 && nodes[group.start].is(DEFINITION_LIST);
            if definitions && previous_definitions {
                break_definition_lists(&mut out);
            }
            previous_definitions = definitions;
            out.extend(lines);
            let node = nodes[group.start];
            previous_open = group.len() == 1 && self.ends_open(node);
            previous_paragraph = is_inline(node) || node.is(PARAGRAPH);
            previous_absorbs = (tight && group.len() == 1 && self.absorbs(node)).then_some(node);
            previous_unclosed =
                (group.len() == 1 && node.is(HTML_BLOCK) && self.ends_open(node)).then_some(node);
        }
        out
    }

    /// Whether lines written right after `node` are read into it: a GFM
    /// table reads a paragraph as a row, and the HTML block CommonMark
    /// writes for a table or footnotes reads everything up to a blank line.
    fn absorbs(&self, node: NodeRef<'_>) -> bool {
        if self.flavor.gfm() {
            node.is(TABLE) || (self.flavor.ext() && node.is(DEFINITION_LIST))
        } else {
            matches!(
                node.kind(),
                TABLE | TABLE_ROW | TABLE_CELL | FOOTNOTES | FOOTNOTE_DEFINITION
            )
        }
    }

    /// Whether `node` ends inside an HTML block that only its container's
    /// end closes (kinds 1 to 5 without their end condition), in a list
    /// item or a GFM footnote definition, where it would take in the blank
    /// line written after it.
    fn ends_open(&self, node: NodeRef<'_>) -> bool {
        self.open_end(node).is_some()
    }

    /// The HTML block [`Self::ends_open`] finds at the end of `node`.
    fn open_end<'v>(&self, node: NodeRef<'v>) -> Option<NodeRef<'v>> {
        if node.is(LIST)
            || node.is(ITEM)
            || (self.flavor.gfm() && (node.is(FOOTNOTES) || node.is(FOOTNOTE_DEFINITION)))
        {
            return self
                .emission
                .content_children(node)
                .last()
                .and_then(|last| self.open_end(*last));
        }
        if !node.is(HTML_BLOCK) {
            return None;
        }
        let html = node.own_literal().unwrap_or("");
        let first = html.split('\n').next().unwrap_or("");
        let first = first.trim_start_matches(' ');
        if !first.starts_with('<') {
            return None;
        }
        (1..=5)
            .find(|&kind| html_block_opens(first, kind))
            .is_some_and(|kind| !html.split('\n').any(|line| html_block_closes(line, kind)))
            .then_some(node)
    }

    /// The author's attributes of `node` as one spec, `{#id .class
    /// key="value"}`, or nothing if it has none or the text is not
    /// `gfmx@1`. What cannot be written so that it reads back is left out
    /// and reported.
    fn spec(&mut self, node: NodeRef<'_>) -> String {
        if !self.flavor.ext() {
            return String::new();
        }
        let (attributes, dropped) = author_attributes(node);
        for name in dropped {
            self.emission.lose(
                node,
                format!("the attribute {name} cannot be written so that it reads back as itself"),
            );
        }
        let mut out = String::new();
        crate::attrs::write(&attributes, &mut out);
        out
    }

    /// `spec`, or in `gfmx@1` for a div or span with no attributes an
    /// empty class, which reads back as none.
    fn bare_spec(&self, spec: String) -> String {
        if spec.is_empty() && self.flavor.ext() {
            BARE_SPEC.to_owned()
        } else {
            spec
        }
    }

    /// Write a div. In `gfmx@1` it is a fenced div whose fence has more
    /// colons than any line inside it, `{class=""}` if it has no
    /// attributes. In GFM and CommonMark it is raw `<div>` and `</div>`
    /// around its blocks, each on a line of its own with a blank line
    /// between it and the blocks.
    fn div(&mut self, node: NodeRef<'_>) -> Vec<String> {
        let spec = self.spec(node);
        let spec = self.bare_spec(spec);
        let children = self.emission.content_children(node);
        let inner = self.blocks(&children, false);
        if !spec.is_empty() {
            let fence = ":".repeat((colon_runs(&inner) + 1).max(3));
            let mut lines = Vec::with_capacity(inner.len() + 2);
            lines.push(format!("{fence} {spec}"));
            lines.extend(inner);
            lines.push(fence);
            return lines;
        }
        self.emission.lose(
            node,
            "a div is written as raw HTML <div> and </div> around its blocks, which read back \
             as html-block",
        );
        if let Some(&last) = children.last()
            && last.is(HTML_BLOCK)
            && let Some(html) = self.open_end(last)
        {
            self.emission.lose(
                html,
                "this HTML block has no end, so the </div> written after it, and what follows, \
                 read back inside it",
            );
        }
        if inner.is_empty() {
            return vec!["<div>".to_owned(), "</div>".to_owned()];
        }
        let mut lines = Vec::with_capacity(inner.len() + 4);
        lines.push("<div>".to_owned());
        lines.push(String::new());
        lines.extend(inner);
        lines.push(String::new());
        lines.push("</div>".to_owned());
        lines
    }

    /// Write an alert as GitHub writes it: a block quote whose first line
    /// is `[!NOTE]` (or another type), then its blocks. In `gfmx@1` its
    /// attributes go on a line of their own before it; GFM and CommonMark
    /// read it back as a block quote.
    fn alert(&mut self, node: NodeRef<'_>) -> Vec<String> {
        let name = node.str_attr("type").unwrap_or("");
        let kind = alert_kind(name).unwrap_or_else(|| {
            self.emission.lose(
                node,
                format!("an alert of type `{name}` is written as a note"),
            );
            AlertKind::Note
        });
        if !self.flavor.ext() {
            self.emission.lose(
                node,
                "an alert is written as GitHub writes one, a block quote whose first line is \
                 its type, which reads back as block-quote",
            );
        }
        let spec = self.spec(node);
        let children = self.emission.content_children(node);
        let inner = self.blocks(&children, false);
        let mut lines = Vec::with_capacity(inner.len() + 2);
        if !spec.is_empty() {
            lines.push(spec);
        }
        lines.push(format!("> [!{}]", kind.name().to_ascii_uppercase()));
        lines.extend(inner.into_iter().map(|line| {
            if line.is_empty() {
                ">".to_owned()
            } else {
                format!("> {line}")
            }
        }));
        lines
    }

    /// Write a `gfmx@1` definition list: its items, a blank line between
    /// each.
    fn definition_list(&mut self, node: NodeRef<'_>) -> Vec<String> {
        let mut lines = Vec::new();
        for item in self.emission.content_children(node) {
            let written = if item.is(DEFINITION_ITEM) {
                self.definition_item(item)
            } else {
                self.emission.lose(
                    item,
                    "a definition list holds something other than items; it is written as \
                     a block between them",
                );
                self.blocks(&[item], false)
            };
            if written.is_empty() {
                continue;
            }
            if !lines.is_empty() {
                lines.push(String::new());
            }
            lines.extend(written);
        }
        lines
    }

    /// Write one definition item: the term's paragraph, then each
    /// definition, `: ` before its first line and two spaces before the
    /// others. A blank line comes between the term and the first
    /// definition if the item is loose, and between definitions.
    fn definition_item(&mut self, item: NodeRef<'_>) -> Vec<String> {
        let tight = item.bool_attr("tight") != Some(false);
        let children = self.emission.content_children(item);
        let mut rest = children.as_slice();
        let mut lines = match rest.split_first() {
            Some((term, after)) if term.is(TERM) => {
                rest = after;
                let inlines = self.emission.content_children(*term);
                self.paragraph(*term, &inlines)
            }
            _ => {
                self.emission.lose(
                    item,
                    "a definition item with no term is written with an empty one",
                );
                vec!["\u{c}".to_owned()]
            }
        };
        if rest.is_empty() {
            self.emission.lose(
                item,
                "a definition item with no definition reads back as a paragraph",
            );
        }
        for (index, definition) in rest.iter().enumerate() {
            let body = if definition.is(DEFINITION) {
                let blocks = self.emission.content_children(*definition);
                self.blocks(&blocks, false)
            } else {
                self.emission.lose(
                    *definition,
                    "a definition item holds something other than a term and definitions; \
                     it is written as a definition",
                );
                self.blocks(&[*definition], false)
            };
            if index > 0 || !tight {
                lines.push(String::new());
            }
            let mut body = body.into_iter();
            match body.next() {
                None => lines.push(":".to_owned()),
                Some(first) => {
                    if first.starts_with([' ', '\t']) {
                        self.emission.lose(
                            *definition,
                            "a definition whose first line starts with whitespace may not \
                             read back as written",
                        );
                    }
                    lines.push(format!(": {first}"));
                }
            }
            lines.extend(body.map(|line| {
                if line.is_empty() {
                    line
                } else {
                    format!("  {line}")
                }
            }));
        }
        lines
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
        let gfm = self.flavor.gfm();
        let ext = self.flavor.ext();
        match node.kind() {
            PARAGRAPH => {
                let children = self.emission.content_children(node);
                if let [math] = children.as_slice()
                    && !ext
                    && math.is(MATH)
                    && math.bool_attr("display") == Some(true)
                {
                    return self.math_block(*math);
                }
                self.paragraph(node, &children)
            }
            DIV => self.div(node),
            ALERT => self.alert(node),
            DEFINITION_LIST if ext => self.definition_list(node),
            DEFINITION_ITEM if ext => {
                self.emission.lose(
                    node,
                    "a definition item outside a definition list reads back in one",
                );
                self.definition_item(node)
            }
            TERM | DEFINITION if ext => {
                self.emission.lose(
                    node,
                    "a term or definition outside a definition item is written as its blocks",
                );
                let children = self.emission.content_children(node);
                self.blocks(&children, tight)
            }
            DEFINITION_LIST | DEFINITION_ITEM | TERM | DEFINITION => self.raw_block(node),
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
            TABLE if gfm => self.table(node),
            FOOTNOTES if gfm => {
                let mut lines = Vec::new();
                let mut previous_open = false;
                for definition in self.emission.content_children(node) {
                    let written = self.footnote_definition(definition);
                    // A definition that ends inside an HTML block would
                    // take in a blank line; the next definition's first
                    // line ends it.
                    if !lines.is_empty() && !written.is_empty() && !previous_open {
                        lines.push(String::new());
                    }
                    if !written.is_empty() {
                        previous_open = self.ends_open(definition);
                    }
                    lines.extend(written);
                }
                lines
            }
            FOOTNOTE_DEFINITION if gfm => self.footnote_definition(node),
            TABLE_ROW | TABLE_CELL if gfm => {
                self.emission.lose(
                    node,
                    "a table row or cell outside a table is written as its text",
                );
                let children = self.emission.content_children(node);
                self.blocks(&children, tight)
            }
            TABLE | TABLE_ROW | TABLE_CELL | FOOTNOTES | FOOTNOTE_DEFINITION => {
                self.raw_block(node)
            }
            _ => {
                let children = self.emission.content_children(node);
                self.blocks(&children, tight)
            }
        }
    }

    /// Write inline nodes as a paragraph, after the box of the task item
    /// it starts, if CommonMark writes one.
    fn paragraph(&mut self, owner: NodeRef<'_>, nodes: &[NodeRef<'_>]) -> Vec<String> {
        let mut text = self.inline_text(owner, nodes, false, true, Block::Paragraph);
        self.task_line = false;
        if let Some(task_box) = self.task_box.take() {
            // GFM writes a space after the box; at the end of the line, a
            // space would be trimmed, so it is written as a reference.
            let space = if text.is_empty() { "&#32;" } else { " " };
            text = format!("{task_box}{space}{text}");
        }
        if text.is_empty() {
            // A paragraph with no text: a line holding only a form feed is
            // not blank, so it opens a paragraph, and the reader trims the
            // form feed away.
            return vec!["\u{c}".to_owned()];
        }
        Self::continuation_lines(&text, self.flavor)
    }

    /// Split a paragraph's inline text into lines, indenting continuation
    /// lines that could otherwise start a block.
    ///
    /// A first line that starts with raw HTML that would open an HTML block
    /// is put after an unused link reference definition, `[//]: #`, so that
    /// it is a paragraph continuation instead. No link is written as a
    /// reference, and text never writes `[//]` unescaped, so the
    /// definition is never used.
    fn continuation_lines(text: &str, flavor: Flavor) -> Vec<String> {
        let mut lines = Vec::new();
        if text.starts_with('<') {
            let first = text.split('\n').next().unwrap_or("");
            if (1..=7).any(|kind| html_block_opens(first, kind)) {
                lines.push("[//]: #".to_owned());
            }
        }
        let after_definition = !lines.is_empty();
        lines.extend(text.split('\n').enumerate().map(|(index, line)| {
            if (index > 0 || after_definition) && needs_indent(line, flavor) {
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
        let spec = self.spec(node);
        let children = self.emission.content_children(node);
        let mut text = self.inline_text(node, &children, false, true, Block::Heading);
        if text.contains('\n') {
            // Written over lines, its text is a paragraph's.
            text = self.inline_text(node, &children, false, true, Block::Paragraph);
        }
        // The attributes end an ATX heading's text, after a space, or go
        // on a line of their own before a heading with no text (`# {#a}`
        // is text) or one written over two lines.
        let mut lines = Vec::new();
        if !spec.is_empty() && (text.is_empty() || text.contains('\n')) {
            lines.push(spec.clone());
        }
        if !text.contains('\n') {
            if spec.is_empty() {
                keep_hashes(&mut text);
            }
            let hashes = "#".repeat(usize::try_from(clamped).unwrap_or(1));
            lines.push(if text.is_empty() {
                hashes
            } else if spec.is_empty() {
                format!("{hashes} {text}")
            } else {
                format!("{hashes} {text} {spec}")
            });
            return lines;
        }
        if clamped <= 2 {
            lines.extend(Self::continuation_lines(&text, self.flavor));
            lines.push(if clamped == 1 { "===" } else { "---" }.to_owned());
            return lines;
        }
        self.emission.lose(
            node,
            "a line break in a heading of level 3 to 6 is written as a space",
        );
        let mut text = self
            .inline_text(node, &children, true, false, Block::Heading)
            .replace('\n', " ");
        if spec.is_empty() {
            keep_hashes(&mut text);
        }
        let hashes = "#".repeat(usize::try_from(clamped).unwrap_or(1));
        lines.push(format!("{hashes} {text}"));
        lines
    }

    fn code_block(&mut self, node: NodeRef<'_>) -> Vec<String> {
        let info = node.str_attr("info").unwrap_or("");
        let code = node.own_literal().unwrap_or("");
        let fence_char = if info.contains('`') { '~' } else { '`' };
        let fence = fence_char
            .to_string()
            .repeat((longest_run(code, fence_char) + 1).max(3));
        let mut opening = fence.clone();
        escape_info(info, self.flavor, &mut opening);
        let spec = self.spec(node);
        if !spec.is_empty() {
            opening.push(' ');
            opening.push_str(&spec);
        }
        if self.flavor.ext() && info.trim_end().ends_with('}') {
            self.emission.lose(
                node,
                "pandoc reads an info string that ends with `}` as attributes, whatever is \
                 escaped, so this code block reads back otherwise there",
            );
        }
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
        let filtered = node.bool_attr("tagfilter") == Some(true);
        if filtered && !self.flavor.gfm() {
            return self.disabled_html_block(node, html);
        }
        if self.flavor.gfm() && !filtered && matches!(tagfilter_block(html), Cow::Owned(_)) {
            self.emission.lose(node, TAG_FILTER_NOTE);
        }
        if html.trim_start_matches(' ').starts_with('\t') {
            // A tab's width depends on its column, which the containers
            // written before it need not keep.
            self.emission.lose(
                node,
                "an HTML block whose first line starts with a tab may read back as code",
            );
        }
        // GFM reads an HTML block that ends with a blank line with its last
        // line ending kept, and every line written reads back with one, so
        // that line ending is not written. A CommonMark literal that ends
        // with a single line ending reads back without it, which renders
        // the same.
        let lines = match html.strip_suffix('\n') {
            Some(rest) if self.flavor.gfm() => rest,
            _ => html,
        };
        lines.split('\n').map(str::to_owned).collect()
    }

    /// Write, for CommonMark, an HTML block that GFM's tag filter changes.
    /// CommonMark has no tag filter, so the block is written as the filter
    /// leaves it, with `&lt;` for each disallowed tag, if that still reads
    /// back as the same HTML block, ended where it was; otherwise it is
    /// written as text. Either way the tags show as text, as in GFM.
    fn disabled_html_block(&mut self, node: NodeRef<'_>, html: &str) -> Vec<String> {
        let filtered = tagfilter_block(html);
        let probe = crate::parse(&format!("{filtered}\n\nx\n"));
        if let [
            Node {
                kind: Kind::HtmlBlock(read),
                ..
            },
            Node {
                kind: Kind::Paragraph,
                ..
            },
        ] = probe.children.as_slice()
            && *read == *filtered
        {
            self.emission.lose(
                node,
                "GFM's tag filter disables tags in this HTML; CommonMark has none, \
                 so each is written starting with `&lt;`, which shows it as GFM does",
            );
            return filtered.split('\n').map(str::to_owned).collect();
        }
        self.emission.lose(
            node,
            "GFM's tag filter disables the tag this HTML starts with; CommonMark has none, \
             so the HTML is written as text, which shows the disabled tags as GFM does, \
             but its other tags and character references as written too",
        );
        let mut line = String::new();
        escape_text(html.trim_end_matches('\n'), true, true, &mut line);
        vec![line]
    }

    /// Write, for CommonMark, a node it has no syntax for (a table, its rows
    /// and cells, the footnotes) as the raw HTML it renders to, through
    /// GFM's tag filter so that no disallowed tag is live in it.
    fn raw_block(&mut self, node: NodeRef<'_>) -> Vec<String> {
        let what = match node.kind() {
            TABLE => "a table is",
            DEFINITION_LIST => "a definition list is",
            DEFINITION_ITEM => "a definition item is",
            TERM => "a term is",
            DEFINITION => "a definition is",
            TABLE_ROW => "a table row is",
            TABLE_CELL => "a table cell is",
            FOOTNOTES => "the footnotes are",
            _ => "a footnote is",
        };
        let html = self.emission.render_html(node);
        self.emission.written_as_html(node);
        let filtered = tagfilter_block(&html);
        let (lines, changed) = raw_lines(&filtered);
        let mut message = format!("{what} written as raw HTML, which reads back as html-block");
        if matches!(filtered, Cow::Owned(_)) {
            message.push_str("; tags GFM's tag filter disables are written starting with `&lt;`");
        }
        if changed {
            message.push_str(
                "; a blank line or carriage return in it is written as a character reference",
            );
        }
        self.emission.lose(node, message);
        lines
    }

    /// Write GFM front matter: `---`, the text, `---`. Front matter that
    /// would not read back as such is left out.
    fn front_matter(&mut self, node: NodeRef<'_>) -> Vec<String> {
        if node.str_attr("format") != Some("yaml") {
            self.emission.lose(
                node,
                "GFM front matter is YAML; front matter in another format is left out",
            );
            return Vec::new();
        }
        let text = node.own_literal().unwrap_or("");
        let text: Cow<'_, str> = if text.ends_with('\n') {
            Cow::Borrowed(text)
        } else {
            Cow::Owned(format!("{text}\n"))
        };
        let written = format!("---\n{text}---\n");
        let reads_back = !text.contains('\0')
            && crate::front_matter::find(&written, 0)
                .is_some_and(|found| found.text == *text && found.next == written.len());
        if !reads_back {
            self.emission.lose(
                node,
                "this front matter would not read back as front matter: its first line \
                 must start a YAML mapping (`key:`), and no line may be `---` or `...`; \
                 it is left out",
            );
            return Vec::new();
        }
        if text.len() != node.own_literal().unwrap_or("").len() {
            self.emission.lose(
                node,
                "front matter that does not end a line gains a line end",
            );
        }
        let mut lines = vec!["---".to_owned()];
        lines.extend(text.split_terminator('\n').map(str::to_owned));
        lines.push("---".to_owned());
        lines
    }

    /// Write a GFM table: the header row, the delimiter row, then the body
    /// rows, each with a pipe at either end. The header row has a cell for
    /// each column; a body row has the cells it holds, which GFM pads.
    fn table(&mut self, node: NodeRef<'_>) -> Vec<String> {
        let align = alignments(node);
        if align.is_empty() {
            self.emission
                .lose(node, "a table with no columns cannot be written in GFM");
            return Vec::new();
        }
        let columns = align.len();
        let mut rows = self.emission.content_children(node).into_iter().peekable();
        let header = rows.next_if(|row| row.is(TABLE_ROW) && row.bool_attr("header") == Some(true));
        let mut lines = Vec::new();
        let spec = self.spec(node);
        if !spec.is_empty() {
            lines.push(spec);
        }
        if let Some(row) = header {
            lines.push(self.row(row, columns, true));
        } else {
            self.emission.lose(
                node,
                "a table with no header row is written with an empty one",
            );
            lines.push(format!("|{}", "  |".repeat(columns)));
        }
        let mut delimiters = String::from("|");
        for name in &align {
            delimiters.push_str(match *name {
                "left" => " :-- |",
                "center" => " :-: |",
                "right" => " --: |",
                _ => " --- |",
            });
            if !matches!(*name, "none" | "left" | "center" | "right") {
                self.emission.lose(
                    node,
                    format!("a column aligned `{name}` is written without alignment"),
                );
            }
        }
        lines.push(delimiters);
        for row in rows {
            if row.is(TABLE_ROW) && row.bool_attr("header") == Some(true) {
                self.emission
                    .lose(row, "a second header row is written as a body row");
            }
            lines.push(self.row(row, columns, false));
        }
        lines
    }

    /// One row of a GFM table: `| a | b |`. A header row has `columns`
    /// cells; a body row its own, at least one and at most `columns`.
    fn row(&mut self, row: NodeRef<'_>, columns: usize, header: bool) -> String {
        let cells = if row.is(TABLE_ROW) {
            self.emission.content_children(row)
        } else {
            self.emission.lose(
                row,
                "a table holds something other than rows; it is written as a row",
            );
            vec![row]
        };
        if cells.len() > columns {
            self.emission
                .lose(row, "cells past the table's columns are not written");
        }
        let count = if header {
            columns
        } else {
            cells.len().clamp(1, columns)
        };
        let mut line = String::from("|");
        for index in 0..count {
            let text = cells.get(index).map_or_default(|cell| self.cell(*cell));
            line.push(' ');
            line.push_str(&text);
            line.push_str(" |");
        }
        line
    }

    /// The text of a GFM table cell, on one line. GFM takes the backslash
    /// off each `\|` in a row before it reads the cells, code spans
    /// included, so every `|` is written `\|`.
    fn cell(&mut self, cell: NodeRef<'_>) -> String {
        let children = if cell.is(TABLE_CELL) {
            self.emission.content_children(cell)
        } else {
            self.emission.lose(
                cell,
                "a table row holds something other than cells; it is written as one",
            );
            vec![cell]
        };
        if children.iter().any(|child| has_break(*child)) {
            self.emission
                .lose(cell, "a line break in a table cell is written as a space");
        }
        self.inline_text(cell, &children, true, true, Block::Cell)
            .replace('|', "\\|")
    }

    /// Write a GFM footnote definition: `[^label]:`, then its blocks, each
    /// line after the first indented by four spaces. A paragraph that
    /// starts it starts on the label's line.
    fn footnote_definition(&mut self, node: NodeRef<'_>) -> Vec<String> {
        let label = node.str_attr("label").unwrap_or("");
        if !footnote_label_ok(label) {
            self.emission.lose(node, LABEL_NOTE);
        }
        let children = self.emission.content_children(node);
        let paragraph_first = children.first().is_some_and(|first| is_paragraph(*first));
        let body = self.blocks(&children, false);
        let mut body = body.into_iter().peekable();
        let head = format!("[^{label}]:");
        let mut lines = Vec::new();
        match body.peek() {
            Some(first)
                if paragraph_first && !first.is_empty() && !first.starts_with([' ', '\t']) =>
            {
                lines.push(format!("{head} {first}"));
                body.next();
            }
            _ => lines.push(head),
        }
        lines.extend(body.map(|line| {
            if line.is_empty() {
                line
            } else {
                format!("    {line}")
            }
        }));
        lines
    }

    /// Report the footnotes that would read back other than as the graph
    /// has them. GFM numbers footnotes in the order of their first
    /// references, counting those inside footnotes where they stand, and
    /// the definitions are written where the graph has them, at the end; a
    /// reference inside a footnote can then read back with another number.
    /// GFM also drops a footnote nothing refers to, or one whose label is
    /// taken, and reads a reference to no footnote as text.
    fn check_footnotes(&mut self, roots: &[NodeRef<'_>]) {
        // Label key → (number, references so far), and the order seen.
        let mut numbers: HashMap<String, (i64, i64)> = HashMap::new();
        let mut references: Vec<(String, NodeRef<'_>)> = Vec::new();
        let mut definitions: Vec<(String, NodeRef<'_>)> = Vec::new();
        let mut stack: Vec<NodeRef<'_>> = roots.iter().rev().copied().collect();
        while let Some(node) = stack.pop() {
            if node.is(IMAGE) {
                // An image's description is written as plain text.
                continue;
            }
            // A label with no key is one GFM cannot write; writing the
            // reference or definition reports that.
            let key = footnote_key(node.str_attr("label").unwrap_or(""));
            if node.is(FOOTNOTE_REFERENCE)
                && let Some(key) = key
            {
                let next = i64::try_from(numbers.len()).unwrap_or(i64::MAX) + 1;
                let entry = numbers.entry(key.clone()).or_insert((next, 0));
                entry.1 += 1;
                let (number, occurrence) = *entry;
                if node.int_attr("number") != Some(number)
                    || node.int_attr("occurrence") != Some(occurrence)
                {
                    self.emission.lose(
                        node,
                        "GFM numbers footnotes in the order their references are written, \
                         and the footnotes are written at the end, so this reference reads \
                         back with another number or count",
                    );
                }
                references.push((key, node));
            } else if node.is(FOOTNOTE_DEFINITION)
                && let Some(key) = key
            {
                definitions.push((key, node));
            }
            let children = self.emission.content_children(node);
            stack.extend(children.into_iter().rev());
        }
        let mut seen = BTreeSet::new();
        let mut last = 0;
        for (key, definition) in &definitions {
            if !seen.insert(key.as_str()) {
                self.emission.lose(
                    *definition,
                    "GFM drops a second footnote with the same label",
                );
                continue;
            }
            let Some(&(number, count)) = numbers.get(key) else {
                self.emission
                    .lose(*definition, "GFM drops a footnote that nothing refers to");
                continue;
            };
            if definition.int_attr("number") != Some(number)
                || definition.int_attr("references") != Some(count)
                || number < last
            {
                self.emission.lose(
                    *definition,
                    "GFM numbers footnotes in the order their references are written, \
                     so this footnote reads back with another number, place or count",
                );
            }
            last = number;
        }
        for (key, reference) in references {
            if !seen.contains(key.as_str()) {
                self.emission.lose(
                    reference,
                    "a reference to a footnote the text does not hold reads back as text",
                );
            }
        }
    }

    /// Write a list. `previous` is the kind and marker of a list written
    /// just before it, which this one must not continue. Item content is
    /// indented at least `width` columns where the marker allows. When the
    /// list `interrupts` a paragraph, an empty first item holds an unused
    /// reference definition, because an empty item cannot interrupt one.
    ///
    /// A task item has its box after the marker in GFM; content that does
    /// not start with a paragraph starts on the next line, as does a
    /// nested list whose first item is a task, since GFM reads a box only
    /// after the first marker on a line. CommonMark writes the box as raw
    /// HTML at the start of the item's first paragraph.
    #[allow(clippy::too_many_lines)]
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
        let mut boxes: Vec<Option<&'static str>> = Vec::with_capacity(items.len());
        let mut paragraph_first: Vec<bool> = Vec::with_capacity(items.len());
        let mut bodies: Vec<Vec<String>> = Vec::with_capacity(items.len());
        for item in &items {
            if !item.is(ITEM) {
                boxes.push(None);
                paragraph_first.push(is_paragraph(*item));
                bodies.push(self.blocks(&[*item], tight));
                continue;
            }
            let children = self.emission.content_children(*item);
            let starts = children.first().is_some_and(|first| is_paragraph(*first));
            let task = item.str_attr("task").map(|task| self.task(*item, task));
            let body = match task {
                Some((_, html)) if !self.flavor.gfm() => {
                    self.emission.lose(
                        *item,
                        "a task's box is written as raw HTML <input …>, which reads back as html-inline",
                    );
                    if starts {
                        self.task_box = Some(html);
                        let body = self.blocks(&children, tight);
                        self.task_box = None;
                        body
                    } else {
                        let rest = self.blocks(&children, tight);
                        let mut body = vec![format!("{html}&#32;")];
                        if !rest.is_empty() && !tight {
                            body.push(String::new());
                        }
                        body.extend(rest);
                        body
                    }
                }
                Some((text, _)) => {
                    self.task_line = starts && text == "[ ]";
                    let body = self.blocks(&children, tight);
                    self.task_line = false;
                    body
                }
                None => self.blocks(&children, tight),
            };
            boxes.push(task.filter(|_| self.flavor.gfm()).map(|(text, _)| text));
            paragraph_first.push(starts);
            bodies.push(body);
        }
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
                        && bodies
                            .iter()
                            .zip(&boxes)
                            .all(|(body, task_box)| match body.first() {
                                Some(first) if task_box.is_none() && !starts_with_space(body) => {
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
        let gfm = self.flavor.gfm();
        let mut out = Vec::new();
        for (index, body) in bodies.into_iter().enumerate() {
            let label = if ordered {
                let number = start + u64::try_from(index).unwrap_or(MAX_START);
                let number = if number > MAX_START { start } else { number };
                format!("{number}{marker}")
            } else {
                marker.to_string()
            };
            if index > 0 && !tight {
                match self.open_end(items[index - 1]) {
                    None => out.push(String::new()),
                    // A CommonMark HTML block that ends with one blank line
                    // holds one line ending less than GFM reads from the
                    // same lines, and that blank line is what makes the
                    // list loose. Written after the block, GFM reads it
                    // into the block.
                    Some(html)
                        if gfm
                            && html.own_literal().is_some_and(|literal| {
                                literal.ends_with('\n') && !literal.ends_with("\n\n")
                            }) =>
                    {
                        self.emission.lose(
                            html,
                            "GFM keeps the blank line that ends this HTML block and makes \
                             its list loose, so it renders with one more line ending",
                        );
                        out.push(String::new());
                    }
                    Some(_) => {}
                }
            }
            let mut lines = body.into_iter();
            // One to four spaces after the marker; an item whose first line
            // is indented starts on the next line, one column past it.
            let spaces = width.saturating_sub(label.len()).clamp(1, 4);
            let mut indent = " ".repeat(label.len() + spaces);
            if let Some(task_box) = boxes[index] {
                // GFM reads a box only with a space or a line end after it,
                // and the rest of its line as a paragraph.
                let pad = " ".repeat(spaces);
                match lines.as_slice().first() {
                    Some(first)
                        if paragraph_first[index]
                            && !first.is_empty()
                            && !first.starts_with([' ', '\t']) =>
                    {
                        let line = format!("{label}{pad}{task_box} {first}");
                        if task_box == "[ ]" && (line.contains("[x]") || line.contains("[X]")) {
                            self.emission.lose(
                                items[index],
                                "GFM reads a task whose first line holds `[x]` anywhere as checked",
                            );
                        }
                        out.push(line);
                        lines.next();
                    }
                    _ => out.push(format!("{label}{pad}{task_box} ")),
                }
            } else {
                match lines.as_slice().first() {
                    None if index == 0 && interrupts => {
                        out.push(format!("{label} [//]: #"));
                        continue;
                    }
                    None => {
                        out.push(label);
                        continue;
                    }
                    Some(first)
                        if first.starts_with([' ', '\t'])
                            || first.is_empty()
                            || (gfm && starts_task(first)) =>
                    {
                        out.push(label.clone());
                        indent = " ".repeat(label.len() + 1);
                    }
                    Some(_) => {
                        if let Some(first) = lines.next() {
                            out.push(format!("{label}{}{first}", " ".repeat(spaces)));
                        }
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

    /// A task item's box, as GFM writes it and as CommonMark's raw HTML,
    /// reporting what GFM would not read back.
    fn task(&mut self, item: NodeRef<'_>, task: &str) -> (&'static str, &'static str) {
        if !matches!(task, "checked" | "unchecked") {
            self.emission.lose(
                item,
                format!("a task that is `{task}` is written as unchecked"),
            );
        }
        if self.flavor.gfm()
            && std::iter::successors(item.parent(), |node| node.parent())
                .any(|ancestor| ancestor.is(BLOCK_QUOTE))
        {
            self.emission.lose(
                item,
                "GFM does not read a task list item inside a block quote as a task",
            );
        }
        if task == "checked" {
            ("[x]", CHECKED_BOX)
        } else {
            ("[ ]", UNCHECKED_BOX)
        }
    }

    /// Write the inline nodes of a paragraph, heading or table cell, trying
    /// each emphasis style, first with the minimal escapes and then with
    /// every punctuation character escaped, until the text reads back to
    /// the same HTML, if `check`. A paragraph's text must also read back
    /// as one paragraph. Unchecked text has every punctuation character
    /// escaped. A `single_line` run has its line breaks written as spaces.
    fn inline_text(
        &mut self,
        owner: NodeRef<'_>,
        nodes: &[NodeRef<'_>],
        single_line: bool,
        check: bool,
        block: Block,
    ) -> String {
        let mut last = String::new();
        let tries: &[Escapes] = if check {
            &[Escapes::Minimal, Escapes::Full]
        } else {
            &[Escapes::Full]
        };
        for &escapes in tries {
            for style in [Style::Stars, Style::Strict, Style::Raw] {
                let context = Context {
                    before: LINE,
                    after: LINE,
                    block: true,
                    single_line,
                    in_link: false,
                    bracketed: false,
                    opens: block == Block::Paragraph,
                    task_line: self.task_line,
                    tildes: 2,
                    style,
                    escapes,
                };
                let mut text = String::new();
                self.inlines(nodes, context, &mut text);
                if !check {
                    return text;
                }
                let read = self.reads_back(nodes, &text, single_line);
                if read != ReadBack::Different
                    && !text.is_empty()
                    && block == Block::Paragraph
                    && escapes == Escapes::Minimal
                    && !one_paragraph(&Self::continuation_lines(&text, self.flavor), self.flavor)
                {
                    last = text;
                    continue;
                }
                match read {
                    ReadBack::Same => return text,
                    ReadBack::Emails => {
                        self.emission.lose(owner, EMAIL_NOTE);
                        return text;
                    }
                    ReadBack::Different => last = text,
                }
            }
        }
        self.emission.lose(
            owner,
            "this text may not read back as the same inline content",
        );
        last
    }

    /// The text `node` is written as, if it is written as text: a literal,
    /// or for CommonMark, inline HTML that GFM's tag filter disables.
    fn as_text<'v>(&self, node: NodeRef<'v>) -> Option<&'v str> {
        node.literal().or_else(|| {
            (!self.flavor.gfm()
                && node.is(HTML_INLINE)
                && node.bool_attr("tagfilter") == Some(true))
            .then(|| node.own_literal().unwrap_or(""))
        })
    }

    /// A graph's inline nodes as a syntax tree, so that the HTML they render
    /// to can be compared with that of the text written for them.
    fn tree(&self, nodes: &[NodeRef<'_>], single_line: bool, out: &mut Vec<Node>) {
        let gfm = self.flavor.gfm();
        let ext = self.flavor.ext();
        for &node in nodes {
            if self.superset_tree(node, single_line, out) {
                continue;
            }
            let text = self.as_text(node).or_else(|| {
                (single_line && (node.is(SOFT_BREAK) || node.is(HARD_BREAK))).then_some(" ")
            });
            if let Some(text) = text {
                push_text(out, text);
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
                STRIKE if gfm => Kind::Strike,
                FOOTNOTE_REFERENCE if gfm => Kind::FootnoteReference {
                    label: link("label"),
                    number: 0,
                    occurrence: 0,
                },
                FOOTNOTE_REFERENCE => Kind::HtmlInline(self.emission.render_html(node)),
                STRIKE | UNDERLINE => {
                    let tag = if node.is(STRIKE) { "del" } else { "u" };
                    out.push(leaf(Kind::HtmlInline(format!("<{tag}>"))));
                    self.tree(&children, single_line, out);
                    out.push(leaf(Kind::HtmlInline(format!("</{tag}>"))));
                    continue;
                }
                _ => {
                    self.tree(&children, single_line, out);
                    continue;
                }
            };
            let mut inner = Vec::new();
            if !matches!(
                kind,
                Kind::Code(_) | Kind::HtmlInline(_) | Kind::FootnoteReference { .. }
            ) {
                self.tree(&children, single_line, &mut inner);
            }
            let attrs = matches!(kind, Kind::Code(_) | Kind::Link { .. } | Kind::Image { .. })
                .then(|| author_attributes(node).0)
                .filter(|attributes| ext && !attributes.is_empty())
                .map(Box::new);
            out.push(Node {
                kind,
                span: 0..0,
                children: inner,
                attrs,
            });
        }
    }

    /// Add the tree of `node` to `out` if it is one of the superset's
    /// inline kinds (math, a span, and in `gfmx@1` underline), as it is
    /// written; returns whether it was.
    fn superset_tree(&self, node: NodeRef<'_>, single_line: bool, out: &mut Vec<Node>) -> bool {
        let ext = self.flavor.ext();
        let raw = |html: &str| leaf(Kind::HtmlInline(html.to_owned()));
        match node.kind() {
            MATH => {
                let tex = node.own_literal().unwrap_or("");
                let display = node.bool_attr("display") == Some(true);
                if !ext {
                    push_text(out, "$");
                    if tex.is_empty() || tex.contains(['\n', '\r']) {
                        out.push(raw("<code>"));
                        push_text(out, tex);
                        out.push(raw("</code>"));
                    } else {
                        out.push(leaf(Kind::Code(tex.to_owned())));
                    }
                    push_text(out, "$");
                } else if math_writable(tex, display) {
                    out.push(leaf(Kind::Math {
                        display,
                        tex: tex.to_owned(),
                    }));
                } else {
                    let (open, close) = math_html_parts(display);
                    out.push(raw(open));
                    push_text(out, &math_text(tex, display));
                    out.push(raw(close));
                }
                true
            }
            SPAN | UNDERLINE if ext => {
                let attributes = if node.is(UNDERLINE) {
                    Attributes {
                        classes: vec!["underline".to_owned()],
                        ..Attributes::default()
                    }
                } else {
                    author_attributes(node).0
                };
                let children: Vec<NodeRef<'_>> = node.children().collect();
                let mut inner = Vec::new();
                self.tree(&children, single_line, &mut inner);
                if attributes.is_empty() {
                    out.push(raw("<span>"));
                    out.extend(inner);
                    out.push(raw("</span>"));
                } else {
                    let mut span = leaf(Kind::Span);
                    span.children = inner;
                    span.attrs = Some(Box::new(attributes));
                    out.push(span);
                }
                true
            }
            SPAN => {
                let children: Vec<NodeRef<'_>> = node.children().collect();
                out.push(raw("<span>"));
                self.tree(&children, single_line, out);
                out.push(raw("</span>"));
                true
            }
            _ => false,
        }
    }

    /// How `written`, read back as a paragraph's text, renders compared
    /// with `nodes`. The block phase strips each line's leading spaces and
    /// tabs and the ends of the whole text before the inline phase sees it.
    fn reads_back(&self, nodes: &[NodeRef<'_>], written: &str, single_line: bool) -> ReadBack {
        let mut expected = Vec::new();
        self.tree(nodes, single_line, &mut expected);
        let subject: Vec<&str> = written
            .split('\n')
            .map(|line| line.trim_start_matches([' ', '\t']))
            .collect();
        let subject = subject.join("\n");
        let subject = subject.trim_matches([' ', '\t', '\n', '\x0b', '\x0c', '\r']);
        self.compare(expected, subject)
    }

    /// How `subject`, read as a paragraph's inline text, renders compared
    /// with the tree `expected`. GFM reads footnote references against the
    /// labels `expected` refers to, and numbers them later, so numbers are
    /// not compared.
    fn compare(&self, mut expected: Vec<Node>, subject: &str) -> ReadBack {
        let map = SourceMap {
            segs: &[(0, 0)],
            base: 0,
        };
        let mut footnotes = FootnoteMap::new();
        if self.flavor.gfm() {
            footnote_labels(&expected, &mut footnotes);
        }
        let cx = inlines::Context {
            refmap: &RefMap::new(),
            reference_budget: &std::cell::Cell::new(0),
            footnotes: &footnotes,
            flavor: self.flavor,
        };
        let mut parsed = inlines::parse(subject, &map, &cx, &mut None);
        unnumber(&mut expected);
        unnumber(&mut parsed);
        if paragraph_html(expected.clone(), self.flavor)
            == paragraph_html(parsed.clone(), self.flavor)
        {
            return ReadBack::Same;
        }
        if self.flavor.gfm()
            && paragraph_html(without_mailto(expected), self.flavor)
                == paragraph_html(without_mailto(parsed), self.flavor)
        {
            return ReadBack::Emails;
        }
        ReadBack::Different
    }

    /// What the node after `nodes[index]` starts with, or `after` at the end.
    fn next_edge(&self, nodes: &[NodeRef<'_>], index: usize, context: Context) -> Edge {
        let Some(&next) = nodes.get(index + 1) else {
            return context.after;
        };
        if let Some((text, end)) = self.text_run(nodes, index + 1) {
            if text.is_empty() {
                return self.next_edge(nodes, end - 1, context);
            }
            let line_end = Self::ends_line(nodes, end - 1, context);
            return match context.escapes {
                Escapes::Minimal => {
                    escape::first_written(&text, line_end, self.flavor).unwrap_or(Edge::Punct)
                }
                Escapes::Full => {
                    let mut written = String::new();
                    escape_text(&text, false, line_end, &mut written);
                    written.chars().next().map_or(Edge::Punct, Edge::Char)
                }
            };
        }
        let gfm = self.flavor.gfm();
        let ext = self.flavor.ext();
        match next.kind() {
            SOFT_BREAK | HARD_BREAK if context.single_line => Edge::Char(' '),
            SOFT_BREAK => LINE,
            HARD_BREAK => Edge::Char('\\'),
            CODE => Edge::Char('`'),
            LINK => match self.link_form(nodes, index + 1, context) {
                LinkForm::Bare(text) => text.chars().next().map_or(Edge::Punct, Edge::Char),
                LinkForm::Angle | LinkForm::Raw => Edge::Char('<'),
                LinkForm::Inline => Edge::Char('['),
            },
            IMAGE => Edge::Char('!'),
            HTML_INLINE => next
                .own_literal()
                .and_then(|html| html.chars().next())
                .map_or(Edge::Punct, Edge::Char),
            FOOTNOTE_REFERENCE if gfm => Edge::Char('['),
            SPAN | UNDERLINE if ext => Edge::Char('['),
            FOOTNOTE_REFERENCE | SPAN | UNDERLINE => Edge::Char('<'),
            STRIKE if !gfm => Edge::Char('<'),
            MATH if !ext => Edge::Char('$'),
            MATH => {
                let tex = next.own_literal().unwrap_or("");
                if math_writable(tex, next.bool_attr("display") == Some(true)) {
                    Edge::Char('$')
                } else {
                    Edge::Char('<')
                }
            }
            _ => Edge::Punct,
        }
    }

    /// The literals of the run of text nodes from `nodes[index]`, written
    /// as one text, and the index after the run; `None` if `nodes[index]`
    /// is not text.
    fn text_run(&self, nodes: &[NodeRef<'_>], index: usize) -> Option<(String, usize)> {
        let mut end = index;
        let mut text = String::new();
        while let Some(&node) = nodes.get(end)
            && let Some(literal) = self.as_text(node)
        {
            text.push_str(literal);
            end += 1;
        }
        (end > index).then_some((text, end))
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

    /// Write `text`, the literals of the run of text nodes `nodes[run]`,
    /// escaped. `before` is what is written before it.
    fn text(
        &self,
        text: &str,
        nodes: &[NodeRef<'_>],
        run: std::ops::Range<usize>,
        before: Edge,
        context: Context,
        out: &mut String,
    ) {
        let line_start = Self::starts_line(nodes, run.start, context);
        let line_end = Self::ends_line(nodes, run.end - 1, context);
        // A digit right after math would keep its closing `$`
        // from closing it, so it is written as a reference.
        let after_math = self.flavor.ext()
            && run.start > 0
            && nodes[run.start - 1].is(MATH)
            && text.starts_with(|c: char| c.is_ascii_digit());
        let mut chars = text.chars();
        let mut before = before;
        if after_math && let Some(digit) = chars.next() {
            push_reference(digit, out);
            before = Edge::Char(';');
        }
        let line_start = line_start && !after_math;
        match context.escapes {
            Escapes::Full => escape_text(chars.as_str(), line_start, line_end, out),
            Escapes::Minimal => {
                let line = if !context.opens || !line_start {
                    Line::Inline
                } else if run.start == 0 {
                    Line::First
                } else {
                    Line::Next
                };
                let around = Around {
                    before,
                    after: self.next_edge(nodes, run.end - 1, context),
                    line_start,
                    line_end,
                    line,
                    bracketed: context.bracketed,
                    task_line: context.task_line,
                };
                escape::minimal(chars.as_str(), around, self.flavor, out);
            }
        }
        // Before a line break, the reader trims the spaces of the
        // last text, character references included; one more space
        // is written for it to trim.
        if line_end
            && text.ends_with(' ')
            && !context.single_line
            && nodes.get(run.end).is_some_and(|next| next.is(SOFT_BREAK))
        {
            out.push_str("&#32;");
        }
    }

    fn inlines(&mut self, nodes: &[NodeRef<'_>], context: Context, out: &mut String) {
        let start = out.len();
        let mut index = 0;
        while index < nodes.len() {
            let node = nodes[index];
            let before = match out[start..].chars().next_back() {
                // An escaped `~` is no part of a run of them. `~` has no
                // other character to stand in for it, as `*` and `_` do
                // for each other, so a run may follow it.
                Some('~') if ends_escaped(&out[start..]) => Edge::Punct,
                Some(c) => Edge::Char(c),
                None => context.before,
            };
            if let Some((text, end)) = self.text_run(nodes, index) {
                for &node in &nodes[index..end] {
                    if node.is(HTML_INLINE) {
                        self.emission.lose(
                            node,
                            "GFM's tag filter disables this tag; CommonMark has none, \
                             so it is written as text, which shows it as GFM does",
                        );
                    }
                }
                let text_before = match out[start..].chars().next_back() {
                    Some(c) => Edge::Char(c),
                    None => context.before,
                };
                self.text(&text, nodes, index..end, text_before, context, out);
                index = end;
                continue;
            }
            let at = index;
            index += 1;
            match node.kind() {
                SOFT_BREAK if context.single_line => out.push(' '),
                SOFT_BREAK => {
                    // A line holding nothing else would be blank and end
                    // the paragraph; a space reference keeps it, and the
                    // reader trims it before the break.
                    if Self::starts_line(nodes, at, context) {
                        out.push_str("&#32;");
                    }
                    out.push('\n');
                }
                HARD_BREAK => {
                    if context.single_line {
                        out.push(' ');
                    } else if at + 1 == nodes.len() && context.block {
                        self.emission
                            .lose(node, "a line break at the end of a paragraph is dropped");
                    } else {
                        out.push_str("\\\n");
                    }
                }
                CODE => self.code(node, before, context.escapes, out),
                HTML_INLINE => {
                    let html = node.own_literal().unwrap_or("");
                    if self.flavor.gfm()
                        && node.bool_attr("tagfilter") != Some(true)
                        && matches!(tagfilter_inline(html), Cow::Owned(_))
                    {
                        self.emission.lose(node, TAG_FILTER_NOTE);
                    }
                    out.push_str(html);
                }
                UNDERLINE if self.flavor.ext() => {
                    self.bracketed(node, "{.underline}", context, out);
                }
                EMPH | STRONG | STRIKE | UNDERLINE => {
                    let after = self.next_edge(nodes, at, context);
                    self.emphasis(node, before, after, context, out);
                }
                SPAN => self.span(node, context, out),
                MATH => self.math(node, context.escapes, out),
                LINK => {
                    let form = self.link_form(nodes, at, context);
                    self.link(node, form, context, out);
                }
                IMAGE => self.image(node, context.escapes, out),
                FOOTNOTE_REFERENCE => self.footnote_reference(node, out),
                _ => {
                    if !is_inline(node) && node.kind() != ITEM {
                        self.emission
                            .lose(node, "a block inside a paragraph is written as its text");
                    }
                    let children = self.emission.content_children(node);
                    let inner = Context {
                        before,
                        after: self.next_edge(nodes, at, context),
                        block: false,
                        ..context
                    };
                    self.inlines(&children, inner, out);
                }
            }
        }
    }

    /// Write a footnote reference: `[^label]` in GFM, and in CommonMark the
    /// raw HTML it renders to.
    fn footnote_reference(&mut self, node: NodeRef<'_>, out: &mut String) {
        if self.flavor.gfm() {
            let label = node.str_attr("label").unwrap_or("");
            if !footnote_label_ok(label) {
                self.emission.lose(node, LABEL_NOTE);
            }
            out.push_str("[^");
            out.push_str(label);
            out.push(']');
        } else {
            self.emission.lose(
                node,
                "a footnote reference is written as raw HTML, which reads back as html-inline",
            );
            out.push_str(self.emission.render_html(node).trim_end_matches('\n'));
        }
    }

    /// Report what in an image's description, which is written as plain
    /// text, the graph holds and the text does not: underline, a footnote
    /// reference, and in CommonMark strike-through.
    fn lose_marks_in_alt(&mut self, image: NodeRef<'_>) {
        let mut stack: Vec<NodeRef<'_>> = image.children().collect();
        while let Some(node) = stack.pop() {
            if (node.is(STRIKE) && !self.flavor.gfm()) || node.is(UNDERLINE) {
                self.emission
                    .lose(node, "written as plain text in an image's description");
            } else if node.is(FOOTNOTE_REFERENCE) {
                self.emission.lose(
                    node,
                    "a footnote reference in an image's description is not written",
                );
            }
            stack.extend(node.children());
        }
    }

    /// How the link `nodes[index]` is written. A link in a link's text (an
    /// autolink can be) would end the outer one, so it is raw HTML. With
    /// the minimal escapes, a link whose only text is its destination, as
    /// an autolink reads it, is written as that text where GFM links it
    /// the same (see [`Self::bare_fits`]), else as an autolink `<…>` if
    /// that reads back; other links are written inline.
    fn link_form(&self, nodes: &[NodeRef<'_>], index: usize, context: Context) -> LinkForm {
        let node = nodes[index];
        if context.in_link {
            return LinkForm::Raw;
        }
        if context.escapes == Escapes::Full {
            return LinkForm::Inline;
        }
        let Some(text) = self.autolink_text(node) else {
            return LinkForm::Inline;
        };
        if self.flavor.gfm() && self.bare_fits(nodes, index, context, text) {
            let mut expected = Vec::new();
            self.tree(&[node], true, &mut expected);
            push_text(&mut expected, " x");
            if self.compare(expected, &format!("{text} x")) == ReadBack::Same {
                return LinkForm::Bare(text.to_owned());
            }
        }
        if self.reads_back(&[node], &format!("<{text}>"), true) == ReadBack::Same {
            return LinkForm::Angle;
        }
        LinkForm::Inline
    }

    /// The text of a link that might be written as an autolink: its one
    /// child, text with no whitespace, and it has no title and no
    /// attributes to write.
    fn autolink_text<'v>(&self, node: NodeRef<'v>) -> Option<&'v str> {
        if !node.str_attr("title").unwrap_or("").is_empty()
            || (self.flavor.ext() && !author_attributes(node).0.is_empty())
        {
            return None;
        }
        let children = self.emission.content_children(node);
        let [child] = children.as_slice() else {
            return None;
        };
        let text = child.literal()?;
        (!text.is_empty() && !text.contains(char::is_whitespace)).then_some(text)
    }

    /// Whether GFM would read `text`, a URL or an email address written
    /// for the link `nodes[index]`, as starting and ending where the link
    /// does: after the start of a line, a space, a tab or `(`, and before
    /// the end of a line, a space or a tab, or punctuation GFM leaves out
    /// of such a link (`.,:!?'"`, and `)` where `text` has no `(`) and
    /// then one of those.
    fn bare_fits(&self, nodes: &[NodeRef<'_>], index: usize, context: Context, text: &str) -> bool {
        let before = match index.checked_sub(1) {
            None => context.before,
            Some(previous) => self.end_edge(nodes[previous], context),
        };
        if !matches!(before, Edge::Char(' ' | '\t' | '\n' | '(')) {
            return false;
        }
        match nodes.get(index + 1) {
            None => matches!(context.after, Edge::Char(' ' | '\t' | '\n')),
            Some(next) if next.is(SOFT_BREAK) => true,
            Some(next) if next.is(HARD_BREAK) => context.single_line,
            Some(_) => {
                let Some((after, end)) = self.text_run(nodes, index + 1) else {
                    return false;
                };
                let left_out: &[char] = if text.contains('(') {
                    &['.', ',', ':', '!', '?', '\'', '"']
                } else {
                    &['.', ',', ':', '!', '?', '\'', '"', ')']
                };
                let rest = after.trim_start_matches(left_out);
                // Spaces that end a line are written as references, which
                // GFM would take into the link.
                let ends_line = Self::ends_line(nodes, end - 1, context);
                if rest.is_empty() {
                    ends_line
                } else {
                    rest.starts_with([' ', '\t'])
                        && (!ends_line || !rest.trim_start_matches([' ', '\t']).is_empty())
                }
            }
        }
    }

    /// What `node`, written, ends with, as far as [`Self::bare_fits`]
    /// needs to know: a text's last character, a line end, or
    /// punctuation.
    fn end_edge(&self, node: NodeRef<'_>, context: Context) -> Edge {
        if let Some(text) = self.as_text(node) {
            return text.chars().next_back().map_or(Edge::Punct, Edge::Char);
        }
        match node.kind() {
            SOFT_BREAK | HARD_BREAK if context.single_line => Edge::Char(' '),
            SOFT_BREAK | HARD_BREAK => LINE,
            _ => Edge::Punct,
        }
    }

    /// Write a link as `form` says.
    fn link(&mut self, node: NodeRef<'_>, form: LinkForm, context: Context, out: &mut String) {
        let children = self.emission.content_children(node);
        let spec = self.spec(node);
        match form {
            LinkForm::Bare(text) => {
                out.push_str(&text);
                return;
            }
            LinkForm::Angle => {
                out.push('<');
                out.push_str(self.autolink_text(node).unwrap_or(""));
                out.push('>');
                return;
            }
            LinkForm::Inline => {}
            LinkForm::Raw => {
                if !spec.is_empty() {
                    self.emission.lose(
                        node,
                        "a link inside a link's text is written as raw HTML <a>, which cannot \
                         take attributes",
                    );
                }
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
        }
        out.push('[');
        let inner = Context {
            before: Edge::Char('['),
            after: Edge::Char(']'),
            block: false,
            in_link: true,
            bracketed: true,
            ..context
        };
        self.inlines(&children, inner, out);
        out.push(']');
        self.destination(node, context.escapes, out);
        out.push_str(&spec);
    }

    /// Write `node`'s children in brackets, then `spec`: a `gfmx@1`
    /// bracketed span.
    fn bracketed(&mut self, node: NodeRef<'_>, spec: &str, context: Context, out: &mut String) {
        let children = self.emission.content_children(node);
        out.push('[');
        let inner = Context {
            before: Edge::Char('['),
            after: Edge::Char(']'),
            block: false,
            bracketed: true,
            ..context
        };
        self.inlines(&children, inner, out);
        out.push(']');
        out.push_str(spec);
    }

    /// Write a span: in `gfmx@1` a bracketed span, `{class=""}` if it has
    /// no attributes; in GFM and CommonMark raw `<span>` and `</span>`
    /// around its children.
    fn span(&mut self, node: NodeRef<'_>, context: Context, out: &mut String) {
        let spec = self.spec(node);
        let spec = self.bare_spec(spec);
        if !spec.is_empty() {
            self.bracketed(node, &spec, context, out);
            return;
        }
        self.emission.lose(
            node,
            "a span is written as raw HTML <span>…</span>, which reads back as html-inline",
        );
        let children = self.emission.content_children(node);
        out.push_str("<span>");
        let inner = Context {
            before: Edge::Char('>'),
            after: Edge::Char('<'),
            block: false,
            ..context
        };
        self.inlines(&children, inner, out);
        out.push_str("</span>");
    }

    /// Write math: in `gfmx@1`, between dollars where it reads back, else
    /// as the raw HTML it renders to with its TeX as text; in GFM and
    /// CommonMark as GitHub writes it, `` $`…`$ ``.
    fn math(&mut self, node: NodeRef<'_>, escapes: Escapes, out: &mut String) {
        let tex = node.own_literal().unwrap_or("");
        let display = node.bool_attr("display") == Some(true);
        if !self.flavor.ext() {
            self.emission.lose(
                node,
                "math is written as GitHub writes it, $`…`$, which reads back as text and code",
            );
            out.push('$');
            self.code_span(tex, Edge::Char('$'), escapes, out);
            out.push('$');
            return;
        }
        if math_writable(tex, display) {
            let dollars = if display { "$$" } else { "$" };
            out.push_str(dollars);
            out.push_str(tex);
            out.push_str(dollars);
            return;
        }
        self.emission.lose(
            node,
            "this TeX would not read back between dollars; it is written as the raw HTML \
             math renders to, which reads back as html-inline and text",
        );
        let (open, close) = math_html_parts(display);
        out.push_str(open);
        self.raw_text(&math_text(tex, display), escapes, out);
        out.push_str(close);
    }

    /// Write `text` escaped between raw HTML tags, `>` before it and `<`
    /// after.
    fn raw_text(&self, text: &str, escapes: Escapes, out: &mut String) {
        match escapes {
            Escapes::Minimal => {
                let around = Around {
                    before: Edge::Char('>'),
                    after: Edge::Char('<'),
                    line_start: false,
                    line_end: false,
                    line: Line::Inline,
                    bracketed: false,
                    task_line: false,
                };
                escape::minimal(text, around, self.flavor, out);
            }
            Escapes::Full => escape_text(text, false, false, out),
        }
    }

    /// Write display math alone in a paragraph, for GFM and CommonMark, as
    /// GitHub writes it: a fenced code block whose info string is `math`.
    fn math_block(&mut self, math: NodeRef<'_>) -> Vec<String> {
        self.emission.lose(
            math,
            "display math is written as GitHub writes it, a fenced `math` code block, \
             which reads back as code-block",
        );
        let tex = math.own_literal().unwrap_or("");
        if tex.contains('\r') {
            self.emission
                .lose(math, "a carriage return in a code block ends a line");
        }
        let fence = "`".repeat((longest_run(tex, '`') + 1).max(3));
        let mut lines = vec![format!("{fence}math")];
        if !tex.is_empty() {
            lines.extend(tex.split('\n').map(str::to_owned));
        }
        lines.push(fence);
        lines
    }

    /// Write a code span and its attributes, or raw `<code>` tags, which
    /// cannot take them.
    fn code(&mut self, node: NodeRef<'_>, before: Edge, escapes: Escapes, out: &mut String) {
        let spec = self.spec(node);
        let span = self.code_span(node.own_literal().unwrap_or(""), before, escapes, out);
        if span {
            out.push_str(&spec);
        } else if !spec.is_empty() {
            self.emission.lose(
                node,
                "this code is written as raw HTML <code>, which cannot take attributes",
            );
        }
    }

    /// Write an image: its alt text in `![…]`, its destination and its
    /// attributes.
    fn image(&mut self, node: NodeRef<'_>, escapes: Escapes, out: &mut String) {
        let spec = self.spec(node);
        self.lose_marks_in_alt(node);
        out.push_str("![");
        let alt = alt_text(node);
        match escapes {
            Escapes::Minimal => {
                let around = Around {
                    before: Edge::Char('['),
                    after: Edge::Char(']'),
                    line_start: false,
                    line_end: false,
                    line: Line::Inline,
                    bracketed: true,
                    task_line: false,
                };
                escape::minimal(&alt, around, self.flavor, out);
            }
            Escapes::Full => escape_text(&alt, false, false, out),
        }
        out.push(']');
        self.destination(node, escapes, out);
        out.push_str(&spec);
    }

    /// Write emphasis or strike-through with delimiters if they read back,
    /// else as raw tags.
    fn emphasis(
        &mut self,
        node: NodeRef<'_>,
        before: Edge,
        after: Edge,
        context: Context,
        out: &mut String,
    ) {
        const STARS: &[char] = &['*', '_'];
        const TILDES: &[char] = &['~'];
        let gfm = self.flavor.gfm();
        let (run, chars, open, close) = match node.kind() {
            EMPH => (1, STARS, "<em>", "</em>"),
            STRONG => (2, STARS, "<strong>", "</strong>"),
            STRIKE if gfm => (context.tildes, TILDES, "<del>", "</del>"),
            STRIKE => (0, TILDES, "<del>", "</del>"),
            _ => (0, TILDES, "<u>", "</u>"),
        };
        let children = self.emission.content_children(node);
        let inner_context = Context {
            before: Edge::Punct,
            after: Edge::Punct,
            block: false,
            tildes: if gfm && node.is(STRIKE) {
                3 - context.tildes
            } else {
                context.tildes
            },
            ..context
        };
        let mut inner = String::new();
        self.inlines(&children, inner_context, &mut inner);
        let chosen = match context.style {
            _ if run == 0 => None,
            Style::Stars => delimiter(chars, before, &inner, after, false),
            Style::Raw if !node.is(STRIKE) => None,
            Style::Strict | Style::Raw => delimiter(chars, before, &inner, after, true),
        };
        if let Some(c) = chosen {
            let delimiters = c.to_string().repeat(run);
            out.push_str(&delimiters);
            out.push_str(&inner);
            out.push_str(&delimiters);
        } else {
            if run == 0 || node.is(STRIKE) {
                self.emission.lose(
                    node,
                    format!("written as raw HTML {open}…{close}, which reads back as html-inline"),
                );
            }
            out.push_str(open);
            out.push_str(&inner);
            out.push_str(close);
        }
    }

    /// Write a code span. A span right after another span's closing
    /// backtick would merge with it, and an empty span or one with a line
    /// ending cannot be written as one, so those are written as raw
    /// `<code>` tags around escaped text.
    ///
    /// Returns whether it was written as a code span.
    fn code_span(&self, code: &str, before: Edge, escapes: Escapes, out: &mut String) -> bool {
        if code.is_empty() || code.contains(['\n', '\r']) || before == Edge::Char('`') {
            out.push_str("<code>");
            self.raw_text(code, escapes, out);
            out.push_str("</code>");
            return false;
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
        true
    }

    /// Write `(destination "title")` for a link or image. With the
    /// minimal escapes the destination, percent-encoded as the reader
    /// would, holds no space or `<`, so it is written as it is: `&` that
    /// starts a character reference is escaped, and parentheses unless
    /// they balance. An empty destination before a title is `<>`. The
    /// title is quoted with `"`, or `'` if it holds `"` and no `'`; that
    /// quote, `\\` before punctuation and `&` that starts a reference are
    /// escaped. With every escape, the destination is `<…>` and every
    /// punctuation character is escaped.
    fn destination(&mut self, node: NodeRef<'_>, escapes: Escapes, out: &mut String) {
        let destination = node.str_attr("destination").unwrap_or("");
        let normalized = normalize_uri(destination);
        if normalized != destination {
            self.emission
                .lose(node, "the link destination is written percent-encoded");
        }
        let title = node.str_attr("title").unwrap_or("");
        if escapes == Escapes::Minimal {
            out.push('(');
            write_destination(&normalized, !title.is_empty(), out);
            if !title.is_empty() {
                out.push(' ');
                write_title(title, out);
            }
            out.push(')');
            return;
        }
        out.push_str("(<");
        for c in normalized.chars() {
            if c.is_ascii_punctuation() {
                out.push('\\');
            }
            out.push(c);
        }
        out.push('>');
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
