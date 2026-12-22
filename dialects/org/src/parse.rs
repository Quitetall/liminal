//! The block syntax of `org@0.1`.
//!
//! A source is split into lines at LF, CRLF and lone CR. Heading lines
//! split it into sections first, so no block runs across a heading, as in
//! Org. Each section is then read as blocks. Every block decision looks at
//! whole lines and their indentation (spaces and tabs, one column each);
//! only the first line of a list item starts after its bullet, and that
//! line can only start a paragraph.
//!
//! Every scan is bounded: a `#+BEGIN_` line finds its `#+END_` line by
//! binary search over the end lines found up front, and lists and quotes
//! nested deeper than [`MAX_NESTING`] are read as text, so each line is
//! looked at a bounded number of times.

use std::ops::Range;

use liminal_dialect::limits::{MAX_NESTING, NESTING_MESSAGE};
use liminal_dialect::{Code, Diagnostic};

use crate::inline::{self, Subject, clean};
use crate::{Kind, Node};

/// What [`parse`] makes of a source.
pub(crate) struct Output {
    /// The top-level nodes: headings and blocks, in source order.
    pub(crate) roots: Vec<Node>,
    /// Problems found, in source order.
    pub(crate) diagnostics: Vec<Diagnostic>,
}

/// One line of the source, without its line ending.
#[derive(Debug, Clone, Copy)]
struct Line {
    start: usize,
    end: usize,
    /// The number of spaces and tabs it starts with.
    indent: usize,
    /// Whether it holds only spaces and tabs.
    blank: bool,
}

/// The part of a line a block reads: the whole line, or, on the first line
/// of a list item, what follows the bullet.
#[derive(Debug, Clone, Copy)]
struct View {
    line: usize,
    start: usize,
    end: usize,
}

/// The kinds of `#+BEGIN_` block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Block {
    Src,
    Example,
    Quote,
}

impl Block {
    const ALL: [Self; 3] = [Self::Src, Self::Example, Self::Quote];

    fn name(self) -> &'static str {
        match self {
            Self::Src => "SRC",
            Self::Example => "EXAMPLE",
            Self::Quote => "QUOTE",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Src => 0,
            Self::Example => 1,
            Self::Quote => 2,
        }
    }
}

/// A list item's bullet.
#[derive(Debug, Clone)]
struct Bullet {
    /// The bullet's column.
    indent: usize,
    ordered: bool,
    /// `-`, `+` or `*` for a bullet; `.` or `)` after a number.
    marker: char,
    /// Source offset where the item's text starts.
    content: usize,
    /// A `[@N]` counter, and its source range.
    counter: Option<(i64, Range<usize>)>,
}

fn split(source: &str) -> Vec<Line> {
    let bytes = source.as_bytes();
    let mut lines = Vec::new();
    let mut at = liminal_dialect::text_start(source);
    while at < bytes.len() {
        let start = at;
        while at < bytes.len() && bytes[at] != b'\n' && bytes[at] != b'\r' {
            at += 1;
        }
        let indent = leading_ws(&source[start..at]);
        lines.push(Line {
            start,
            end: at,
            indent,
            blank: start + indent == at,
        });
        if bytes.get(at) == Some(&b'\r') && bytes.get(at + 1) == Some(&b'\n') {
            at += 2;
        } else if at < bytes.len() {
            at += 1;
        }
    }
    lines
}

/// The number of spaces and tabs `text` starts with.
pub(crate) fn leading_ws(text: &str) -> usize {
    text.bytes()
        .take_while(|b| matches!(b, b' ' | b'\t'))
        .count()
}

fn is_blank(text: &str) -> bool {
    text.bytes().all(|b| matches!(b, b' ' | b'\t'))
}

fn trim_end(text: &str) -> &str {
    text.trim_end_matches([' ', '\t'])
}

