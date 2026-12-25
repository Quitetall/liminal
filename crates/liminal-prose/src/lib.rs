//! `prose@1`: the schema of running text, shared by the prose dialects.
//!
//! CommonMark, plain text and Org all lower to these kinds, so a graph
//! written from one can be rendered, checked and emitted as another. The
//! kind names are the ones CommonMark has always used. Text itself is the
//! pipeline's own `literal` kind.
//!
//! [`PROSE_HTML`] renders the kinds as the CommonMark specification's
//! examples expect, byte for byte, and GFM's kinds (tables, task items,
//! strikethrough, footnotes, the tag filter) as cmark-gfm 0.29.0.gfm.14
//! renders them.
//!
//! The Markdown superset (`gfmx@1`) adds divs, spans, alerts, definition
//! lists and math, and lets an author put an id, classes and key-value
//! pairs on some kinds ([`AUTHOR_ATTRIBUTES`]). [`PROSE_HTML`] writes
//! them as `docs/design/superset-plan.md` section 7 says: a div as `<div>`,
//! an alert with GitHub's markup, a definition list as `<dl>`, math as
//! `<span class="math inline">\(…\)</span>`, and an author's pairs as
//! `data-KEY` unless the key is on a short safe list.
//!
//! On a page of a built site ([`liminal_dialect::html::SiteOptions`]),
//! code is highlighted with classes that [`theme_css`] colours, a code
//! block can name its file as a caption, math is MathML, headings link to
//! themselves, tables scroll sideways and images load lazily.

pub mod cite;
pub mod footnotes;
mod front_matter;
mod highlight;
mod html;
mod math;
mod tagfilter;

pub use front_matter::{front_matter_string, front_matter_title};
pub use highlight::theme_css;
pub use html::{PROSE_HTML, ProseHtml, alert_title, info_title, math_html, span_element};
pub use liminal_dialect::html::{encode_uri, escape_href, escape_html};
pub use tagfilter::{mark_tagfilter, tagfilter_block, tagfilter_inline};

use liminal_dialect::schema::{AttrDecl, AttrType, KindDecl, Role, Schema};

