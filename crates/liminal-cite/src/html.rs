//! The inlines the citation processor gives, written as HTML as Pandoc's
//! HTML writer writes them: `<em>`, `<span class="smallcaps">`, curly
//! quotes, the bibliography's layout spans as `<div>`s, a link to an
//! entry with `role="doc-biblioref"`. A link only to a web, mail or FTP
//! address or a fragment is written as one; another, such as a
//! `javascript:` URL in a bibliography, is its text alone.

use std::fmt::Write as _;

use weavon_ast::{Block, Inline, MathType, QuoteType};

/// The classes of the bibliography's layout spans, written as `<div>`s.
const LAYOUT: [&str; 4] = [
    "csl-block",
    "csl-left-margin",
    "csl-right-inline",
    "csl-indent",
];

/// HTML being written: the text, and the notes a note style puts
/// citations in, each the HTML of its text.
#[derive(Debug, Default)]
pub(crate) struct Writer {
    pub(crate) out: String,
    pub(crate) notes: Vec<String>,
}

impl Writer {
    /// Write `inlines`.
    pub(crate) fn inlines(&mut self, inlines: &[Inline]) {
        for inline in inlines {
            self.inline(inline, false);
        }
    }

    /// Write the blocks of a note or an entry, each paragraph's inlines
    /// after a space.
    pub(crate) fn blocks(&mut self, blocks: &[Block]) {
        for (at, block) in blocks.iter().enumerate() {
            if at > 0 {
                self.out.push(' ');
            }
            match block {
                Block::Para(inlines) | Block::Plain(inlines) => self.inlines(inlines),
                Block::Div(div) => self.blocks(&div.1),
                _ => {}
            }
        }
    }

    /// Write `inline`, inside a link if `linked`: a link in a link is its
    /// text.
    fn inline(&mut self, inline: &Inline, linked: bool) {
        match inline {
            Inline::Str(text) => escape(text, &mut self.out),
            Inline::Space => self.out.push(' '),
            Inline::SoftBreak => self.out.push('\n'),
            Inline::LineBreak => self.out.push_str("<br />"),
            Inline::Emph(inner) => self.wrap("<em>", inner, "</em>", linked),
            Inline::Underline(inner) => self.wrap("<u>", inner, "</u>", linked),
            Inline::Strong(inner) => self.wrap("<strong>", inner, "</strong>", linked),
            Inline::Strikeout(inner) => self.wrap("<del>", inner, "</del>", linked),
            Inline::Superscript(inner) => self.wrap("<sup>", inner, "</sup>", linked),
            Inline::Subscript(inner) => self.wrap("<sub>", inner, "</sub>", linked),
            Inline::SmallCaps(inner) => {
                self.wrap("<span class=\"smallcaps\">", inner, "</span>", linked);
            }
            Inline::Quoted(kind, inner) => match kind {
                QuoteType::DoubleQuote => self.wrap("\u{201c}", inner, "\u{201d}", linked),
                QuoteType::SingleQuote => self.wrap("\u{2018}", inner, "\u{2019}", linked),
            },
            Inline::Cite(cite) => {
                let (cites, content) = &**cite;
                self.out.push_str("<span class=\"citation\" data-cites=\"");
                for (at, cited) in cites.iter().enumerate() {
                    if at > 0 {
                        self.out.push(' ');
                    }
                    escape(&cited.id, &mut self.out);
                }
                self.out.push_str("\">");
                for inline in content {
                    self.inline(inline, linked);
                }
                self.out.push_str("</span>");
            }
            Inline::Code(code) => {
                self.out.push_str("<code>");
                escape(&code.1, &mut self.out);
                self.out.push_str("</code>");
            }
            Inline::Math(kind, tex) => {
                let (class, open, close) = match kind {
                    MathType::InlineMath => ("inline", "\\(", "\\)"),
                    MathType::DisplayMath => ("display", "\\[", "\\]"),
                };
                self.out.push_str("<span class=\"math ");
                self.out.push_str(class);
                self.out.push_str("\">");
                self.out.push_str(open);
                escape(tex, &mut self.out);
                self.out.push_str(close);
                self.out.push_str("</span>");
            }
            // Raw markup is written as text: a bibliography is not trusted
            // to hold HTML.
            Inline::RawInline(raw) => escape(&raw.1, &mut self.out),
            Inline::Link(link) => {
                let (_, content, target) = &**link;
                if linked || !safe(&target.url) {
                    for inline in content {
                        self.inline(inline, linked);
                    }
                    return;
                }
                self.out.push_str("<a href=\"");
                escape_href(&target.url, &mut self.out);
                self.out.push('"');
                if !target.title.is_empty() {
                    self.out.push_str(" title=\"");
                    escape(&target.title, &mut self.out);
                    self.out.push('"');
                }
                if target.url.starts_with("#ref-") {
                    self.out.push_str(" role=\"doc-biblioref\"");
                }
                self.out.push('>');
                for inline in content {
                    self.inline(inline, true);
                }
                self.out.push_str("</a>");
            }
            // An image's description stands for it.
            Inline::Image(image) => {
                for inline in &image.1 {
                    self.inline(inline, linked);
                }
            }
            Inline::Note(blocks) => self.note(blocks, linked),
            Inline::Span(span) => self.span(&span.0, &span.1, linked),
        }
    }

