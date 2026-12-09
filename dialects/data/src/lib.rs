//! The data dialects: `json@rfc8259` and `csv@rfc4180`.
//!
//! Both write the same graph, the `data@1` schema ([`DATA`]):
//!
//! - `data.object` holds `data.member` nodes in source order. Duplicate keys
//!   are kept, in order.
//! - `data.member` has a `key` attribute and one value child.
//! - `data.array` holds values.
//! - `data.string` carries its decoded text as a literal.
//! - `data.number` carries its lexeme as a literal, because Human IR has no
//!   floating-point value.
//! - `data.bool` has a `value` attribute; `data.null` has nothing.
//!
//! JSON is read strictly (RFC 8259): every departure is a diagnostic, and
//! the parser recovers and goes on. Containers nested deeper than
//! [`MAX_NESTING`] are read as text: the whole deeper value becomes one
//! `data.string` holding its source text, with one diagnostic.
//!
//! A CSV file (RFC 4180) becomes one `data.array` of `data.object` rows. The
//! first record is the header and gives the member keys; every cell is a
//! `data.string`. A row with more cells than the header gets a diagnostic,
//! and its extra cells the keys `column N` (N counts from 1). A row with
//! fewer cells gets a diagnostic and fewer members. Records may end in CRLF,
//! LF or a lone CR; empty lines are skipped. A header with no rows below it
//! does not reach the graph.
//!
//! Both dialects render through [`DATA_HTML`]: an array of objects that all
//! have the same keys and only scalar values is a `<table>`; other objects
//! are `<dl>` lists, other arrays `<ol>` lists.
//!
//! The JSON emitter ([`JSON_EMITTER`]) carries every data kind. The CSV
//! emitter ([`CSV_EMITTER`]) carries arrays, objects, members and strings;
//! numbers, booleans and null are written as their text and reported as
//! lost, and a shape that is not a table is written as well as it can be
//! and reported with a note. CSV is written with LF line endings.
//!
//! [`MAX_NESTING`]: liminal_dialect::limits::MAX_NESTING

mod csv;
mod emit;
mod html;
mod json;

use std::fmt::Write as _;
use std::ops::Range;

use liminal_dialect::emit::Emitter;
use liminal_dialect::schema::{AttrDecl, AttrType, KindDecl, Role, Schema};
use liminal_dialect::view::GraphView;
use liminal_dialect::{
    Diagnostic, Dialect, Embed, EmbedLower, Form, HirDocument, HirError, HirValue, Parsed,
    Registry, Results, SourceBasis, SyntaxNode, lower_tree, pipeline,
};

pub use emit::{CSV_EMITTER, CsvEmitter, JSON_EMITTER, JsonEmitter};
pub use html::{DATA_HTML, DataHtml};

/// Kind names of the `data@1` schema.
pub mod kinds {
    /// An object: members in order.
    pub const OBJECT: &str = "data.object";
    /// One member of an object: a `key` and one value child.
    pub const MEMBER: &str = "data.member";
    /// An array: values in order.
    pub const ARRAY: &str = "data.array";
    /// A string; its text is its literal.
    pub const STRING: &str = "data.string";
    /// A number; its lexeme is its literal.
    pub const NUMBER: &str = "data.number";
    /// `true` or `false`, in the `value` attribute.
    pub const BOOL: &str = "data.bool";
    /// `null`.
    pub const NULL: &str = "data.null";
}

const fn kind(name: &'static str, attributes: &'static [AttrDecl], literal: bool) -> KindDecl {
    KindDecl {
        name,
        attributes,
        literal,
        role: Role::Content,
        href: None,
    }
}

