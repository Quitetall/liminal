//! Block phase: consume the source line by line and build the tree of
//! container and leaf blocks (spec appendix, "Phase 1: block structure").

use std::collections::HashMap;
use std::ops::Range;

use crate::footnote::{FootnoteMap, footnote_key};
use crate::inlines::{self, RefMap, SourceMap};
use crate::scan::{
    is_space_or_tab, normalize_label, scan_close_tag, scan_link_destination, scan_link_label,
    scan_link_title, scan_open_tag, skip_spnl, unescape,
};
use crate::table;
use crate::{Alignment, Flavor, Kind, Node};
use liminal_dialect::limits::MAX_NESTING;

const CODE_INDENT: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BKind {
    Document,
    BlockQuote,
    List,
    Item,
    Paragraph,
    Heading,
    ThematicBreak,
    CodeBlock,
    HtmlBlock,
    /// GFM front matter: always closed, the document's first child.
    FrontMatter,
    /// A GFM table: a paragraph whose last line turned out to be a header
    /// row. Its children are rows, which are always closed.
    Table,
    /// A row of a GFM table.
    TableRow,
    /// A cell of a GFM table row: its text, ready for the inline phase.
    TableCell,
    /// A GFM footnote definition; its label is in `info`.
    FootnoteDefinition,
}

/// What a GFM table keeps while it takes rows.
#[derive(Debug, Default)]
struct TableData {
    alignments: Vec<Alignment>,
    /// Rows so far, the header included.
    rows: usize,
    /// Cells written in those rows, at most one per column each. The rest
    /// of `rows * columns` are padded with empty cells when rendered.
    cells: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct ListData {
    ordered: bool,
    tight: bool,
    bullet: u8,
    start: u64,
    delimiter: u8,
    padding: usize,
    marker_offset: usize,
}

#[derive(Debug)]
#[allow(clippy::struct_excessive_bools)] // found by clippy 1.97; left as it is in this change
struct Block {
    kind: BKind,
    parent: usize,
    children: Vec<usize>,
    open: bool,
    last_line_blank: bool,
    last_line_checked: bool,
    /// Source byte range.
    start: usize,
    end: usize,
    start_line: usize,
    /// Accumulated text of a leaf, one `\n` after each line.
    content: String,
    /// `(offset in content, offset in source)` at the start of each line.
    segs: Vec<(usize, usize)>,
    /// Where the inline content starts, after link reference definitions.
    content_start: usize,
    /// End of the last non-blank line added (indented code trims to it).
    last_nonblank_end: usize,
    list: ListData,
    fenced: bool,
    fence_len: usize,
    fence_char: u8,
    fence_offset: usize,
    html_type: u8,
    level: u8,
    /// A fenced code block's info string, or a footnote definition's label.
    info: String,
    /// A GFM task list item: whether its box is checked.
    task: Option<bool>,
    /// A GFM table's columns and counts.
    table: TableData,
    /// A GFM table row is the header row.
    header: bool,
    /// A paragraph that GFM has tried, and failed, to read as a table
    /// header. cmark-gfm does not try it again, which keeps a long
    /// paragraph of delimiter-like lines linear.
    table_visited: bool,
    /// The paragraph's last line was a lazy continuation line with
    /// whitespace before its text. cmark-gfm keeps that whitespace in the
    /// paragraph's text, and it can make a cell of a table header.
    lazy_space: bool,
}

enum Cont {
    Matched,
    Failed,
    /// The line was a closing code fence and is fully consumed.
    Done,
}

enum Start {
    None,
    Container,
    Leaf,
}

#[allow(clippy::struct_excessive_bools)] // found by clippy 1.97; left as it is in this change
struct Parser<'a> {
    blocks: Vec<Block>,
    tip: usize,
    oldtip: usize,
    last_matched: usize,
    all_closed: bool,
    line: &'a str,
    line_start: usize,
    line_number: usize,
    prev_line_end: usize,
    offset: usize,
    column: usize,
    next_nonspace: usize,
    next_nonspace_column: usize,
    indent: usize,
    indented: bool,
    blank: bool,
    partially_consumed_tab: bool,
    refmap: RefMap,
    /// GFM footnote definitions, filled as they are finalized.
    footnotes: FootnoteMap,
    /// CommonMark, or GFM with its extensions.
    flavor: Flavor,
    /// Source offset of the first opener read as text because it was nested
    /// deeper than [`MAX_NESTING`].
    deep: Option<usize>,
    /// The current line had whitespace between the prefixes of the
    /// containers it continued and its text.
    lead_space: bool,
    /// A GFM table header was read on the current line.
    table_header_line: bool,
}

/// Parse a whole document. Also returns the source offset of the first
/// opener that was read as text because it was nested too deeply, if any.
pub(crate) fn parse(source: &str, flavor: Flavor) -> (Node, Option<usize>) {
    let parser = block_phase(source, flavor);
    let mut deep = parser.deep;
    let mut root = parser.build(0, &mut deep);
    if parser.flavor.gfm() {
        crate::footnote::collect(&mut root);
    }
    (root, deep)
}

/// Read every line of `source` into finished blocks.
fn block_phase(source: &str, flavor: Flavor) -> Parser<'_> {
    let mut parser = Parser {
        blocks: Vec::new(),
        tip: 0,
        oldtip: 0,
        last_matched: 0,
        all_closed: true,
        line: "",
        line_start: 0,
        line_number: 0,
        prev_line_end: 0,
        offset: 0,
        column: 0,
        next_nonspace: 0,
        next_nonspace_column: 0,
        indent: 0,
        indented: false,
        blank: false,
        partially_consumed_tab: false,
        refmap: HashMap::new(),
        footnotes: FootnoteMap::new(),
        flavor,
        deep: None,
        lead_space: false,
        table_header_line: false,
    };
    parser.new_block(BKind::Document, 0, 0);
    let bytes = source.as_bytes();
    let mut at = liminal_dialect::text_start(source);
    if parser.flavor.gfm()
        && let Some(found) = crate::front_matter::find(source, at)
    {
        let block = parser.new_block(BKind::FrontMatter, 0, at);
        let b = &mut parser.blocks[block];
        b.open = false;
        b.end = found.end;
        b.content = found.text;
        parser.blocks[0].children.push(block);
        parser.prev_line_end = found.end;
        at = found.next;
    }
    while at < bytes.len() {
        let mut end = at;
        while end < bytes.len() && bytes[end] != b'\n' && bytes[end] != b'\r' {
            end += 1;
        }
        parser.incorporate_line(&source[at..end], at);
        parser.prev_line_end = end;
        at = match bytes.get(end) {
            Some(b'\r') if bytes.get(end + 1) == Some(&b'\n') => end + 2,
            Some(_) => end + 1,
            None => end,
        };
    }
    while parser.tip != 0 {
        parser.finalize(parser.tip, parser.prev_line_end);
    }
    parser.finalize(0, source.len());
    parser
}