    /// A span with `attr` and `content`: a div if a class of it lays out a
    /// part of a bibliography's entry, as Pandoc writes those.
    fn span(&mut self, attr: &weavon_ast::Attr, content: &[Inline], linked: bool) {
        if let Some(class) = attr
            .classes
            .iter()
            .find(|class| LAYOUT.contains(&class.as_str()))
        {
            self.out.push_str("<div class=\"");
            self.out.push_str(class);
            self.out.push_str("\">");
            for inline in content {
                self.inline(inline, linked);
            }
            self.out.push_str("</div>");
            return;
        }
        self.out.push_str("<span");
        if !attr.id.is_empty() {
            self.out.push_str(" id=\"");
            escape(&attr.id, &mut self.out);
            self.out.push('"');
        }
        if !attr.classes.is_empty() {
            self.out.push_str(" class=\"");
            for (at, class) in attr.classes.iter().enumerate() {
                if at > 0 {
                    self.out.push(' ');
                }
                escape(class, &mut self.out);
            }
            self.out.push('"');
        }
        for (name, value) in &attr.attributes {
            data_attribute(name, value, &mut self.out);
        }
        self.out.push('>');
        for inline in content {
            self.inline(inline, linked);
        }
        self.out.push_str("</span>");
    }

    fn wrap(&mut self, open: &str, inner: &[Inline], close: &str, linked: bool) {
        self.out.push_str(open);
        for inline in inner {
            self.inline(inline, linked);
        }
        self.out.push_str(close);
    }

    /// A note: its text kept in [`Writer::notes`], and a reference to it
    /// written, `<sup>1</sup>` linked to it (its text alone in a link).
    fn note(&mut self, blocks: &[Block], linked: bool) {
        let mut text = Self::default();
        text.blocks(blocks);
        self.notes.push(text.out);
        let number = self.notes.len();
        if linked {
            let _ = write!(self.out, "<sup>{number}</sup>");
            return;
        }
        let _ = write!(
            self.out,
            "<a href=\"#{NOTE}{number}\" id=\"{NOTE_REFERENCE}{number}\" \
             class=\"citation-note-ref\" role=\"doc-noteref\"><sup>{number}</sup></a>"
        );
    }
}

/// Append ` data-NAME="VALUE"`, as Pandoc writes an attribute HTML does
/// not have; nothing if `name` is not a plain name, of ASCII letters,
/// digits and `-`.
pub(crate) fn data_attribute(name: &str, value: &str, out: &mut String) {
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return;
    }
    out.push_str(" data-");
    out.push_str(name);
    out.push_str("=\"");
    escape(value, out);
    out.push('"');
}

/// The start of the id of a citation's note: `citation-note-1`.
pub(crate) const NOTE: &str = "citation-note-";

/// The start of the id of a reference to a citation's note.
pub(crate) const NOTE_REFERENCE: &str = "citation-noteref-";

