//! The data dialects: `json@rfc8259` and `csv@rfc4180`.
//!
//! These are stubs with the dialects' final ids and extensions. They read
//! every source as an empty document; the parsers come later.

use std::ops::Range;

use liminal_dialect::{
    Diagnostic, Dialect, Embed, EmbedLower, Form, HirDocument, HirError, Parsed, Results,
    SourceBasis, SyntaxNode, lower_tree,
};

/// The `json@rfc8259` dialect.
#[derive(Debug, Clone, Copy)]
pub struct Json;

impl Dialect for Json {
    fn id(&self) -> &'static str {
        "json@rfc8259"
    }

    fn summary(&self) -> &'static str {
        "JSON, as specified by RFC 8259 (not read yet)"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["json"]
    }

    fn parse(&self, _source: &str) -> Box<dyn Parsed> {
        Box::new(Empty)
    }
}

/// The `csv@rfc4180` dialect.
#[derive(Debug, Clone, Copy)]
pub struct Csv;

impl Dialect for Csv {
    fn id(&self) -> &'static str {
        "csv@rfc4180"
    }

    fn summary(&self) -> &'static str {
        "Comma-separated values, as specified by RFC 4180 (not read yet)"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["csv"]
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
