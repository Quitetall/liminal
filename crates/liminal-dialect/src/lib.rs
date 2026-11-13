//! The dialect contract.
//!
//! A dialect is one format Liminal can read: CommonMark, PGN, FEN. It
//! implements [`Dialect`], whose [`Dialect::parse`] accepts any text and
//! returns a [`Parsed`] document. From a parsed document Liminal can show the
//! syntax tree, lower it to Human IR (and from there to the graph), and
//! render it.
//!
//! The contract was drawn from two real dialects, `commonmark` and `chess`,
//! and holds only what both needed. A [`Registry`] finds the dialect for a
//! file name or for the info string of a fenced block in another dialect.

use std::ops::Range;

pub use liminal_hir::{HirDocument, HirError, HirValue, SourceBasis};

/// A problem found while parsing. Parsing never fails; it reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Source byte range the problem is at.
    pub range: Range<usize>,
    /// What is wrong, in one sentence.
    pub message: String,
}

/// Renders a region written in another dialect, such as a fenced `pgn` block
/// in a CommonMark file. It is given the block's name and its text, and
/// returns HTML, or `None` when no dialect claims the name.
pub type Embed<'a> = dyn Fn(&str, &str) -> Option<String> + 'a;

/// One format Liminal can read.
pub trait Dialect: Sync {
    /// Stable id with the format's version, such as `commonmark@0.31.2`.
    fn id(&self) -> &'static str;

    /// One line saying what the format is.
    fn summary(&self) -> &'static str;

    /// File extensions the dialect claims, lower-case, without the dot.
    fn extensions(&self) -> &'static [&'static str];

    /// Names under which another dialect may embed this one.
    fn embed_names(&self) -> &'static [&'static str] {
        &[]
    }

    /// Parse source text. Every input is accepted; problems become
    /// [`Diagnostic`]s on the result.
    fn parse(&self, source: &str) -> Box<dyn Parsed>;
}

/// A parsed document of some dialect.
pub trait Parsed {
    /// An indented outline of the syntax tree: one line per node with its
    /// kind, source byte range and data.
    fn outline(&self) -> String;

    /// Problems found while parsing, in source order.
    fn diagnostics(&self) -> Vec<Diagnostic>;

    /// Lower to Human IR tied to `basis`. `source_len` is the byte length of
    /// the source the document was parsed from.
    ///
    /// # Errors
    ///
    /// Fails if a node's range lies outside the source.
    fn lower(&self, basis: SourceBasis, source_len: u64) -> Result<HirDocument, HirError>;

    /// Render as HTML. `embed` renders regions written in other dialects.
    fn html(&self, embed: &Embed<'_>) -> String;

    /// Write the document back in its own dialect's canonical form, if the
    /// dialect has one.
    fn canonical(&self) -> Option<String> {
        None
    }
}

/// The dialects a program knows.
#[derive(Default)]
pub struct Registry {
    dialects: Vec<&'static dyn Dialect>,
}

impl Registry {
    /// An empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a dialect. Earlier dialects win when two claim the same name.
    pub fn register(&mut self, dialect: &'static dyn Dialect) {
        self.dialects.push(dialect);
    }

    /// Every registered dialect, in registration order.
    #[must_use]
    pub fn all(&self) -> &[&'static dyn Dialect] {
        &self.dialects
    }

    /// The dialect with this id. The version may be left out: `commonmark`
    /// finds `commonmark@0.31.2`.
    #[must_use]
    pub fn by_id(&self, id: &str) -> Option<&'static dyn Dialect> {
        self.dialects
            .iter()
            .copied()
            .find(|d| d.id() == id || d.id().split('@').next() == Some(id))
    }

    /// The dialect that claims a file name's extension.
    #[must_use]
    pub fn for_file_name(&self, name: &str) -> Option<&'static dyn Dialect> {
        let extension = name.rsplit_once('.')?.1.to_ascii_lowercase();
        self.dialects
            .iter()
            .copied()
            .find(|d| d.extensions().contains(&extension.as_str()))
    }

    /// The dialect that may be embedded under `name`.
    #[must_use]
    pub fn for_embed_name(&self, name: &str) -> Option<&'static dyn Dialect> {
        let name = name.to_ascii_lowercase();
        self.dialects
            .iter()
            .copied()
            .find(|d| d.embed_names().contains(&name.as_str()))
    }

    /// Render an embedded region with the dialect that claims `name`.
    #[must_use]
    pub fn embed(&self, name: &str, text: &str) -> Option<String> {
        let dialect = self.for_embed_name(name)?;
        Some(dialect.parse(text).html(&|inner, body| self.embed(inner, body)))
    }
}

