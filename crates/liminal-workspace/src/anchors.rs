//! The ids a page has, found by walking its graph as the site renderer
//! walks it, with headings, footnotes, code blocks and links on the way.
//!
//! The site renderer (`liminal_dialect::html::render_into` with heading
//! ids) first keeps every id the document's backend gives other elements
//! (`HtmlBackend::ids`: an author's ids and footnotes' ids) from the
//! headings, then gives each heading it renders, in order, the next unique
//! slug of its text. The walk here does the same with the same `Page`, so
//! the ids agree; the test `anchors_oracle` checks them against the ids of
//! the rendered HTML.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::ops::Range;

use liminal_cir::view::NodeRef;
use liminal_dialect::html::{Links, Page, encode_uri};
use liminal_dialect::schema::Role;
use liminal_dialect::{HirValue, Registry, author, raw_html};
use liminal_hir::reserved;
use liminal_prose::kinds::{
    ALERT, CITATION, CITE, CODE, CODE_BLOCK, DIV, FOOTNOTE_DEFINITION, FOOTNOTE_REFERENCE,
    FRONT_MATTER, HEADING, HTML_BLOCK, HTML_INLINE, IMAGE, LINK, PARAGRAPH, SPAN, TABLE,
};

use crate::analysis::{
    Anchor, AnchorKind, Citation, Cite, FootnoteDefinition, FootnoteReference, Heading,
    SUMMARY_CHARS,
};
use crate::text::{cut, plain_text, slug_text};

/// The prose kinds whose HTML carries the id an author gave them.
const AUTHOR_KINDS: [&str; 9] = [
    HEADING, CODE_BLOCK, CODE, LINK, IMAGE, TABLE, DIV, SPAN, ALERT,
];

/// What a walk of a document found.
#[derive(Debug, Default)]
pub(crate) struct Walked {
    /// Each link: its range, destination, whether it is an image, and
    /// whether it is a URL in raw HTML (see [`raw_html`]) rather than a
    /// link node.
    pub(crate) links: Vec<(Range<usize>, String, bool, bool)>,
    /// For a URL in raw HTML that is not written as it is spelled: the
    /// place the renderer notes it at (see `Page::note_href`), and the
    /// range of `links` it is spelled at.
    pub(crate) html_hrefs: Vec<(Range<usize>, Range<usize>)>,
    pub(crate) headings: Vec<Heading>,
    pub(crate) anchors: Vec<Anchor>,
    pub(crate) footnotes: Vec<FootnoteDefinition>,
    pub(crate) footnote_references: Vec<FootnoteReference>,
    /// Each cite of each citation.
    pub(crate) cites: Vec<Cite>,
    /// Each citation, in source order.
    pub(crate) citations: Vec<Citation>,
    /// The first div whose id is `refs`, where a page's bibliography goes.
    pub(crate) refs: Option<Range<usize>>,
    pub(crate) code_blocks: Vec<Range<usize>>,
    /// Raw HTML blocks and front matter, where no link definition is.
    pub(crate) opaque: Vec<Range<usize>>,
    pub(crate) duplicate_ids: Vec<(Range<usize>, String)>,
    /// The author's classes, each once, in order of first use.
    pub(crate) classes: Vec<String>,
    pub(crate) title: Option<String>,
    pub(crate) summary: Option<String>,
    pub(crate) front: crate::analysis::FrontMatter,
    /// The elements a query finds, by where each starts.
    pub(crate) elements: Vec<crate::element::Element>,
    /// The `lim-query` blocks, in source order.
    pub(crate) query_blocks: Vec<crate::element::QueryBlock>,
}

/// The byte range of the source a node was read from, or `0..0`.
pub(crate) fn node_range(node: NodeRef<'_>) -> Range<usize> {
    node.provenance().map_or(0..0, |p| {
        usize::try_from(p.range.start).unwrap_or(usize::MAX)
            ..usize::try_from(p.range.end).unwrap_or(usize::MAX)
    })
}

