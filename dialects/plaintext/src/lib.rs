//! `text@1`: plain text. It is also the dialect for files no other dialect
//! claims.
//!
//! This is a stub with the dialect's final id and extensions. It reads every
//! source as an empty document; the parser comes later.

use std::ops::Range;

use liminal_dialect::{
    Diagnostic, Dialect, Embed, EmbedLower, Form, HirDocument, HirError, Parsed, Results,
    SourceBasis, SyntaxNode, lower_tree,
};

/// The `text@1` dialect.
#[derive(Debug, Clone, Copy)]
pub struct Text;

impl Dialect for Text {
    fn id(&self) -> &'static str {
        "text@1"
    }

    fn summary(&self) -> &'static str {
        "Plain text, and any file no other dialect claims (not read yet)"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["txt", "text"]
    }

    fn parse(&self, _source: &str) -> Box<dyn Parsed> {
        Box::new(Empty)
    }
}

/// No syntax node: a stub reads every source as an empty document.
enum Never {}

impl SyntaxNode for Never {
    fn span(&self) -> Range<usize> {
        match *self {}
    }

    fn children(&self) -> &[Self] {
        match *self {}
    }

    fn form(&self) -> Form<'_> {
        match *self {}
    }
}

/// An empty document.
struct Empty;

impl Parsed for Empty {
    fn outline(&self) -> String {
        String::new()
    }

    fn diagnostics(&self) -> Vec<Diagnostic> {
        Vec::new()
    }

    fn lower(
        &self,
        basis: SourceBasis,
        source_len: u64,
        embed: &EmbedLower<'_>,
    ) -> Result<HirDocument, HirError> {
        lower_tree::<Never>(&[], basis, source_len, embed)
    }

    fn html(&self, _embed: &Embed<'_>, _results: &Results) -> String {
        String::new()
    }
}