/// `data@1`: what the JSON and CSV dialects write into the graph.
pub static DATA: Schema = Schema {
    id: "data@1",
    kinds: &[
        kind(kinds::OBJECT, &[], false),
        kind(
            kinds::MEMBER,
            &[AttrDecl {
                name: "key",
                ty: AttrType::String,
                required: true,
            }],
            false,
        ),
        kind(kinds::ARRAY, &[], false),
        kind(kinds::STRING, &[], true),
        kind(kinds::NUMBER, &[], true),
        kind(
            kinds::BOOL,
            &[AttrDecl {
                name: "value",
                ty: AttrType::Bool,
                required: true,
            }],
            false,
        ),
        kind(kinds::NULL, &[], false),
    ],
    relations: &[],
    extensions: &[],
    html: &DATA_HTML,
};

static SCHEMAS: [&Schema; 1] = [&DATA];

/// The most diagnostics a document reports; one more says the rest were
/// left out.
const MAX_DIAGNOSTICS: usize = 100;

/// Diagnostics, at most [`MAX_DIAGNOSTICS`] of them.
#[derive(Debug, Default)]
struct Diagnostics {
    list: Vec<Diagnostic>,
    /// Where the first problem past the limit was found.
    more: Option<Range<usize>>,
}

impl Diagnostics {
    fn push(&mut self, range: Range<usize>, message: impl Into<String>) {
        if self.list.len() < MAX_DIAGNOSTICS {
            self.list.push(Diagnostic {
                range,
                message: message.into(),
            });
        } else if self.more.is_none() {
            self.more = Some(range);
        }
    }

    /// The diagnostics in source order, then one saying more were found
    /// if there were.
    fn finish(self) -> Vec<Diagnostic> {
        let mut list = self.list;
        list.sort_by_key(|d| (d.range.start, d.range.end));
        if let Some(range) = self.more {
            list.push(Diagnostic {
                range,
                message: "more problems follow; they are not reported".to_owned(),
            });
        }
        list
    }
}

/// What a data node is, with its own data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// An object.
    Object,
    /// A member of an object, with its key.
    Member {
        /// The decoded key.
        key: String,
    },
    /// An array.
    Array,
    /// A string, decoded.
    String(String),
    /// A number, as written.
    Number(String),
    /// `true` or `false`.
    Bool(bool),
    /// `null`.
    Null,
}

impl Kind {
    /// The graph kind this node becomes.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Object => kinds::OBJECT,
            Kind::Member { .. } => kinds::MEMBER,
            Kind::Array => kinds::ARRAY,
            Kind::String(_) => kinds::STRING,
            Kind::Number(_) => kinds::NUMBER,
            Kind::Bool(_) => kinds::BOOL,
            Kind::Null => kinds::NULL,
        }
    }
}

/// One node of a parsed data document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// What the node is.
    pub kind: Kind,
    /// Its source byte range.
    pub span: Range<usize>,
    /// Its children: an object's members, an array's values, a member's
    /// value.
    pub children: Vec<Node>,
}

impl Node {
    fn leaf(kind: Kind, span: Range<usize>) -> Self {
        Self {
            kind,
            span,
            children: Vec::new(),
        }
    }
}

impl SyntaxNode for Node {
    fn span(&self) -> Range<usize> {
        self.span.clone()
    }

    fn children(&self) -> &[Self] {
        &self.children
    }

    fn form(&self) -> Form<'_> {
        let (attributes, literal) = match &self.kind {
            Kind::Member { key } => (vec![("key", HirValue::String(key.clone()))], None),
            Kind::String(text) | Kind::Number(text) => (Vec::new(), Some(text.as_str())),
            Kind::Bool(value) => (vec![("value", HirValue::Bool(*value))], None),
            Kind::Object | Kind::Array | Kind::Null => (Vec::new(), None),
        };
        Form::Node {
            name: self.kind.name(),
            attributes,
            literal,
        }
    }
}

/// Which data dialect a document was read with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Json,
    Csv,
}

/// A parsed JSON or CSV document.
#[derive(Debug)]
pub struct Document {
    format: Format,
    source: String,
    /// The top-level values: at most one for JSON, exactly one array for
    /// CSV.
    pub nodes: Vec<Node>,
    diagnostics: Vec<Diagnostic>,
}