impl<'a> Parser<'a> {
    fn new_block(&mut self, kind: BKind, parent: usize, start: usize) -> usize {
        self.blocks.push(Block {
            kind,
            parent,
            children: Vec::new(),
            open: true,
            last_line_blank: false,
            last_line_checked: false,
            start,
            end: start,
            start_line: self.line_number,
            content: String::new(),
            segs: Vec::new(),
            content_start: 0,
            last_nonblank_end: start,
            list: ListData::default(),
            fenced: false,
            fence_len: 0,
            fence_char: 0,
            fence_offset: 0,
            html_type: 0,
            level: 0,
            info: String::new(),
            task: None,
            table: TableData::default(),
            header: false,
            table_visited: false,
            lazy_space: false,
        });
        self.blocks.len() - 1
    }

    fn peek(&self, at: usize) -> Option<u8> {
        self.line.as_bytes().get(at).copied()
    }

    fn find_next_nonspace(&mut self) {
        let bytes = self.line.as_bytes();
        let mut i = self.offset;
        let mut cols = self.column;
        while let Some(&c) = bytes.get(i) {
            match c {
                b' ' => cols += 1,
                b'\t' => cols += 4 - (cols % 4),
                _ => break,
            }
            i += 1;
        }
        self.blank = i >= bytes.len();
        self.next_nonspace = i;
        self.next_nonspace_column = cols;
        self.indent = cols - self.column;
        self.indented = self.indent >= CODE_INDENT;
    }

    fn advance_next_nonspace(&mut self) {
        self.offset = self.next_nonspace;
        self.column = self.next_nonspace_column;
        self.partially_consumed_tab = false;
    }

    fn advance_offset(&mut self, mut count: usize, columns: bool) {
        let bytes = self.line.as_bytes();
        while count > 0 {
            let Some(&c) = bytes.get(self.offset) else {
                break;
            };
            if c == b'\t' {
                let to_tab = 4 - (self.column % 4);
                if columns {
                    self.partially_consumed_tab = to_tab > count;
                    let advance = to_tab.min(count);
                    self.column += advance;
                    if !self.partially_consumed_tab {
                        self.offset += 1;
                    }
                    count -= advance;
                } else {
                    self.partially_consumed_tab = false;
                    self.column += to_tab;
                    self.offset += 1;
                    count -= 1;
                }
            } else {
                self.partially_consumed_tab = false;
                self.offset += 1;
                self.column += 1;
                count -= 1;
            }
        }
    }

    fn advance_to_line_end(&mut self) {
        self.offset = self.line.len();
        self.partially_consumed_tab = false;
    }

    fn line_end(&self) -> usize {
        self.line_start + self.line.len()
    }

    fn add_line(&mut self) {
        let mut pad = 0;
        if self.partially_consumed_tab {
            self.offset += 1;
            pad = 4 - (self.column % 4);
        }
        let line_end = self.line_end();
        let blank = self.blank;
        let rest = &self.line[self.offset..];
        let source_at = self.line_start + self.offset;
        let tip = &mut self.blocks[self.tip];
        for _ in 0..pad {
            tip.content.push(' ');
        }
        tip.segs.push((tip.content.len(), source_at));
        tip.content.push_str(rest);
        tip.content.push('\n');
        if !blank {
            tip.last_nonblank_end = line_end;
        }
    }

    fn can_contain(parent: BKind, child: BKind) -> bool {
        match parent {
            BKind::Document | BKind::BlockQuote | BKind::Item | BKind::FootnoteDefinition => {
                child != BKind::Item
            }
            BKind::List => child == BKind::Item,
            _ => false,
        }
    }

    fn add_child(&mut self, kind: BKind, offset: usize) -> usize {
        while !Self::can_contain(self.blocks[self.tip].kind, kind) {
            self.finalize(self.tip, self.prev_line_end);
        }
        let block = self.new_block(kind, self.tip, self.line_start + offset);
        self.blocks[self.tip].children.push(block);
        self.tip = block;
        block
    }

    fn close_unmatched_blocks(&mut self) {
        if !self.all_closed {
            while self.oldtip != self.last_matched {
                let parent = self.blocks[self.oldtip].parent;
                self.finalize(self.oldtip, self.prev_line_end);
                self.oldtip = parent;
            }
            self.all_closed = true;
        }
    }

    fn unlink(&mut self, block: usize) {
        let parent = self.blocks[block].parent;
        self.blocks[parent].children.retain(|&child| child != block);
    }

    /// Consume leading link reference definitions of a paragraph's content.
    fn take_reference_definitions(&mut self, block: usize) {
        loop {
            let b = &self.blocks[block];
            let rest = &b.content[b.content_start..];
            if !rest.starts_with('[') {
                break;
            }
            let used = parse_reference(rest, &mut self.refmap);
            if used == 0 {
                break;
            }
            self.blocks[block].content_start += used;
        }
    }

