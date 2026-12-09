//! `org@0.1`: a subset of Org mode.
//!
//! This is a stub with the dialect's final id and extension. It reads every
//! source as an empty document; the parser comes later.

use std::ops::Range;

use liminal_dialect::{
    Diagnostic, Dialect, Embed, EmbedLower, Form, HirDocument, HirError, Parsed, Results,
    SourceBasis, SyntaxNode, lower_tree,
};

/// The `org@0.1` dialect.
#[derive(Debug, Clone, Copy)]
pub struct Org;

impl Dialect for Org {
    fn id(&self) -> &'static str {
        "org@0.1"
    }

    fn summary(&self) -> &'static str {
        "A subset of Org mode (not read yet)"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["org"]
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
