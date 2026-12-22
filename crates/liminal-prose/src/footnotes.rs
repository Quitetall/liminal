//! Footnotes in HTML, byte for byte as cmark-gfm 0.29.0.gfm.14 writes them.
//! Both renderers write footnotes with these: [`crate::PROSE_HTML`] from
//! the graph, and the CommonMark dialect's renderer from its syntax tree.
//!
//! A reference is a superscript link to its definition. The definitions
//! are a numbered list in a section at the end of the document, each with
//! a link back to every reference to it: after the text of its last
//! paragraph, or on a line of its own when its last block is not a
//! paragraph. A footnote's label appears in `id`s and `href`s
//! percent-encoded as a link destination is, then escaped for an
//! attribute.

use std::fmt::Write as _;

use liminal_dialect::html::{encode_uri, escape_href};

/// What starts the section of footnotes, before the first definition.
pub const SECTION_START: &str = "<section class=\"footnotes\" data-footnotes>\n<ol>\n";

/// What ends the section of footnotes, after the last definition.
pub const SECTION_END: &str = "</ol>\n</section>\n";

/// Append a footnote label for use in an `id` or an `href`.
fn label(label: &str, out: &mut String) {
    escape_href(&encode_uri(label), out);
}

/// Append a reference to footnote `number`, whose definition's label is
/// `definition`: its `occurrence`-th reference, counting from 1.
///
/// `<sup class="footnote-ref"><a href="#fn-L" id="fnref-L" data-footnote-ref>N</a></sup>`,
/// with `-k` after the `id` of the `k`-th reference from the second on.
pub fn reference(definition: &str, number: i64, occurrence: i64, out: &mut String) {
    out.push_str("<sup class=\"footnote-ref\"><a href=\"#fn-");
    label(definition, out);
    out.push_str("\" id=\"fnref-");
    label(definition, out);
    if occurrence > 1 {
        let _ = write!(out, "-{occurrence}");
    }
    let _ = write!(out, "\" data-footnote-ref>{number}</a></sup>");
}

/// Append the start of the definition labelled `definition`, up to its
/// first block: `<li id="fn-L">` and a line ending.
pub fn definition_start(definition: &str, out: &mut String) {
    out.push_str("<li id=\"fn-");
    label(definition, out);
    out.push_str("\">\n");
}

/// Append the `id`s, as the HTML reads them, that the footnote labelled
/// `definition` with `references` references gives: its item's
/// (`fn-L`), and its first reference's (`fnref-L`) and each later one's
/// (`fnref-L-k`).
pub fn ids(definition: &str, references: i64, out: &mut Vec<String>) {
    let label = encode_uri(definition);
    out.push(format!("fn-{label}"));
    out.push(format!("fnref-{label}"));
    for k in 2..=references {
        out.push(format!("fnref-{label}-{k}"));
    }
}

/// Append the links from the definition of footnote `number`, labelled
/// `definition`, back to its `references` references: one for the first,
/// and one with a superscript `k` for the `k`-th from the second on. A
/// definition always has the first; a graph made by hand may say it has
/// none.
pub fn backrefs(definition: &str, number: i64, references: i64, out: &mut String) {
    write_backrefs(definition, number, references, "\u{21a9}", out);
}

/// As [`backrefs`], with each `↩` followed by U+FE0E, which asks a browser
/// to draw it as text rather than as a colour emoji: for a built site's
/// pages (see [`liminal_dialect::html::SiteOptions::text_symbols`]).
pub fn text_backrefs(definition: &str, number: i64, references: i64, out: &mut String) {
    write_backrefs(definition, number, references, "\u{21a9}\u{fe0e}", out);
}

/// [`backrefs`], each link showing `arrow`.
fn write_backrefs(definition: &str, number: i64, references: i64, arrow: &str, out: &mut String) {
    out.push_str("<a href=\"#fnref-");
    label(definition, out);
    let _ = write!(
        out,
        "\" class=\"footnote-backref\" data-footnote-backref data-footnote-backref-idx=\"{number}\" \
         aria-label=\"Back to reference {number}\">{arrow}</a>"
    );
    for k in 2..=references {
        out.push_str(" <a href=\"#fnref-");
        label(definition, out);
        let _ = write!(
            out,
            "-{k}\" class=\"footnote-backref\" data-footnote-backref \
             data-footnote-backref-idx=\"{number}-{k}\" aria-label=\"Back to reference {number}-{k}\">\
             {arrow}<sup class=\"footnote-ref\">{k}</sup></a>"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_those_the_html_gives() {
        let mut out = Vec::new();
        ids("it's 1", 3, &mut out);
        assert_eq!(
            out,
            [
                "fn-it's%201",
                "fnref-it's%201",
                "fnref-it's%201-2",
                "fnref-it's%201-3"
            ]
        );
    }

    #[test]
    fn a_reference_links_to_its_definition() {
        let mut out = String::new();
        reference("a-footnote", 1, 1, &mut out);
        assert_eq!(
            out,
            "<sup class=\"footnote-ref\"><a href=\"#fn-a-footnote\" id=\"fnref-a-footnote\" \
             data-footnote-ref>1</a></sup>"
        );
        out.clear();
        reference("a-footnote", 1, 3, &mut out);
        assert_eq!(
            out,
            "<sup class=\"footnote-ref\"><a href=\"#fn-a-footnote\" id=\"fnref-a-footnote-3\" \
             data-footnote-ref>1</a></sup>"
        );
    }

    #[test]
    fn labels_are_encoded_and_escaped() {
        let mut out = String::new();
        definition_start("\"><script>alert(1)</script>", &mut out);
        assert_eq!(
            out,
            "<li id=\"fn-%22%3E%3Cscript%3Ealert(1)%3C/script%3E\">\n"
        );
        out.clear();
        definition_start("it's & caf\u{e9}", &mut out);
        assert_eq!(out, "<li id=\"fn-it&#x27;s%20&amp;%20caf%C3%A9\">\n");
    }

    #[test]
    fn every_reference_gets_a_backref() {
        let mut out = String::new();
        backrefs("n", 2, 1, &mut out);
        assert_eq!(
            out,
            "<a href=\"#fnref-n\" class=\"footnote-backref\" data-footnote-backref \
             data-footnote-backref-idx=\"2\" aria-label=\"Back to reference 2\">\u{21a9}</a>"
        );
        let mut three = String::new();
        backrefs("n", 2, 3, &mut three);
        assert_eq!(
            three,
            format!(
                "{out} <a href=\"#fnref-n-2\" class=\"footnote-backref\" data-footnote-backref \
                 data-footnote-backref-idx=\"2-2\" aria-label=\"Back to reference 2-2\">\
                 \u{21a9}<sup class=\"footnote-ref\">2</sup></a> \
                 <a href=\"#fnref-n-3\" class=\"footnote-backref\" data-footnote-backref \
                 data-footnote-backref-idx=\"2-3\" aria-label=\"Back to reference 2-3\">\
                 \u{21a9}<sup class=\"footnote-ref\">3</sup></a>"
            )
        );
        let mut none = String::new();
        backrefs("n", 2, 0, &mut none);
        assert_eq!(none, out);
    }
}
