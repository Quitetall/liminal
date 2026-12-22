//! `org@0.1`: a subset of Org mode.
//!
//! The subset reads these Org constructs, with the meaning Org gives them:
//!
//! - **Headings.** A line of one or more `*` at column 0 followed by a
//!   space or the line's end. An optional `TODO` or `DONE` keyword and
//!   trailing `:tag:tag:` tags become the `org.todo` and `org.tags`
//!   attributes. Levels above 6 are read as 6. Headings are lowered flat,
//!   as CommonMark's are: the blocks after a heading are its siblings, not
//!   its children.
//! - **Paragraphs**, ended by a blank line or by the start of another
//!   block.
//! - **Lists.** Items start with `-` or `+` (or `*` when indented), or with
//!   a number followed by `.` or `)`. Items at one indentation form one
//!   list, whatever their bullets, and an item runs until a line indented
//!   no deeper than its bullet. Two blank lines in a row end a list. A list
//!   is loose if a blank line separates two of its items, or two blocks
//!   inside one item, and tight otherwise. An ordered list counts from 1,
//!   or from `N` when its first item has a `[@N]` counter.
//! - **Blocks.** `#+BEGIN_SRC lang` … `#+END_SRC` and `#+BEGIN_EXAMPLE` …
//!   `#+END_EXAMPLE` are code blocks; `#+BEGIN_QUOTE` … `#+END_QUOTE` is a
//!   block quote. A block ends at the first matching `#+END_` line, so
//!   blocks of one type do not nest. A `#+BEGIN_` line with no matching end
//!   is text. A code block's common indentation is removed, and a comma
//!   before a line-leading `*` or `#+` is dropped (Org's comma escaping). A
//!   source block whose language names another dialect, such as `pgn`, is
//!   lowered by that dialect too.
//! - **The title**: a `#+TITLE:` line outside lists and quotes, its key in
//!   any case, becomes a [`KEYWORD`] node with `key` `TITLE` and the rest of
//!   the line, trimmed, as its `value`. It shows nothing on the page; a
//!   built site titles the page with it, as Org's export does.
//! - **Thematic breaks**: a line of five or more `-`.
//! - **Markup**: `*bold*`, `/italic/`, `_underline_`, `+strike+`,
//!   `=verbatim=` and `~code~`, under Org's rules for the characters that
//!   may come before and after a marker. Whitespace there is what Emacs
//!   counts as whitespace, which includes the zero-width space (U+200B).
//! - **Links**: `[[target][description]]` and `[[target]]`. A target
//!   `file:PATH`, Org's file link, is read as the local path `PATH` when
//!   `PATH` is relative (it does not start with `/`, `~`, `#` or `*` and
//!   has no scheme) and holds no `::` search. Every other target is read
//!   as a URI, as it is written: `[[*Heading]]`, `file:PATH::search` and
//!   `file:/abs` stay as they are. `\[`, `\]` and `\\` in a target stand
//!   for `[`, `]` and `\`.
//! - **Line breaks**: `\\` at the end of a line.
//! - **Escapes.** Org has no backslash escape. The subset reads the Org
//!   entities in [`ESCAPES`], such as `\star{}` for `*`, as the characters
//!   they stand for. As an extension of its own, it also reads `\x{HH}`,
//!   two hexadecimal digits, as the ASCII character with that code. Emacs
//!   reads `\x{HH}` as a LaTeX fragment and shows it as written.
//!
//! Anything else is text: other `#+` lines, comments, tables, drawers,
//! footnotes, plain URLs, subscripts, timestamps and entities not in
//! [`ESCAPES`]. Indentation counts each space or tab as one column.
//!
//! The dialect writes `prose@1` kinds and the [`ORG`] schema's heading
//! attributes, so the prose HTML backend renders it, and [`OrgEmitter`]
//! writes a prose graph back as Org. [`ReadableOrgEmitter`] writes it to
//! read naturally in Emacs instead, with zero-width spaces (U+200B) where
//! the other writes escapes. Parsing caps the nesting of lists,
//! quotes and markup at [`MAX_NESTING`](liminal_dialect::limits::MAX_NESTING)
//! levels; deeper openers are read as text.

