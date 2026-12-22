//! Plain text of headings and paragraphs: as the site renderer makes a
//! heading's id from it, and as a title or a hover shows it.

use std::fmt::Write as _;

use liminal_cir::view::NodeRef;
use liminal_dialect::html::Page;
use liminal_prose::kinds::{FOOTNOTE_REFERENCE, HARD_BREAK, HTML_INLINE, IMAGE, SOFT_BREAK};

/// The text of a heading as its HTML shows it, from which the site
/// renderer makes its id: the text of its literals and code, the number of
/// a footnote reference, a line ending for a line break, and raw HTML that
/// GFM's tag filter disables. An image's alternative text and the tags of
/// other raw HTML do not count. The same as `liminal_prose`'s.
pub(crate) fn slug_text(heading: NodeRef<'_>, page: &Page<'_>) -> String {
    let mut text = String::new();
    let mut stack: Vec<NodeRef<'_>> = page.content_children(heading).into_iter().rev().collect();
    while let Some(node) = stack.pop() {
        if let Some(literal) = node.literal() {
            text.push_str(literal);
        } else if node.is(SOFT_BREAK) || node.is(HARD_BREAK) {
            text.push('\n');
        } else if node.is(FOOTNOTE_REFERENCE) {
            let _ = write!(text, "{}", node.int_attr("number").unwrap_or(0));
        } else if node.is(HTML_INLINE) {
            if node.bool_attr("tagfilter") == Some(true) {
                text.push_str(node.own_literal().unwrap_or(""));
            }
        } else if !node.is(IMAGE) {
            stack.extend(page.content_children(node).into_iter().rev());
        }
    }
    text
}

/// The text of a node on one line, as a page's title shows a heading:
/// its literals in order, a line break as a space and raw inline HTML left
/// out (the text between tags is kept), with runs of white space made one
/// space. The same as the site builder's title of a heading.
pub(crate) fn plain_text(node: NodeRef<'_>) -> String {
    let mut text = String::new();
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        if node.is(HTML_INLINE) {
            continue;
        }
        if node.is(SOFT_BREAK) || node.is(HARD_BREAK) {
            text.push(' ');
            continue;
        }
        if let Some(literal) = node.literal() {
            text.push_str(literal);
        }
        stack.extend(node.children().rev());
    }
    collapse(&text)
}

/// `text` with runs of white space made one space, and none at the ends.
pub(crate) fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// `text` cut after `chars` characters, at a space if one is near, with
/// `…` after it when it was cut.
pub(crate) fn cut(text: String, chars: usize) -> String {
    let Some((at, _)) = text.char_indices().nth(chars) else {
        return text;
    };
    let head = &text[..at];
    let end = head
        .rfind(' ')
        .filter(|&space| space * 2 >= at)
        .unwrap_or(at);
    let mut out = head[..end].trim_end().to_owned();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapsing_and_cutting() {
        assert_eq!(collapse("  a \n b\t c "), "a b c");
        assert_eq!(cut("abc".to_owned(), 5), "abc");
        assert_eq!(cut("one two three four".to_owned(), 12), "one two…");
        assert_eq!(cut("abcdefgh".to_owned(), 4), "abcd…");
    }
}