/// How one syntax node appears in Human IR: this is a dialect's schema.
pub enum Form<'a> {
    /// Plain text: a literal item.
    Literal(&'a str),
    /// A node construction named `name`, with its data as attributes. If
    /// `literal` is given it becomes the node's first child, a literal item.
    Node {
        /// The schema kind, such as `heading` or `chess.move`.
        name: &'static str,
        /// The node's own data.
        attributes: Vec<(&'static str, liminal_hir::HirValue)>,
        /// Verbatim text the node carries, such as a code block's code.
        literal: Option<&'a str>,
    },
}

/// A node of a dialect's syntax tree, as lowering sees it.
pub trait SyntaxNode: Sized {
    /// Byte range in the source.
    fn span(&self) -> Range<usize>;
    /// Ordered children.
    fn children(&self) -> &[Self];
    /// How the node appears in Human IR.
    fn form(&self) -> Form<'_>;
}

/// Lower a syntax tree to Human IR. Each node becomes one item (two when it
/// carries literal text), in document order, with its exact source range.
///
/// # Errors
///
/// Fails if a node's range lies outside the source.
pub fn lower_tree<N: SyntaxNode>(
    roots: &[N],
    basis: SourceBasis,
    source_len: u64,
) -> Result<HirDocument, HirError> {
    use liminal_hir::{
        Annotation, AnnotationKind, HirId, HirItem, HirItemKind, SourceMap, SourceRange,
        validate_source_map,
    };
    use std::collections::BTreeMap;

    struct Lowering {
        items: Vec<HirItem>,
        annotations: Vec<Annotation>,
    }

    impl Lowering {
        fn push(&mut self, range: SourceRange, kind: HirItemKind) -> HirId {
            let id = HirId(u32::try_from(self.items.len()).unwrap_or(u32::MAX));
            self.annotations.push(Annotation {
                kind: if matches!(kind, HirItemKind::Literal { .. }) {
                    AnnotationKind::Token
                } else {
                    AnnotationKind::Form
                },
                range,
                hir: Some(id),
            });
            self.items.push(HirItem {
                id,
                range,
                kind,
                attributes: BTreeMap::new(),
                children: Vec::new(),
            });
            id
        }

        fn node<N: SyntaxNode>(&mut self, node: &N) -> HirId {
            let span = node.span();
            let range = SourceRange {
                start: span.start as u64,
                end: span.end as u64,
            };
            let literal_item = |value: &str| HirItemKind::Literal {
                value: value.to_owned(),
            };
            match node.form() {
                Form::Literal(value) => self.push(range, literal_item(value)),
                Form::Node {
                    name,
                    attributes,
                    literal,
                } => {
                    let id = self.push(
                        range,
                        HirItemKind::NodeConstruction {
                            name: name.to_owned(),
                        },
                    );
                    let mut children = Vec::new();
                    if let Some(value) = literal {
                        children.push(self.push(range, literal_item(value)));
                    }
                    for child in node.children() {
                        children.push(self.node(child));
                    }
                    let item = &mut self.items[id.0 as usize];
                    item.children = children;
                    item.attributes = attributes
                        .into_iter()
                        .map(|(key, value)| (key.to_owned(), value))
                        .collect();
                    id
                }
            }
        }
    }

    let mut lowering = Lowering {
        items: Vec::new(),
        annotations: Vec::new(),
    };
    let roots = roots.iter().map(|root| lowering.node(root)).collect();
    let Lowering {
        items,
        mut annotations,
    } = lowering;
    annotations.sort_by_key(|a| (a.range.start, a.range.end, a.kind, a.hir));
    let source_map = SourceMap {
        basis: basis.clone(),
        annotations,
    };
    validate_source_map(&source_map, source_len)?;
    Ok(HirDocument {
        basis,
        roots,
        items,
        source_map,
    })
}