/// Parse JSON text.
#[must_use]
pub fn parse_json(source: &str) -> Document {
    let (nodes, diagnostics) = json::parse(source);
    Document {
        format: Format::Json,
        source: source.to_owned(),
        nodes,
        diagnostics,
    }
}

/// Parse CSV text.
#[must_use]
pub fn parse_csv(source: &str) -> Document {
    let (nodes, diagnostics) = csv::parse(source);
    Document {
        format: Format::Csv,
        source: source.to_owned(),
        nodes,
        diagnostics,
    }
}

fn outline(node: &Node, depth: usize, out: &mut String) {
    let _ = write!(
        out,
        "{:indent$}{} {}..{}",
        "",
        node.kind.name(),
        node.span.start,
        node.span.end,
        indent = depth * 2
    );
    let _ = match &node.kind {
        Kind::Member { key } => write!(out, " key={key:?}"),
        Kind::String(text) => write!(out, " {text:?}"),
        Kind::Number(lexeme) => write!(out, " {lexeme}"),
        Kind::Bool(value) => write!(out, " {value}"),
        Kind::Object | Kind::Array | Kind::Null => Ok(()),
    };
    out.push('\n');
    for child in &node.children {
        outline(child, depth + 1, out);
    }
}

impl Document {
    fn dialect(&self) -> &'static dyn Dialect {
        match self.format {
            Format::Json => &Json,
            Format::Csv => &Csv,
        }
    }

    /// The document written by its own dialect's emitter, through the
    /// graph.
    fn emitted(&self) -> Option<String> {
        let registry = registry();
        let dialect = self.dialect();
        let resolved = pipeline::graph(&registry, dialect, "input", &self.source).ok()?;
        let view = GraphView::new(&resolved.graph).ok()?;
        let document = view.documents().next()?;
        liminal_dialect::emit::convert(&registry, document, dialect)
            .ok()
            .map(|(text, _)| text)
    }
}

/// A registry of the two data dialects.
fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&Json);
    registry.register(&Csv);
    registry
}

impl Parsed for Document {
    fn outline(&self) -> String {
        let mut out = String::new();
        for node in &self.nodes {
            outline(node, 0, &mut out);
        }
        out
    }

    fn diagnostics(&self) -> Vec<Diagnostic> {
        self.diagnostics.clone()
    }

    fn lower(
        &self,
        basis: SourceBasis,
        source_len: u64,
        embed: &EmbedLower<'_>,
    ) -> Result<HirDocument, HirError> {
        lower_tree(&self.nodes, basis, source_len, embed)
    }

    /// The graph HTML: the data dialects have no separate syntax-tree
    /// renderer.
    fn html(&self, _embed: &Embed<'_>, _results: &Results) -> String {
        pipeline::html(&registry(), self.dialect(), "input", &self.source)
            .map(|rendered| rendered.html)
            .unwrap_or_default()
    }

    fn canonical(&self) -> Option<String> {
        self.emitted()
    }
}

/// The `json@rfc8259` dialect.
#[derive(Debug, Clone, Copy)]
pub struct Json;

impl Dialect for Json {
    fn id(&self) -> &'static str {
        "json@rfc8259"
    }

    fn summary(&self) -> &'static str {
        "JSON, as specified by RFC 8259"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["json"]
    }

    fn parse(&self, source: &str) -> Box<dyn Parsed> {
        Box::new(parse_json(source))
    }

    fn schemas(&self) -> &'static [&'static Schema] {
        &SCHEMAS
    }

    fn emitter(&self) -> Option<&'static dyn Emitter> {
        Some(&JSON_EMITTER)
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
        "Comma-separated values with a header row, as specified by RFC 4180"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["csv"]
    }

    fn parse(&self, source: &str) -> Box<dyn Parsed> {
        Box::new(parse_csv(source))
    }

    fn schemas(&self) -> &'static [&'static Schema] {
        &SCHEMAS
    }

    fn emitter(&self) -> Option<&'static dyn Emitter> {
        Some(&CSV_EMITTER)
    }
}
