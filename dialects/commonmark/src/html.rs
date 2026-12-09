//! HTML backend: render a document tree the way the CommonMark spec's
//! examples expect.

use crate::scan::{escape_href, escape_html};
use liminal_dialect::Embed;

use crate::{Kind, Node};

/// Render a parsed document as HTML.
#[must_use]
pub fn to_html(document: &Node) -> String {
    to_html_with(document, &|_, _| None)
}

/// Render a parsed document as HTML. A fenced code block whose info string
/// names another dialect is rendered by `embed` when it returns HTML.
#[must_use]
pub fn to_html_with(document: &Node, embed: &Embed<'_>) -> String {
    let mut renderer = Renderer {
        out: String::new(),
        embed,
    };
    renderer.node(document, false);
    renderer.out
}

struct Renderer<'a> {
    out: String,
    embed: &'a Embed<'a>,
}

impl Renderer<'_> {
    /// Start a new line unless the output is already at one.
    fn cr(&mut self) {
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
    }

    fn children(&mut self, node: &Node, tight: bool) {
        for child in &node.children {
            self.node(child, tight);
        }
    }

    fn container(&mut self, node: &Node, open: &str, close: &str, tight: bool) {
        self.cr();
        self.out.push_str(open);
        self.cr();
        self.children(node, tight);
        self.cr();
        self.out.push_str(close);
        self.cr();
    }

    fn inline(&mut self, node: &Node, open: &str, close: &str) {
        self.out.push_str(open);
        self.children(node, false);
        self.out.push_str(close);
    }

    /// `tight` is set for the direct children of an item in a tight list.
    #[allow(clippy::too_many_lines)] // found by clippy 1.97; left as it is in this change
    fn node(&mut self, node: &Node, tight: bool) {
        match &node.kind {
            Kind::Document => self.children(node, false),
            Kind::BlockQuote => self.container(node, "<blockquote>", "</blockquote>", false),
            Kind::List {
                ordered,
                start,
                tight,
                ..
            } => {
                let open = match (ordered, start) {
                    (false, _) => "<ul>".to_owned(),
                    (true, 1) => "<ol>".to_owned(),
                    (true, n) => format!("<ol start=\"{n}\">"),
                };
                let close = if *ordered { "</ol>" } else { "</ul>" };
                self.container(node, &open, close, *tight);
            }
            Kind::Item => {
                self.out.push_str("<li>");
                self.children(node, tight);
                self.out.push_str("</li>");
                self.cr();
            }
            Kind::Paragraph => {
                if tight {
                    self.children(node, false);
                } else {
                    self.cr();
                    self.inline(node, "<p>", "</p>");
                    self.cr();
                }
            }
            Kind::Heading { level } => {
                self.cr();
                self.inline(node, &format!("<h{level}>"), &format!("</h{level}>"));
                self.cr();
            }
            Kind::ThematicBreak => {
                self.cr();
                self.out.push_str("<hr />");
                self.cr();
            }
            Kind::CodeBlock { info, literal, .. } => {
                self.cr();
                let embedded = info
                    .split_ascii_whitespace()
                    .next()
                    .and_then(|name| (self.embed)(name, literal));
                if let Some(html) = embedded {
                    self.out.push_str(&html);
                    self.cr();
                    return;
                }
                match info.split_ascii_whitespace().next() {
                    Some(word) => {
                        self.out.push_str("<pre><code class=\"");
                        if !word.starts_with("language-") {
                            self.out.push_str("language-");
                        }
                        escape_html(word, &mut self.out);
                        self.out.push_str("\">");
                    }
                    None => self.out.push_str("<pre><code>"),
                }
                escape_html(literal, &mut self.out);
                self.out.push_str("</code></pre>");
                self.cr();
            }
            Kind::HtmlBlock(literal) => {
                self.cr();
                self.out.push_str(literal);
                self.cr();
            }
            Kind::Text(text) => escape_html(text, &mut self.out),
            Kind::SoftBreak => self.out.push('\n'),
            Kind::HardBreak => self.out.push_str("<br />\n"),
            Kind::Code(code) => {
                self.out.push_str("<code>");
                escape_html(code, &mut self.out);
                self.out.push_str("</code>");
            }
            Kind::Emph => self.inline(node, "<em>", "</em>"),
            Kind::Strong => self.inline(node, "<strong>", "</strong>"),
            Kind::Link { destination, title } => {
                self.out.push_str("<a href=\"");
                escape_href(destination, &mut self.out);
                self.title(title);
                self.out.push_str("\">");
                self.children(node, false);
                self.out.push_str("</a>");
            }
            Kind::Image { destination, title } => {
                self.out.push_str("<img src=\"");
                escape_href(destination, &mut self.out);
                self.out.push_str("\" alt=\"");
                let mut alt = String::new();
                plain_text(node, &mut alt);
                escape_html(&alt, &mut self.out);
                self.title(title);
                self.out.push_str("\" />");
            }
            Kind::HtmlInline(literal) => self.out.push_str(literal),
        }
    }

    /// Close the current attribute and, if there is a title, open `title="`.
    fn title(&mut self, title: &str) {
        if !title.is_empty() {
            self.out.push_str("\" title=\"");
            escape_html(title, &mut self.out);
        }
    }
}

/// The text of a node's descendants, for an image's `alt`.
fn plain_text(node: &Node, out: &mut String) {
    for child in &node.children {
        match &child.kind {
            Kind::Text(text) | Kind::Code(text) | Kind::HtmlInline(text) => out.push_str(text),
            Kind::SoftBreak | Kind::HardBreak => out.push(' '),
            _ => plain_text(child, out),
        }
    }
}