    fn finalize(&mut self, block: usize, end: usize) {
        let above = self.blocks[block].parent;
        self.blocks[block].open = false;
        self.blocks[block].end = end.max(self.blocks[block].start);
        match self.blocks[block].kind {
            BKind::Paragraph => {
                self.take_reference_definitions(block);
                let b = &self.blocks[block];
                if b.content_start > 0 && b.content[b.content_start..].trim().is_empty() {
                    self.unlink(block);
                }
            }
            BKind::CodeBlock => {
                let b = &mut self.blocks[block];
                if b.fenced {
                    let newline = b.content.find('\n').unwrap_or(b.content.len());
                    b.info = clean(&unescape(b.content[..newline].trim_matches(INLINE_TRIM)));
                    b.content_start = (newline + 1).min(b.content.len());
                } else {
                    // Drop trailing blank lines, but keep the last line's
                    // own trailing spaces.
                    let mut kept = b.content.len();
                    for line in b.content.split_inclusive('\n').rev() {
                        if !line.trim().is_empty() {
                            break;
                        }
                        kept -= line.len();
                    }
                    b.content.truncate(kept);
                    b.end = b.last_nonblank_end.max(b.start);
                }
            }
            BKind::HtmlBlock => {
                // The literal drops the last line ending, which the
                // renderers write back unless the literal already ends with
                // one. A block of kind 1 to 5 can end with blank lines, and
                // cmark-gfm writes every one of them, so GFM keeps the last
                // line ending of such a block. CommonMark drops it, as it
                // always has.
                let keep = self.flavor.gfm();
                let b = &mut self.blocks[block];
                if !(keep && b.content.ends_with("\n\n")) && b.content.ends_with('\n') {
                    b.content.pop();
                }
            }
            BKind::List => {
                let mut tight = true;
                let items = self.blocks[block].children.clone();
                'items: for (i, &item) in items.iter().enumerate() {
                    let item_is_last = i + 1 == items.len();
                    if self.ends_with_blank_line(item) && !item_is_last {
                        tight = false;
                        break;
                    }
                    let subs = self.blocks[item].children.clone();
                    for (j, &sub) in subs.iter().enumerate() {
                        let sub_is_last = j + 1 == subs.len();
                        if self.ends_with_blank_line(sub) && !(item_is_last && sub_is_last) {
                            tight = false;
                            break 'items;
                        }
                    }
                }
                self.blocks[block].list.tight = tight;
            }
            BKind::FootnoteDefinition => {
                let b = &mut self.blocks[block];
                if b.children.is_empty() {
                    b.end = b.last_nonblank_end;
                }
                let label = &self.blocks[block].info;
                if let Some(key) = footnote_key(label) {
                    self.footnotes.entry(key).or_insert_with(|| label.clone());
                }
            }
            _ => {}
        }
        if matches!(
            self.blocks[block].kind,
            BKind::List | BKind::Item | BKind::FootnoteDefinition
        ) && let Some(&last) = self.blocks[block].children.last()
        {
            self.blocks[block].end = self.blocks[last].end;
        }
        self.tip = above;
    }

    fn ends_with_blank_line(&mut self, mut block: usize) -> bool {
        loop {
            if self.blocks[block].last_line_blank {
                return true;
            }
            let b = &mut self.blocks[block];
            let descend = !b.last_line_checked && matches!(b.kind, BKind::List | BKind::Item);
            b.last_line_checked = true;
            match (descend, b.children.last()) {
                (true, Some(&last)) => block = last,
                _ => return false,
            }
        }
    }

    fn continue_block(&mut self, container: usize) -> Cont {
        match self.blocks[container].kind {
            BKind::Document | BKind::List => Cont::Matched,
            BKind::BlockQuote => {
                if !self.indented && self.peek(self.next_nonspace) == Some(b'>') {
                    self.advance_next_nonspace();
                    self.advance_offset(1, false);
                    if self.peek(self.offset).is_some_and(is_space_or_tab) {
                        self.advance_offset(1, true);
                    }
                    Cont::Matched
                } else {
                    Cont::Failed
                }
            }
            BKind::Item => {
                let data = self.blocks[container].list;
                // The indent is checked first, so that a whitespace-only line
                // inside the item's code block keeps its extra spaces.
                if self.indent >= data.marker_offset + data.padding {
                    self.advance_offset(data.marker_offset + data.padding, true);
                    Cont::Matched
                } else if self.blank && !self.blocks[container].children.is_empty() {
                    self.advance_next_nonspace();
                    Cont::Matched
                } else {
                    Cont::Failed
                }
            }
            BKind::Heading
            | BKind::ThematicBreak
            | BKind::FrontMatter
            | BKind::TableRow
            | BKind::TableCell => Cont::Failed,
            // cmark-gfm continues a table on any line that has a cell,
            // whatever its indent; a block that starts on the line closes
            // the table.
            BKind::Table => {
                if table::split_row(&self.line[self.next_nonspace..])
                    .is_some_and(|cells| !cells.is_empty())
                {
                    Cont::Matched
                } else {
                    Cont::Failed
                }
            }
            // A footnote definition continues on a line indented four
            // columns, and on an empty line; a line of spaces ends it.
            BKind::FootnoteDefinition => {
                if self.indent >= CODE_INDENT {
                    self.advance_offset(CODE_INDENT, true);
                    Cont::Matched
                } else if self.line.is_empty() {
                    Cont::Matched
                } else {
                    Cont::Failed
                }
            }
            BKind::CodeBlock => {
                let (fenced, fence_char, fence_len, fence_offset) = {
                    let b = &self.blocks[container];
                    (b.fenced, b.fence_char, b.fence_len, b.fence_offset)
                };
                if fenced {
                    if self.indent <= 3 && self.peek(self.next_nonspace) == Some(fence_char) {
                        let rest = &self.line.as_bytes()[self.next_nonspace..];
                        let run = rest.iter().take_while(|&&c| c == fence_char).count();
                        if run >= fence_len && rest[run..].iter().all(|&c| is_space_or_tab(c)) {
                            self.finalize(container, self.line_end());
                            return Cont::Done;
                        }
                    }
                    let mut i = fence_offset;
                    while i > 0 && self.peek(self.offset).is_some_and(is_space_or_tab) {
                        self.advance_offset(1, true);
                        i -= 1;
                    }
                    Cont::Matched
                } else if self.indent >= CODE_INDENT {
                    self.advance_offset(CODE_INDENT, true);
                    Cont::Matched
                } else if self.blank {
                    self.advance_next_nonspace();
                    Cont::Matched
                } else {
                    Cont::Failed
                }
            }
            BKind::HtmlBlock => {
                if self.blank && matches!(self.blocks[container].html_type, 6 | 7) {
                    Cont::Failed
                } else {
                    Cont::Matched
                }
            }
            BKind::Paragraph => {
                if self.blank {
                    Cont::Failed
                } else {
                    Cont::Matched
                }
            }
        }
    }

    fn parse_list_marker(&mut self, container: usize) -> Option<ListData> {
        if self.indent >= 4 {
            return None;
        }
        let rest = &self.line.as_bytes()[self.next_nonspace..];
        let mut data = ListData {
            tight: true,
            marker_offset: self.indent,
            ..ListData::default()
        };
        let in_paragraph = self.blocks[container].kind == BKind::Paragraph;
        let marker_len = match rest.first()? {
            c @ (b'*' | b'+' | b'-') => {
                data.bullet = *c;
                1
            }
            c if c.is_ascii_digit() => {
                let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
                if digits > 9 {
                    return None;
                }
                let delimiter = *rest.get(digits)?;
                if delimiter != b'.' && delimiter != b')' {
                    return None;
                }
                let start: u64 = std::str::from_utf8(&rest[..digits]).ok()?.parse().ok()?;
                if in_paragraph && start != 1 {
                    return None;
                }
                data.ordered = true;
                data.start = start;
                data.delimiter = delimiter;
                digits + 1
            }
            _ => return None,
        };
        match rest.get(marker_len) {
            None | Some(b' ' | b'\t') => {}
            Some(_) => return None,
        }
        if in_paragraph && rest[marker_len..].iter().all(|&c| is_space_or_tab(c)) {
            return None;
        }
        self.advance_next_nonspace();
        self.advance_offset(marker_len, true);
        let spaces_start_col = self.column;
        let spaces_start_offset = self.offset;
        let spaces_start_tab = self.partially_consumed_tab;
        loop {
            self.advance_offset(1, true);
            let next = self.peek(self.offset);
            if !(self.column - spaces_start_col < 5 && next.is_some_and(is_space_or_tab)) {
                break;
            }
        }
        let blank_item = self.peek(self.offset).is_none();
        let spaces_after_marker = self.column - spaces_start_col;
        if !(1..5).contains(&spaces_after_marker) || blank_item {
            data.padding = marker_len + 1;
            self.column = spaces_start_col;
            self.offset = spaces_start_offset;
            self.partially_consumed_tab = spaces_start_tab;
            if self.peek(self.offset).is_some_and(is_space_or_tab) {
                self.advance_offset(1, true);
            }
        } else {
            data.padding = marker_len + spaces_after_marker;
        }
        Some(data)
    }

    /// How many block quotes and list items enclose `block`, itself
    /// included.
    fn nesting(&self, mut block: usize) -> usize {
        let mut depth = 0;
        while block != 0 {
            if matches!(
                self.blocks[block].kind,
                BKind::BlockQuote | BKind::Item | BKind::FootnoteDefinition
            ) {
                depth += 1;
            }
            block = self.blocks[block].parent;
        }
        depth
    }

    /// Record that the opener at the next non-space position was read as
    /// text because it was nested too deeply.
    fn too_deep(&mut self) {
        if self.deep.is_none() {
            self.deep = Some(self.line_start + self.next_nonspace);
        }
    }

    #[allow(clippy::too_many_lines)] // found by clippy 1.97; left as it is in this change
    fn try_starts(&mut self, container: usize) -> Start {
        let line = self.line;
        let bytes = line.as_bytes();
        let first = self.peek(self.next_nonspace);
        let container_kind = self.blocks[container].kind;
        // Block quotes and list items open only below the nesting limit;
        // deeper openers are read as text.
        let may_nest = self.nesting(container) < MAX_NESTING;

        // Block quote.
        if !self.indented && first == Some(b'>') && !may_nest {
            self.too_deep();
        } else if !self.indented && first == Some(b'>') {
            self.advance_next_nonspace();
            self.advance_offset(1, false);
            if self.peek(self.offset).is_some_and(is_space_or_tab) {
                self.advance_offset(1, true);
            }
            self.close_unmatched_blocks();
            self.add_child(BKind::BlockQuote, self.next_nonspace);
            return Start::Container;
        }

        // ATX heading.
        if !self.indented && first == Some(b'#') {
            let rest = &bytes[self.next_nonspace..];
            let hashes = rest.iter().take_while(|&&c| c == b'#').count();
            if hashes <= 6 && rest.get(hashes).is_none_or(|&c| is_space_or_tab(c)) {
                let marker_end = self.next_nonspace + hashes;
                let content_at = marker_end
                    + bytes[marker_end..]
                        .iter()
                        .take_while(|&&c| is_space_or_tab(c))
                        .count();
                let start = self.next_nonspace;
                self.advance_next_nonspace();
                self.close_unmatched_blocks();
                let heading = self.add_child(BKind::Heading, start);
                let raw = &line[content_at..];
                let trimmed = raw.trim_end_matches([' ', '\t']);
                let without = trimmed.trim_end_matches('#');
                let content = if without.len() == trimmed.len() {
                    trimmed
                } else if without.is_empty() || without.ends_with([' ', '\t']) {
                    without.trim_end_matches([' ', '\t'])
                } else {
                    trimmed
                };
                let block = &mut self.blocks[heading];
                block.level = u8::try_from(hashes).unwrap_or(6);
                content.clone_into(&mut block.content);
                block.segs.push((0, self.line_start + content_at));
                self.advance_to_line_end();
                return Start::Leaf;
            }
        }

        // Fenced code block.
        if !self.indented && matches!(first, Some(b'`' | b'~')) {
            let fence_char = first.unwrap_or(b'`');
            let rest = &bytes[self.next_nonspace..];
            let run = rest.iter().take_while(|&&c| c == fence_char).count();
            if run >= 3 && (fence_char == b'~' || !rest[run..].contains(&b'`')) {
                self.close_unmatched_blocks();
                let block = self.add_child(BKind::CodeBlock, self.next_nonspace);
                let indent = self.indent;
                let b = &mut self.blocks[block];
                b.fenced = true;
                b.fence_len = run;
                b.fence_char = fence_char;
                b.fence_offset = indent;
                self.advance_next_nonspace();
                self.advance_offset(run, false);
                return Start::Leaf;
            }
        }

        // HTML block.
        if !self.indented && first == Some(b'<') {
            let rest = &line[self.next_nonspace..];
            let maybe_lazy =
                !self.all_closed && !self.blank && self.blocks[self.tip].kind == BKind::Paragraph;
            for html_type in 1..=7u8 {
                if html_block_opens(rest, html_type)
                    && (html_type < 7 || (container_kind != BKind::Paragraph && !maybe_lazy))
                {
                    self.close_unmatched_blocks();
                    let block = self.add_child(BKind::HtmlBlock, self.offset);
                    self.blocks[block].html_type = html_type;
                    return Start::Leaf;
                }
            }
        }

        // Setext heading. A paragraph that was only link reference
        // definitions is no heading.
        let mut underline = false;
        if !self.indented
            && container_kind == BKind::Paragraph
            && matches!(first, Some(b'=' | b'-'))
        {
            let marker = first.unwrap_or(b'=');
            let rest = &bytes[self.next_nonspace..];
            let run = rest.iter().take_while(|&&c| c == marker).count();
            underline = rest[run..].iter().all(|&c| is_space_or_tab(c));
            if underline {
                self.close_unmatched_blocks();
                self.take_reference_definitions(container);
                let block = &mut self.blocks[container];
                if block.content_start < block.content.len() {
                    block.kind = BKind::Heading;
                    block.level = if marker == b'=' { 1 } else { 2 };
                    self.tip = container;
                    self.advance_to_line_end();
                    return Start::Leaf;
                }
            }
        }

        // Thematic break.
        if !self.indented && matches!(first, Some(b'*' | b'_' | b'-')) {
            let marker = first.unwrap_or(b'*');
            let rest = &bytes[self.next_nonspace..];
            #[allow(clippy::naive_bytecount)] // found by clippy 1.97; left as it is in this change
            let count = rest.iter().filter(|&&c| c == marker).count();
            if count >= 3 && rest.iter().all(|&c| c == marker || is_space_or_tab(c)) {
                self.close_unmatched_blocks();
                self.add_child(BKind::ThematicBreak, self.next_nonspace);
                self.advance_to_line_end();
                return Start::Leaf;
            }
        }

        // GFM footnote definition.
        if self.flavor.gfm()
            && !self.indented
            && let Some((label_end, opening)) =
                scan_footnote_definition(&bytes[self.next_nonspace..])
        {
            if may_nest {
                let start = self.next_nonspace;
                let label = clean(&line[start + 2..start + label_end]);
                self.close_unmatched_blocks();
                let block = self.add_child(BKind::FootnoteDefinition, start);
                let line_end = self.line_end();
                let b = &mut self.blocks[block];
                b.info = label;
                b.last_nonblank_end = line_end;
                self.advance_next_nonspace();
                self.advance_offset(opening, false);
                return Start::Container;
            }
            self.too_deep();
        }

        // List item.
        if (!self.indented || container_kind == BKind::List)
            && !may_nest
            && starts_list_marker(&bytes[self.next_nonspace..])
            && self.indent < 4
        {
            self.too_deep();
        } else if (!self.indented || container_kind == BKind::List)
            && may_nest
            && let Some(data) = self.parse_list_marker(container)
        {
            self.close_unmatched_blocks();
            let tip = &self.blocks[self.tip];
            let same_list = tip.kind == BKind::List
                && tip.list.ordered == data.ordered
                && tip.list.delimiter == data.delimiter
                && tip.list.bullet == data.bullet;
            if !same_list {
                let list = self.add_child(BKind::List, self.next_nonspace);
                self.blocks[list].list = data;
            }
            let item = self.add_child(BKind::Item, self.next_nonspace);
            self.blocks[item].list = data;
            return Start::Container;
        }

        // Indented code block.
        if self.indented && self.blocks[self.tip].kind != BKind::Paragraph && !self.blank {
            self.advance_offset(CODE_INDENT, true);
            self.close_unmatched_blocks();
            self.add_child(BKind::CodeBlock, self.offset);
            return Start::Leaf;
        }

        // GFM tables and task list items, which cmark-gfm's extensions try
        // after every other block start. A setext underline under a
        // paragraph of link reference definitions starts nothing in
        // cmark-gfm, so it is no delimiter row either.
        if self.flavor.gfm() {
            match container_kind {
                BKind::Paragraph if !self.indented && !underline => {
                    if let Some(start) = self.try_table_header(container) {
                        return start;
                    }
                }
                BKind::Table if !self.indented && !self.blank => {
                    if let Some(start) = self.try_table_row(container) {
                        return start;
                    }
                }
                BKind::Item => self.try_task(container),
                _ => {}
            }
        }

        Start::None
    }

    /// GFM: read the line as the delimiter row of a table whose header row
    /// is the last line of the paragraph `container`, as cmark-gfm's
    /// `try_opening_table_header` does. The paragraph becomes the table,
    /// and the lines before its last, if any, a new paragraph before it,
    /// whose text keeps no link reference definitions and loses the
    /// backslash of each `\|`.
    fn try_table_header(&mut self, container: usize) -> Option<Start> {
        let line: &'a str = self.line;
        let line = &line[self.next_nonspace..];
        if self.blocks[container].table_visited || !table::is_delimiter_row(line) {
            return None;
        }
        let delimiters = table::split_row(line)?;
        let b = &self.blocks[container];
        let found = table::header_row(&b.content[b.content_start..], b.lazy_space);
        let Some((last_line, cells)) = found.filter(|(_, cells)| cells.len() == delimiters.len())
        else {
            self.blocks[container].table_visited = true;
            return None;
        };
        let alignments = delimiters
            .iter()
            .map(|range| table::alignment(&line[range.clone()]))
            .collect();
        let b = &mut self.blocks[container];
        let content = std::mem::take(&mut b.content);
        let segs = std::mem::take(&mut b.segs);
        let header_at = b.content_start + last_line;
        let header_source = table::source_at(&segs, header_at);
        if last_line > 0 {
            let (text, map) =
                table::unescape_pipes_mapped(&content, b.content_start..header_at, &segs);
            let (parent, start) = (b.parent, b.start);
            let prefix = self.new_block(BKind::Paragraph, parent, start);
            let p = &mut self.blocks[prefix];
            p.open = false;
            p.end = table::source_at(&segs, header_at - 1);
            p.content = text;
            p.segs = map;
            let siblings = &mut self.blocks[parent].children;
            siblings.insert(siblings.len() - 1, prefix);
        }
        let b = &mut self.blocks[container];
        b.kind = BKind::Table;
        b.start = header_source;
        b.content_start = 0;
        b.table = TableData {
            alignments,
            rows: 1,
            cells: cells.len(),
        };
        let header_line = &content[header_at..content.len() - 1];
        let row = self.new_block(BKind::TableRow, container, header_source);
        let r = &mut self.blocks[row];
        r.open = false;
        r.header = true;
        r.end = header_source + header_line.len();
        self.blocks[container].children.push(row);
        for range in cells {
            self.table_cell(row, header_line, header_source, range);
        }
        self.advance_to_line_end();
        self.table_header_line = true;
        Some(Start::Leaf)
    }

    /// GFM: read the line as a body row of the table `container`, as
    /// cmark-gfm's `try_opening_table_row` does. Cells past the table's
    /// columns are dropped. Once the table has padded more than
    /// [`table::MAX_AUTOCOMPLETED_CELLS`] missing cells, it takes no more
    /// rows.
    fn try_table_row(&mut self, container: usize) -> Option<Start> {
        let data = &self.blocks[container].table;
        let columns = data.alignments.len();
        let padded = columns.saturating_mul(data.rows).saturating_sub(data.cells);
        if padded > table::MAX_AUTOCOMPLETED_CELLS {
            return None;
        }
        let line: &'a str = self.line;
        let line = &line[self.next_nonspace..];
        let cells = table::split_row(line).filter(|cells| !cells.is_empty())?;
        let source = self.line_start + self.next_nonspace;
        let row = self.new_block(BKind::TableRow, container, source);
        let line_end = self.line_end();
        let r = &mut self.blocks[row];
        r.open = false;
        r.end = line_end;
        self.blocks[container].children.push(row);
        let written = cells.len().min(columns);
        for range in cells.into_iter().take(written) {
            self.table_cell(row, line, source, range);
        }
        let data = &mut self.blocks[container].table;
        data.rows += 1;
        data.cells += written;
        self.advance_to_line_end();
        Some(Start::Leaf)
    }

    /// Add a cell to the table row `row`: `line[range]`, where `line`
    /// starts at offset `source` of the source.
    fn table_cell(&mut self, row: usize, line: &str, source: usize, range: Range<usize>) {
        let (text, map) = table::unescape_pipes_mapped(line, range.clone(), &[(0, source)]);
        let cell = self.new_block(BKind::TableCell, row, source + range.start);
        let c = &mut self.blocks[cell];
        c.open = false;
        c.end = source + range.end;
        c.content = text;
        c.segs = map;
        self.blocks[row].children.push(cell);
    }

    /// GFM: make the item `container` a task list item if its line reads
    /// as one, as cmark-gfm's `open_tasklist_item` does: the line, from its
    /// very start, is spaces, a list marker, spaces, `[ ]`, `[x]` or
    /// `[X]`, and a space. Then the box is skipped, and the item is checked
    /// if `[x]` or `[X]` appears anywhere on the line. The rest of the line
    /// is the item's text; no other block starts on it.
    fn try_task(&mut self, container: usize) {
        if !is_task_line(self.line) {
            return;
        }
        let checked = self.line.contains("[x]") || self.line.contains("[X]");
        self.blocks[container].task = Some(checked);
        self.advance_offset(3, false);
        self.find_next_nonspace();
    }

    fn incorporate_line(&mut self, line: &'a str, line_start: usize) {
        let mut container = 0;
        self.oldtip = self.tip;
        self.offset = 0;
        self.column = 0;
        self.blank = false;
        self.partially_consumed_tab = false;
        self.lead_space = false;
        self.line_number += 1;
        self.line = line;
        self.line_start = line_start;

        while let Some(&last) = self.blocks[container].children.last() {
            if !self.blocks[last].open {
                break;
            }
            container = last;
            self.find_next_nonspace();
            match self.continue_block(container) {
                Cont::Matched => {}
                Cont::Failed => {
                    container = self.blocks[container].parent;
                    break;
                }
                Cont::Done => return,
            }
        }

        self.all_closed = container == self.oldtip;
        self.last_matched = container;

        let mut matched_leaf = matches!(
            self.blocks[container].kind,
            BKind::CodeBlock | BKind::HtmlBlock
        );
        while !matched_leaf {
            self.find_next_nonspace();
            match self.try_starts(container) {
                Start::Container => container = self.tip,
                Start::Leaf => {
                    container = self.tip;
                    matched_leaf = true;
                }
                Start::None => {
                    self.lead_space = self.next_nonspace > self.offset;
                    self.advance_next_nonspace();
                    break;
                }
            }
        }

        if !self.all_closed && !self.blank && self.blocks[self.tip].kind == BKind::Paragraph {
            // Lazy paragraph continuation.
            self.add_line();
            self.blocks[self.tip].lazy_space = self.lead_space;
            return;
        }

        self.close_unmatched_blocks();
        if self.blank
            && let Some(&last) = self.blocks[container].children.last()
        {
            self.blocks[last].last_line_blank = true;
        }
        let block = &self.blocks[container];
        let kind = block.kind;
        // Block quote lines are never blank, since they start with `>`. Blank
        // lines in fenced code do not count towards loose lists, and neither
        // does the line that opens an empty list item.
        let last_line_blank = self.blank
            && !(kind == BKind::BlockQuote
                || (kind == BKind::CodeBlock && block.fenced)
                || (kind == BKind::Item
                    && block.children.is_empty()
                    && block.start_line == self.line_number));
        let mut up = container;
        loop {
            self.blocks[up].last_line_blank = last_line_blank;
            if up == 0 {
                break;
            }
            up = self.blocks[up].parent;
        }
        // cmark-gfm reads the rest of a table header's line as blank, so
        // a table with no body rows ends with a blank line, and makes the
        // list around it loose.
        if std::mem::take(&mut self.table_header_line) {
            self.blocks[container].last_line_blank = true;
        }

        match kind {
            BKind::Paragraph | BKind::CodeBlock | BKind::HtmlBlock => {
                self.add_line();
                self.blocks[container].lazy_space = false;
                let html_type = self.blocks[container].html_type;
                if kind == BKind::HtmlBlock
                    && (1..=5).contains(&html_type)
                    && html_block_closes(&self.line[self.offset..], html_type)
                {
                    self.finalize(container, self.line_end());
                }
            }
            _ => {
                if self.offset < self.line.len() && !self.blank {
                    self.add_child(BKind::Paragraph, self.offset);
                    self.advance_next_nonspace();
                    self.add_line();
                }
            }
        }
    }

    /// Convert a finished block and its children into the public tree.
    /// `deep` records where inline openers were first read as text.
    fn build(&self, index: usize, deep: &mut Option<usize>) -> Node {
        let block = &self.blocks[index];
        let mut children: Vec<Node> = block
            .children
            .iter()
            .map(|&c| self.build(c, deep))
            .collect();
        let kind = match block.kind {
            BKind::Document => Kind::Document,
            BKind::BlockQuote => Kind::BlockQuote,
            BKind::List => Kind::List {
                ordered: block.list.ordered,
                start: block.list.start,
                tight: block.list.tight,
                marker: if block.list.ordered {
                    block.list.delimiter
                } else {
                    block.list.bullet
                },
            },
            BKind::Item => match block.task {
                Some(checked) => Kind::TaskItem { checked },
                None => Kind::Item,
            },
            BKind::Table => Kind::Table {
                alignments: block.table.alignments.clone(),
            },
            BKind::TableRow => Kind::TableRow {
                header: block.header,
            },
            BKind::FootnoteDefinition => Kind::FootnoteDefinition {
                label: block.info.clone(),
                number: 0,
                references: 0,
            },
            BKind::ThematicBreak => Kind::ThematicBreak,
            BKind::CodeBlock => Kind::CodeBlock {
                info: block.info.clone(),
                literal: clean(&block.content[block.content_start..]),
                fenced: block.fenced,
                lines: block
                    .segs
                    .iter()
                    .filter(|seg| seg.0 >= block.content_start)
                    .map(|seg| (seg.0 - block.content_start, seg.1))
                    .collect(),
            },
            BKind::HtmlBlock => Kind::HtmlBlock(clean(&block.content)),
            BKind::FrontMatter => Kind::FrontMatter(clean(&block.content)),
            BKind::Paragraph | BKind::Heading | BKind::TableCell => {
                // ASCII whitespace is trimmed, as cmark does; other
                // Unicode whitespace, such as U+00A0, is content. A table
                // cell's text is already trimmed as cmark-gfm trims it.
                let trim: &[char] = if block.kind == BKind::TableCell {
                    &[]
                } else {
                    &INLINE_TRIM
                };
                let raw = &block.content[block.content_start..];
                let subject = raw.trim_start_matches(trim);
                let lead = raw.len() - subject.len();
                let subject = subject.trim_end_matches(trim);
                let map = SourceMap {
                    segs: &block.segs,
                    base: block.content_start + lead,
                };
                let cx = inlines::Context {
                    refmap: &self.refmap,
                    footnotes: &self.footnotes,
                    flavor: self.flavor,
                };
                children = inlines::parse(subject, &map, &cx, deep);
                match block.kind {
                    BKind::Paragraph => Kind::Paragraph,
                    BKind::Heading => Kind::Heading { level: block.level },
                    _ => Kind::TableCell,
                }
            }
        };
        Node {
            kind,
            span: block.start..block.end,
            children,
            attrs: None,
        }
    }
}

