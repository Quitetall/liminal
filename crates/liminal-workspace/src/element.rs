//! The elements of a page that a query finds (see [`crate::query`]): its
//! headings, its GFM task list items, every node an author gave an id, a
//! class or an attribute, and the records of a language of its own, such
//! as BibTeX's entries, found on the walk of its graph.
//!
//! An element keeps only what a query asks of it: its kind, place, id,
//! classes, attributes and a short text. A heading's attributes speak for
//! its whole section, so a heading also keeps its section's bytes.

use std::ops::Range;

use liminal_cir::view::NodeRef;
use liminal_dialect::{HirValue, author};
use liminal_id::NodeId;
use liminal_prose::kinds::{
    ALERT, CODE, CODE_BLOCK, DEFINITION, DIV, HARD_BREAK, HEADING, HTML_INLINE, IMAGE, ITEM, LINK,
    LIST, PARAGRAPH, SOFT_BREAK, SPAN, TABLE, TABLE_CELL, TERM,
};

use crate::anchors::node_range;
use crate::query::{Query, QueryError};
use crate::text::cut;

/// How many characters of its text an [`Element`] keeps.
pub const TEXT_CHARS: usize = 120;

/// What kind of node an [`Element`] is, as `kind:` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ElementKind {
    /// A heading: every heading is an element.
    Heading,
    /// A GFM task list item (`- [ ] …`), with the attribute `done`.
    Task,
    /// A list item given attributes by an attribute line at its start.
    ListItem,
    /// A paragraph given attributes by an attribute line before it.
    Paragraph,
    /// A fenced div (`::: {.note}`), the div an attribute line puts around
    /// another block, or an alert.
    Div,
    /// A bracketed span (`[text]{.c}`), or a word given attributes.
    Span,
    /// A code block or inline code.
    Code,
    /// A link or an image.
    Link,
    /// A table.
    Table,
    /// A node of a language's own with an id or pairs, such as a BibTeX
    /// entry, whose key is its id and whose fields are its pairs.
    Record,
}

impl ElementKind {
    /// Every kind, in the order the guide lists them.
    pub const ALL: [Self; 10] = [
        Self::Heading,
        Self::Task,
        Self::ListItem,
        Self::Paragraph,
        Self::Div,
        Self::Span,
        Self::Code,
        Self::Link,
        Self::Table,
        Self::Record,
    ];

    /// The kind's name, as `kind:` and the output of `lim query` write it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Heading => "heading",
            Self::Task => "task",
            Self::ListItem => "list-item",
            Self::Paragraph => "paragraph",
            Self::Div => "div",
            Self::Span => "span",
            Self::Code => "code",
            Self::Link => "link",
            Self::Table => "table",
            Self::Record => "record",
        }
    }

    /// The kind named `name`.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// A node of a page a query can find: a heading, a task, or a node with an
/// author's id, class or attribute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    /// What kind of node it is.
    pub kind: ElementKind,
    /// The node's bytes. For a heading, the heading line alone (see
    /// [`Element::section`]).
    pub range: Range<usize>,
    /// Its id: the id its author gave it, or a heading's slug.
    pub id: Option<String>,
    /// The classes its author gave it, in the order written.
    pub classes: Vec<String>,
    /// Its attributes, by key, each value as written: the author's pairs,
    /// and a task's `done` (`true` or `false`).
    pub attributes: Vec<(String, String)>,
    /// Its text on one line: a heading's text, or the first words of any
    /// other, cut after about [`TEXT_CHARS`] characters.
    pub text: String,
    /// For a heading, its section: from the heading to the next heading
    /// of the same or a higher level, or the end of the file. The
    /// heading's attributes speak for all of it.
    pub section: Option<Range<usize>>,
}

impl Element {
    /// The value of attribute `key`.
    #[must_use]
    pub fn attribute(&self, key: &str) -> Option<&str> {
        self.attributes
            .binary_search_by(|(name, _)| name.as_str().cmp(key))
            .ok()
            .map(|at| self.attributes[at].1.as_str())
    }

    /// The bytes it speaks for: its section if it is a heading, else its
    /// own.
    #[must_use]
    pub fn extent(&self) -> Range<usize> {
        self.section.clone().unwrap_or_else(|| self.range.clone())
    }
}

/// A fenced code block whose info string's first word is `lim-query`: a
/// query whose results a built page shows in its place.
#[derive(Debug, Clone, PartialEq)]
pub struct QueryBlock {
    /// The code block's bytes.
    pub range: Range<usize>,
    /// The query, or why it does not parse. A position in the error counts
    /// from the start of the query's text.
    pub query: Result<Query, QueryError>,
    /// Where the query's text is in the file, when it could be found.
    pub text_start: Option<usize>,
    /// The caption the info string gives it with `title=`.
    pub title: Option<String>,
    /// The id its author gave the block.
    pub id: Option<String>,
    /// The classes its author gave it.
    pub classes: Vec<String>,
    /// The attributes its author gave it, by key.
    pub attributes: Vec<(String, String)>,
}

