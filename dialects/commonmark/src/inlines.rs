//! Inline phase: turn the text of a paragraph or heading into inline nodes
//! (spec appendix, "Phase 2: inline structure").
//!
//! For GFM it also reads strikethrough (`~text~`, `~~text~~`), extended
//! autolinks (`src/autolink.rs`) and footnote references (`[^label]`), as
//! cmark-gfm 0.29.0.gfm.14 does. Every GFM branch is behind `gfm`.
//!
//! For `gfmx@1` it also reads, as pandoc 3.11 does, attributes after an
//! inline (`*a*{.x}`, `` `c`{.rust} ``, `[l](u){#i}`), bracketed spans
//! (`[text]{.class}`), the attributes of the link reference definition a
//! link uses, and TeX math (`$…$`, `$$…$$`, `src/math.rs`). Every such
//! branch is behind `ext`.
//!
//! A run of attributes is read where it is written and applied once
//! emphasis and links are resolved, to the inline just before it: a code
//! span, link, image or span takes them; anything else is wrapped in a
//! span that takes them (pandoc's `wrapper=1`), and of text only the last
//! word, the last run of spaces, or the last other character is wrapped.
//! A run with nothing before it stays text (deviation 1 of the plan).

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;

use crate::attrs::{Attributes, Scanner};
use crate::autolink::{self, DomainScan};
use crate::footnote::{FootnoteMap, footnote_key};
use crate::math::MathScanner;
use crate::scan::{
    decode_entity, is_ascii_punct, is_punct, is_unicode_ws, normalize_label, normalize_uri,
    scan_html_inline, scan_link_destination, scan_link_label, scan_link_title, skip_spnl,
};
use crate::{Cite, Flavor, Kind, Node};
use liminal_dialect::limits::MAX_NESTING;

/// One link reference definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reference {
    /// The destination, percent-encoded.
    pub(crate) destination: String,
    /// The title, or empty.
    pub(crate) title: String,
    /// The attributes written after the definition (`gfmx@1`), which every
    /// link that uses it takes after its own.
    pub(crate) attrs: Option<Box<Attributes>>,
}

/// Link reference definitions by normalized label.
pub(crate) type RefMap = HashMap<String, Reference>;

/// `gfmx@1`: how many attributes (an id, a class or a pair each) the
/// links of one document may take from reference definitions in all. A
/// link past it takes none from its definition, only its own. Without it,
/// N links to a definition with N classes hold N² of them, which every
/// later stage copies; as `table::MAX_AUTOCOMPLETED_CELLS` bounds the
/// cells a table fills in.
pub(crate) const MAX_REFERENCE_ATTRIBUTES: usize = 0x8_0000;

/// What the inline phase needs to know of the document around a leaf
/// block.
pub(crate) struct Context<'a> {
    /// The document's link reference definitions.
    pub(crate) refmap: &'a RefMap,
    /// `gfmx@1`: how many more attributes links may take from reference
    /// definitions (see [`MAX_REFERENCE_ATTRIBUTES`]).
    pub(crate) reference_budget: &'a Cell<usize>,
    /// The document's footnote definitions (GFM).
    pub(crate) footnotes: &'a FootnoteMap,
    /// CommonMark, or GFM with its inline extensions.
    pub(crate) flavor: Flavor,
}

/// Maps offsets in a leaf block's inline text back to source offsets.
pub(crate) struct SourceMap<'a> {
    /// `(offset in block content, offset in source)` at the start of each line.
    pub(crate) segs: &'a [(usize, usize)],
    /// Offset of the inline text within the block content.
    pub(crate) base: usize,
}

impl SourceMap<'_> {
    fn at(&self, pos: usize) -> usize {
        let content = self.base + pos;
        let after = self.segs.partition_point(|seg| seg.0 <= content);
        match after.checked_sub(1).and_then(|i| self.segs.get(i)) {
            Some(&(content_at, source_at)) => source_at + (content - content_at),
            None => content,
        }
    }

    fn range(&self, start: usize, end: usize) -> Range<usize> {
        let source_start = self.at(start);
        let source_end = if end > start {
            self.at(end - 1) + 1
        } else {
            source_start
        };
        source_start..source_end
    }
}

const NONE: usize = usize::MAX;

/// The longest run of tildes cmark-gfm reads as one; a longer run is read
/// in runs of this length. Only runs of one or two strike through.
const MAX_TILDES: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IKind {
    Root,
    Text,
    SoftBreak,
    HardBreak,
    Code,
    Emph,
    Strong,
    Link,
    Image,
    HtmlInline,
    /// GFM strikethrough.
    Strike,
    /// Source text kept as written: an unknown footnote reference. Its
    /// text is the subject's bytes from `start` to `end`, taken only when
    /// the tree is built, so that nested ones are copied once.
    Raw,
    /// A GFM footnote reference. Its literal is the definition's label.
    FootnoteRef,
    /// A `gfmx@1` span: bracketed, or wrapped around an inline by the
    /// attributes after it.
    Span,
    /// `gfmx@1` inline math, `$…$`. Its literal is the TeX.
    Math,
    /// `gfmx@1` display math, `$$…$$`. Its literal is the TeX.
    DisplayMath,
    /// A `gfmx@1` citation, `[@key]`. Its cites are kept apart, in
    /// [`Parser::cites`].
    Citation,
    /// A run of attributes, `{…}`, not yet applied to the inline before
    /// it. None is left once the inline phase is done.
    Attrs,
}

impl IKind {
    /// Whether the node counts toward [`MAX_NESTING`].
    fn nests(self) -> bool {
        matches!(
            self,
            IKind::Emph | IKind::Strong | IKind::Strike | IKind::Link | IKind::Image | IKind::Span
        )
    }
}

struct INode {
    kind: IKind,
    literal: String,
    destination: String,
    title: String,
    start: usize,
    end: usize,
    parent: usize,
    prev: usize,
    next: usize,
    first: usize,
    last: usize,
    /// The attributes written on the node (`gfmx@1`).
    attrs: Option<Box<Attributes>>,
    /// A run of delimiters left as text: attributes after it wrap all of
    /// it, not its last character.
    whole: bool,
}

struct Delim {
    cc: u8,
    num: usize,
    orig: usize,
    node: usize,
    prev: Option<usize>,
    next: Option<usize>,
    can_open: bool,
    can_close: bool,
}

#[allow(clippy::struct_field_names)] // found by clippy 1.97; left as it is in this change
struct Bracket {
    node: usize,
    prev_delim: Option<usize>,
    index: usize,
    image: bool,
    bracket_after: bool,
}

struct Parser<'a> {
    s: &'a str,
    pos: usize,
    nodes: Vec<INode>,
    delims: Vec<Delim>,
    top: Option<usize>,
    brackets: Vec<Bracket>,
    refmap: &'a RefMap,
    reference_budget: &'a Cell<usize>,
    footnotes: &'a FootnoteMap,
    /// GFM's inline extensions are on.
    gfm: bool,
    /// The last host name scan of a `www.` autolink, which later `www.`s
    /// in the same name reuse.
    domain: Option<DomainScan>,
    /// For each backtick run length, where the last run of that length
    /// starts. Built on first use. An opener at or after that position has
    /// no closer, which keeps code spans linear.
    last_backtick_run: Option<HashMap<usize, usize>>,
    /// Link openers in `brackets` below this index are inactive: a link
    /// was matched after them, and a link cannot hold a link. Keeping the
    /// boundary, not a flag on each opener, spares each matched link a walk
    /// over the image openers left open below it.
    link_floor: usize,
    /// The superset's inline extensions are on (`gfmx@1`).
    ext: bool,
    /// Reads attribute runs, built on first use.
    attributes: Option<Scanner<'a>>,
    /// Reads math, built on first use.
    math: Option<MathScanner>,
    /// The attribute runs read, in order, to apply once the subject is
    /// read.
    markers: Vec<usize>,
    /// The cites of each citation, by its node, each with its range.
    cites: HashMap<usize, Vec<(Range<usize>, Cite)>>,
}

