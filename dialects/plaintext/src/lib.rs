//! `text@1`: plain text. It is also the dialect for files no other dialect
//! claims.
//!
//! A text file is a run of paragraphs separated by blank lines. Each
//! paragraph lowers to a `paragraph` node of the `prose@1` schema whose
//! children are the paragraph's lines, as `literal` items, with a
//! `soft-break` between each two. Line endings may be LF, CRLF or a lone
//! CR. A line holding only spaces and tabs is blank, spaces and tabs at the
//! end of a line are dropped, and NUL becomes U+FFFD. Nothing else is
//! interpreted, so every text is valid and parsing reports no diagnostics.
//!
//! The dialect writes only `prose@1` kinds, so the prose HTML backend
//! renders it and [`TextEmitter`] writes any prose graph back as text.
//! [`normalize`] is what a text file reads as: emitting the graph of `x`
//! gives `normalize(x)`.

mod emit;

use std::fmt::Write as _;
use std::ops::Range;

use liminal_dialect::emit::Emitter;
use liminal_dialect::schema::Schema;
use liminal_dialect::{
    Diagnostic, Dialect, Embed, EmbedLower, Form, HirDocument, HirError, Parsed, Results,
    SourceBasis, SyntaxNode, lower_tree,
};
use liminal_prose::PROSE;
use liminal_prose::kinds::{PARAGRAPH, SOFT_BREAK};

pub use emit::{TEXT_EMITTER, TextEmitter};

/// The `text@1` dialect.
#[derive(Debug, Clone, Copy)]
pub struct Text;

static SCHEMAS: [&Schema; 1] = [&PROSE];

impl Dialect for Text {
    fn id(&self) -> &'static str {
        "text@1"
    }

    fn summary(&self) -> &'static str {
        "Plain text: paragraphs separated by blank lines; also any file no other dialect claims"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["txt", "text"]
    }

    fn parse(&self, source: &str) -> Box<dyn Parsed> {
        Box::new(Document {
            paragraphs: parse(source),
            source_len: source.len(),
            canonical: normalize(source),
        })
    }

    fn schemas(&self) -> &'static [&'static Schema] {
        &SCHEMAS
    }

    fn emitter(&self) -> Option<&'static dyn Emitter> {
        Some(&TEXT_EMITTER)
    }
}

/// One line of a source: where its text starts and ends, without the
/// spaces and tabs at its end.
#[derive(Debug, Clone, Copy)]
struct Line {
    start: usize,
    end: usize,
}

/// The lines of `source`, split at LF, CRLF and lone CR. A source that ends
/// with a line ending has no empty line after it.
fn lines(source: &str) -> impl Iterator<Item = Line> + '_ {
    let bytes = source.as_bytes();
    let mut at = 0;
    std::iter::from_fn(move || {
        if at >= bytes.len() {
            return None;
        }
        let start = at;
        let mut stop = start;
        while stop < bytes.len() && bytes[stop] != b'\n' && bytes[stop] != b'\r' {
            stop += 1;
        }
        let next = match bytes.get(stop) {
            Some(b'\r') if bytes.get(stop + 1) == Some(&b'\n') => stop + 2,
            Some(_) => stop + 1,
            None => stop,
        };
        let mut end = stop;
        while end > start && matches!(bytes[end - 1], b' ' | b'\t') {
            end -= 1;
        }
        at = next;
        Some(Line { start, end })
    })
}

/// A line's text as it reads: NUL becomes U+FFFD.
fn line_text(text: &str) -> String {
    text.replace('\0', "\u{FFFD}")
}

/// What a text file reads as, written back as text: LF line endings, no
/// spaces or tabs at the end of a line, NUL as U+FFFD, no blank lines
/// before the first paragraph or after the last, one blank line between
/// paragraphs, and a line ending after the last line. A source with no
/// text reads as the empty string.
#[must_use]
pub fn normalize(source: &str) -> String {
    let mut out = String::with_capacity(source.len() + 1);
    let mut blank = false;
    for line in lines(source) {
        let text = &source[line.start..line.end];
        if text.is_empty() {
            blank = !out.is_empty();
            continue;
        }
        if blank {
            out.push('\n');
            blank = false;
        }
        out.push_str(&line_text(text));
        out.push('\n');
    }
    out
}

/// What a node of the syntax tree is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A run of lines with no blank line in it.
    Paragraph,
    /// One line's text.
    Line,
    /// The end of one line of a paragraph and the start of the next.
    Break,
}

/// A node of the syntax tree.
#[derive(Debug)]
struct Node {
    kind: Kind,
    span: Range<usize>,
    /// A line's text; empty for the other kinds.
    text: String,
    children: Vec<Node>,
}

impl SyntaxNode for Node {
    fn span(&self) -> Range<usize> {
        self.span.clone()
    }

    fn children(&self) -> &[Self] {
        &self.children
    }

    fn form(&self) -> Form<'_> {
        match self.kind {
            Kind::Paragraph => Form::Node {
                name: PARAGRAPH,
                attributes: Vec::new(),
                literal: None,
            },
            Kind::Line => Form::Literal(&self.text),
            Kind::Break => Form::Node {
                name: SOFT_BREAK,
                attributes: Vec::new(),
                literal: None,
            },
        }
    }
}