/// The number of stars of a heading line.
pub(crate) fn heading(text: &str) -> Option<usize> {
    let stars = text.bytes().take_while(|&b| b == b'*').count();
    (stars > 0 && matches!(text.as_bytes().get(stars), None | Some(b' ' | b'\t'))).then_some(stars)
}

/// A `#+BEGIN_` line: the block it opens and what follows its name.
pub(crate) fn begin(text: &str) -> Option<(Block, &str)> {
    let text = &text[leading_ws(text)..];
    let prefix = text.get(..8)?;
    if !prefix.eq_ignore_ascii_case("#+BEGIN_") {
        return None;
    }
    let rest = &text[8..];
    Block::ALL.into_iter().find_map(|block| {
        let name = block.name();
        let head = rest.get(..name.len())?;
        let after = &rest[name.len()..];
        (head.eq_ignore_ascii_case(name)
            && matches!(after.as_bytes().first(), None | Some(b' ' | b'\t')))
        .then_some((block, after))
    })
}

fn is_end(text: &str, block: Block) -> bool {
    let text = text.trim_matches([' ', '\t']);
    text.len() == 6 + block.name().len()
        && text
            .get(..6)
            .is_some_and(|head| head.eq_ignore_ascii_case("#+END_"))
        && text[6..].eq_ignore_ascii_case(block.name())
}

fn is_rule(text: &str) -> bool {
    let text = text.trim_matches([' ', '\t']);
    text.len() >= 5 && text.bytes().all(|b| b == b'-')
}

/// The value of a `#+TITLE:` line, the document's title, trimmed: the key
/// in any case, then `:` and white space or the line's end.
pub(crate) fn title_keyword(text: &str) -> Option<&str> {
    let text = text.trim_matches([' ', '\t']);
    let key = text.get(..8)?;
    if !key.eq_ignore_ascii_case("#+TITLE:") {
        return None;
    }
    let value = &text[8..];
    matches!(value.as_bytes().first(), None | Some(b' ' | b'\t'))
        .then(|| value.trim_matches([' ', '\t']))
}

/// What a heading's text holds after its stars.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HeadingParts {
    pub(crate) todo: Option<&'static str>,
    /// The title's range in the text.
    pub(crate) title: Range<usize>,
    pub(crate) tags: Vec<String>,
}

fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '@' | '#' | '%')
}

/// Split a heading's text after its stars into keyword, title and tags.
pub(crate) fn split_heading(text: &str) -> HeadingParts {
    let mut start = leading_ws(text);
    let mut end = trim_end(text).len().max(start);
    let mut todo = None;
    for keyword in ["TODO", "DONE"] {
        let rest = &text[start..end];
        if rest.starts_with(keyword)
            && matches!(
                rest.as_bytes().get(keyword.len()),
                None | Some(b' ' | b'\t')
            )
        {
            todo = Some(keyword);
            start += keyword.len();
            start += leading_ws(&text[start..end]);
            break;
        }
    }
    let mut tags = Vec::new();
    let rest = &text[start..end];
    if rest.ends_with(':') {
        let token_start = rest.rfind([' ', '\t']).map_or(0, |at| at + 1);
        let token = &rest[token_start..];
        if token.len() >= 3
            && token.starts_with(':')
            && token[1..token.len() - 1]
                .split(':')
                .all(|tag| !tag.is_empty() && tag.chars().all(is_tag_char))
        {
            tags = token[1..token.len() - 1]
                .split(':')
                .map(str::to_owned)
                .collect();
            end = start + trim_end(&rest[..token_start]).len();
        }
    }
    HeadingParts {
        todo,
        title: start..end,
        tags,
    }
}

struct Parser<'s> {
    source: &'s str,
    lines: Vec<Line>,
    /// For each block kind, the lines that end such a block, in order.
    ends: [Vec<usize>; 3],
    diagnostics: Vec<Diagnostic>,
    /// Source offset of the first opener nested too deeply.
    deep: Option<usize>,
}