/// Parse the inline content `subject` of one leaf block, in the document
/// `cx` describes. Emphasis, links and images nested more than
/// [`MAX_NESTING`] deep are read as their source text, and `deep` records
/// the source offset of the first one.
pub(crate) fn parse(
    subject: &str,
    map: &SourceMap<'_>,
    cx: &Context<'_>,
    deep: &mut Option<usize>,
) -> Vec<Node> {
    let mut parser = Parser {
        s: subject,
        pos: 0,
        nodes: Vec::new(),
        delims: Vec::new(),
        top: None,
        brackets: Vec::new(),
        refmap: cx.refmap,
        reference_budget: cx.reference_budget,
        footnotes: cx.footnotes,
        gfm: cx.flavor.gfm(),
        domain: None,
        last_backtick_run: None,
        link_floor: 0,
        ext: cx.flavor.ext(),
        attributes: None,
        math: None,
        markers: Vec::new(),
        cites: HashMap::new(),
    };
    parser.new_node(IKind::Root, String::new(), 0, subject.len());
    while parser.pos < subject.len() {
        parser.parse_inline();
    }
    parser.process_emphasis(None);
    parser.apply_attributes();
    parser.build(0, map, 0, false, deep)
}

impl Parser<'_> {
    fn new_node(&mut self, kind: IKind, literal: String, start: usize, end: usize) -> usize {
        self.nodes.push(INode {
            kind,
            literal,
            destination: String::new(),
            title: String::new(),
            start,
            end,
            parent: NONE,
            prev: NONE,
            next: NONE,
            first: NONE,
            last: NONE,
            attrs: None,
            whole: false,
        });
        self.nodes.len() - 1
    }

    fn append_child(&mut self, parent: usize, child: usize) {
        let last = self.nodes[parent].last;
        self.nodes[child].parent = parent;
        self.nodes[child].prev = last;
        self.nodes[child].next = NONE;
        if last == NONE {
            self.nodes[parent].first = child;
        } else {
            self.nodes[last].next = child;
        }
        self.nodes[parent].last = child;
    }

    fn unlink(&mut self, node: usize) {
        let INode {
            parent, prev, next, ..
        } = self.nodes[node];
        if prev == NONE {
            if parent != NONE {
                self.nodes[parent].first = next;
            }
        } else {
            self.nodes[prev].next = next;
        }
        if next == NONE {
            if parent != NONE {
                self.nodes[parent].last = prev;
            }
        } else {
            self.nodes[next].prev = prev;
        }
        let n = &mut self.nodes[node];
        n.parent = NONE;
        n.prev = NONE;
        n.next = NONE;
    }

    fn insert_after(&mut self, node: usize, new: usize) {
        let parent = self.nodes[node].parent;
        let next = self.nodes[node].next;
        self.nodes[new].parent = parent;
        self.nodes[new].prev = node;
        self.nodes[new].next = next;
        self.nodes[node].next = new;
        if next == NONE {
            if parent != NONE {
                self.nodes[parent].last = new;
            }
        } else {
            self.nodes[next].prev = new;
        }
    }

    /// Append a node to the root.
    fn push(&mut self, kind: IKind, literal: String, start: usize, end: usize) -> usize {
        let node = self.new_node(kind, literal, start, end);
        self.append_child(0, node);
        node
    }

    fn push_text(&mut self, start: usize, end: usize) -> usize {
        let literal = self.s[start..end].to_owned();
        self.push(IKind::Text, literal, start, end)
    }

    fn peek(&self) -> Option<u8> {
        self.s.as_bytes().get(self.pos).copied()
    }

    fn parse_inline(&mut self) {
        let start = self.pos;
        let handled = match self.s.as_bytes()[start] {
            b'\n' => self.parse_newline(),
            b'\\' => self.parse_backslash(),
            b'`' => self.parse_backticks(),
            c @ (b'*' | b'_') => self.handle_delim(c),
            b'~' if self.gfm => self.handle_delim(b'~'),
            // Text when no autolink starts here, so that a word starting
            // with `w` stays one text node and attributes after it take
            // the whole word.
            b'w' if self.gfm => self.parse_www() || self.parse_string(),
            b':' if self.gfm => self.parse_url(),
            b'[' => {
                self.pos += 1;
                let node = self.push_text(start, start + 1);
                self.add_bracket(node, start, false);
                true
            }
            b'!' => {
                let bytes = self.s.as_bytes();
                // In GFM `![^` opens no image, so its `[^` can open a
                // footnote reference.
                if bytes.get(start + 1) == Some(&b'[')
                    && !(self.gfm && bytes.get(start + 2) == Some(&b'^'))
                {
                    self.pos += 2;
                    let node = self.push_text(start, start + 2);
                    self.add_bracket(node, start + 1, true);
                } else {
                    self.pos += 1;
                    self.push_text(start, start + 1);
                }
                true
            }
            b']' => self.parse_close_bracket(),
            b'<' => self.parse_autolink() || self.parse_html_tag(),
            b'&' => self.parse_entity(),
            b'{' if self.ext => self.parse_attributes(),
            b'$' if self.ext => self.parse_math(),
            _ => self.parse_string(),
        };
        if !handled {
            let len = self.s[start..].chars().next().map_or(1, char::len_utf8);
            self.pos = start + len;
            self.push_text(start, start + len);
        }
    }

    /// Whether plain text ends before the byte at `at`, because a
    /// construct may start there.
    fn special(&self, at: usize) -> bool {
        let bytes = self.s.as_bytes();
        match bytes[at] {
            b'\n' | b'`' | b'[' | b']' | b'\\' | b'!' | b'<' | b'&' | b'*' | b'_' => true,
            b'~' => self.gfm,
            // Only where an extended autolink can start, so that text is
            // not cut at every `w` and `:`.
            b'w' => {
                self.gfm
                    && bytes[at..].starts_with(b"www.")
                    && (at == 0
                        || matches!(
                            bytes[at - 1],
                            b' ' | b'\t' | b'\n' | b'\r' | b'*' | b'_' | b'~' | b'('
                        ))
            }
            b':' => self.gfm && bytes[at..].starts_with(b"://"),
            b'{' | b'$' => self.ext,
            _ => false,
        }
    }

    fn parse_string(&mut self) -> bool {
        let bytes = self.s.as_bytes();
        let start = self.pos;
        let mut end = start;
        while end < bytes.len() && !self.special(end) {
            end += 1;
        }
        if end == start {
            return false;
        }
        self.pos = end;
        self.push_text(start, end);
        true
    }

    fn parse_newline(&mut self) -> bool {
        let start = self.pos;
        self.pos += 1;
        let last = self.nodes[0].last;
        let mut kind = IKind::SoftBreak;
        let mut break_start = start;
        if last != NONE && self.nodes[last].kind == IKind::Text {
            let node = &mut self.nodes[last];
            // GFM trims tabs too, as cmark-gfm does, from text as the
            // source has it; a tab written `&#9;` stays.
            let raw = self.gfm
                && node.end == start
                && node.literal.as_bytes() == &self.s.as_bytes()[node.start..node.end];
            let trimmed: &[char] = if raw { &[' ', '\t'] } else { &[' '] };
            if node.literal.ends_with(trimmed) {
                if node.literal.ends_with("  ") {
                    kind = IKind::HardBreak;
                }
                let kept = node.literal.trim_end_matches(trimmed).len();
                let removed = node.literal.len() - kept;
                node.literal.truncate(kept);
                if node.end - node.start >= removed {
                    node.end -= removed;
                    break_start = node.end;
                }
            }
        }
        while self.peek() == Some(b' ') {
            self.pos += 1;
        }
        self.push(kind, String::new(), break_start, start + 1);
        true
    }

    fn parse_backslash(&mut self) -> bool {
        let start = self.pos;
        match self.s.as_bytes().get(start + 1) {
            Some(b'\n') => {
                self.pos += 2;
                self.push(IKind::HardBreak, String::new(), start, start + 2);
            }
            Some(&c) if is_ascii_punct(c) => {
                self.pos += 2;
                self.push(IKind::Text, (c as char).to_string(), start, start + 2);
            }
            _ => {
                self.pos += 1;
                self.push_text(start, start + 1);
            }
        }
        true
    }

    fn parse_backticks(&mut self) -> bool {
        let bytes = self.s.as_bytes();
        let start = self.pos;
        let ticks = bytes[start..].iter().take_while(|&&c| c == b'`').count();
        let after_open = start + ticks;
        let last_runs = self.last_backtick_run.get_or_insert_with(|| {
            let mut runs = HashMap::new();
            let mut at = 0;
            while at < bytes.len() {
                if bytes[at] == b'`' {
                    let run = bytes[at..].iter().take_while(|&&c| c == b'`').count();
                    runs.insert(run, at);
                    at += run;
                } else {
                    at += 1;
                }
            }
            runs
        });
        let closable = last_runs.get(&ticks).is_some_and(|&last| last > start);
        let mut i = if closable { after_open } else { bytes.len() };
        while i < bytes.len() {
            if bytes[i] != b'`' {
                i += 1;
                continue;
            }
            let run = bytes[i..].iter().take_while(|&&c| c == b'`').count();
            if run == ticks {
                let mut contents = self.s[after_open..i].replace('\n', " ");
                if contents.len() >= 2
                    && contents.starts_with(' ')
                    && contents.ends_with(' ')
                    && contents.bytes().any(|c| c != b' ')
                {
                    #[allow(clippy::assigning_clones)]
                    // found by clippy 1.97; left as it is in this change
                    {
                        contents = contents[1..contents.len() - 1].to_owned();
                    }
                }
                self.pos = i + run;
                self.push(IKind::Code, contents, start, i + run);
                return true;
            }
            i += run;
        }
        self.pos = after_open;
        self.push_text(start, after_open);
        true
    }

    fn handle_delim(&mut self, cc: u8) -> bool {
        let bytes = self.s.as_bytes();
        let start = self.pos;
        // A run of tildes is read 100 at a time, as cmark-gfm reads it.
        // Counting no further keeps a long run linear.
        let most = if cc == b'~' { MAX_TILDES } else { usize::MAX };
        let num = bytes[start..]
            .iter()
            .take(most)
            .take_while(|&&c| c == cc)
            .count();
        let (mut before, mut after) = (&self.s[..start], &self.s[start + num..]);
        if self.gfm && cc != b'~' {
            // cmark-gfm looks past the strikethrough extension's tildes for
            // the characters around `*` and `_`.
            before = before.trim_end_matches('~');
            after = after.trim_start_matches('~');
        }
        let before = before.chars().next_back().unwrap_or('\n');
        let after = after.chars().next().unwrap_or('\n');
        let after_ws = is_unicode_ws(after);
        let after_punct = is_punct(after);
        let before_ws = is_unicode_ws(before);
        let before_punct = is_punct(before);
        let left_flanking = !after_ws && (!after_punct || before_ws || before_punct);
        let right_flanking = !before_ws && (!before_punct || after_ws || after_punct);
        let (can_open, can_close) = if cc == b'_' {
            (
                left_flanking && (!right_flanking || before_punct),
                right_flanking && (!left_flanking || after_punct),
            )
        } else {
            (left_flanking, right_flanking)
        };
        self.pos = start + num;
        let node = self.push_text(start, start + num);
        self.nodes[node].whole = true;
        if (can_open || can_close) && (cc != b'~' || num <= 2) {
            self.delims.push(Delim {
                cc,
                num,
                orig: num,
                node,
                prev: self.top,
                next: None,
                can_open,
                can_close,
            });
            let index = self.delims.len() - 1;
            if let Some(prev) = self.top {
                self.delims[prev].next = Some(index);
            }
            self.top = Some(index);
        }
        true
    }

    fn remove_delim(&mut self, delim: usize) {
        let prev = self.delims[delim].prev;
        let next = self.delims[delim].next;
        if let Some(prev) = prev {
            self.delims[prev].next = next;
        }
        match next {
            None => self.top = prev,
            Some(next) => self.delims[next].prev = prev,
        }
    }

    /// The first delimiter above `stack_bottom`. Above a given bottom it is
    /// the bottom's successor, which keeps text with many links after many
    /// unmatched delimiters linear; with no bottom it is the oldest.
    fn first_above(&self, stack_bottom: Option<usize>) -> Option<usize> {
        if let Some(bottom) = stack_bottom {
            return self.delims[bottom].next;
        }
        let mut first = self.top;
        while let Some(c) = first {
            if self.delims[c].prev.is_none() {
                break;
            }
            first = self.delims[c].prev;
        }
        first
    }

    fn process_emphasis(&mut self, stack_bottom: Option<usize>) {
        let mut openers_bottom = [stack_bottom; 17];
        let mut closer = self.first_above(stack_bottom);
        while let Some(c) = closer {
            if !self.delims[c].can_close {
                closer = self.delims[c].next;
                continue;
            }
            let cc = self.delims[c].cc;
            let closer_can_open = self.delims[c].can_open;
            let closer_orig = self.delims[c].orig;
            let bottom_index = if cc == b'~' {
                // cmark-gfm keeps one bottom per tilde run length, whether
                // the closer can open or not.
                14 + closer_orig % 3
            } else {
                let base = if cc == b'_' { 2 } else { 8 };
                base + if closer_can_open { 3 } else { 0 } + closer_orig % 3
            };
            let mut opener = self.delims[c].prev;
            let mut found = None;
            while let Some(o) = opener {
                if opener == stack_bottom || opener == openers_bottom[bottom_index] {
                    break;
                }
                let od = &self.delims[o];
                let odd_match = (closer_can_open || od.can_close)
                    && !closer_orig.is_multiple_of(3)
                    && (od.orig + closer_orig).is_multiple_of(3);
                if od.cc == cc && od.can_open && !odd_match {
                    found = Some(o);
                    break;
                }
                opener = od.prev;
            }
            if let Some(o) = found
                && cc == b'~'
            {
                closer = self.insert_strike(o, c);
            } else if let Some(o) = found {
                let use_delims = if self.delims[c].num >= 2 && self.delims[o].num >= 2 {
                    2
                } else {
                    1
                };
                let opener_node = self.delims[o].node;
                let closer_node = self.delims[c].node;
                self.delims[o].num -= use_delims;
                self.delims[c].num -= use_delims;
                let opener_len = self.nodes[opener_node].literal.len() - use_delims;
                self.nodes[opener_node].literal.truncate(opener_len);
                self.nodes[opener_node].end -= use_delims;
                let closer_len = self.nodes[closer_node].literal.len() - use_delims;
                self.nodes[closer_node].literal.truncate(closer_len);
                self.nodes[closer_node].start += use_delims;

                let kind = if use_delims == 1 {
                    IKind::Emph
                } else {
                    IKind::Strong
                };
                let emph = self.new_node(
                    kind,
                    String::new(),
                    self.nodes[opener_node].end,
                    self.nodes[closer_node].start,
                );
                let mut tmp = self.nodes[opener_node].next;
                while tmp != NONE && tmp != closer_node {
                    let next = self.nodes[tmp].next;
                    self.unlink(tmp);
                    self.append_child(emph, tmp);
                    tmp = next;
                }
                self.insert_after(opener_node, emph);

                if self.delims[o].next != Some(c) {
                    self.delims[o].next = Some(c);
                    self.delims[c].prev = Some(o);
                }
                if self.delims[o].num == 0 {
                    self.unlink(opener_node);
                    self.remove_delim(o);
                }
                if self.delims[c].num == 0 {
                    self.unlink(closer_node);
                    let next = self.delims[c].next;
                    self.remove_delim(c);
                    closer = next;
                }
            } else {
                closer = self.delims[c].next;
                openers_bottom[bottom_index] = self.delims[c].prev;
                if !closer_can_open {
                    self.remove_delim(c);
                }
            }
        }
        while self.top.is_some() && self.top != stack_bottom {
            let top = self.top.unwrap_or(0);
            self.remove_delim(top);
        }
    }

    /// Strike through what lies between the tilde runs `opener` and
    /// `closer` if they have the same length, and take both, and every
    /// delimiter between them, off the stack, as cmark-gfm's
    /// strikethrough extension does. Returns the delimiter after `closer`.
    fn insert_strike(&mut self, opener: usize, closer: usize) -> Option<usize> {
        let after = self.delims[closer].next;
        if self.delims[opener].num == self.delims[closer].num {
            let opener_node = self.delims[opener].node;
            let closer_node = self.delims[closer].node;
            let strike = self.new_node(
                IKind::Strike,
                String::new(),
                self.nodes[opener_node].start,
                self.nodes[closer_node].end,
            );
            let mut tmp = self.nodes[opener_node].next;
            while tmp != NONE && tmp != closer_node {
                let next = self.nodes[tmp].next;
                self.unlink(tmp);
                self.append_child(strike, tmp);
                tmp = next;
            }
            self.insert_after(opener_node, strike);
            self.unlink(opener_node);
            self.unlink(closer_node);
        }
        let mut delim = Some(closer);
        while let Some(d) = delim
            && d != opener
        {
            delim = self.delims[d].prev;
            self.remove_delim(d);
        }
        self.remove_delim(opener);
        after
    }

    /// Take every delimiter above `stack_bottom` off the stack.
    fn drop_delims(&mut self, stack_bottom: Option<usize>) {
        while let Some(top) = self.top
            && Some(top) != stack_bottom
        {
            self.remove_delim(top);
        }
    }

    fn add_bracket(&mut self, node: usize, index: usize, image: bool) {
        if let Some(last) = self.brackets.last_mut() {
            last.bracket_after = true;
        }
        // Openers taken off since the floor was set can leave it above the
        // stack. Lower it, so the new opener is active; every opener below
        // it was below the floor already.
        self.link_floor = self.link_floor.min(self.brackets.len());
        if self.gfm && !image {
            // cmark-gfm keeps one flag for all link openers, which a new
            // one sets back: so `[a [b](/u) [c] d](/v)` is a link holding
            // a link, and a `[^` before a link can still close.
            self.link_floor = 0;
        }
        self.brackets.push(Bracket {
            node,
            prev_delim: self.top,
            index,
            image,
            bracket_after: false,
        });
    }

    fn parse_close_bracket(&mut self) -> bool {
        let close_at = self.pos;
        self.pos += 1;
        let start = self.pos;
        if self.brackets.is_empty() {
            self.push_text(close_at, start);
            return true;
        }
        if self.ext && self.bracketed_span(close_at) {
            return true;
        }
        let Some(opener) = self.brackets.last() else {
            return true;
        };
        if !opener.image && self.brackets.len() - 1 < self.link_floor {
            self.brackets.pop();
            self.push_text(close_at, start);
            return true;
        }
        let image = opener.image;
        let opener_node = opener.node;
        let opener_index = opener.index;
        let bracket_after = opener.bracket_after;
        let prev_delim = opener.prev_delim;
        let bytes = self.s.as_bytes();

        let mut matched: Option<(String, String)> = None;
        let mut reference_attrs = None;

        // Inline link?
        if self.peek() == Some(b'(') {
            let at = skip_spnl(self.s, self.pos + 1);
            if let Some((destination, after_destination)) = scan_link_destination(self.s, at) {
                let mut p = skip_spnl(self.s, after_destination);
                let mut title = String::new();
                if p > after_destination
                    && let Some((found, after_title)) = scan_link_title(self.s, p)
                {
                    title = found;
                    p = skip_spnl(self.s, after_title);
                }
                if bytes.get(p) == Some(&b')') {
                    self.pos = p + 1;
                    matched = Some((destination, title));
                }
            }
        }

        if matched.is_none() {
            // Reference link: full, collapsed or shortcut.
            let before_label = self.pos;
            let n = scan_link_label(self.s, before_label);
            let label = if n > 2 {
                Some(&self.s[before_label..before_label + n])
            } else if !bracket_after {
                Some(&self.s[opener_index..start])
            } else {
                None
            };
            if n > 0 {
                self.pos = before_label + n;
            }
            if let Some(label) = label
                && let Some(reference) = self.refmap.get(&normalize_label(label))
            {
                matched = Some((reference.destination.clone(), reference.title.clone()));
                reference_attrs = self.reference_attributes(reference);
            }
        }

        let Some((destination, title)) = matched else {
            self.unmatched(close_at, start);
            return true;
        };

        let node_start = self.nodes[opener_node].start;
        let kind = if image { IKind::Image } else { IKind::Link };
        let node = self.new_node(kind, String::new(), node_start, self.pos);
        self.nodes[node].destination = destination;
        self.nodes[node].title = title;
        self.nodes[node].attrs = reference_attrs;
        let mut tmp = self.nodes[opener_node].next;
        while tmp != NONE {
            let next = self.nodes[tmp].next;
            self.unlink(tmp);
            self.append_child(node, tmp);
            tmp = next;
        }
        self.append_child(0, node);
        self.process_emphasis(prev_delim);
        self.brackets.pop();
        self.unlink(opener_node);
        if !image {
            // No links inside links: earlier link openers become inactive.
            self.link_floor = self.brackets.len();
        }
        true
    }

    /// GFM: `[^label]`, whose `]` at `close_at` matched no link, is a
    /// footnote reference. It replaces everything from its `[`: a reference
    /// if the document defines the label, else its source text as written,
    /// which is what cmark-gfm leaves of an unknown reference (no emphasis,
    /// code or links inside it). Delimiters inside it close nothing outside.
    fn footnote_reference(
        &mut self,
        opener_node: usize,
        close_at: usize,
        bracket_after: bool,
        prev_delim: Option<usize>,
    ) {
        let start = self.nodes[opener_node].start;
        let end = close_at + 1;
        // If a bracket opened after this one, a `]` closed it before this
        // one, and no definition's label holds a `]`. Skipping the lookup
        // keeps nested `[^` linear.
        let label = if bracket_after {
            None
        } else {
            // The block phase reads a definition's NUL as U+FFFD, and so
            // does cmark-gfm on both sides.
            footnote_key(&without_nul(&self.s[start + 2..close_at]))
                .and_then(|key| self.footnotes.get(&key))
                .cloned()
        };
        self.drop_delims(prev_delim);
        let mut tmp = opener_node;
        while tmp != NONE {
            let next = self.nodes[tmp].next;
            self.unlink(tmp);
            tmp = next;
        }
        match label {
            Some(label) => self.push(IKind::FootnoteRef, label, start, end),
            None => self.push(IKind::Raw, String::new(), start, end),
        };
        self.brackets.pop();
        self.pos = end;
    }

    /// The citation that arena node `index` is, at `span` of the source,
    /// with a cite for each work.
    fn citation_node(&self, index: usize, span: Range<usize>, map: &SourceMap<'_>) -> Node {
        let node = &self.nodes[index];
        let cites = self.cites.get(&index).map_or(&[][..], Vec::as_slice);
        let children = cites
            .iter()
            .map(|(range, cite)| Node {
                kind: Kind::Cite(cite.clone()),
                span: map.range(range.start, range.end),
                children: Vec::new(),
                attrs: None,
            })
            .collect();
        Node {
            kind: Kind::Citation(crate::cite::one_line(&without_nul(
                &self.s[node.start..node.end],
            ))),
            span,
            children,
            attrs: None,
        }
    }

    /// The `]` at `close_at` closes the bracket on top of the stack with
    /// no link: it is a footnote reference, in `gfmx@1` a citation, or
    /// text, and reading goes on from `start`.
    fn unmatched(&mut self, close_at: usize, start: usize) {
        let Some(&Bracket {
            node: opener_node,
            prev_delim,
            index: opener_index,
            image,
            bracket_after,
        }) = self.brackets.last()
        else {
            return;
        };
        if self.gfm
            && !image
            && self.s.as_bytes().get(opener_index + 1) == Some(&b'^')
            && close_at > opener_index + 2
        {
            self.footnote_reference(opener_node, close_at, bracket_after, prev_delim);
            return;
        }
        // A bracket that opened after this one has closed inside it, and
        // a citation holds no bracket.
        if self.ext
            && !image
            && !bracket_after
            && let Some(cites) = self.citation_cites(opener_node, opener_index, close_at)
        {
            self.citation(opener_node, cites, prev_delim, close_at);
            return;
        }
        self.brackets.pop();
        self.pos = start;
        self.push_text(close_at, start);
    }

    /// `gfmx@1`: the cites of the bracket from `opener_index` to its `]`
    /// at `close_at`, whose first node is `opener_node`, if it is a
    /// citation (see [`crate::cite::cites`]). What was read inside it as
    /// code, math, HTML, a link or attributes holds no key or separator.
    /// The caller asks only of a bracket with no bracket after its `[`, so
    /// the nodes after it are its own, and no text is read twice: each
    /// `[` is closed once, and no other is inside it.
    fn citation_cites(
        &self,
        opener_node: usize,
        opener_index: usize,
        close_at: usize,
    ) -> Option<Vec<(Range<usize>, Cite)>> {
        let inner = opener_index + 1;
        let mut skip = Vec::new();
        let mut at = self.nodes[opener_node].next;
        while at != NONE {
            let node = &self.nodes[at];
            if !matches!(node.kind, IKind::Text | IKind::SoftBreak | IKind::HardBreak) {
                skip.push(node.start.saturating_sub(inner)..node.end.saturating_sub(inner));
            }
            at = node.next;
        }
        let mut cites = crate::cite::cites(&self.s[inner..close_at], &skip)?;
        for (range, _) in &mut cites {
            *range = inner + range.start..inner + range.end;
        }
        Some(cites)
    }

    /// `gfmx@1`: the citation whose cites are `cites`, whose `]` is at
    /// `close_at`. It replaces everything from its `[`, as a footnote
    /// reference does; delimiters inside it close nothing outside.
    fn citation(
        &mut self,
        opener_node: usize,
        cites: Vec<(Range<usize>, Cite)>,
        prev_delim: Option<usize>,
        close_at: usize,
    ) {
        let start = self.nodes[opener_node].start;
        let end = close_at + 1;
        self.drop_delims(prev_delim);
        let mut tmp = opener_node;
        while tmp != NONE {
            let next = self.nodes[tmp].next;
            self.unlink(tmp);
            tmp = next;
        }
        let node = self.push(IKind::Citation, String::new(), start, end);
        self.cites.insert(node, cites);
        self.brackets.pop();
        self.pos = end;
    }

    /// Whether the footnote reference `[^label]` whose `]` is at
    /// `close_at` refers to a definition, as [`Self::footnote_reference`]
    /// decides it.
    fn defined_footnote(&self, opener: &Bracket, close_at: usize) -> bool {
        let bytes = self.s.as_bytes();
        let start = self.nodes[opener.node].start;
        self.gfm
            && !opener.image
            && !opener.bracket_after
            && bytes.get(opener.index + 1) == Some(&b'^')
            && close_at > opener.index + 2
            && footnote_key(&without_nul(&self.s[start + 2..close_at]))
                .is_some_and(|key| self.footnotes.contains_key(&key))
    }

    /// `gfmx@1`: if a run of attributes follows the `]` at `close_at`, the
    /// brackets it closes are a span that takes them, before any link
    /// (pandoc's bracketed span). An image opener's `!` stays text. A
    /// footnote reference to a definition stays a reference, and the run
    /// wraps it.
    fn bracketed_span(&mut self, close_at: usize) -> bool {
        let Some(opener) = self.brackets.last() else {
            return false;
        };
        if self.defined_footnote(opener, close_at) {
            return false;
        }
        let (opener_node, image, prev_delim) = (opener.node, opener.image, opener.prev_delim);
        let Some((attrs, end)) = self.attributes_at(close_at + 1) else {
            return false;
        };
        let start = self.nodes[opener_node].start + usize::from(image);
        let span = self.new_node(IKind::Span, String::new(), start, end);
        self.nodes[span].attrs = Some(Box::new(attrs));
        let mut tmp = self.nodes[opener_node].next;
        while tmp != NONE {
            let next = self.nodes[tmp].next;
            self.unlink(tmp);
            self.append_child(span, tmp);
            tmp = next;
        }
        self.append_child(0, span);
        self.process_emphasis(prev_delim);
        self.brackets.pop();
        if image {
            let node = &mut self.nodes[opener_node];
            node.literal.truncate(1);
            node.end = node.start + 1;
        } else {
            self.unlink(opener_node);
        }
        self.pos = end;
        true
    }

    /// The run of attributes at `at`, and the offset after it.
    fn attributes_at(&mut self, at: usize) -> Option<(Attributes, usize)> {
        let s = self.s;
        self.attributes
            .get_or_insert_with(|| Scanner::new(s))
            .run(at)
    }

    /// `gfmx@1`: a run of attributes at `{`, kept as a marker until
    /// [`Self::apply_attributes`] gives it to the inline before it.
    fn parse_attributes(&mut self) -> bool {
        let start = self.pos;
        let Some((attrs, end)) = self.attributes_at(start) else {
            return false;
        };
        let node = self.push(IKind::Attrs, String::new(), start, end);
        self.nodes[node].attrs = Some(Box::new(attrs));
        self.markers.push(node);
        self.pos = end;
        true
    }

    /// `gfmx@1`: math at `$`, inline or display.
    fn parse_math(&mut self) -> bool {
        let start = self.pos;
        let s = self.s;
        let found = self
            .math
            .get_or_insert_with(|| MathScanner::new(s))
            .at(s, start);
        let Some(found) = found else {
            return false;
        };
        let kind = if found.display {
            IKind::DisplayMath
        } else {
            IKind::Math
        };
        self.push(kind, s[found.tex].to_owned(), start, found.end);
        self.pos = found.end;
        true
    }

    /// Give each run of attributes to the inline before it, now that
    /// emphasis and links are resolved: a code span, link, image or span
    /// takes them, after any it has (a link's from its reference
    /// definition come after its own); any other inline is wrapped in a
    /// span that takes them, and of text only the last word, run of
    /// spaces or other character. A run with nothing before it is text.
    fn apply_attributes(&mut self) {
        for marker in std::mem::take(&mut self.markers) {
            // A footnote reference that was not one took its inside away.
            if self.nodes[marker].parent == NONE {
                continue;
            }
            let mut target = self.nodes[marker].prev;
            if target == NONE {
                self.nodes[marker].kind = IKind::Raw;
                continue;
            }
            let attrs = self.nodes[marker].attrs.take().unwrap_or_default();
            let end = self.nodes[marker].end;
            self.unlink(marker);
            if let Some(link) = self.trailing_email(target) {
                target = link;
            }
            match self.nodes[target].kind {
                IKind::Code | IKind::Link | IKind::Image | IKind::Span => {
                    let node = &mut self.nodes[target];
                    let mut own = *attrs;
                    if let Some(earlier) = node.attrs.take() {
                        own.merge(*earlier);
                    }
                    node.attrs = Some(Box::new(own));
                    node.end = end;
                    continue;
                }
                IKind::Text | IKind::Raw => target = self.split_last_token(target),
                _ => {}
            }
            let start = self.nodes[target].start;
            let span = self.new_node(IKind::Span, String::new(), start, end);
            self.nodes[span].attrs = Some(attrs);
            self.insert_after(target, span);
            self.unlink(target);
            self.append_child(span, target);
        }
    }

    /// GFM: if the text node `node` ends in an email address that GFM
    /// would link, outside links, make that address the link now, so that
    /// attributes after it go to the link, as pandoc gives them. Returns
    /// the link.
    fn trailing_email(&mut self, node: usize) -> Option<usize> {
        let INode {
            kind,
            ref literal,
            start,
            end,
            whole,
            ..
        } = self.nodes[node];
        let source = &self.s[start..end];
        if !self.gfm || kind != IKind::Text || whole || literal != source {
            return None;
        }
        let (range, mailto) = autolink::emails(source.as_bytes()).pop()?;
        if range.end != source.len() || self.inside_link(node) {
            return None;
        }
        let email = &source[range.clone()];
        let destination = if mailto {
            normalize_uri(&format!("mailto:{email}"))
        } else {
            normalize_uri(email)
        };
        let text = if range.start == 0 {
            node
        } else {
            let cut = start + range.start;
            let tail = self.new_node(IKind::Text, email.to_owned(), cut, end);
            let head = &mut self.nodes[node];
            head.literal.truncate(range.start);
            head.end = cut;
            self.insert_after(node, tail);
            tail
        };
        let link_start = self.nodes[text].start;
        let link = self.new_node(IKind::Link, String::new(), link_start, end);
        self.nodes[link].destination = destination;
        self.insert_after(text, link);
        self.unlink(text);
        self.append_child(link, text);
        Some(link)
    }

    /// Whether `node` is inside a link, or nested deeper than links are
    /// read.
    fn inside_link(&self, node: usize) -> bool {
        let mut at = self.nodes[node].parent;
        for _ in 0..=MAX_NESTING {
            if at == NONE {
                return false;
            }
            if self.nodes[at].kind == IKind::Link {
                return true;
            }
            at = self.nodes[at].parent;
        }
        true
    }

    /// Split the text node `node` before its last token, as pandoc's
    /// tokenizer reads it: a word (letters and digits), a run of spaces and
    /// tabs, or one other character. Returns the node holding that token.
    /// Text that is not its source as written (an escape, a character
    /// reference) or a run of delimiters is one token.
    fn split_last_token(&mut self, node: usize) -> usize {
        let INode {
            kind,
            ref literal,
            start,
            end,
            whole,
            ..
        } = self.nodes[node];
        let source = &self.s[start..end];
        if whole || (kind == IKind::Text && literal != source) {
            return node;
        }
        let Some(last) = source.chars().next_back() else {
            return node;
        };
        let kept = if last == ' ' || last == '\t' {
            source.trim_end_matches([' ', '\t']).len()
        } else if last.is_alphanumeric() {
            source.trim_end_matches(char::is_alphanumeric).len()
        } else {
            source.len() - last.len_utf8()
        };
        if kept == 0 {
            return node;
        }
        let cut = start + kept;
        let tail = self.new_node(IKind::Text, self.s[cut..end].to_owned(), cut, end);
        let node_ref = &mut self.nodes[node];
        if node_ref.kind == IKind::Text {
            node_ref.literal.truncate(kept);
        }
        node_ref.end = cut;
        self.insert_after(node, tail);
        tail
    }

    /// `gfmx@1`: the attributes a link takes from its reference
    /// definition, while the document's budget for them lasts.
    fn reference_attributes(&self, reference: &Reference) -> Option<Box<Attributes>> {
        let attrs = reference.attrs.as_ref()?;
        let size = usize::from(attrs.id.is_some()) + attrs.classes.len() + attrs.pairs.len();
        let left = self.reference_budget.get().checked_sub(size)?;
        self.reference_budget.set(left);
        Some(attrs.clone())
    }

    /// GFM: a `www.` autolink here, unless a bracket is open.
    fn parse_www(&mut self) -> bool {
        if !self.brackets.is_empty() {
            return false;
        }
        let start = self.pos;
        let Some(end) = autolink::www(self.s, start, &mut self.domain) else {
            return false;
        };
        let destination = format!("http://{}", &self.s[start..end]);
        self.push_autolink(start..end, &destination);
        true
    }

    /// GFM: an `http://`, `https://` or `ftp://` autolink whose `:` is
    /// here, unless a bracket is open. Its scheme was read as text, which
    /// gives those letters back, as cmark-gfm does.
    fn parse_url(&mut self) -> bool {
        if !self.brackets.is_empty() {
            return false;
        }
        let colon = self.pos;
        let Some(link) = autolink::url(self.s, colon) else {
            return false;
        };
        self.unput(colon - link.start);
        let destination = self.s[link.clone()].to_owned();
        self.push_autolink(link, &destination);
        true
    }

    /// Append an extended autolink: a link to `destination` whose text is
    /// the subject's `range`.
    fn push_autolink(&mut self, range: Range<usize>, destination: &str) {
        let text = self.new_node(
            IKind::Text,
            self.s[range.clone()].to_owned(),
            range.start,
            range.end,
        );
        let link = self.push(IKind::Link, String::new(), range.start, range.end);
        // cmark-gfm reads U+FFFD where the subject has NUL.
        self.nodes[link].destination = normalize_uri(&destination.replace('\0', "\u{fffd}"));
        self.append_child(link, text);
        self.pos = range.end;
    }

    /// Take the last `n` bytes off the text at the end of the root, as
    /// cmark-gfm's `cmark_node_unput` does. They are ASCII letters read as
    /// plain text, so each text node's range shrinks with its literal.
    fn unput(&mut self, mut n: usize) {
        let mut at = self.nodes[0].last;
        while n > 0 && at != NONE && self.nodes[at].kind == IKind::Text {
            let node = &mut self.nodes[at];
            let keep = node.literal.len().saturating_sub(n);
            if !node.literal.is_char_boundary(keep) {
                break;
            }
            let taken = node.literal.len() - keep;
            n -= taken;
            node.end = node.end.saturating_sub(taken).max(node.start);
            node.literal.truncate(keep);
            at = node.prev;
        }
    }

    fn parse_autolink(&mut self) -> bool {
        let bytes = self.s.as_bytes();
        let start = self.pos;
        let (end, email) = if let Some(end) = scan_email_autolink(bytes, start) {
            (end, true)
        } else if let Some(end) = scan_uri_autolink(bytes, start) {
            (end, false)
        } else {
            return false;
        };
        let target = &self.s[start + 1..end - 1];
        let destination = if email {
            normalize_uri(&format!("mailto:{target}"))
        } else {
            normalize_uri(target)
        };
        let text = self.new_node(IKind::Text, target.to_owned(), start + 1, end - 1);
        let link = self.push(IKind::Link, String::new(), start, end);
        self.nodes[link].destination = destination;
        self.append_child(link, text);
        self.pos = end;
        true
    }

    fn parse_html_tag(&mut self) -> bool {
        let start = self.pos;
        let Some(end) = scan_html_inline(self.s.as_bytes(), start) else {
            return false;
        };
        self.pos = end;
        let literal = self.s[start..end].to_owned();
        self.push(IKind::HtmlInline, literal, start, end);
        true
    }

    fn parse_entity(&mut self) -> bool {
        let start = self.pos;
        let Some((text, len)) = decode_entity(&self.s[start..]) else {
            return false;
        };
        self.pos = start + len;
        self.push(IKind::Text, text, start, start + len);
        true
    }

    /// Convert the children of `parent`, which is nested `depth` deep, into
    /// public nodes, merging runs of adjacent text. Emphasis, links and
    /// images that would nest deeper than [`MAX_NESTING`] become their
    /// source text. For GFM, email addresses in merged text outside links
    /// become links, as cmark-gfm finds them after merging text.
    fn build(
        &self,
        parent: usize,
        map: &SourceMap<'_>,
        depth: usize,
        in_link: bool,
        deep: &mut Option<usize>,
    ) -> Vec<Node> {
        let mut out: Vec<Node> = Vec::new();
        // Where each run of merged text came from, for the email pass.
        let mut runs = Runs {
            on: self.gfm && !in_link && depth < MAX_NESTING,
            list: Vec::new(),
        };
        let mut at = self.nodes[parent].first;
        while at != NONE {
            let index = at;
            let node = &self.nodes[index];
            at = node.next;
            if node.kind.nests() && depth >= MAX_NESTING {
                // The node's range covers its delimiters or brackets.
                let (start, end) = (node.start, node.end);
                let source = map.range(start, end);
                deep.get_or_insert(source.start);
                runs.add(&mut out, &self.s[start..end], start..end, true, source);
                continue;
            }
            let span = map.range(node.start, node.end);
            let kind = match node.kind {
                // Every run of attributes was applied or made text.
                IKind::Root | IKind::Attrs => continue,
                IKind::Text => {
                    if node.literal.is_empty() {
                        continue;
                    }
                    let range = node.start..node.end;
                    let exact = runs.on && node.literal == self.s[range.clone()];
                    runs.add(&mut out, &node.literal, range, exact, span);
                    continue;
                }
                IKind::Raw => {
                    let range = node.start..node.end;
                    runs.add(&mut out, &self.s[range.clone()], range, true, span);
                    continue;
                }
                IKind::SoftBreak => Kind::SoftBreak,
                IKind::HardBreak => Kind::HardBreak,
                IKind::Code => Kind::Code(without_nul(&node.literal)),
                IKind::Emph => Kind::Emph,
                IKind::Strong => Kind::Strong,
                IKind::Strike => Kind::Strike,
                IKind::Link => Kind::Link {
                    destination: node.destination.clone(),
                    title: node.title.clone(),
                },
                IKind::Image => Kind::Image {
                    destination: node.destination.clone(),
                    title: node.title.clone(),
                },
                IKind::HtmlInline => Kind::HtmlInline(without_nul(&node.literal)),
                // Track `blocks` numbers references once the whole document
                // is read (`footnote::collect`).
                IKind::FootnoteRef => Kind::FootnoteReference {
                    label: without_nul(&node.literal),
                    number: 0,
                    occurrence: 0,
                },
                IKind::Span => Kind::Span,
                IKind::Math | IKind::DisplayMath => Kind::Math {
                    display: node.kind == IKind::DisplayMath,
                    tex: without_nul(&node.literal),
                },
                IKind::Citation => {
                    out.push(self.citation_node(index, span, map));
                    continue;
                }
            };
            let attrs = node
                .attrs
                .as_ref()
                .map(|attrs| Box::new(in_source(attrs, map)));
            let in_link = in_link || node.kind == IKind::Link;
            out.push(Node {
                kind,
                span,
                children: self.build(index, map, depth + 1, in_link, deep),
                attrs,
            });
        }
        // Each run holding an address is split, in one pass over `out`.
        let split: Vec<(usize, Vec<Node>)> = runs
            .list
            .iter()
            .filter_map(|(index, pieces)| Some((*index, link_emails(&out[*index], pieces, map)?)))
            .collect();
        if !split.is_empty() {
            let mut split = split.into_iter().peekable();
            let mut rebuilt = Vec::with_capacity(out.len());
            for (index, node) in out.into_iter().enumerate() {
                match split.next_if(|(at, _)| *at == index) {
                    Some((_, nodes)) => rebuilt.extend(nodes),
                    None => rebuilt.push(node),
                }
            }
            out = rebuilt;
        }
        // NUL reads as U+FFFD (spec §2.3), once the email pass is done
        // with the text as the source has it.
        for node in &mut out {
            if let Kind::Text(text) = &mut node.kind
                && text.contains('\0')
            {
                *text = text.replace('\0', "\u{fffd}");
            }
        }
        out
    }
}