/// Whether `url` is one a page may link to: a web, mail or FTP address,
/// one relative to the page without a scheme, or a fragment. A browser
/// drops the spaces and control characters around a URL, and the tabs and
/// line breaks inside it, before it reads the scheme, so a URL with a space
/// or a control character is none (`" javascript:…"`, `"java\tscript:…"`).
/// A colon before the first `/`, `?` or `#` ends a scheme.
fn safe(url: &str) -> bool {
    if url.chars().any(|c| c == ' ' || c.is_ascii_control()) {
        return false;
    }
    let head = url.find(['/', '?', '#']).map_or(url, |end| &url[..end]);
    head.find(':').is_none_or(|end| {
        matches!(
            head[..end].to_ascii_lowercase().as_str(),
            "http" | "https" | "mailto" | "ftp"
        )
    })
}

/// Append `text` to `out` with `&`, `<`, `>` and `"` escaped, and each
/// control character but tab and line breaks, which HTML may not hold, as
/// U+FFFD.
pub(crate) fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c.is_control() => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
}

/// Append the link destination `url` to `out` for an attribute: as
/// [`escape`], with `'` escaped too.
fn escape_href(url: &str, out: &mut String) {
    for (at, part) in url.split('\'').enumerate() {
        if at > 0 {
            out.push_str("&#x27;");
        }
        escape(part, out);
    }
}

#[cfg(test)]
mod tests {
    use weavon_ast::{Attr, Target};

    use super::*;

    fn html(inlines: &[Inline]) -> String {
        let mut writer = Writer::default();
        writer.inlines(inlines);
        writer.out
    }

    fn link(url: &str, text: &str) -> Inline {
        Inline::Link(Box::new((
            Attr::default(),
            vec![Inline::Str(text.into())],
            Target {
                url: url.into(),
                title: "".into(),
            },
        )))
    }

    #[test]
    fn styles_quotes_and_layout() {
        assert_eq!(
            html(&[
                Inline::Emph(vec![Inline::Str("T&C".into())]),
                Inline::Space,
                Inline::SmallCaps(vec![Inline::Str("Ab".into())]),
                Inline::Quoted(QuoteType::DoubleQuote, vec![Inline::Str("q".into())]),
                Inline::Span(Box::new((
                    Attr::new("", vec!["csl-left-margin".into()], Vec::new()),
                    vec![Inline::Str("1.".into())],
                ))),
                Inline::Str("\u{1}<".into()),
            ]),
            "<em>T&amp;C</em> <span class=\"smallcaps\">Ab</span>\u{201c}q\u{201d}\
             <div class=\"csl-left-margin\">1.</div>\u{fffd}&lt;"
        );
    }

    #[test]
    fn only_safe_links_are_links() {
        assert_eq!(
            html(&[link("#ref-k", "K"), link("https://x.org/?a='b'", "X")]),
            "<a href=\"#ref-k\" role=\"doc-biblioref\">K</a>\
             <a href=\"https://x.org/?a=&#x27;b&#x27;\">X</a>"
        );
        assert_eq!(html(&[link("javascript:alert(1)", "J")]), "J");
        assert_eq!(html(&[link("JavaScript:alert(1)", "J")]), "J");
        assert_eq!(html(&[link("data:text/html,x", "D")]), "D");
        assert_eq!(html(&[link("a/b:c", "R")]), "<a href=\"a/b:c\">R</a>");
        assert_eq!(
            html(&[link("mailto:a@b.org", "M")]),
            "<a href=\"mailto:a@b.org\">M</a>"
        );
        // What a browser reads as a script, once it drops spaces, control
        // characters, tabs and line breaks.
        for url in [
            " javascript:alert(1)",
            " javascript://x%0aalert(1)",
            "java\tscript:alert(1)",
            "javascript\n:alert(1)",
            "\u{1}javascript:alert(1)",
            "https://x.org/\r",
            "vbscript:x",
            "javascript:/x",
        ] {
            assert_eq!(html(&[link(url, "S")]), "S", "{url:?}");
        }
    }

    #[test]
    fn a_note_is_kept_and_referred_to() {
        let mut writer = Writer::default();
        writer.inlines(&[Inline::Note(vec![Block::Para(vec![Inline::Str(
            "Knuth.".into(),
        )])])]);
        assert_eq!(writer.notes, ["Knuth."]);
        assert_eq!(
            writer.out,
            "<a href=\"#citation-note-1\" id=\"citation-noteref-1\" \
             class=\"citation-note-ref\" role=\"doc-noteref\"><sup>1</sup></a>"
        );
    }
}