/// What is trimmed from both ends of a paragraph's or heading's text.
const INLINE_TRIM: [char; 6] = [' ', '\t', '\n', '\x0b', '\x0c', '\r'];

/// Whether `rest` (a line from its first non-space byte) begins with a list
/// marker followed by a space, a tab or the end of the line. Used only to
/// report openers too deep to read as list items.
fn starts_list_marker(rest: &[u8]) -> bool {
    let marker_len = match rest.first() {
        Some(b'*' | b'+' | b'-') => 1,
        Some(c) if c.is_ascii_digit() => {
            let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
            if digits > 9 || !matches!(rest.get(digits), Some(b'.' | b')')) {
                return false;
            }
            digits + 1
        }
        _ => return false,
    };
    matches!(rest.get(marker_len), None | Some(b' ' | b'\t'))
}

/// A space character of cmark-gfm's extension scanners: space, tab,
/// vertical tab or form feed.
fn is_spacechar(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | 0x0b | 0x0c)
}

/// Whether a line reads as cmark-gfm's task list scanner requires, from
/// the line's very start: space characters, a list marker (`-`, `+`, `*`,
/// or digits and any one character), space characters, `[ ]`, `[x]` or
/// `[X]`, and a space character. Because the scan starts at the line's
/// start, an item opened after a block quote marker or another list
/// marker on the same line is not a task.
fn is_task_line(line: &str) -> bool {
    let b = line.as_bytes();
    let lead = b.iter().take_while(|&&c| is_spacechar(c)).count();
    match b.get(lead) {
        Some(b'-' | b'+' | b'*') => spaced_box(b, lead + 1),
        Some(c) if c.is_ascii_digit() => {
            let digits = b[lead..].iter().take_while(|c| c.is_ascii_digit()).count();
            let end = lead + digits;
            // The "any one character" is the last digit, or the character
            // after the digits.
            (digits > 1 && spaced_box(b, end))
                || line[end..]
                    .chars()
                    .next()
                    .is_some_and(|c| spaced_box(b, end + c.len_utf8()))
        }
        _ => false,
    }
}