/// Parse a source into headings and blocks.
pub(crate) fn parse(source: &str) -> Output {
    let lines = split(source);
    let mut ends: [Vec<usize>; 3] = Default::default();
    for (index, line) in lines.iter().enumerate() {
        let text = &source[line.start..line.end];
        for block in Block::ALL {
            if is_end(text, block) {
                ends[block.index()].push(index);
            }
        }
    }
    let mut parser = Parser {
        source,
        lines,
        ends,
        diagnostics: Vec::new(),
        deep: None,
    };
    let mut roots = Vec::new();
    let mut section = 0;
    for index in 0..parser.lines.len() {
        let line = parser.lines[index];
        if let Some(stars) = heading(&source[line.start..line.end]) {
            parser.section(section..index, &mut roots);
            roots.push(parser.heading(index, stars));
            section = index + 1;
        }
    }
    parser.section(section..parser.lines.len(), &mut roots);
    let mut diagnostics = parser.diagnostics;
    if let Some(at) = parser.deep {
        diagnostics.push(Diagnostic::new(Code::TooDeep, at..at + 1, NESTING_MESSAGE));
    }
    diagnostics.sort_by_key(|diagnostic| diagnostic.range.start);
    Output { roots, diagnostics }
}

impl Parser<'_> {
    fn text(&self, view: View) -> &str {
        &self.source[view.start..view.end]
    }

    fn view(&self, line: usize) -> View {
        let Line { start, end, .. } = self.lines[line];
        View { line, start, end }
    }

    /// The number of spaces and tabs `view` starts with.
    fn indent(&self, view: View) -> usize {
        let line = self.lines[view.line];
        if view.start == line.start {
            line.indent
        } else {
            leading_ws(self.text(view))
        }
    }

    /// Whether `view` holds only spaces and tabs.
    fn blank(&self, view: View) -> bool {
        let line = self.lines[view.line];
        if view.start == line.start {
            line.blank
        } else {
            is_blank(self.text(view))
        }
    }

    /// `view` without the spaces and tabs it starts with.
    fn content(&self, view: View) -> &str {
        &self.text(view)[self.indent(view)..]
    }

    fn diagnose(&mut self, range: Range<usize>, message: String) {
        self.diagnostics
            .push(Diagnostic::new(Code::Org, range, message));
    }

    fn too_deep(&mut self, at: usize) {
        self.deep.get_or_insert(at);
    }

    fn inlines(&mut self, subject: &Subject) -> Vec<Node> {
        let (nodes, deep) = inline::parse(subject);
        if let Some(at) = deep {
            self.too_deep(at);
        }
        nodes
    }

    fn section(&mut self, lines: Range<usize>, out: &mut Vec<Node>) {
        let views: Vec<View> = lines.map(|line| self.view(line)).collect();
        out.extend(self.blocks(&views, 0, false).0);
    }

    fn heading(&mut self, index: usize, stars: usize) -> Node {
        let line = self.lines[index];
        if stars > 6 {
            self.diagnose(
                line.start..line.start + stars,
                "a heading deeper than level 6 is read as level 6".to_owned(),
            );
        }
        let after = line.start + stars;
        let parts = split_heading(&self.source[after..line.end]);
        let title = after + parts.title.start..after + parts.title.end;
        let subject = Subject::new([(title.start, &self.source[title])]);
        let children = self.inlines(&subject);
        let level = u8::try_from(stars.min(6)).unwrap_or(6);
        Node {
            kind: Kind::Heading {
                level,
                todo: parts.todo.map(str::to_owned),
                tags: parts.tags,
            },
            span: line.start..line.start + trim_end(&self.source[line.start..line.end]).len(),
            children,
        }
    }

    /// The index in `views` of the line that ends the `block` opened at
    /// `views[at]`, if there is one among `views`. `views` are whole,
    /// consecutive lines after `at`.
    fn end_of(&self, views: &[View], at: usize, block: Block) -> Option<usize> {
        let line = views[at].line;
        let last = views.last()?.line;
        let ends = &self.ends[block.index()];
        let end = *ends.get(ends.partition_point(|&end| end <= line))?;
        (end <= last).then_some(at + (end - line))
    }

    /// The list bullet `view` starts with, if it is a whole line.
    fn bullet(&self, view: View) -> Option<Bullet> {
        if view.start != self.lines[view.line].start {
            return None;
        }
        let indent = self.indent(view);
        let rest = self.content(view).as_bytes();
        let (width, ordered, marker) = match rest.first()? {
            b'-' => (1, false, '-'),
            b'+' => (1, false, '+'),
            b'*' if indent > 0 => (1, false, '*'),
            b'0'..=b'9' => {
                let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
                let marker = match rest.get(digits) {
                    Some(b'.') => '.',
                    Some(b')') => ')',
                    _ => return None,
                };
                if digits > 9 {
                    return None;
                }
                (digits + 1, true, marker)
            }
            _ => return None,
        };
        if !matches!(rest.get(width), None | Some(b' ' | b'\t')) {
            return None;
        }
        let mut content = view.start + indent + width;
        content += leading_ws(&self.source[content..view.end]);
        let mut counter = None;
        let after = &self.source[content..view.end];
        if let Some(inner) = after.strip_prefix("[@") {
            let digits = inner.bytes().take_while(u8::is_ascii_digit).count();
            if (1..=9).contains(&digits)
                && inner.as_bytes().get(digits) == Some(&b']')
                && matches!(inner.as_bytes().get(digits + 1), None | Some(b' ' | b'\t'))
            {
                let value = inner[..digits].parse().unwrap_or(1);
                let end = content + 3 + digits;
                counter = Some((value, content..end));
                content = end + leading_ws(&self.source[end..view.end]);
            }
        }
        Some(Bullet {
            indent,
            ordered,
            marker,
            content,
            counter,
        })
    }

    /// Whether `views[at]` starts a block that ends a paragraph.
    fn interrupts(&mut self, views: &[View], at: usize, depth: usize) -> bool {
        let view = views[at];
        let content = self.content(view);
        let start = view.start + self.indent(view);
        if is_rule(content) || (depth == 0 && title_keyword(content).is_some()) {
            return true;
        }
        if let Some((block, _)) = begin(content)
            && self.end_of(views, at, block).is_some()
        {
            if block == Block::Quote && depth >= MAX_NESTING {
                self.too_deep(start);
                return false;
            }
            return true;
        }
        if self.bullet(view).is_some() {
            if depth >= MAX_NESTING {
                self.too_deep(start);
                return false;
            }
            return true;
        }
        false
    }

    /// Read `views` as blocks. `depth` is how many lists and quotes they
    /// are inside. With `item`, the first view is the text after a list
    /// item's bullet, which can only start a paragraph. Also returns
    /// whether a blank line separates two of the blocks.
    fn blocks(&mut self, views: &[View], depth: usize, item: bool) -> (Vec<Node>, bool) {
        let mut out = Vec::new();
        let mut loose = false;
        let mut blank = false;
        let mut at = 0;
        while at < views.len() {
            if self.blank(views[at]) {
                blank |= !out.is_empty();
                at += 1;
                continue;
            }
            if blank {
                loose = true;
                blank = false;
            }
            if !(item && at == 0)
                && let Some((node, next)) = self.block(views, at, depth)
            {
                out.push(node);
                at = next;
                continue;
            }
            let (node, next) = self.paragraph(views, at, depth);
            out.push(node);
            at = next;
        }
        (out, loose)
    }

    /// The block other than a paragraph that `views[at]` starts, if any,
    /// and the index after it.
    fn block(&mut self, views: &[View], at: usize, depth: usize) -> Option<(Node, usize)> {
        let view = views[at];
        let content = self.content(view);
        let start = view.start + self.indent(view);
        let end = start + trim_end(content).len();
        if is_rule(content) {
            return Some((Node::leaf(Kind::Rule, start..end), at + 1));
        }
        if depth == 0
            && let Some(value) = title_keyword(content)
        {
            let keyword = Kind::Keyword {
                key: "TITLE".to_owned(),
                value: clean(value),
            };
            return Some((Node::leaf(keyword, start..end), at + 1));
        }
        if let Some((block, rest)) = begin(content) {
            let close = self.end_of(views, at, block)?;
            let close_view = views[close];
            let span = start..close_view.start + trim_end(self.text(close_view)).len();
            let content = &views[at + 1..close];
            let node = match block {
                Block::Quote => {
                    if depth >= MAX_NESTING {
                        self.too_deep(start);
                        return None;
                    }
                    Node {
                        kind: Kind::Quote,
                        span,
                        children: self.blocks(content, depth + 1, false).0,
                    }
                }
                Block::Src => self.code(content, clean(rest.trim_matches([' ', '\t'])), span),
                Block::Example => self.code(content, String::new(), span),
            };
            return Some((node, close + 1));
        }
        self.bullet(view)?;
        if depth >= MAX_NESTING {
            self.too_deep(start);
            return None;
        }
        Some(self.list(views, at, depth))
    }

    /// A code block's literal: its lines without their common indentation
    /// and with Org's comma escapes removed.
    fn code(&self, views: &[View], info: String, span: Range<usize>) -> Node {
        let common = views
            .iter()
            .map(|&view| self.text(view))
            .filter(|text| !is_blank(text))
            .map(leading_ws)
            .min()
            .unwrap_or(0);
        let mut literal = String::new();
        let mut lines = Vec::with_capacity(views.len());
        for &view in views {
            let text = self.text(view);
            let strip = leading_ws(text).min(common);
            let text = &text[strip..];
            let mut source = view.start + strip;
            let indent = leading_ws(text);
            let after = &text[indent..];
            let commas = after.bytes().take_while(|&b| b == b',').count();
            let escaped = commas > 0
                && (after[commas..].starts_with('*') || after[commas..].starts_with("#+"));
            lines.push((literal.len(), source));
            if escaped {
                if indent == 0 {
                    source += 1;
                    lines.last_mut().expect("just pushed").1 = source;
                }
                literal.push_str(&clean(&text[..indent]));
                literal.push_str(&clean(&after[1..]));
            } else {
                literal.push_str(&clean(text));
            }
            literal.push('\n');
        }
        Node::leaf(
            Kind::Code {
                info,
                literal,
                lines,
            },
            span,
        )
    }

    /// A paragraph starting at `views[at]`, and the index after it.
    fn paragraph(&mut self, views: &[View], at: usize, depth: usize) -> (Node, usize) {
        let mut next = at + 1;
        while next < views.len() && !self.blank(views[next]) && !self.interrupts(views, next, depth)
        {
            next += 1;
        }
        for index in at..next {
            let view = views[index];
            let start = view.start + self.indent(view);
            let line = trim_end(self.content(view));
            if !line.starts_with("#+") {
                continue;
            }
            let message = match begin(line) {
                Some((block, _)) if self.end_of(views, index, block).is_none() => {
                    let name = block.name();
                    format!("#+BEGIN_{name} has no #+END_{name}; the line is read as text")
                }
                Some(_) => continue,
                None => "#+ lines other than #+TITLE outside lists and quotes, and #+BEGIN_SRC, #+BEGIN_EXAMPLE and #+BEGIN_QUOTE blocks, are read as text".to_owned(),
            };
            self.diagnose(start..start + line.len(), message);
        }
        let paragraph = &views[at..next];
        let subject = Subject::new(paragraph.iter().map(|&view| (view.start, self.text(view))));
        let children = self.inlines(&subject);
        let first = paragraph[0];
        let last = paragraph[paragraph.len() - 1];
        let span = first.start + leading_ws(self.text(first))
            ..last.start + trim_end(self.text(last)).len();
        let span = span.start..span.end.max(span.start);
        (
            Node {
                kind: Kind::Paragraph,
                span,
                children,
            },
            next,
        )
    }

    /// The last view of the list item whose bullet is `views[at]`, at
    /// column `indent`, and whether two blank lines ended it.
    fn item_extent(&self, views: &[View], at: usize, indent: usize) -> (usize, bool) {
        let mut next = at + 1;
        let mut last = at;
        let mut blanks = 0;
        while next < views.len() {
            let view = views[next];
            if self.blank(view) {
                blanks += 1;
                if blanks >= 2 {
                    return (last, true);
                }
                next += 1;
                continue;
            }
            if self.indent(view) <= indent {
                break;
            }
            blanks = 0;
            if let Some((block, _)) = begin(self.content(view))
                && let Some(close) = self.end_of(views, next, block)
            {
                last = close;
                next = close + 1;
                continue;
            }
            last = next;
            next += 1;
        }
        (last, false)
    }

    /// The list whose first bullet is `views[at]`, and the index after it.
    fn list(&mut self, views: &[View], at: usize, depth: usize) -> (Node, usize) {
        let first = self.bullet(views[at]).expect("a list starts at a bullet");
        let indent = first.indent;
        let mut items = Vec::new();
        let mut loose = false;
        let mut start = 1;
        let mut at = at;
        let end = loop {
            let bullet = self.bullet(views[at]).expect("an item starts at a bullet");
            let (last, two_blank) = self.item_extent(views, at, indent);
            if let Some((value, range)) = bullet.counter {
                if items.is_empty() {
                    start = value;
                } else {
                    self.diagnose(
                        range,
                        "a counter after the first item of a list is ignored".to_owned(),
                    );
                }
            }
            let mut item_views = Vec::with_capacity(last - at + 1);
            item_views.push(View {
                line: views[at].line,
                start: bullet.content,
                end: views[at].end,
            });
            item_views.extend_from_slice(&views[at + 1..=last]);
            let (children, blank) = self.blocks(&item_views, depth + 1, true);
            loose |= blank;
            let last_view = views[last];
            let span =
                views[at].start + indent..last_view.start + trim_end(self.text(last_view)).len();
            let span = span.start..span.end.max(span.start);
            items.push(Node {
                kind: Kind::Item,
                span,
                children,
            });
            if two_blank {
                break last + 1;
            }
            let mut next = last + 1;
            let mut blanks = 0;
            while next < views.len() && self.blank(views[next]) {
                blanks += 1;
                next += 1;
            }
            match views.get(next).and_then(|&view| self.bullet(view)) {
                Some(bullet) if blanks < 2 && bullet.indent == indent => {
                    loose |= blanks > 0;
                    at = next;
                }
                _ => break last + 1,
            }
        };
        let span = items[0].span.start..items[items.len() - 1].span.end;
        (
            Node {
                kind: Kind::List {
                    ordered: first.ordered,
                    tight: !loose,
                    start: if first.ordered { start } else { 1 },
                    marker: first.marker,
                },
                span,
                children: items,
            },
            end,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;

    fn shape(nodes: &[Node]) -> String {
        let mut out = String::new();
        for node in nodes {
            let name = match &node.kind {
                Kind::Text(text) => {
                    out.push_str(text);
                    continue;
                }
                Kind::SoftBreak => {
                    out.push('|');
                    continue;
                }
                Kind::List {
                    ordered,
                    tight,
                    start,
                    marker,
                } => format!(
                    "list{}{}{start}{marker}",
                    if *ordered { "#" } else { "" },
                    if *tight { "" } else { "~" }
                ),
                Kind::Code { info, literal, .. } => format!("code[{info}]{literal:?}"),
                Kind::Heading { level, todo, tags } => {
                    format!("h{level}{}{tags:?}", todo.as_deref().unwrap_or(""))
                }
                kind => kind.name().to_owned(),
            };
            let _ = write!(out, "{name}(");
            out.push_str(&shape(&node.children));
            out.push(')');
        }
        out
    }

    fn read(source: &str) -> String {
        shape(&parse(source).roots)
    }

    #[test]
    fn headings_split_sections_and_carry_keywords_and_tags() {
        assert_eq!(
            read("* TODO Title :a:b@:\ntext\n*** x\n*bold* no"),
            "h1TODO[\"a\", \"b@\"](Title)paragraph(text)h3[](x)paragraph(strong(bold) no)"
        );
        assert_eq!(read("*\n* :a:\n* DONE"), "h1[]()h1[\"a\"]()h1DONE[]()");
        assert_eq!(read("******** deep"), "h6[](deep)");
    }

    #[test]
    fn lists_nest_by_indentation() {
        assert_eq!(
            read("- a\n - b\n  - c\n- d"),
            "list1-(item(paragraph(a)list1-(item(paragraph(b)list1-(item(paragraph(c))))))\
             item(paragraph(d)))"
        );
    }

    #[test]
    fn tightness_counters_and_two_blank_lines() {
        assert_eq!(
            read("- a\n- b"),
            "list1-(item(paragraph(a))item(paragraph(b)))"
        );
        assert_eq!(
            read("+ a\n\n+ b"),
            "list~1+(item(paragraph(a))item(paragraph(b)))"
        );
        assert_eq!(
            read("3. [@3] a\n4. b"),
            "list#3.(item(paragraph(a))item(paragraph(b)))"
        );
        assert_eq!(read("2) a"), "list#1)(item(paragraph(a)))");
        assert_eq!(
            read("- a\n\n\n- b"),
            "list1-(item(paragraph(a)))list1-(item(paragraph(b)))"
        );
        assert_eq!(
            read("- a\n\n  b"),
            "list~1-(item(paragraph(a)paragraph(b)))"
        );
        assert_eq!(read("-\n  - a"), "list1-(item(list1-(item(paragraph(a)))))");
        assert_eq!(read("- - a"), "list1-(item(paragraph(- a)))");
    }

    #[test]
    fn blocks_end_at_their_first_end_line() {
        assert_eq!(
            read("#+begin_src pgn :x\n  ,* a\n  ,#+END_SRC\n    b\n#+END_SRC"),
            "code[pgn :x]\"* a\\n#+END_SRC\\n  b\\n\"()"
        );
        assert_eq!(
            read("#+BEGIN_QUOTE\na\n#+BEGIN_QUOTE\nb\n#+END_QUOTE\nc\n#+END_QUOTE"),
            "block-quote(paragraph(a|#+BEGIN_QUOTE|b))paragraph(c|#+END_QUOTE)"
        );
        assert_eq!(read("#+BEGIN_SRC\nx"), "paragraph(#+BEGIN_SRC|x)");
        assert_eq!(
            read("- a\n  #+BEGIN_EXAMPLE\nless\n  #+END_EXAMPLE\n- b"),
            "list1-(item(paragraph(a)code[]\"less\\n\"())item(paragraph(b)))"
        );
        assert_eq!(
            read("a\n-----\nb"),
            "paragraph(a)thematic-break()paragraph(b)"
        );
    }

    #[test]
    fn deep_nesting_is_read_as_text() {
        let mut deep = String::new();
        for n in 0..200 {
            let _ = writeln!(deep, "{}- a", " ".repeat(n));
        }
        let output = parse(&deep);
        assert_eq!(output.diagnostics.len(), 1);
        assert_eq!(output.diagnostics[0].message, NESTING_MESSAGE);
    }
}