/// `attrs` with each spec's range in the subject mapped to the source.
fn in_source(attrs: &Attributes, map: &SourceMap<'_>) -> Attributes {
    let mut attrs = attrs.clone();
    for spec in &mut attrs.specs {
        *spec = map.range(spec.start, spec.end);
    }
    attrs
}

/// `text` with NUL read as U+FFFD (spec §2.3).
fn without_nul(text: &str) -> String {
    if text.contains('\0') {
        text.replace('\0', "\u{fffd}")
    } else {
        text.to_owned()
    }
}

/// Part of a run of merged text, and where it came from.
struct Piece {
    /// Its offset in the merged text.
    at: usize,
    /// Its length there.
    len: usize,
    /// The subject range it was read from.
    sub: Range<usize>,
    /// It is that range's bytes as they are (not an escape or a character
    /// reference), so offsets inside it map to the source one to one.
    exact: bool,
}

/// The runs of merged text among one node's children: for each, its
/// index among them and its pieces. Kept only when `on`, for GFM's email
/// pass.
struct Runs {
    on: bool,
    list: Vec<(usize, Vec<Piece>)>,
}

impl Runs {
    /// Add `text`, read from the subject's `sub`, to `out`, merged into the
    /// text before it if there is some.
    fn add(
        &mut self,
        out: &mut Vec<Node>,
        text: &str,
        sub: Range<usize>,
        exact: bool,
        span: Range<usize>,
    ) {
        if let Some(Node {
            kind: Kind::Text(previous),
            span: previous_span,
            ..
        }) = out.last_mut()
        {
            if self.on
                && let Some((_, pieces)) = self.list.last_mut()
            {
                pieces.push(Piece {
                    at: previous.len(),
                    len: text.len(),
                    sub,
                    exact,
                });
            }
            previous.push_str(text);
            previous_span.end = span.end.max(previous_span.end);
            return;
        }
        if self.on {
            let piece = Piece {
                at: 0,
                len: text.len(),
                sub,
                exact,
            };
            self.list.push((out.len(), vec![piece]));
        }
        out.push(Node {
            kind: Kind::Text(text.to_owned()),
            span,
            children: Vec::new(),
            attrs: None,
        });
    }
}