mod emit;
mod inline;
mod parse;

use std::fmt::Write as _;
use std::ops::Range;

use liminal_dialect::emit::Emitter;
use liminal_dialect::schema::{AttrDecl, AttrType, ExtensionDecl, KindDecl, Role, Schema};
use liminal_dialect::view::GraphView;
use liminal_dialect::{
    Diagnostic, Dialect, EmbedLower, EmbedRequests, Embedded, Form, HirDocument, HirError,
    HirValue, Parsed, Part, Registry, Request, SourceBasis, SyntaxNode, lower_tree,
    lower_tree_part, parts_of, pipeline,
};
use liminal_prose::kinds;
use liminal_prose::{PROSE, PROSE_HTML};

pub use emit::{ORG_EMITTER, OrgEmitter, READABLE_ORG_EMITTER, ReadableOrgEmitter};

/// The Org entities the subset reads as escapes, with the character each
/// stands for. Each name is an entity of Org's `org-entities.el` (checked
/// against the copy shipped with Emacs 31.1) whose HTML export is that
/// same ASCII character. The emitter writes these for markup characters
/// in text, and `\x{HH}` for any other character that needs escaping.
pub const ESCAPES: &[(&str, char)] = &[
    ("star", '*'),
    ("slash", '/'),
    ("equal", '='),
    ("tilde", '~'),
    ("plus", '+'),
    ("under", '_'),
    ("vbar", '|'),
    ("colon", ':'),
];

/// The `org.todo` attribute of a heading: its `TODO` or `DONE` keyword.
pub const TODO: &str = "org.todo";

/// The `org.tags` attribute of a heading: its tags, in order.
pub const TAGS: &str = "org.tags";

/// The kind of a `#+KEY: value` line Org reads: attributes `key`, in upper
/// case, and `value`. The subset reads `#+TITLE:`.
pub const KEYWORD: &str = "org.keyword";

/// The `org@0.1` schema: the attributes Org adds to `prose@1` headings, and
/// its keyword lines. Every other kind Org writes is a `prose@1` kind, and
/// its HTML backend is the prose one, which shows a keyword as nothing.
pub static ORG: Schema = Schema {
    id: "org@0.1",
    kinds: &[KindDecl {
        name: KEYWORD,
        attributes: &[
            AttrDecl {
                name: "key",
                ty: AttrType::String,
                required: true,
            },
            AttrDecl {
                name: "value",
                ty: AttrType::String,
                required: true,
            },
        ],
        literal: false,
        role: Role::Content,
        href: None,
    }],
    relations: &[],
    extensions: &[ExtensionDecl {
        kind: kinds::HEADING,
        attributes: &[
            AttrDecl {
                name: TODO,
                ty: AttrType::String,
                required: false,
            },
            AttrDecl {
                name: TAGS,
                ty: AttrType::StringList,
                required: false,
            },
        ],
    }],
    html: &PROSE_HTML,
};

static SCHEMAS: [&Schema; 2] = [&PROSE, &ORG];

/// The `org@0.1` dialect.
#[derive(Debug, Clone, Copy)]
pub struct Org;

impl Dialect for Org {
    fn id(&self) -> &'static str {
        "org@0.1"
    }

    fn summary(&self) -> &'static str {
        "A subset of Org mode: headings, lists, blocks, markup and links"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["org"]
    }

    fn parse(&self, source: &str) -> Box<dyn Parsed> {
        let parsed = parse::parse(source);
        Box::new(Document {
            roots: parsed.roots,
            diagnostics: parsed.diagnostics,
            source: source.to_owned(),
        })
    }

    fn schemas(&self) -> &'static [&'static Schema] {
        &SCHEMAS
    }

    fn emitter(&self) -> Option<&'static dyn Emitter> {
        Some(&ORG_EMITTER)
    }

    fn readable_emitter(&self) -> Option<&'static dyn Emitter> {
        Some(&READABLE_ORG_EMITTER)
    }
}