/// The paragraphs of `source`. A line's span is its text without the
/// spaces and tabs at its end; a break spans from there to the start of
/// the next line.
fn parse(source: &str) -> Vec<Node> {
    let mut paragraphs = Vec::new();
    let mut current: Option<Node> = None;
    for line in lines(source) {
        if line.end == line.start {
            if let Some(paragraph) = current.take() {
                paragraphs.push(paragraph);
            }
            continue;
        }
        let text = Node {
            kind: Kind::Line,
            span: line.start..line.end,
            text: line_text(&source[line.start..line.end]),
            children: Vec::new(),
        };
        match &mut current {
            Some(paragraph) => {
                paragraph.children.push(Node {
                    kind: Kind::Break,
                    span: paragraph.span.end..line.start,
                    text: String::new(),
                    children: Vec::new(),
                });
                paragraph.span.end = line.end;
                paragraph.children.push(text);
            }
            None => {
                current = Some(Node {
                    kind: Kind::Paragraph,
                    span: line.start..line.end,
                    text: String::new(),
                    children: vec![text],
                });
            }
        }
    }
    paragraphs.extend(current);
    paragraphs
}

/// A parsed text document.
struct Document {
    paragraphs: Vec<Node>,
    source_len: usize,
    canonical: String,
}

impl Parsed for Document {
    fn outline(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "document 0..{}", self.source_len);
        for paragraph in &self.paragraphs {
            let span = &paragraph.span;
            let _ = writeln!(out, "  paragraph {}..{}", span.start, span.end);
            for child in &paragraph.children {
                let span = &child.span;
                let _ = match child.kind {
                    Kind::Line => {
                        writeln!(
                            out,
                            "    text {}..{} {:?}",
                            span.start, span.end, child.text
                        )
                    }
                    Kind::Break | Kind::Paragraph => {
                        writeln!(out, "    soft-break {}..{}", span.start, span.end)
                    }
                };
            }
        }
        out
    }

    fn diagnostics(&self) -> Vec<Diagnostic> {
        // Every text is valid plain text.
        Vec::new()
    }

    fn lower(
        &self,
        basis: SourceBasis,
        source_len: u64,
        embed: &EmbedLower<'_>,
    ) -> Result<HirDocument, HirError> {
        lower_tree(&self.paragraphs, basis, source_len, embed)
    }

    /// The same HTML the `prose@1` backend writes from the graph. Only the
    /// syntax-tree path of the transition calls this; it goes when that
    /// path does.
    fn html(&self, _embed: &Embed<'_>, _results: &Results) -> String {
        let mut out = String::new();
        for paragraph in &self.paragraphs {
            out.push_str("<p>");
            for child in &paragraph.children {
                match child.kind {
                    Kind::Line => liminal_prose::escape_html(&child.text, &mut out),
                    Kind::Break | Kind::Paragraph => out.push('\n'),
                }
            }
            out.push_str("</p>\n");
        }
        out
    }

    fn canonical(&self) -> Option<String> {
        Some(self.canonical.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(source: &str) -> Vec<(Kind, Range<usize>, String)> {
        let mut out = Vec::new();
        for paragraph in parse(source) {
            out.push((paragraph.kind, paragraph.span.clone(), String::new()));
            for child in paragraph.children {
                out.push((child.kind, child.span, child.text));
            }
        }
        out
    }

    #[test]
    fn paragraphs_are_runs_of_lines() {
        assert_eq!(
            spans("a\nb\n\nc\n"),
            [
                (Kind::Paragraph, 0..3, String::new()),
                (Kind::Line, 0..1, "a".to_owned()),
                (Kind::Break, 1..2, String::new()),
                (Kind::Line, 2..3, "b".to_owned()),
                (Kind::Paragraph, 5..6, String::new()),
                (Kind::Line, 5..6, "c".to_owned()),
            ]
        );
    }

    #[test]
    fn line_endings_trailing_blanks_and_nul() {
        assert_eq!(
            spans("a \t\r\n\0b\r \r\nc"),
            [
                (Kind::Paragraph, 0..7, String::new()),
                (Kind::Line, 0..1, "a".to_owned()),
                (Kind::Break, 1..5, String::new()),
                (Kind::Line, 5..7, "\u{FFFD}b".to_owned()),
                (Kind::Paragraph, 11..12, String::new()),
                (Kind::Line, 11..12, "c".to_owned()),
            ]
        );
    }

    #[test]
    fn normal_form() {
        assert_eq!(normalize(""), "");
        assert_eq!(normalize("\n \n\t\r\n"), "");
        assert_eq!(normalize("a"), "a\n");
        assert_eq!(
            normalize("\n\na  \r\n\r\n\r\n  b\t\rc\0\n\n"),
            "a\n\n  b\nc\u{FFFD}\n"
        );
    }

    #[test]
    fn tree_html_is_paragraphs() {
        let parsed = Text.parse("a\n<b>\n\nc & d");
        let html = parsed.html(&|_, _| None, &Results::none());
        assert_eq!(html, "<p>a\n&lt;b&gt;</p>\n<p>c &amp; d</p>\n");
    }
}