/// The text node `run`, made of `pieces`, split around the email
/// addresses in it, each made a link; `None` if it has none.
fn link_emails(run: &Node, pieces: &[Piece], map: &SourceMap<'_>) -> Option<Vec<Node>> {
    let Kind::Text(text) = &run.kind else {
        return None;
    };
    let found = autolink::emails(text.as_bytes());
    if found.is_empty() {
        return None;
    }
    let span = run.span.clone();
    let mut nodes = Vec::new();
    let (mut done, mut done_source) = (0, span.start);
    for (range, mailto) in found {
        let start = source_at(pieces, map, range.start, false).clamp(done_source, span.end);
        let end = source_at(pieces, map, range.end, true).clamp(start, span.end);
        if range.start > done {
            nodes.push(Node {
                kind: Kind::Text(text[done..range.start].to_owned()),
                span: done_source..start,
                children: Vec::new(),
                attrs: None,
            });
        }
        let email = &text[range.clone()];
        let destination = if mailto {
            normalize_uri(&format!("mailto:{email}"))
        } else {
            normalize_uri(email)
        };
        nodes.push(Node {
            kind: Kind::Link {
                destination,
                title: String::new(),
            },
            span: start..end,
            children: vec![Node {
                kind: Kind::Text(email.to_owned()),
                span: start..end,
                children: Vec::new(),
                attrs: None,
            }],
            attrs: None,
        });
        done = range.end;
        done_source = end;
    }
    if done < text.len() {
        nodes.push(Node {
            kind: Kind::Text(text[done..].to_owned()),
            span: done_source..span.end,
            children: Vec::new(),
            attrs: None,
        });
    }
    Some(nodes)
}