/// The prose kind names.
pub mod kinds {
    /// A heading; attribute `level` (1 to 6).
    pub const HEADING: &str = "heading";
    /// A paragraph.
    pub const PARAGRAPH: &str = "paragraph";
    /// A bullet or ordered list; attributes `ordered`, `tight`, `start`,
    /// `marker`.
    pub const LIST: &str = "list";
    /// A list item; attribute `task` (`checked` or `unchecked`) on a GFM
    /// task list item.
    pub const ITEM: &str = "item";
    /// A block quote.
    pub const BLOCK_QUOTE: &str = "block-quote";
    /// A thematic break.
    pub const THEMATIC_BREAK: &str = "thematic-break";
    /// A code block; attributes `info`, `fenced`; its code is its literal.
    pub const CODE_BLOCK: &str = "code-block";
    /// A raw HTML block; the HTML is its literal. Attribute `tagfilter`
    /// (true) when GFM's tag filter disables tags in it.
    pub const HTML_BLOCK: &str = "html-block";
    /// A soft line break.
    pub const SOFT_BREAK: &str = "soft-break";
    /// A hard line break.
    pub const HARD_BREAK: &str = "hard-break";
    /// A code span; the code is its literal.
    pub const CODE: &str = "code";
    /// Emphasis.
    pub const EMPH: &str = "emph";
    /// Strong emphasis.
    pub const STRONG: &str = "strong";
    /// A link; attributes `destination`, `title`.
    pub const LINK: &str = "link";
    /// An image; attributes `destination`, `title`; its children are the
    /// alternative text.
    pub const IMAGE: &str = "image";
    /// Raw inline HTML; the HTML is its literal. Attribute `tagfilter` as
    /// for [`HTML_BLOCK`].
    pub const HTML_INLINE: &str = "html-inline";
    /// Struck-through text.
    pub const STRIKE: &str = "strike";
    /// Underlined text.
    pub const UNDERLINE: &str = "underline";
    /// A table; attribute `align`, one of `none`, `left`, `center` or
    /// `right` per column. Its children are [`TABLE_ROW`]s.
    pub const TABLE: &str = "table";
    /// A table row; attribute `header`. Its children are [`TABLE_CELL`]s,
    /// at most one per column; a shorter row renders padded.
    pub const TABLE_ROW: &str = "table-row";
    /// A table cell. Its children are inlines.
    pub const TABLE_CELL: &str = "table-cell";
    /// A reference to a footnote; attributes `label` (the definition's),
    /// `number` and `occurrence` (which reference to that footnote this
    /// is, from 1).
    pub const FOOTNOTE_REFERENCE: &str = "footnote-reference";
    /// A footnote's text; attributes `label`, `number` and `references`
    /// (how many references point at it). Its children are blocks.
    pub const FOOTNOTE_DEFINITION: &str = "footnote-definition";
    /// The footnotes of a document, in number order, at its end. Its
    /// children are [`FOOTNOTE_DEFINITION`]s.
    pub const FOOTNOTES: &str = "footnotes";
    /// Front matter, such as YAML between `---` lines at the start of a
    /// Markdown file; attribute `format` (`yaml`); the text is its
    /// literal. It renders as nothing.
    pub const FRONT_MATTER: &str = "front-matter";
    /// A division of blocks: a Markdown fenced div (`::: {.note}`), or the
    /// div an attribute line puts around a block. Its children are blocks.
    pub const DIV: &str = "div";
    /// A span of inlines: a Markdown bracketed span (`[text]{.c}`), or the
    /// span attributes put around a word or other inline. Its children
    /// are inlines.
    pub const SPAN: &str = "span";
    /// A GitHub alert (`> [!NOTE]`); attribute `type`: `note`, `tip`,
    /// `important`, `warning` or `caution`. Its children are blocks; the
    /// title is implied by the type.
    pub const ALERT: &str = "alert";
    /// A definition list. Its children are [`DEFINITION_ITEM`]s.
    pub const DEFINITION_LIST: &str = "definition-list";
    /// A term with its definitions: one [`TERM`], then one or more
    /// [`DEFINITION`]s; attribute `tight`: the definitions' paragraphs
    /// render without `<p>`.
    pub const DEFINITION_ITEM: &str = "definition-item";
    /// The term of a [`DEFINITION_ITEM`]. Its children are inlines.
    pub const TERM: &str = "term";
    /// One definition of a [`DEFINITION_ITEM`]. Its children are blocks.
    pub const DEFINITION: &str = "definition";
    /// TeX math; the TeX is its literal. Attribute `display`, written only
    /// when true, for display math.
    pub const MATH: &str = "math";
    /// A citation of works a bibliography lists, such as `[see @knuth84,
    /// p. 3; @sicp]` in the Markdown superset; its literal is the
    /// citation as written. Its children are [`CITE`]s, one for each
    /// work, in the order written.
    pub const CITATION: &str = "citation";
    /// One work a [`CITATION`] cites: attribute `key`, the work's key in
    /// a bibliography; `prefix` and `suffix`, the text written before and
    /// after it, such as `see` and `, p. 3`, each written only when there
    /// is one; and `suppress-author`, written only when true (`-@key`),
    /// for a work whose author the text around it already names.
    pub const CITE: &str = "cite";
}

/// The attributes an author may put on a heading, code block, code span,
/// link, image, table, div, span or alert (see
/// [`liminal_dialect::author`]): an id, a list of classes, and string
/// pairs under `attr.`.
pub const AUTHOR_ATTRIBUTES: &[AttrDecl] = &[
    attr("id", AttrType::String, false),
    attr("class", AttrType::StringList, false),
    attr("attr.*", AttrType::String, false),
];

const fn attr(name: &'static str, ty: AttrType, required: bool) -> AttrDecl {
    AttrDecl { name, ty, required }
}

const fn kind(
    name: &'static str,
    attributes: &'static [AttrDecl],
    literal: bool,
    href: Option<&'static str>,
) -> KindDecl {
    KindDecl {
        name,
        attributes,
        literal,
        role: Role::Content,
        href,
    }
}

const TAGFILTER: &[AttrDecl] = &[attr("tagfilter", AttrType::Bool, false)];

const LINK_ATTRIBUTES: &[AttrDecl] = &[
    attr("destination", AttrType::String, true),
    attr("title", AttrType::String, true),
    attr("id", AttrType::String, false),
    attr("class", AttrType::StringList, false),
    attr("attr.*", AttrType::String, false),
];