/// What a node of the syntax tree is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A heading line.
    Heading {
        level: u8,
        todo: Option<String>,
        tags: Vec<String>,
    },
    /// A paragraph.
    Paragraph,
    /// A list of items.
    List {
        ordered: bool,
        tight: bool,
        start: i64,
        marker: char,
    },
    /// One item of a list.
    Item,
    /// A `#+BEGIN_QUOTE` block.
    Quote,
    /// A line of five or more `-`.
    Rule,
    /// A `#+KEY: value` line.
    Keyword { key: String, value: String },
    /// A `#+BEGIN_SRC` or `#+BEGIN_EXAMPLE` block.
    Code {
        info: String,
        literal: String,
        /// `(offset in literal, offset in source)` at the start of each
        /// line of the literal.
        lines: Vec<(usize, usize)>,
    },
    /// Text, with escapes decoded.
    Text(String),
    /// The end of a line inside a paragraph.
    SoftBreak,
    /// `\\` at the end of a line.
    HardBreak,
    /// `=verbatim=` or `~code~`.
    Verbatim(String),
    /// `*bold*`.
    Strong,
    /// `/italic/`.
    Emph,
    /// `_underline_`.
    Underline,
    /// `+strike-through+`.
    Strike,
    /// A link.
    Link { destination: String },
}

impl Kind {
    fn name(&self) -> &'static str {
        match self {
            Self::Heading { .. } => kinds::HEADING,
            Self::Paragraph => kinds::PARAGRAPH,
            Self::List { .. } => kinds::LIST,
            Self::Item => kinds::ITEM,
            Self::Quote => kinds::BLOCK_QUOTE,
            Self::Rule => kinds::THEMATIC_BREAK,
            Self::Keyword { .. } => KEYWORD,
            Self::Code { .. } => kinds::CODE_BLOCK,
            Self::Text(_) => "text",
            Self::SoftBreak => kinds::SOFT_BREAK,
            Self::HardBreak => kinds::HARD_BREAK,
            Self::Verbatim(_) => kinds::CODE,
            Self::Strong => kinds::STRONG,
            Self::Emph => kinds::EMPH,
            Self::Underline => kinds::UNDERLINE,
            Self::Strike => kinds::STRIKE,
            Self::Link { .. } => kinds::LINK,
        }
    }
}

/// A node of the syntax tree.
#[derive(Debug, Clone)]
pub(crate) struct Node {
    pub(crate) kind: Kind,
    pub(crate) span: Range<usize>,
    pub(crate) children: Vec<Node>,
}

impl Node {
    pub(crate) fn leaf(kind: Kind, span: Range<usize>) -> Self {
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
        let string = |value: &str| HirValue::String(value.to_owned());
        let mut literal = None;
        let attributes = match &self.kind {
            Kind::Text(text) => return Form::Literal(text),
            Kind::Heading { level, todo, tags } => {
                let mut attributes = vec![("level", HirValue::Integer(i64::from(*level)))];
                if let Some(todo) = todo {
                    attributes.push((TODO, string(todo)));
                }
                if !tags.is_empty() {
                    attributes.push((
                        TAGS,
                        HirValue::List(tags.iter().map(|tag| string(tag)).collect()),
                    ));
                }
                attributes
            }
            Kind::List {
                ordered,
                tight,
                start,
                marker,
            } => {
                let mut attributes = vec![
                    ("ordered", HirValue::Bool(*ordered)),
                    ("tight", HirValue::Bool(*tight)),
                    ("marker", string(&marker.to_string())),
                ];
                if *ordered {
                    attributes.push(("start", HirValue::Integer(*start)));
                }
                attributes
            }
            Kind::Code {
                info,
                literal: code,
                ..
            } => {
                literal = Some(code.as_str());
                vec![("info", string(info)), ("fenced", HirValue::Bool(true))]
            }
            Kind::Verbatim(code) => {
                literal = Some(code.as_str());
                Vec::new()
            }
            Kind::Link { destination } => {
                vec![("destination", string(destination)), ("title", string(""))]
            }
            Kind::Keyword { key, value } => vec![("key", string(key)), ("value", string(value))],
            _ => Vec::new(),
        };
        Form::Node {
            name: self.kind.name(),
            attributes,
            literal,
        }
    }