/// Space characters, then `[ ]`, `[x]` or `[X]`, then a space character,
/// at `at`.
fn spaced_box(b: &[u8], at: usize) -> bool {
    let spaces = b[at..].iter().take_while(|&&c| is_spacechar(c)).count();
    let at = at + spaces;
    spaces > 0
        && b.get(at) == Some(&b'[')
        && matches!(b.get(at + 1), Some(b' ' | b'x' | b'X'))
        && b.get(at + 2) == Some(&b']')
        && b.get(at + 3).is_some_and(|&c| is_spacechar(c))
}

/// GFM: the opening of a footnote definition at the start of `rest`, as
/// cmark-gfm's `scan_footnote_definition` reads it: `[^`, a label of one
/// or more characters other than `]`, space, tab and line endings, `]:`,
/// and spaces or tabs. Returns where the label ends and the opening's
/// length.
fn scan_footnote_definition(rest: &[u8]) -> Option<(usize, usize)> {
    if !rest.starts_with(b"[^") {
        return None;
    }
    let label_end = 2 + rest[2..]
        .iter()
        .take_while(|&&c| !matches!(c, b']' | b' ' | b'\t' | b'\r' | b'\n'))
        .count();
    if label_end == 2 || !rest[label_end..].starts_with(b"]:") {
        return None;
    }
    let after = label_end + 2;
    Some((
        label_end,
        after
            + rest[after..]
                .iter()
                .take_while(|&&c| is_space_or_tab(c))
                .count(),
    ))
}