/// The part a node's kind plays; kinds no schema declares are content.
fn role(registry: &Registry, node: NodeRef<'_>) -> Role {
    registry
        .kind_decl(node.kind())
        .map_or(Role::Content, |decl| decl.role)
}

/// The attribute holding the URI a node points at, if its kind has one.
fn href_attribute(registry: &Registry, node: NodeRef<'_>) -> Option<&'static str> {
    registry.kind_decl(node.kind())?.href
}

/// What the walk needs to know of a node's kind.
#[derive(Debug, Clone, Copy)]
struct KindFacts {
    /// Whether its role is content.
    content: bool,
    /// The attribute holding the URI it points at, if it has one.
    href: Option<&'static str>,
    /// Whether the HTML carries an id its author gives it: one of
    /// [`AUTHOR_KINDS`] other than a heading, whose ids are found apart.
    author: bool,
    /// Whether it is a kind of a language's own, not of prose, whose ids
    /// and pairs make it a record (see [`crate::element::ElementKind`]).
    record: bool,
}

/// The [`KindFacts`] of each kind of a view, found once per kind by
/// [`NodeRef::kind_index`]: a large page has many nodes and few kinds.
struct Kinds<'r> {
    registry: &'r Registry,
    known: Vec<Option<KindFacts>>,
}

impl<'r> Kinds<'r> {
    fn new(registry: &'r Registry) -> Self {
        Self {
            registry,
            known: Vec::new(),
        }
    }

    fn of(&mut self, node: NodeRef<'_>) -> KindFacts {
        let at = node.kind_index();
        if let Some(Some(facts)) = self.known.get(at) {
            return *facts;
        }
        let facts = KindFacts {
            content: role(self.registry, node) == Role::Content,
            href: href_attribute(self.registry, node),
            author: !node.is(HEADING) && AUTHOR_KINDS.contains(&node.kind()),
            record: liminal_prose::PROSE.kind(node.kind()).is_none(),
        };
        if self.known.len() <= at {
            self.known.resize(at + 1, None);
        }
        self.known[at] = Some(facts);
        facts
    }
}

/// Whether the page renders a node's children as content: not those of a
/// code block whose text is shown (one with no region in another dialect
/// that has a schema), nor front matter's.
fn renders_children(registry: &Registry, node: NodeRef<'_>) -> bool {
    if node.is(FRONT_MATTER) {
        return false;
    }
    if node.is(CODE_BLOCK) {
        return node
            .str_attr(reserved::EMBEDDED)
            .and_then(|name| registry.for_embed_name(name))
            .and_then(|guest| registry.primary_schema(guest))
            .is_some();
    }
    true
}

/// The bytes of a node's content: the hull of its children's ranges.
fn content_range(node: NodeRef<'_>) -> Option<Range<usize>> {
    let mut hull: Option<Range<usize>> = None;
    let mut stack: Vec<NodeRef<'_>> = node.children().collect();
    while let Some(child) = stack.pop() {
        if child.is_shared() {
            continue;
        }
        let range = node_range(child);
        if range.is_empty() {
            stack.extend(child.children());
            continue;
        }
        hull = Some(match hull {
            Some(hull) => hull.start.min(range.start)..hull.end.max(range.end),
            None => range,
        });
    }
    hull
}