/// The source offset of offset `at` in a run of merged text made of
/// `pieces`: where the character at `at` starts, or with `end`, where the
/// one before it ends. Inside a piece that is not its source as written
/// (an escape or a character reference), it snaps to the piece's start, or
/// with `end` its end.
fn source_at(pieces: &[Piece], map: &SourceMap<'_>, at: usize, end: bool) -> usize {
    let index = if end {
        pieces.partition_point(|p| p.at + p.len < at)
    } else {
        pieces.partition_point(|p| p.at + p.len <= at)
    };
    let Some(piece) = pieces.get(index).or(pieces.last()) else {
        return 0;
    };
    let offset = at.clamp(piece.at, piece.at + piece.len) - piece.at;
    match (piece.exact, end) {
        (true, false) => map.at(piece.sub.start + offset),
        (true, true) if offset > 0 => map.at(piece.sub.start + offset - 1) + 1,
        (true, true) => map.at(piece.sub.start),
        (false, false) => map.range(piece.sub.start, piece.sub.end).start,
        (false, true) => map.range(piece.sub.start, piece.sub.end).end,
    }
}

fn scan_uri_autolink(b: &[u8], pos: usize) -> Option<usize> {
    if !b.get(pos + 1)?.is_ascii_alphabetic() {
        return None;
    }
    let mut i = pos + 2;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'.' | b'+' | b'-')) {
        i += 1;
    }
    let scheme_len = i - (pos + 1);
    if !(2..=32).contains(&scheme_len) || b.get(i) != Some(&b':') {
        return None;
    }
    i += 1;
    while i < b.len() {
        match b[i] {
            b'>' => return Some(i + 1),
            b'<' => return None,
            c if c <= 0x20 => return None,
            _ => i += 1,
        }
    }
    None
}

