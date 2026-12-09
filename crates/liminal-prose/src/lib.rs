//! `prose@1`: the schema of running text, shared by the prose dialects.
//!
//! CommonMark, plain text and Org all lower to these kinds, so a graph
//! written from one can be rendered, checked and emitted as another. The
//! kind names are the ones CommonMark has always used. Text itself is the
//! pipeline's own `literal` kind.
//!
//! [`PROSE_HTML`] renders the kinds as the CommonMark specification's
//! examples expect, byte for byte.

mod html;

pub use html::{PROSE_HTML, ProseHtml};
pub use liminal_dialect::html::{escape_href, escape_html};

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
    /// A list item.
    pub const ITEM: &str = "item";
    /// A block quote.
    pub const BLOCK_QUOTE: &str = "block-quote";
    /// A thematic break.
    pub const THEMATIC_BREAK: &str = "thematic-break";
    /// A code block; attributes `info`, `fenced`; its code is its literal.
    pub const CODE_BLOCK: &str = "code-block";
    /// A raw HTML block; the HTML is its literal.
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
    /// Raw inline HTML; the HTML is its literal.
    pub const HTML_INLINE: &str = "html-inline";
    /// Struck-through text.
    pub const STRIKE: &str = "strike";
    /// Underlined text.
    pub const UNDERLINE: &str = "underline";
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
        kind(kinds::ITEM, &[], false, None),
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
        kind(kinds::HTML_BLOCK, &[], true, None),
        kind(kinds::SOFT_BREAK, &[], false, None),
        kind(kinds::HARD_BREAK, &[], false, None),
        kind(kinds::CODE, &[], true, None),
        kind(kinds::EMPH, &[], false, None),
        kind(kinds::STRONG, &[], false, None),
        kind(kinds::LINK, LINK_ATTRIBUTES, false, Some("destination")),
        kind(kinds::IMAGE, LINK_ATTRIBUTES, false, Some("destination")),
        kind(kinds::HTML_INLINE, &[], true, None),
        kind(kinds::STRIKE, &[], false, None),
        kind(kinds::UNDERLINE, &[], false, None),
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