/// Replace NUL with U+FFFD (spec §2.3).
fn clean(text: &str) -> String {
    if text.contains('\0') {
        text.replace('\0', "\u{fffd}")
    } else {
        text.to_owned()
    }
}

fn starts_with_ignore_case(text: &[u8], prefix: &[u8]) -> bool {
    text.len() >= prefix.len() && text[..prefix.len()].eq_ignore_ascii_case(prefix)
}

const HTML_BLOCK_TAGS: &[&str] = &[
    "address",
    "article",
    "aside",
    "base",
    "basefont",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hr",
    "html",
    "iframe",
    "legend",
    "li",
    "link",
    "main",
    "menu",
    "menuitem",
    "nav",
    "noframes",
    "ol",
    "optgroup",
    "option",
    "p",
    "param",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
    "ul",
];

/// Whether `line` (starting at `<`) opens an HTML block of the given type
/// (spec §4.6, start conditions 1 to 7).
pub(crate) fn html_block_opens(line: &str, html_type: u8) -> bool {
    let b = line.as_bytes();
    match html_type {
        1 => ["script", "pre", "textarea", "style"].iter().any(|tag| {
            starts_with_ignore_case(&b[1..], tag.as_bytes())
                && b.get(1 + tag.len())
                    .is_none_or(|&c| c == b'>' || crate::scan::is_ws(c))
        }),
        2 => b.starts_with(b"<!--"),
        3 => b.starts_with(b"<?"),
        4 => b.starts_with(b"<!") && b.get(2).is_some_and(u8::is_ascii_alphabetic),
        5 => b.starts_with(b"<![CDATA["),
        6 => {
            let at = if b.get(1) == Some(&b'/') { 2 } else { 1 };
            let len = b[at..]
                .iter()
                .take_while(|c| c.is_ascii_alphanumeric())
                .count();
            let name = line[at..at + len].to_ascii_lowercase();
            if !HTML_BLOCK_TAGS.contains(&name.as_str()) {
                return false;
            }
            let after = &b[at + len..];
            after.is_empty()
                || crate::scan::is_ws(after[0])
                || after[0] == b'>'
                || after.starts_with(b"/>")
        }
        _ => scan_open_tag(b, 0)
            .or_else(|| scan_close_tag(b, 0))
            .is_some_and(|end| b[end..].iter().all(|&c| crate::scan::is_ws(c))),
    }
}