/// Walk `document`, read from `text`, as the site renders it.
#[allow(clippy::too_many_lines)]
pub(crate) fn walk(registry: &Registry, text: &str, document: NodeRef<'_>) -> Walked {
    let mut page = Page::new(registry, Links::Verbatim).with_heading_ids();
    let mut found = Walked::default();
    let mut kinds = Kinds::new(registry);
    let mut headings: Vec<NodeRef<'_>> = Vec::new();
    let mut first_paragraph = None;
    let mut seen_classes: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut elements = crate::element::Elements::default();
    // (node, rendered as content, the footnote it is in by its index in
    // `found.footnotes`)
    let mut stack: Vec<(NodeRef<'_>, bool, Option<usize>)> = document
        .children()
        .rev()
        .map(|node| (node, kinds.of(node).content, None))
        .collect();
    while let Some((node, content, in_footnote)) = stack.pop() {
        if node.is_shared() {
            continue;
        }
        let range = node_range(node);
        if let Some(attribute) = kinds.of(node).href
            && let Some(destination) = node.str_attr(attribute)
        {
            found
                .links
                .push((range.clone(), destination.to_owned(), node.is(IMAGE), false));
        }
        let mut in_footnote = in_footnote;
        if content {
            match node.kind() {
                HEADING => headings.push(node),
                FOOTNOTE_DEFINITION => {
                    in_footnote = Some(found.footnotes.len());
                    found.footnotes.push(FootnoteDefinition {
                        label: node.str_attr("label").unwrap_or("").to_owned(),
                        number: node.int_attr("number").unwrap_or(0),
                        range: range.clone(),
                        text: plain_text(node),
                    });
                }
                FOOTNOTE_REFERENCE => found.footnote_references.push(FootnoteReference {
                    label: node.str_attr("label").unwrap_or("").to_owned(),
                    occurrence: node.int_attr("occurrence").unwrap_or(1),
                    range: range.clone(),
                }),
                CITATION => found.citations.push(Citation {
                    range: range.clone(),
                    cites: found.cites.len()..found.cites.len(),
                    footnote: in_footnote,
                }),
                CITE => {
                    let key = node.str_attr("key").unwrap_or("");
                    // A cite is a child of its citation, which the walk
                    // has just passed.
                    if let Some(citation) = found.citations.last_mut()
                        && citation.cites.end == found.cites.len()
                        && citation.range.start <= range.start
                        && range.end <= citation.range.end
                    {
                        citation.cites.end += 1;
                    }
                    found.cites.push(Cite {
                        key: key.to_owned(),
                        range: range.clone(),
                        key_range: key_range(text, &range, key),
                        prefix: node.str_attr("prefix").unwrap_or("").to_owned(),
                        suffix: node.str_attr("suffix").unwrap_or("").to_owned(),
                        suppress_author: node.bool_attr("suppress-author") == Some(true),
                    });
                }
                CODE_BLOCK => found.code_blocks.push(range.clone()),
                HTML_BLOCK | HTML_INLINE => {
                    if node.is(HTML_BLOCK) {
                        found.opaque.push(range.clone());
                    }
                    in_raw_html(text, node, &range, &mut found);
                }
                FRONT_MATTER => found.opaque.push(range.clone()),
                PARAGRAPH if first_paragraph.is_none() && in_footnote.is_none() => {
                    let words = plain_text(node);
                    if !words.is_empty() {
                        first_paragraph = Some(words);
                    }
                }
                _ => {}
            }
            // Classes are written in braces, `{.name}`, or given by a
            // grammar's templates.
            if let Some(HirValue::List(values)) = node.attr(author::CLASS) {
                for value in values {
                    if let HirValue::String(class) = value
                        && seen_classes.insert(class.clone())
                    {
                        found.classes.push(class.clone());
                    }
                }
            }
            let facts = kinds.of(node);
            let author_kind = facts.author;
            elements.visit(node, text, author_kind, facts.record);
            if author_kind && let Some(id) = node.str_attr(author::ID).filter(|id| !id.is_empty()) {
                if id == "refs" && node.is(DIV) && found.refs.is_none() {
                    found.refs = Some(range.clone());
                }
                found.anchors.push(Anchor {
                    id: id.to_owned(),
                    kind: AnchorKind::Explicit,
                    id_range: explicit_id(text, &range, id, false),
                    range: range.clone(),
                    heading: None,
                });
            }
        }
        let children_content = content && renders_children(registry, node);
        for child in node.children().rev() {
            let content = children_content && kinds.of(child).content;
            stack.push((child, content, in_footnote));
        }
    }

    // The ids kept from headings, as `render_into` keeps them.
    let nodes = page.content_children(document);

    let schema = document
        .str_attr(reserved::DIALECT)
        .and_then(|id| registry.by_id(id))
        .and_then(|dialect| registry.primary_schema(dialect));
    let mut duplicates = BTreeSet::new();
    if let Some(schema) = schema {
        let mut seen = BTreeSet::new();
        for id in schema.html.ids(&nodes, &page) {
            if seen.contains(&id) {
                duplicates.insert(id);
            } else {
                seen.insert(id.clone());
                page.reserve_id(id);
            }
        }
        if schema.id == liminal_prose::PROSE.id {
            footnote_anchors(
                &found.footnotes,
                &found.footnote_references,
                &mut found.anchors,
            );
        } else {
            // Another dialect's ids, such as Tessel's, at the top-level
            // node that gives each: those the walk has not found already,
            // such as a heading's in a grammar's document, each as many
            // times as it found them there.
            let walked = found.anchors.len();
            for node in &nodes {
                let range = node_range(*node);
                let mut inside: Vec<&str> = found.anchors[..walked]
                    .iter()
                    .filter(|a| range.start <= a.range.start && a.range.end <= range.end)
                    .map(|a| a.id.as_str())
                    .collect();
                let mut other = Vec::new();
                for id in schema.html.ids(std::slice::from_ref(node), &page) {
                    if let Some(at) = inside.iter().position(|known| *known == id) {
                        inside.swap_remove(at);
                        continue;
                    }
                    other.push(Anchor {
                        id,
                        kind: AnchorKind::Other,
                        range: range.clone(),
                        id_range: None,
                        heading: None,
                    });
                }
                found.anchors.extend(other);
            }
        }
    }

    let mut heading_elements = Vec::with_capacity(headings.len());
    for node in headings {
        let range = node_range(node);
        let written = node.str_attr(author::ID);
        let id = match written {
            Some(id) => (!id.is_empty()).then(|| id.to_owned()),
            None => page.heading_id(&slug_text(node, &page)),
        };
        let index = found.headings.len();
        if let Some(id) = &id {
            found.anchors.push(Anchor {
                id: id.clone(),
                kind: if written.is_some() {
                    AnchorKind::Explicit
                } else {
                    AnchorKind::Slug
                },
                id_range: written.and_then(|id| explicit_id(text, &range, id, true)),
                range: range.clone(),
                heading: Some(index),
            });
        }
        let words = plain_text(node);
        heading_elements.push(crate::element::heading(
            node,
            id.clone(),
            &words,
            range.clone(),
        ));
        found.headings.push(Heading {
            level: u8::try_from(node.int_attr("level").unwrap_or(1).clamp(1, 6)).unwrap_or(1),
            text: words,
            text_range: content_range(node),
            range,
            id,
            explicit_id: written.is_some(),
        });
    }
    let levels: Vec<(Range<usize>, u8)> = found
        .headings
        .iter()
        .map(|heading| (heading.range.clone(), heading.level))
        .collect();
    for (element, section) in heading_elements
        .iter_mut()
        .zip(crate::element::sections(&levels, text.len()))
    {
        element.section = Some(section);
    }
    found.elements = elements.found;
    found.elements.append(&mut heading_elements);
    found
        .elements
        .sort_by_key(|element| (element.range.start, element.range.end));
    found.query_blocks = elements.query_blocks;
    found
        .anchors
        .sort_by_key(|anchor| (anchor.range.start, anchor.range.end));
    found.duplicate_ids = duplicate_places(document, &duplicates);
    // And each element of raw HTML whose id is another's.
    let html = found
        .anchors
        .iter()
        .filter(|anchor| anchor.kind == AnchorKind::Html && duplicates.contains(&anchor.id))
        .map(|anchor| {
            let at = anchor
                .id_range
                .clone()
                .unwrap_or_else(|| anchor.range.clone());
            (at, anchor.id.clone())
        });
    found.duplicate_ids.extend(html.collect::<Vec<_>>());
    found
        .duplicate_ids
        .sort_by(|(a, x), (b, y)| (a.start, a.end, x).cmp(&(b.start, b.end, y)));
    found.duplicate_ids.dedup();

    found.title = liminal_prose::front_matter_title(document)
        .or_else(|| keyword_title(document))
        .or_else(|| first_heading(document))
        .or_else(|| data_title(document));
    let front = |key: &str| liminal_prose::front_matter_string(document, key);
    found.front = crate::analysis::FrontMatter {
        description: front("description"),
        date: front("date"),
        order: front("order"),
        draft: front("draft"),
        toc: front("toc"),
    };
    found.summary = first_paragraph.map(|text| cut(text, SUMMARY_CHARS));
    found
}

/// The ids footnotes give: each definition's `fn-LABEL`, at the
/// definition, and each reference's `fnref-LABEL` or `fnref-LABEL-N`, at
/// the reference. Only a reference the page shows gives one. GFM numbers
/// a footnote's references in the order they are read, those in a
/// definition the page leaves out (one nothing refers to) too, so the
/// first reference shown may be the second: a definition's back links
/// can point at references the page does not show.
fn footnote_anchors(
    definitions: &[FootnoteDefinition],
    references: &[FootnoteReference],
    anchors: &mut Vec<Anchor>,
) {
    let mut given = BTreeSet::new();
    for reference in references {
        let mut id = format!("fnref-{}", encode_uri(&reference.label));
        if reference.occurrence > 1 {
            let _ = write!(id, "-{}", reference.occurrence);
        }
        if given.insert(id.clone()) {
            anchors.push(Anchor {
                id,
                kind: AnchorKind::FootnoteReference,
                range: reference.range.clone(),
                id_range: None,
                heading: None,
            });
        }
    }
    for definition in definitions {
        let id = format!("fn-{}", encode_uri(&definition.label));
        if given.insert(id.clone()) {
            anchors.push(Anchor {
                id,
                kind: AnchorKind::Footnote,
                range: definition.range.clone(),
                id_range: None,
                heading: None,
            });
        }
    }
}

/// The ids and links of the raw HTML of `node`, as the page writes it
/// (GFM's tag filter applied; see [`liminal_dialect::raw_html`]).
///
/// An id or a link is at the place its value is spelled when it can be
/// found, else at the node. The renderer notes a link at the place of its
/// value counted from the start of the node (see `Page::note_href`): where
/// the HTML is written as it is in the source, as it is outside lists and
/// quotes, that is where it is spelled; where not, as when the tag filter
/// or a NUL lengthens it, `html_hrefs` ties the one to the other.
fn in_raw_html(text: &str, node: NodeRef<'_>, range: &Range<usize>, found: &mut Walked) {
    let literal = node.own_literal().unwrap_or("");
    let written = if node.bool_attr("tagfilter") == Some(true) {
        if node.is(HTML_BLOCK) {
            liminal_prose::tagfilter_block(literal)
        } else {
            liminal_prose::tagfilter_inline(literal)
        }
    } else {
        std::borrow::Cow::Borrowed(literal)
    };
    let source = text.get(range.clone()).unwrap_or("");
    let same = source == written.as_ref();
    let mut from = 0;
    // The last id given, and the element it was given to: an `a` may give
    // its id as both `id` and `name`.
    let mut last: Option<(usize, String)> = None;
    // Where `value`, the next attribute value, is spelled in the source.
    let mut find = |value: &str| {
        source
            .get(from..)
            .and_then(|rest| rest.find(value))
            .map(|at| {
                from += at + value.len();
                range.start + from - value.len()..range.start + from
            })
    };
    for attribute in raw_html::attributes(&written) {
        let spelled = attribute.value.clone();
        if attribute.is_link() {
            let noted = range.start + spelled.start..range.start + spelled.end;
            let place = if same {
                noted.clone()
            } else if let Some(place) = find(&written[spelled.clone()]) {
                found.html_hrefs.push((noted, place.clone()));
                place
            } else {
                range.clone()
            };
            found.links.push((
                place,
                raw_html::value(&written[spelled]).into_owned(),
                attribute.is_embedded(),
                true,
            ));
            continue;
        }
        if !attribute.is_id() {
            continue;
        }
        let id = raw_html::value(&written[spelled.clone()]).into_owned();
        let element = Some((attribute.tag_start, id.clone()));
        if id.is_empty() || last == element {
            continue;
        }
        last = element;
        let id_range = if same {
            Some(range.start + spelled.start..range.start + spelled.end)
        } else {
            find(&written[spelled.clone()])
        };
        found.anchors.push(Anchor {
            id,
            kind: AnchorKind::Html,
            range: range.clone(),
            id_range,
            heading: None,
        });
    }
}

/// Where `id` is written in an attribute block (`{#id}`, `{id=id}`,
/// `{id="id"}`) inside `range` of `text`: the last such place for a
/// heading, whose attributes end it, else the first.
fn explicit_id(text: &str, range: &Range<usize>, id: &str, last: bool) -> Option<Range<usize>> {
    let b = text.as_bytes();
    let end = range.end.min(b.len());
    let space = |c: u8| c.is_ascii_whitespace();
    let mut found = None;
    let mut i = range.start;
    while i < end {
        if b[i] != b'{' {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        loop {
            while j < end && space(b[j]) {
                j += 1;
            }
            if j >= end || b[j] == b'}' || b[j] == b'{' {
                break;
            }
            if b[j] == b'#' {
                let start = j + 1;
                while j < end && !space(b[j]) && b[j] != b'}' {
                    j += 1;
                }
                if &text[start..j] == id {
                    found = Some(start..j);
                    if !last {
                        return found;
                    }
                }
                continue;
            }
            let start = j;
            while j < end && !space(b[j]) && !matches!(b[j], b'}' | b'=') {
                j += 1;
            }
            if j >= end || b[j] != b'=' {
                continue;
            }
            let key = &text[start..j];
            j += 1;
            let value = if j < end && matches!(b[j], b'"' | b'\'') {
                let quote = b[j];
                let from = j + 1;
                j = from;
                while j < end && b[j] != quote {
                    j += 1;
                }
                let value = from..j;
                j = (j + 1).min(end);
                value
            } else {
                let from = j;
                while j < end && !space(b[j]) && b[j] != b'}' {
                    j += 1;
                }
                from..j
            };
            if key == "id" && &text[value.clone()] == id {
                found = Some(value);
                if !last {
                    return found;
                }
            }
        }
        i = j.max(i + 1);
    }
    found
}

/// Where each content node of `document` whose author's id is one of
/// `duplicates` starts, with the id, in source order.
fn duplicate_places(
    document: NodeRef<'_>,
    duplicates: &BTreeSet<String>,
) -> Vec<(Range<usize>, String)> {
    let mut found = Vec::new();
    if duplicates.is_empty() {
        return found;
    }
    let mut stack: Vec<NodeRef<'_>> = document.children().collect();
    while let Some(node) = stack.pop() {
        if node.is_shared() {
            continue;
        }
        if let Some(id) = node.str_attr(author::ID)
            && duplicates.contains(id)
        {
            found.push((node_range(node), id.to_owned()));
        }
        stack.extend(node.children());
    }
    found.sort_by(|(a, x), (b, y)| (a.start, a.end, x).cmp(&(b.start, b.end, y)));
    found
}

/// `text` on one line: each run of white space one space, none at either
/// end. `None` if nothing is left.
fn one_line(text: &str) -> Option<String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!line.is_empty()).then_some(line)
}