/// The author's id, classes and pairs of a node, pairs by key; `None` if it
/// has none of them.
type Authored = (Option<String>, Vec<String>, Vec<(String, String)>);

/// What the author wrote about `node`: its id, classes and pairs.
fn authored(node: NodeRef<'_>) -> Option<Authored> {
    let id = node
        .str_attr(author::ID)
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    let classes: Vec<String> = match node.attr(author::CLASS) {
        Some(HirValue::List(values)) => values
            .iter()
            .filter_map(|value| match value {
                HirValue::String(class) if !class.is_empty() => Some(class.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let pairs: Vec<(String, String)> = node
        .attributes()
        .filter_map(|(name, value)| {
            let key = name.strip_prefix(author::PREFIX)?;
            match value {
                HirValue::String(value) => Some((key.to_owned(), value.clone())),
                _ => None,
            }
        })
        .collect();
    (id.is_some() || !classes.is_empty() || !pairs.is_empty()).then_some((id, classes, pairs))
}

/// Add `more`, written later, to `into`: the first id wins, classes are
/// kept once, and a pair replaces one with the same key.
fn merge(into: &mut Authored, more: Authored) {
    if into.0.is_none() {
        into.0 = more.0;
    }
    for class in more.1 {
        if !into.1.contains(&class) {
            into.1.push(class);
        }
    }
    for (key, value) in more.2 {
        match into.2.binary_search_by(|(name, _)| name.cmp(&key)) {
            Ok(at) => into.2[at].1 = value,
            Err(at) => into.2.insert(at, (key, value)),
        }
    }
}

/// Whether `node` is a div that an attribute line put around the block
/// after it, which its source starts with: `{.note}` on a line of its
/// own, not a fenced div's `:::`.
fn attribute_line_div(node: NodeRef<'_>, text: &str) -> bool {
    node.is(DIV)
        && text
            .get(node_range(node))
            .is_some_and(|source| source.starts_with('{'))
}

/// The text of `node` on one line, cut after about [`TEXT_CHARS`]
/// characters: its literals, with runs of white space, line breaks and
/// the bounds of blocks made one space, raw inline HTML and the nodes of
/// kinds `skip` left out. It stops once it has enough.
pub(crate) fn short_text(node: NodeRef<'_>, skip: &[&str]) -> String {
    let mut out = String::new();
    let mut chars = 0;
    let mut space = false;
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        let kind = node.kind();
        if kind == HTML_INLINE || skip.contains(&kind) {
            continue;
        }
        if matches!(
            kind,
            SOFT_BREAK | HARD_BREAK | PARAGRAPH | TABLE_CELL | ITEM | HEADING | TERM | DEFINITION
        ) {
            space = !out.is_empty();
        }
        if let Some(literal) = node.literal() {
            for c in literal.chars() {
                if c.is_whitespace() {
                    space = !out.is_empty();
                    continue;
                }
                if space {
                    out.push(' ');
                    chars += 1;
                    space = false;
                }
                out.push(c);
                chars += 1;
                if chars > TEXT_CHARS {
                    return cut(out, TEXT_CHARS);
                }
            }
        }
        stack.extend(node.children().rev());
    }
    out
}

/// The first line of a code block's code that is not blank, cut.
fn first_line(code: &str) -> String {
    let line = code
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    cut(crate::text::collapse(line), TEXT_CHARS)
}

/// What the walk of a page finds for its elements, besides headings,
/// which it makes at the end.
#[derive(Debug, Default)]
pub(crate) struct Elements {
    pub(crate) found: Vec<Element>,
    pub(crate) query_blocks: Vec<QueryBlock>,
    /// Nodes whose attributes a list item took: they are not elements of
    /// their own.
    taken: Vec<NodeId>,
}

impl Elements {
    /// Look at `node`, a node of a page whose text is `text` that the
    /// page renders as content. `author` says whether the node's kind
    /// carries an author's attributes; `record` whether it is a kind of a
    /// language's own, whose attributes make it a record.
    pub(crate) fn visit(&mut self, node: NodeRef<'_>, text: &str, author: bool, record: bool) {
        if node.is(ITEM) {
            self.item(node, text);
            return;
        }
        if node.is(CODE_BLOCK) {
            self.query_block(node, text);
        }
        if !(author || record) {
            return;
        }
        if !self.taken.is_empty() && self.taken.contains(&node.id()) {
            return;
        }
        let Some((id, classes, attributes)) = authored(node) else {
            return;
        };
        let range = node_range(node);
        let (kind, text) = match node.kind() {
            DIV if attribute_line_div(node, text) && node.children().len() == 1 => {
                match node.children().next().filter(|child| child.is(PARAGRAPH)) {
                    Some(paragraph) => (ElementKind::Paragraph, short_text(paragraph, &[])),
                    None => (ElementKind::Div, short_text(node, &[])),
                }
            }
            DIV | ALERT => (ElementKind::Div, short_text(node, &[])),
            SPAN => (ElementKind::Span, short_text(node, &[])),
            CODE_BLOCK => (
                ElementKind::Code,
                first_line(node.own_literal().unwrap_or("")),
            ),
            CODE => (
                ElementKind::Code,
                cut(
                    crate::text::collapse(node.own_literal().unwrap_or("")),
                    TEXT_CHARS,
                ),
            ),
            LINK | IMAGE => (ElementKind::Link, short_text(node, &[])),
            TABLE => (ElementKind::Table, short_text(node, &[])),
            _ if record => (ElementKind::Record, short_text(node, &[])),
            _ => return,
        };
        self.found.push(Element {
            kind,
            range,
            id,
            classes,
            attributes,
            text,
            section: None,
        });
    }

    /// A list item: an element if it is a task, or if an attribute line at
    /// its start gives it attributes. A task also takes the attributes of
    /// a span of nothing but white space that ends its first paragraph, as
    /// `{due=2026-12-31}` after a space writes.
    fn item(&mut self, node: NodeRef<'_>, text: &str) {
        let task = node.str_attr("task");
        let mut written: Option<Authored> = None;
        if let Some(first) = node.children().next()
            && attribute_line_div(first, text)
            && let Some(found) = authored(first)
        {
            self.taken.push(first.id());
            written = Some(found);
        }
        if task.is_some()
            && let Some(span) = node
                .children()
                .find(|child| child.is(PARAGRAPH))
                .and_then(|paragraph| paragraph.children().next_back())
                .filter(|last| last.is(SPAN) && last.text().trim().is_empty())
            && let Some(found) = authored(span)
        {
            self.taken.push(span.id());
            match &mut written {
                Some(written) => merge(written, found),
                None => written = Some(found),
            }
        }
        if task.is_none() && written.is_none() {
            return;
        }
        let (id, classes, mut pairs) = written.unwrap_or_default();
        let kind = if let Some(task) = task {
            let done = if task == "checked" { "true" } else { "false" };
            match pairs.binary_search_by(|(name, _)| name.as_str().cmp("done")) {
                Ok(at) => done.clone_into(&mut pairs[at].1),
                Err(at) => pairs.insert(at, ("done".to_owned(), done.to_owned())),
            }
            ElementKind::Task
        } else {
            ElementKind::ListItem
        };
        self.found.push(Element {
            kind,
            range: node_range(node),
            id,
            classes,
            attributes: pairs,
            text: short_text(node, &[LIST]),
            section: None,
        });
    }

    /// A code block whose language is `lim-query`: its query, parsed.
    fn query_block(&mut self, node: NodeRef<'_>, text: &str) {
        let info = node.str_attr("info").unwrap_or("");
        if info.split_ascii_whitespace().next() != Some("lim-query") {
            return;
        }
        let range = node_range(node);
        let code = node.own_literal().unwrap_or("");
        // Where the code is spelled: inside the block, when it is written
        // there as it is (not across a block quote's or list's prefixes).
        let text_start = text
            .get(range.clone())
            .and_then(|source| source.find(code).filter(|_| !code.is_empty()))
            .map(|at| range.start + at);
        let (id, classes, attributes) = authored(node).unwrap_or_default();
        self.query_blocks.push(QueryBlock {
            range,
            query: Query::parse(code),
            text_start,
            title: liminal_prose::info_title(info).map(str::to_owned),
            id,
            classes,
            attributes,
        });
    }
}

/// The element of a heading `node`, whose id is `id`, whose text on one
/// line is `text` and whose section is `section`.
pub(crate) fn heading(
    node: NodeRef<'_>,
    id: Option<String>,
    text: &str,
    section: Range<usize>,
) -> Element {
    let (_, classes, attributes) = authored(node).unwrap_or_default();
    Element {
        kind: ElementKind::Heading,
        range: node_range(node),
        id,
        classes,
        attributes,
        text: cut(text.to_owned(), TEXT_CHARS),
        section: Some(section),
    }
}

/// The section of each heading of `headings`, given by its bytes and
/// level, in the same order: from the heading up to the next heading, in
/// source order, of the same or a higher level, or else to `end`.
pub(crate) fn sections(headings: &[(Range<usize>, u8)], end: usize) -> Vec<Range<usize>> {
    let mut order: Vec<usize> = (0..headings.len()).collect();
    order.sort_by_key(|&at| (headings[at].0.start, headings[at].0.end));
    let mut sections: Vec<Range<usize>> = headings.iter().map(|(range, _)| range.clone()).collect();
    // Headings not yet closed, by index.
    let mut open: Vec<usize> = Vec::new();
    for at in order {
        let (range, level) = &headings[at];
        while let Some(&before) = open.last().filter(|&&before| headings[before].1 >= *level) {
            sections[before].end = range.start.max(headings[before].0.end);
            open.pop();
        }
        open.push(at);
    }
    for at in open {
        sections[at].end = end.max(headings[at].0.end);
    }
    sections
}
