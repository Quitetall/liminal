//! Inline phase: turn the text of a paragraph or heading into inline nodes
//! (spec appendix, "Phase 2: inline structure").

use std::collections::HashMap;
use std::ops::Range;

use crate::footnote::FootnoteMap;
use crate::scan::{
    decode_entity, is_ascii_punct, is_punct, is_unicode_ws, normalize_label, normalize_uri,
    scan_html_inline, scan_link_destination, scan_link_label, scan_link_title, skip_spnl,
};
use crate::{Flavor, Kind, Node};
use liminal_dialect::limits::MAX_NESTING;

/// Link reference definitions: normalized label → (destination, title).
pub(crate) type RefMap = HashMap<String, (String, String)>;

/// What the inline phase needs to know of the document around a leaf
/// block.
pub(crate) struct Context<'a> {
    /// The document's link reference definitions.
    pub(crate) refmap: &'a RefMap,
    /// The document's footnote definitions (GFM).
    #[expect(dead_code, reason = "track `inlines` reads it for footnote references")]
    pub(crate) footnotes: &'a FootnoteMap,
    /// CommonMark, or GFM with its inline extensions.
    #[expect(dead_code, reason = "track `inlines` reads it")]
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
    /// For each backtick run length, where the last run of that length
    /// starts. Built on first use. An opener at or after that position has
    /// no closer, which keeps code spans linear.
    last_backtick_run: Option<HashMap<usize, usize>>,
    /// Link openers in `brackets` below this index are inactive: a link
    /// was matched after them, and a link cannot hold a link. Keeping the
    /// boundary, not a flag on each opener, spares each matched link a walk
    /// over the image openers left open below it.
    link_floor: usize,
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
        last_backtick_run: None,
        link_floor: 0,
    };
    parser.new_node(IKind::Root, String::new(), 0, subject.len());
    while parser.pos < subject.len() {
        parser.parse_inline();
    }
    parser.process_emphasis(None);
    parser.build(0, map, 0, deep)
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
            b'[' => {
                self.pos += 1;
                let node = self.push_text(start, start + 1);
                self.add_bracket(node, start, false);
                true
            }
            b'!' => {
                if self.s.as_bytes().get(start + 1) == Some(&b'[') {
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
            _ => self.parse_string(),
        };
        if !handled {
            let len = self.s[start..].chars().next().map_or(1, char::len_utf8);
            self.pos = start + len;
            self.push_text(start, start + len);
        }
    }

    fn parse_string(&mut self) -> bool {
        let bytes = self.s.as_bytes();
        let start = self.pos;
        let mut end = start;
        while end < bytes.len()
            && !matches!(
                bytes[end],
                b'\n' | b'`' | b'[' | b']' | b'\\' | b'!' | b'<' | b'&' | b'*' | b'_'
            )
        {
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
            if node.literal.ends_with(' ') {
                if node.literal.ends_with("  ") {
                    kind = IKind::HardBreak;
                }
                let kept = node.literal.trim_end_matches(' ').len();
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
        let num = bytes[start..].iter().take_while(|&&c| c == cc).count();
        let before = self.s[..start].chars().next_back().unwrap_or('\n');
        let after = self.s[start + num..].chars().next().unwrap_or('\n');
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
        if can_open || can_close {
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
        let mut openers_bottom = [stack_bottom; 14];
        let mut closer = self.first_above(stack_bottom);
        while let Some(c) = closer {
            if !self.delims[c].can_close {
                closer = self.delims[c].next;
                continue;
            }
            let cc = self.delims[c].cc;
            let closer_can_open = self.delims[c].can_open;
            let closer_orig = self.delims[c].orig;
            let bottom_index = if cc == b'_' { 2 } else { 8 }
                + if closer_can_open { 3 } else { 0 }
                + closer_orig % 3;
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
            if let Some(o) = found {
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

    fn add_bracket(&mut self, node: usize, index: usize, image: bool) {
        if let Some(last) = self.brackets.last_mut() {
            last.bracket_after = true;
        }
        // Openers taken off since the floor was set can leave it above the
        // stack. Lower it, so the new opener is active; every opener below
        // it was below the floor already.
        self.link_floor = self.link_floor.min(self.brackets.len());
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
        let Some(opener) = self.brackets.last() else {
            self.push_text(close_at, start);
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
                && let Some((destination, title)) = self.refmap.get(&normalize_label(label))
            {
                matched = Some((destination.clone(), title.clone()));
            }
        }

        let Some((destination, title)) = matched else {
            self.brackets.pop();
            self.pos = start;
            self.push_text(close_at, start);
            return true;
        };

        let node_start = self.nodes[opener_node].start;
        let kind = if image { IKind::Image } else { IKind::Link };
        let node = self.new_node(kind, String::new(), node_start, self.pos);
        self.nodes[node].destination = destination;
        self.nodes[node].title = title;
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
    /// source text.
    fn build(
        &self,
        parent: usize,
        map: &SourceMap<'_>,
        depth: usize,
        deep: &mut Option<usize>,
    ) -> Vec<Node> {
        let mut out: Vec<Node> = Vec::new();
        let mut at = self.nodes[parent].first;
        while at != NONE {
            let index = at;
            let node = &self.nodes[index];
            at = node.next;
            let nests = matches!(
                node.kind,
                IKind::Emph | IKind::Strong | IKind::Link | IKind::Image
            );
            if nests && depth >= MAX_NESTING {
                // The node's range covers its delimiters or brackets.
                let (start, end) = (node.start, node.end);
                let source = map.range(start, end);
                deep.get_or_insert(source.start);
                let text = self.s[start..end].replace('\0', "\u{fffd}");
                match out.last_mut() {
                    Some(Node {
                        kind: Kind::Text(previous),
                        span: previous_span,
                        ..
                    }) => {
                        previous.push_str(&text);
                        previous_span.end = source.end.max(previous_span.end);
                    }
                    _ => out.push(Node {
                        kind: Kind::Text(text),
                        span: source,
                        children: Vec::new(),
                    }),
                }
                continue;
            }
            let span = map.range(node.start, node.end);
            let literal = || {
                if node.literal.contains('\0') {
                    node.literal.replace('\0', "\u{fffd}")
                } else {
                    node.literal.clone()
                }
            };
            let kind = match node.kind {
                IKind::Root => continue,
                IKind::Text => {
                    if node.literal.is_empty() {
                        continue;
                    }
                    if let Some(Node {
                        kind: Kind::Text(previous),
                        span: previous_span,
                        ..
                    }) = out.last_mut()
                    {
                        previous.push_str(&literal());
                        previous_span.end = span.end.max(previous_span.end);
                        continue;
                    }
                    Kind::Text(literal())
                }
                IKind::SoftBreak => Kind::SoftBreak,
                IKind::HardBreak => Kind::HardBreak,
                IKind::Code => Kind::Code(literal()),
                IKind::Emph => Kind::Emph,
                IKind::Strong => Kind::Strong,
                IKind::Link => Kind::Link {
                    destination: node.destination.clone(),
                    title: node.title.clone(),
                },
                IKind::Image => Kind::Image {
                    destination: node.destination.clone(),
                    title: node.title.clone(),
                },
                IKind::HtmlInline => Kind::HtmlInline(literal()),
            };
            out.push(Node {
                kind,
                span,
                children: self.build(index, map, depth + 1, deep),
            });
        }
        out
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