/// The title an Org document's `#+TITLE:` lines give it: their values, one
/// after another, as Org joins them.
fn keyword_title(document: NodeRef<'_>) -> Option<String> {
    let values: Vec<&str> = document
        .children()
        .filter(|node| !node.is_shared() && node.is(liminal_org::KEYWORD))
        .filter(|node| node.str_attr("key") == Some("TITLE"))
        .filter_map(|node| node.str_attr("value"))
        .collect();
    one_line(&values.join(" "))
}

/// The title a document of data gives itself: the `Event` tag its PGN
/// games share (`?`, unknown, is none), or else, for one game, its players,
/// `White – Black`; or the string a JSON object's `title` member holds.
fn data_title(document: NodeRef<'_>) -> Option<String> {
    let top: Vec<NodeRef<'_>> = document
        .children()
        .filter(|node| !node.is_shared())
        .collect();
    let games: Vec<NodeRef<'_>> = top
        .iter()
        .copied()
        .filter(|node| node.is("chess.game"))
        .collect();
    if !games.is_empty() {
        let tag = |game: NodeRef<'_>, name: &str| {
            game.children()
                .find(|tag| tag.is("chess.tag") && tag.str_attr("name") == Some(name))
                .and_then(|tag| tag.str_attr("value"))
                .filter(|value| value.trim() != "?")
                .and_then(one_line)
        };
        let events: Vec<Option<String>> = games.iter().map(|game| tag(*game, "Event")).collect();
        if let Some(Some(event)) = events.first()
            && events.iter().all(|other| other.as_ref() == Some(event))
        {
            return Some(event.clone());
        }
        if let [game] = games.as_slice()
            && let (Some(white), Some(black)) = (tag(*game, "White"), tag(*game, "Black"))
        {
            return Some(format!("{white} \u{2013} {black}"));
        }
        return None;
    }
    let [object] = top.as_slice() else {
        return None;
    };
    if !object.is(liminal_data::kinds::OBJECT) {
        return None;
    }
    let member = object.children().find(|member| {
        member.is(liminal_data::kinds::MEMBER) && member.str_attr("key") == Some("title")
    })?;
    let value = member.children().find(|value| !value.is_shared())?;
    if !value.is(liminal_data::kinds::STRING) {
        return None;
    }
    one_line(value.own_literal()?)
}

