//! HTML for the `tessel@1` graph: the code, in one `<pre>`, with keywords,
//! numbers, comments and the names of functions marked for a stylesheet.
//! A function's name where it is defined gets the id `tessel-NAME` on a
//! page of its own, so other pages can link to it.

use liminal_dialect::html::{HtmlBackend, Page, escape_html};
use liminal_dialect::view::NodeRef;

use crate::kinds::{EXTERN, FUNCTION};
use crate::syntax::{Tok, lex};

const DOCUMENT: &str = "document";

/// Renders `tessel@1` nodes.
#[derive(Debug)]
pub struct TesselHtml;

/// The `tessel@1` HTML backend.
pub static TESSEL_HTML: TesselHtml = TesselHtml;

/// Write `text` with its tokens marked. `defines` is the name the text
/// defines, if any, and whether it gets an id.
fn highlight(text: &str, defines: Option<(&str, bool)>, out: &mut String) {
    let (tokens, _) = lex(text, 0);
    let mut at = 0;
    let mut named = false;
    for token in tokens {
        escape_html(&text[at..token.span.start], out);
        let raw = &text[token.span.clone()];
        let class = match &token.tok {
            Tok::Kw(_) => Some("tessel-keyword"),
            Tok::Int(_) => Some("tessel-number"),
            Tok::Comment => Some("tessel-comment"),
            Tok::Ident(name) if !named && defines.is_some_and(|(d, _)| d == name) => {
                named = true;
                out.push_str("<span class=\"tessel-name\"");
                if let Some((_, true)) = defines {
                    out.push_str(" id=\"tessel-");
                    escape_html(name, out);
                    out.push('"');
                }
                out.push('>');
                escape_html(raw, out);
                out.push_str("</span>");
                at = token.span.end;
                continue;
            }
            _ => None,
        };
        match class {
            Some(class) => {
                out.push_str("<span class=\"");
                out.push_str(class);
                out.push_str("\">");
                escape_html(raw, out);
                out.push_str("</span>");
            }
            None => escape_html(raw, out),
        }
        at = token.span.end;
    }
    escape_html(&text[at..], out);
}

/// Write one top-level node as a `<pre>` of its own, so a document given
/// to [`HtmlBackend::region`] in two runs is written as it is in one.
fn write_node(node: NodeRef<'_>, page: &mut Page<'_>) {
    let text = node.own_literal().unwrap_or("");
    // A page of its own has the document as the parent of its nodes; an
    // embedded region's parent is the host's code block, whose page may
    // hold other regions with the same names.
    let own = node.parent().is_some_and(|p| p.is(DOCUMENT));
    let defines = if node.is(FUNCTION) || node.is(EXTERN) {
        node.str_attr("name")
            .map(|name| (name, own && node.is(FUNCTION)))
    } else {
        None
    };
    page.out
        .push_str("<pre class=\"tessel\"><code class=\"language-tessel\">");
    highlight(text, defines, &mut page.out);
    page.out.push_str("</code></pre>\n");
}

impl HtmlBackend for TesselHtml {
    fn node(&self, node: NodeRef<'_>, page: &mut Page<'_>) {
        write_node(node, page);
    }

    fn ids(&self, nodes: &[NodeRef<'_>], _page: &Page<'_>) -> Vec<String> {
        nodes
            .iter()
            .filter(|n| n.is(FUNCTION) && n.parent().is_some_and(|p| p.is(DOCUMENT)))
            .filter_map(|n| n.str_attr("name"))
            .map(|name| format!("tessel-{name}"))
            .collect()
    }
}
