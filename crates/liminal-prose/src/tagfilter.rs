//! GFM's tag filter ("Disallowed Raw HTML", GFM spec 0.29 §6.11), as
//! cmark-gfm 0.29.0.gfm.14 applies it: in raw HTML, the `<` of a tag named
//! `title`, `textarea`, `style`, `xmp`, `iframe`, `noembed`, `noframes`,
//! `script` or `plaintext` is written `&lt;`, so the browser shows the tag
//! instead of obeying it.
//!
//! cmark-gfm filters every such `<` in an HTML block, but only the leading
//! `<` of inline HTML, which is a single tag: inline, `<!-- <script> -->`
//! stays as it is.

use std::borrow::Cow;

use liminal_dialect::HirDocument;
use liminal_dialect::HirValue;
use liminal_hir::HirItemKind;

use crate::kinds::{HTML_BLOCK, HTML_INLINE};

/// The tags the filter disables, lower-case.
const DISALLOWED: [&[u8]; 9] = [
    b"title",
    b"textarea",
    b"style",
    b"xmp",
    b"iframe",
    b"noembed",
    b"noframes",
    b"script",
    b"plaintext",
];

/// Whether `rest`, which starts with `<`, opens or closes a disallowed tag:
/// `<`, an optional `/`, a disallowed name in any case, then a space, tab,
/// line feed, vertical tab, form feed, carriage return, `>` or `/>`. This
/// is cmark-gfm's `is_tag`, which also wants a byte after the name. In an
/// HTML block (`block`), the end of `rest` counts as a line feed: an HTML
/// block's HTML ends with one in cmark-gfm, which a literal leaves out at
/// the end of the document.
fn disallowed(rest: &[u8], block: bool) -> bool {
    let at = if rest.get(1) == Some(&b'/') { 2 } else { 1 };
    DISALLOWED.iter().any(|name| {
        let end = at + name.len();
        rest.len() >= end
            && rest[at..end].eq_ignore_ascii_case(name)
            && match rest.get(end) {
                None => block,
                Some(b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | b'>') => true,
                Some(b'/') => rest.get(end + 1) == Some(&b'>'),
                Some(_) => false,
            }
    })
}

/// An HTML block as GFM's tag filter writes it: the `<` of each disallowed
/// tag becomes `&lt;`. Borrowed when nothing changes. Linear in `html`.
#[must_use]
pub fn tagfilter_block(html: &str) -> Cow<'_, str> {
    let bytes = html.as_bytes();
    let mut out = String::new();
    let mut run = 0;
    for (at, _) in html.match_indices('<') {
        if disallowed(&bytes[at..], true) {
            out.push_str(&html[run..at]);
            out.push_str("&lt;");
            run = at + 1;
        }
    }
    if run == 0 {
        return Cow::Borrowed(html);
    }
    out.push_str(&html[run..]);
    Cow::Owned(out)
}

/// Inline HTML as GFM's tag filter writes it: if it starts with a
/// disallowed tag, its leading `<` becomes `&lt;`. Borrowed when nothing
/// changes.
#[must_use]
pub fn tagfilter_inline(html: &str) -> Cow<'_, str> {
    if html.starts_with('<') && disallowed(html.as_bytes(), false) {
        Cow::Owned(format!("&lt;{}", &html[1..]))
    } else {
        Cow::Borrowed(html)
    }
}

/// Mark each `html-block` and `html-inline` of a lowered document whose HTML
/// the tag filter changes with `tagfilter = true`, so that it renders
/// filtered. A dialect that filters raw HTML, as GFM does, calls this after
/// lowering; the HTML is the node's literal, its first child.
pub fn mark_tagfilter(hir: &mut HirDocument) {
    for index in 0..hir.items.len() {
        let item = &hir.items[index];
        let HirItemKind::NodeConstruction { name } = &item.kind else {
            continue;
        };
        let filter: fn(&str) -> Cow<'_, str> = match name.as_str() {
            HTML_BLOCK => tagfilter_block,
            HTML_INLINE => tagfilter_inline,
            _ => continue,
        };
        // Item ids are indices into `items`.
        let filtered = item
            .children
            .first()
            .and_then(|id| usize::try_from(id.0).ok())
            .and_then(|id| hir.items.get(id))
            .is_some_and(|literal| match &literal.kind {
                HirItemKind::Literal { value } => matches!(filter(value), Cow::Owned(_)),
                _ => false,
            });
        if filtered {
            hir.items[index]
                .attributes
                .insert("tagfilter".to_owned(), HirValue::Bool(true));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disallowed_tags_are_disabled() {
        for (html, filtered) in [
            ("<script>", "&lt;script>"),
            ("</script>", "&lt;/script>"),
            ("<SCRIPT >", "&lt;SCRIPT >"),
            ("<TEXTAREA/>", "&lt;TEXTAREA/>"),
            ("</plaintext >", "&lt;/plaintext >"),
            ("<script/>", "&lt;script/>"),
            ("<style\n", "&lt;style\n"),
            ("<xmp\t", "&lt;xmp\t"),
            ("<iframe\x0b", "&lt;iframe\x0b"),
            ("<noembed\x0c", "&lt;noembed\x0c"),
            ("<noframes\r", "&lt;noframes\r"),
            ("<title>", "&lt;title>"),
        ] {
            assert_eq!(tagfilter_block(html), filtered, "{html:?}");
            assert_eq!(tagfilter_inline(html), filtered, "{html:?}");
        }
    }

    #[test]
    fn a_block_is_filtered_throughout_and_inline_html_at_its_start() {
        for (html, block, inline) in [
            (
                "<!-- <script> -->",
                "<!-- &lt;script> -->",
                "<!-- <script> -->",
            ),
            (
                "<div title=\"<script>\">",
                "<div title=\"&lt;script>\">",
                "<div title=\"<script>\">",
            ),
            (
                "<style>p{}</style>",
                "&lt;style>p{}&lt;/style>",
                "&lt;style>p{}</style>",
            ),
            // A block's HTML ends with a line feed, which a literal at the
            // end of the document leaves out.
            ("<div><script", "<div>&lt;script", "<div><script"),
            ("<script", "&lt;script", "<script"),
        ] {
            assert_eq!(tagfilter_block(html), block, "{html:?}");
            assert_eq!(tagfilter_inline(html), inline, "{html:?}");
        }
    }

    #[test]
    fn other_tags_are_kept() {
        for html in [
            "<scripts>",
            "<script/",
            "<script/x>",
            "</ script>",
            "<em>",
            "<",
            "<<",
            "</",
            "plain",
            "<titl>",
            "<\u{e9}script>",
        ] {
            assert!(
                matches!(tagfilter_block(html), Cow::Borrowed(_)),
                "{html:?}"
            );
            assert!(
                matches!(tagfilter_inline(html), Cow::Borrowed(_)),
                "{html:?}"
            );
        }
    }
}