/// The `prose@1` schema.
pub static PROSE: Schema = Schema {
    id: "prose@1",
    kinds: &[
        kind(
            kinds::HEADING,
            &[
                attr("level", AttrType::Integer, true),
                attr("id", AttrType::String, false),
                attr("class", AttrType::StringList, false),
                attr("attr.*", AttrType::String, false),
            ],
            false,
            None,
        ),
        kind(kinds::PARAGRAPH, &[], false, None),
        kind(
            kinds::LIST,
            &[
                attr("ordered", AttrType::Bool, true),
                attr("tight", AttrType::Bool, true),
                attr("start", AttrType::Integer, false),
                attr("marker", AttrType::String, false),
            ],
            false,
            None,
        ),
        kind(
            kinds::ITEM,
            &[attr("task", AttrType::String, false)],
            false,
            None,
        ),
        kind(kinds::BLOCK_QUOTE, &[], false, None),
        kind(kinds::THEMATIC_BREAK, &[], false, None),
        kind(
            kinds::CODE_BLOCK,
            &[
                attr("info", AttrType::String, true),
                attr("fenced", AttrType::Bool, false),
                attr("id", AttrType::String, false),
                attr("class", AttrType::StringList, false),
                attr("attr.*", AttrType::String, false),
            ],
            true,
            None,
        ),
        kind(kinds::HTML_BLOCK, TAGFILTER, true, None),
        kind(kinds::SOFT_BREAK, &[], false, None),
        kind(kinds::HARD_BREAK, &[], false, None),
        kind(kinds::CODE, AUTHOR_ATTRIBUTES, true, None),
        kind(kinds::EMPH, &[], false, None),
        kind(kinds::STRONG, &[], false, None),
        kind(kinds::LINK, LINK_ATTRIBUTES, false, Some("destination")),
        kind(kinds::IMAGE, LINK_ATTRIBUTES, false, Some("destination")),
        kind(kinds::HTML_INLINE, TAGFILTER, true, None),
        kind(kinds::STRIKE, &[], false, None),
        kind(kinds::UNDERLINE, &[], false, None),
        kind(
            kinds::TABLE,
            &[
                attr("align", AttrType::StringList, true),
                attr("id", AttrType::String, false),
                attr("class", AttrType::StringList, false),
                attr("attr.*", AttrType::String, false),
            ],
            false,
            None,
        ),
        kind(
            kinds::TABLE_ROW,
            &[attr("header", AttrType::Bool, true)],
            false,
            None,
        ),
        kind(kinds::TABLE_CELL, &[], false, None),
        kind(
            kinds::FOOTNOTE_REFERENCE,
            &[
                attr("label", AttrType::String, true),
                attr("number", AttrType::Integer, true),
                attr("occurrence", AttrType::Integer, true),
            ],
            false,
            None,
        ),
        kind(
            kinds::FOOTNOTE_DEFINITION,
            &[
                attr("label", AttrType::String, true),
                attr("number", AttrType::Integer, true),
                attr("references", AttrType::Integer, true),
            ],
            false,
            None,
        ),
        kind(kinds::FOOTNOTES, &[], false, None),
        kind(
            kinds::FRONT_MATTER,
            &[attr("format", AttrType::String, true)],
            true,
            None,
        ),
        kind(kinds::DIV, AUTHOR_ATTRIBUTES, false, None),
        kind(kinds::SPAN, AUTHOR_ATTRIBUTES, false, None),
        kind(
            kinds::ALERT,
            &[
                attr("type", AttrType::String, true),
                attr("id", AttrType::String, false),
                attr("class", AttrType::StringList, false),
                attr("attr.*", AttrType::String, false),
            ],
            false,
            None,
        ),
        kind(kinds::DEFINITION_LIST, &[], false, None),
        kind(
            kinds::DEFINITION_ITEM,
            &[attr("tight", AttrType::Bool, true)],
            false,
            None,
        ),
        kind(kinds::TERM, &[], false, None),
        kind(kinds::DEFINITION, &[], false, None),
        kind(
            kinds::MATH,
            &[attr("display", AttrType::Bool, false)],
            true,
            None,
        ),
        kind(kinds::CITATION, &[], true, None),
        kind(
            kinds::CITE,
            &[
                attr("key", AttrType::String, true),
                attr("prefix", AttrType::String, false),
                attr("suffix", AttrType::String, false),
                attr("suppress-author", AttrType::Bool, false),
            ],
            false,
            None,
        ),
    ],
    relations: &[],
    extensions: &[],
    html: &PROSE_HTML,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_and_attribute_names_are_identifiers() {
        for decl in PROSE.kinds {
            assert!(liminal_hir::is_ident(decl.name), "{}", decl.name);
            for attribute in decl.attributes {
                // A pattern such as `attr.*` must be an identifier before
                // its star.
                let name = attribute.name.strip_suffix('*').unwrap_or(attribute.name);
                assert!(liminal_hir::is_ident(name), "{}", attribute.name);
            }
        }
    }

    #[test]
    fn kind_ids_do_not_collide() {
        assert_eq!(liminal_dialect::schema::check_kind_ids(&[&PROSE]), Ok(()));
    }
}