fn scan_email_autolink(b: &[u8], pos: usize) -> Option<usize> {
    let mut i = pos + 1;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&b[i])) {
        i += 1;
    }
    if i == pos + 1 || b.get(i) != Some(&b'@') {
        return None;
    }
    i += 1;
    loop {
        let label = i;
        while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'-') {
            i += 1;
        }
        let len = i - label;
        if len == 0 || len > 63 || b[label] == b'-' || b[i - 1] == b'-' {
            return None;
        }
        if b.get(i) == Some(&b'.') {
            i += 1;
        } else {
            break;
        }
    }
    (b.get(i) == Some(&b'>')).then_some(i + 1)
}

#[cfg(test)]
mod tests {
    //! Footnote references against a hand-filled [`FootnoteMap`], as the
    //! block phase fills it from the document's definitions.

    use super::*;
    use crate::outline;

    /// The inline outline of `subject` read as GFM in a document that
    /// defines `labels`.
    fn read(subject: &str, labels: &[&str]) -> String {
        let footnotes: FootnoteMap = labels
            .iter()
            .filter_map(|label| Some((footnote_key(label)?, (*label).to_owned())))
            .collect();
        let cx = Context {
            refmap: &RefMap::new(),
            reference_budget: &Cell::new(0),
            footnotes: &footnotes,
            flavor: Flavor::Gfm,
        };
        let map = SourceMap {
            segs: &[(0, 0)],
            base: 0,
        };
        let nodes = parse(subject, &map, &cx, &mut None);
        let document = Node {
            kind: Kind::Paragraph,
            span: 0..subject.len(),
            children: nodes,
            attrs: None,
        };
        outline(&document)
    }