/// Whether `line` holds the end condition of an HTML block of type 1 to 5.
pub(crate) fn html_block_closes(line: &str, html_type: u8) -> bool {
    match html_type {
        1 => {
            let lower = line.to_ascii_lowercase();
            ["</script>", "</pre>", "</textarea>", "</style>"]
                .iter()
                .any(|tag| lower.contains(tag))
        }
        2 => line.contains("-->"),
        3 => line.contains("?>"),
        4 => line.contains('>'),
        _ => line.contains("]]>"),
    }
}

/// Try to read one link reference definition from the start of `text`
/// (spec §4.7). Returns the number of bytes it occupies, or 0.
fn parse_reference(text: &str, refmap: &mut RefMap) -> usize {
    let b = text.as_bytes();
    let label_len = scan_link_label(text, 0);
    if label_len == 0 || b.get(label_len) != Some(&b':') {
        return 0;
    }
    let pos = skip_spnl(text, label_len + 1);
    let Some((destination, after_destination)) = scan_link_destination(text, pos) else {
        return 0;
    };
    if after_destination == pos {
        return 0;
    }
    let line_ends_at = |from: usize| -> Option<usize> {
        let mut i = from;
        while i < b.len() && is_space_or_tab(b[i]) {
            i += 1;
        }
        match b.get(i) {
            None => Some(i),
            Some(b'\n') => Some(i + 1),
            Some(_) => None,
        }
    };
    let before_title = skip_spnl(text, after_destination);
    let with_title = (before_title != after_destination)
        .then(|| scan_link_title(text, before_title))
        .flatten()
        .and_then(|(title, after)| line_ends_at(after).map(|end| (title, end)));
    let (title, end) = match with_title {
        Some(found) => found,
        None => match line_ends_at(after_destination) {
            Some(end) => (String::new(), end),
            None => return 0,
        },
    };
    let label = normalize_label(&text[..label_len]);
    if label.is_empty() {
        return 0;
    }
    refmap.entry(label).or_insert(inlines::Reference {
        destination,
        title,
        attrs: None,
    });
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The footnote definitions the block phase finds.
    fn footnotes(source: &str) -> Vec<(String, String)> {
        let mut map: Vec<(String, String)> = block_phase(source, Flavor::Gfm)
            .footnotes
            .into_iter()
            .collect();
        map.sort();
        map
    }

    #[test]
    fn footnote_definitions_fill_the_map_as_they_end() {
        assert_eq!(
            footnotes("[^Foo]: a\n[^foo]: b\n\n- [^x y]: c\n- [^\u{b}]: d\n> [^Bar]: e\n"),
            [
                ("BAR".to_owned(), "Bar".to_owned()),
                ("FOO".to_owned(), "Foo".to_owned()),
            ]
        );
        // The inner definition ends first, so its label is the one kept.
        assert_eq!(
            footnotes("[^a]: x\n    [^A]: y\n"),
            [("A".to_owned(), "A".to_owned())]
        );
        assert_eq!(footnotes("[^a]: x").len(), 1);
        assert!(
            block_phase("[^a]: x", Flavor::CommonMark)
                .footnotes
                .is_empty()
        );
    }

    #[test]
    fn task_lines() {
        for yes in [
            "- [ ] a",
            "* [x] a",
            "+ [X] a",
            "  - [ ]\t",
            "1. [ ] a",
            "1) [x] a",
            "12 [ ] a",
            "1\u{e9} [ ] a",
            "-\t[ ]\x0ba",
            "1  [ ] a",
        ] {
            assert!(is_task_line(yes), "{yes:?}");
        }
        for no in [
            "- [ ]",
            "-[ ] a",
            "- [y] a",
            "- [  ] a",
            "> - [ ] a",
            "- - [ ] a",
            "1 [ ] a",
            "1.[ ] a",
            "a [ ] b",
            "",
            "1",
        ] {
            assert!(!is_task_line(no), "{no:?}");
        }
    }
}