    fn embedded(&self) -> Option<Embedded<'_>> {
        let Kind::Code {
            info,
            literal,
            lines,
        } = &self.kind
        else {
            return None;
        };
        Some(Embedded {
            name: info.split_ascii_whitespace().next()?,
            text: literal,
            lines,
        })
    }
}

/// Write an indented outline of `roots`: one line per node with its kind,
/// its source byte range and its data.
fn outline(roots: &[Node]) -> String {
    let mut out = String::new();
    let mut stack: Vec<(&Node, usize)> = roots.iter().rev().map(|node| (node, 0)).collect();
    while let Some((node, depth)) = stack.pop() {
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
            Kind::Heading { level, todo, tags } => write!(
                out,
                " level={level} todo={:?} tags={tags:?}",
                todo.as_deref().unwrap_or("")
            ),
            Kind::List {
                ordered,
                tight,
                start,
                marker,
            } => write!(
                out,
                " ordered={ordered} start={start} tight={tight} marker={marker:?}"
            ),
            Kind::Code { info, literal, .. } => write!(out, " info={info:?} {literal:?}"),
            Kind::Text(text) | Kind::Verbatim(text) => write!(out, " {text:?}"),
            Kind::Link { destination } => write!(out, " destination={destination:?}"),
            Kind::Keyword { key, value } => write!(out, " {key}={value:?}"),
            _ => Ok(()),
        };
        out.push('\n');
        stack.extend(node.children.iter().rev().map(|child| (child, depth + 1)));
    }
    out
}

/// A registry of the Org dialect alone, for [`Parsed::canonical`].
fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&Org);
    registry
}

/// A parsed Org document.
struct Document {
    roots: Vec<Node>,
    diagnostics: Vec<Diagnostic>,
    source: String,
}

impl Parsed for Document {
    fn outline(&self) -> String {
        outline(&self.roots)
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
        lower_tree(&self.roots, basis, source_len, embed)
    }

    fn parts(&self, size: usize) -> Vec<Part> {
        parts_of(&self.roots, size)
    }

    fn lower_part(
        &self,
        part: &Part,
        basis: SourceBasis,
        source_len: u64,
        embed: &EmbedLower<'_>,
    ) -> Result<HirDocument, HirError> {
        lower_tree_part(&self.roots, part, basis, source_len, embed)
    }

    /// The document written back by [`OrgEmitter`].
    fn canonical(&self) -> Option<String> {
        let registry = registry();
        let resolved = pipeline::graph(&registry, &Org, "input.org", &self.source).ok()?;
        let view = GraphView::new(&resolved.graph).ok()?;
        let document = view.documents().next()?;
        liminal_dialect::emit::convert(&registry, document, &Org)
            .ok()
            .map(|(text, _)| text)
    }

    fn requests(&self, embed: &EmbedRequests<'_>) -> Vec<Request> {
        let mut out = Vec::new();
        let mut stack: Vec<&Node> = self.roots.iter().rev().collect();
        while let Some(node) = stack.pop() {
            if let Kind::Code { info, literal, .. } = &node.kind
                && let Some(name) = info.split_ascii_whitespace().next()
            {
                out.extend(embed(name, literal));
            }
            stack.extend(node.children.iter().rev());
        }
        out
    }
}