    /// The inline outline of `subject` read as `gfmx@1` in a document
    /// whose one reference definition, `[foo]: /url`, carries the
    /// attributes `{#ref .r k=1}`.
    fn read_with_reference(subject: &str) -> String {
        let (attrs, _) = Scanner::new("{#ref .r k=1}").run(0).expect("attributes");
        let refmap: RefMap = [(
            normalize_label("[foo]"),
            Reference {
                destination: "/url".to_owned(),
                title: String::new(),
                attrs: Some(Box::new(attrs)),
            },
        )]
        .into_iter()
        .collect();
        let cx = Context {
            refmap: &refmap,
            reference_budget: &Cell::new(MAX_REFERENCE_ATTRIBUTES),
            footnotes: &FootnoteMap::new(),
            flavor: Flavor::Gfmx,
        };
        let map = SourceMap {
            segs: &[(0, 0)],
            base: 0,
        };
        let document = Node::new(
            Kind::Paragraph,
            0..subject.len(),
            parse(subject, &map, &cx, &mut None),
        );
        outline(&document)
    }

    #[test]
    fn a_link_takes_its_reference_attributes_after_its_own() {
        assert_eq!(
            read_with_reference("[foo]"),
            "paragraph 0..5\n  link 0..5 destination=\"/url\" title=\"\" {#ref .r k=\"1\"}\n    \
             text 1..4 \"foo\"\n"
        );
        assert_eq!(
            read_with_reference("[foo][]{#own .o k=2}"),
            "paragraph 0..20\n  link 0..20 destination=\"/url\" title=\"\" {#own .o .r k=\"1\"}\n    \
             text 1..4 \"foo\"\n"
        );
        // A bracketed span comes before the reference, and a link not
        // made from it takes nothing of it.
        assert!(read_with_reference("[foo]{.s}").contains("span 0..9 {.s}"));
        assert!(read_with_reference("[foo](/u)").contains("title=\"\"\n"));
    }

