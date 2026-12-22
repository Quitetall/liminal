//! The data dialects: `json@rfc8259` and `csv@rfc4180`.
//!
//! Both write the same graph, the `data@1` schema ([`DATA`]):
//!
//! - `data.object` holds `data.member` nodes in source order. Duplicate keys
//!   are kept, in order.
//! - `data.member` has a `key` attribute and one value child.
//! - `data.array` holds values. An array read from CSV may carry a
//!   `columns` attribute: the header row, when no row below it has a cell
//!   for every header column (so the rows' keys alone would lose some).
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
//! `data.string`. A row with more cells than the header gets a diagnostic
//! naming the keys its extra cells get: `column N` (N counts from 1), or
//! the next `column N` no header cell or other extra cell uses. A row with
//! fewer cells gets a diagnostic and fewer members. Records may end in CRLF,
//! LF or a lone CR; empty lines are skipped. The header is content: when no
//! row has a cell for every header column (a header with no rows below it,
//! say), the array keeps it in its `columns` attribute.
//!
//! Both dialects render through [`DATA_HTML`]: an array of objects with
//! only scalar values, whose keys are each a prefix of one column list, is
//! a `<table>`, with empty cells where a row is short; other objects are
//! `<dl>` lists, other arrays `<ol>` lists.
//!
//! The JSON emitter ([`JSON_EMITTER`]) carries every data kind. It writes
//! only RFC 8259 JSON: a number whose lexeme JSON cannot write is written
//! as a string and reported as lost, and so is a header kept in `columns`.
//! The CSV emitter ([`CSV_EMITTER`]) carries arrays (with their columns),
//! objects, members and strings; numbers, booleans and null are written as
//! their text and reported as lost, and a shape that is not a table is
//! written as well as it can be and reported with a note. CSV is written
//! with LF line endings.
//!
//! [`MAX_NESTING`]: liminal_dialect::limits::MAX_NESTING

mod csv;
mod emit;
mod html;
mod json;

use std::collections::BinaryHeap;
use std::fmt::Write as _;
use std::ops::Range;

use liminal_dialect::emit::Emitter;
use liminal_dialect::schema::{AttrDecl, AttrType, KindDecl, Role, Schema};
use liminal_dialect::view::GraphView;
use liminal_dialect::{
    Code, Diagnostic, Dialect, EmbedLower, Form, HirDocument, HirError, HirValue, Parsed, Part,
    Registry, SourceBasis, SyntaxNode, lower_tree, lower_tree_part, parts_of, pipeline,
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
        kind(
            kinds::ARRAY,
            &[AttrDecl {
                name: "columns",
                ty: AttrType::StringList,
                required: false,
            }],
            false,
        ),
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

/// Diagnostics: the first [`MAX_DIAGNOSTICS`] in source order, whatever
/// order they are found in, and where the first one past them is.
#[derive(Debug)]
struct Diagnostics {
    /// The code of the dialect's problems.
    code: Code,
    /// The earliest problems found so far, one more than are reported:
    /// (start, end, order found, message, code), the latest on top.
    kept: BinaryHeap<(usize, usize, usize, String, Code)>,
    /// How many problems were found.
    found: usize,
}

impl Diagnostics {
    /// Problems of kind `code`, the dialect's own, unless said otherwise.
    fn new(code: Code) -> Self {
        Self {
            code,
            kept: BinaryHeap::new(),
            found: 0,
        }
    }

    fn push(&mut self, range: Range<usize>, message: impl Into<String>) {
        self.push_as(self.code, range, message);
    }

    fn push_as(&mut self, code: Code, range: Range<usize>, message: impl Into<String>) {
        let entry = (range.start, range.end, self.found, message.into(), code);
        self.found += 1;
        if self.kept.len() <= MAX_DIAGNOSTICS {
            self.kept.push(entry);
        } else if let Some(mut latest) = self.kept.peek_mut()
            && entry < *latest
        {
            *latest = entry;
        }
    }

    /// The first [`MAX_DIAGNOSTICS`] diagnostics in source order, then, if
    /// there were more, one saying so at the first left out.
    fn finish(self) -> Vec<Diagnostic> {
        let mut list: Vec<Diagnostic> = self
            .kept
            .into_sorted_vec()
            .into_iter()
            .map(|(start, end, _, message, code)| Diagnostic::new(code, start..end, message))
            .collect();
        if list.len() > MAX_DIAGNOSTICS {
            list.truncate(MAX_DIAGNOSTICS + 1);
            if let Some(first_left_out) = list.last_mut() {
                first_left_out.code = Code::MoreProblems;
                "more problems follow; they are not reported"
                    .clone_into(&mut first_left_out.message);
            }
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
    /// An array, with the CSV header it keeps (see [`DATA`]); empty for
    /// JSON and for CSV whose rows carry the header.
    Array {
        /// The header row, if the array keeps it.
        columns: Vec<String>,
    },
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
            Kind::Array { .. } => kinds::ARRAY,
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
            Kind::Array { columns } if !columns.is_empty() => (
                vec![(
                    "columns",
                    HirValue::List(columns.iter().cloned().map(HirValue::String).collect()),
                )],
                None,
            ),
            Kind::Object | Kind::Array { .. } | Kind::Null => (Vec::new(), None),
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
        Kind::Array { columns } if !columns.is_empty() => write!(out, " columns={columns:?}"),
        Kind::Object | Kind::Array { .. } | Kind::Null => Ok(()),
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

    fn parts(&self, size: usize) -> Vec<Part> {
        parts_of(&self.nodes, size)
    }

    fn lower_part(
        &self,
        part: &Part,
        basis: SourceBasis,
        source_len: u64,
        embed: &EmbedLower<'_>,
    ) -> Result<HirDocument, HirError> {
        lower_tree_part(&self.nodes, part, basis, source_len, embed)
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