/// The text of the first heading of a document, in reading order, as the
/// site titles a page.
fn first_heading(document: NodeRef<'_>) -> Option<String> {
    let mut stack: Vec<NodeRef<'_>> = document.children().rev().collect();
    while let Some(node) = stack.pop() {
        if node.is_shared() {
            continue;
        }
        if node.is(HEADING) {
            let text = plain_text(node);
            if !text.is_empty() {
                return Some(text);
            }
        }
        stack.extend(node.children().rev());
    }
    None
}

/// Where in `text` the cite at `range` writes `key`, `@` and all: after
/// the start of the cite, white space or the `-` that leaves the author
/// out. The whole cite if it is not found.
fn key_range(text: &str, range: &Range<usize>, key: &str) -> Range<usize> {
    let Some(cite) = text.get(range.clone()) else {
        return range.clone();
    };
    for written in [format!("@{{{key}}}"), format!("@{key}")] {
        let found = cite.match_indices(written.as_str()).find(|(at, _)| {
            cite[..*at]
                .chars()
                .next_back()
                .is_none_or(|c| c.is_whitespace() || c == '-')
        });
        if let Some((at, _)) = found {
            let start = range.start + at;
            return start..start + written.len();
        }
    }
    range.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_ids_are_found_in_attribute_blocks() {
        let text = "# A [b]{#x} {#x .c id=y}";
        let at = |id: &str, last: bool| {
            explicit_id(text, &(0..text.len()), id, last).map(|range| &text[range])
        };
        assert_eq!(at("x", true), Some("x"));
        assert_eq!(
            explicit_id(text, &(0..text.len()), "x", true)
                .unwrap()
                .start,
            14
        );
        assert_eq!(
            explicit_id(text, &(0..text.len()), "x", false)
                .unwrap()
                .start,
            9
        );
        assert_eq!(at("y", false), Some("y"));
        assert_eq!(at("z", false), None);
        let quoted = "::: {id=\"q r\"}";
        assert_eq!(
            explicit_id(quoted, &(0..quoted.len()), "q r", false).map(|r| &quoted[r]),
            Some("q r")
        );
    }
}
