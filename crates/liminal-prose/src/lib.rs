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

pub mod footnotes;
mod front_matter;
mod html;
mod tagfilter;

pub use front_matter::front_matter_title;
pub use html::{PROSE_HTML, ProseHtml};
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
}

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
];

/// The `prose@1` schema.
pub static PROSE: Schema = Schema {
    id: "prose@1",
    kinds: &[
        kind(
            kinds::HEADING,
            &[attr("level", AttrType::Integer, true)],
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
            ],
            true,
            None,
        ),
        kind(kinds::HTML_BLOCK, TAGFILTER, true, None),
        kind(kinds::SOFT_BREAK, &[], false, None),
        kind(kinds::HARD_BREAK, &[], false, None),
        kind(kinds::CODE, &[], true, None),
        kind(kinds::EMPH, &[], false, None),
        kind(kinds::STRONG, &[], false, None),
        kind(kinds::LINK, LINK_ATTRIBUTES, false, Some("destination")),
        kind(kinds::IMAGE, LINK_ATTRIBUTES, false, Some("destination")),
        kind(kinds::HTML_INLINE, TAGFILTER, true, None),
        kind(kinds::STRIKE, &[], false, None),
        kind(kinds::UNDERLINE, &[], false, None),
        kind(
            kinds::TABLE,
            &[attr("align", AttrType::StringList, true)],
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
                assert!(liminal_hir::is_ident(attribute.name), "{}", attribute.name);
            }
        }
    }

    #[test]
    fn kind_ids_do_not_collide() {
        assert_eq!(liminal_dialect::schema::check_kind_ids(&[&PROSE]), Ok(()));
    }
}