    #[test]
    fn a_defined_label_is_a_reference() {
        assert_eq!(
            read("x[^Note] y", &["note"]),
            "paragraph 0..10\n  text 0..1 \"x\"\n  \
             footnote-reference 1..8 label=\"note\" number=0 occurrence=0\n  text 8..10 \" y\"\n"
        );
        // The label is matched as written: escapes and character
        // references are not read.
        assert!(read("[^a&amp;]", &["a&amp;"]).contains("footnote-reference"));
        assert!(!read("[^a&]", &["a&amp;"]).contains("footnote-reference"));
        assert!(read("[^*a*]", &["*a*"]).contains("label=\"*a*\""));
    }

    #[test]
    fn an_unknown_label_stays_source_text() {
        assert_eq!(
            read("a [^*b*] c", &["x"]),
            "paragraph 0..10\n  text 0..10 \"a [^*b*] c\"\n"
        );
        // Delimiters inside close nothing outside, as in cmark-gfm.
        assert_eq!(
            read("*x [^a*] y*", &[]),
            "paragraph 0..11\n  emph 0..11\n    text 1..10 \"x [^a*] y\"\n"
        );
        // Line breaks inside stay as written.
        assert_eq!(
            read("[^a  \nb] c", &[]),
            "paragraph 0..10\n  text 0..10 \"[^a  \\nb] c\"\n"
        );
    }

    #[test]
    fn a_link_comes_before_a_reference() {
        assert!(read("[^a](/u)", &["a"]).contains("link 0..8"));
        assert_eq!(
            read("[^a][^a]", &["a"])
                .matches("footnote-reference")
                .count(),
            2
        );
        let read = read("[^a][]", &["a"]);
        assert!(read.contains("footnote-reference 0..4"), "{read}");
        assert!(read.contains("text 4..6 \"[]\""), "{read}");
    }

    #[test]
    fn what_is_not_a_reference() {
        for subject in ["[^]", "[\\^a]", "[&#94;a]", "[ ^a]"] {
            assert!(
                !read(subject, &["a", ""]).contains("footnote-reference"),
                "{subject}"
            );
        }
        // `![^` opens no image in GFM: the `!` stays, and `[^a]` refers.
        assert_eq!(
            read("![^a]", &["a"]),
            "paragraph 0..5\n  text 0..1 \"!\"\n  \
             footnote-reference 1..5 label=\"a\" number=0 occurrence=0\n"
        );
        // Inside link text a reference refers, and leaves the link open.
        assert!(read("[x [^a]](/u)", &["a"]).contains("link 0..12"));
    }

    #[test]
    fn nested_references_are_read_once() {
        let depth = 20_000;
        let subject = format!("{}a{}", "[^".repeat(depth), "]".repeat(depth));
        let outline = read(&subject, &["a"]);
        // The innermost is a reference; each one around it holds a `]`
        // and stays text.
        assert_eq!(outline.matches("footnote-reference").count(), 0);
        assert!(outline.starts_with("paragraph 0..60001\n  text 0..60001 "));
        let subject = "[^[^a]]";
        assert_eq!(
            read(subject, &["a"]),
            "paragraph 0..7\n  text 0..7 \"[^[^a]]\"\n"
        );
    }
}
