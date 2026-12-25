//! The dialect contract.
//!
//! A dialect is one format Liminal can read: CommonMark, PGN, FEN. It
//! implements [`Dialect`], whose [`Dialect::parse`] accepts any text and
//! returns a [`Parsed`] document. From a parsed document Liminal can show the
//! syntax tree and lower it to Human IR, and from there to the graph.
//!
//! The contract was drawn from two real dialects, `commonmark` and `chess`,
//! and holds only what both needed. A [`Registry`] finds the dialect for a
//! file name or for the info string of a fenced block in another dialect.
//!
//! A dialect also declares the [`schema::Schema`]s of what it writes into
//! the graph, whose HTML backends render the graph ([`html`]), and has an
//! [`emit::Emitter`] that writes a graph back as its text. HTML is made
//! from the graph only. [`pipeline`] is the one path from text to graph and
//! HTML.

pub mod emit;
pub mod html;
pub mod limits;
pub mod line_index;
pub mod pipeline;
pub mod problem;
pub mod raw_html;
pub mod schema;
pub mod stream;
pub mod unicode;

use std::collections::BTreeMap;
use std::ops::Range;

pub use liminal_cir::view;
pub use liminal_effect::{Found, Receipt, Request, Results};
pub use liminal_hir::{HirDocument, HirError, HirValue, SourceBasis};
pub use problem::{Code, Problem, Severity};

use crate::emit::Emitter;
use crate::limits::MAX_EMBED_DEPTH;
use crate::schema::Schema;

/// A problem found while parsing. Parsing never fails; it reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Which kind of problem it is.
    pub code: Code,
    /// Source byte range the problem is at.
    pub range: Range<usize>,
    /// What is wrong, in one sentence.
    pub message: String,
}

impl Diagnostic {
    /// A problem of kind `code` at `range`.
    #[must_use]
    pub fn new(code: Code, range: Range<usize>, message: impl Into<String>) -> Self {
        Self {
            code,
            range,
            message: message.into(),
        }
    }
}

/// Lowers a region written in another dialect. It is given the region's
/// name, its text, the host document's basis and a map from a range of
/// that text to the host's source, and returns Human IR whose ranges are
/// offsets into that text, or `None` when no dialect claims the name. What
/// the guest dialect finds wrong in the region it reports at host ranges,
/// through the map (see [`Registry::lower_embedded`]).
pub type EmbedLower<'a> = dyn Fn(&str, &str, &SourceBasis, &ToHost<'_>) -> Option<HirDocument> + 'a;

/// Maps a byte range of an embedded region's text to the host's source.
pub type ToHost<'a> = dyn Fn(Range<usize>) -> Range<usize> + 'a;

/// An embedded region lowered by its guest dialect.
#[derive(Debug)]
pub struct Guest {
    /// The region's Human IR, with ranges into its text, unless lowering
    /// failed.
    pub hir: Option<HirDocument>,
    /// What the guest dialect found wrong in the region and in the regions
    /// nested in it, at ranges into the region's text, in that order.
    pub diagnostics: Vec<Diagnostic>,
}

/// Collects the effect requests of a region written in another dialect,
/// given its name and its text.
pub type EmbedRequests<'a> = dyn Fn(&str, &str) -> Vec<Request> + 'a;

/// An embedder that knows no other dialect.
#[must_use]
pub fn no_embed(
    _name: &str,
    _text: &str,
    _basis: &SourceBasis,
    _to_host: &ToHost<'_>,
) -> Option<HirDocument> {
    None
}

/// Where the text of `source` starts: after one leading byte order mark
/// (U+FEFF), which marks the encoding and is not text. A dialect reads from
/// there, so a file saved with a byte order mark reads as the same file
/// without one, and every range stays a byte offset into the file.
#[must_use]
pub fn text_start(source: &str) -> usize {
    if source.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    }
}

/// `text` as written to a file that a dialect will read back: a text whose
/// first character is U+FEFF gets a byte order mark before it, since a
/// reader skips one leading U+FEFF (see [`text_start`]) and would otherwise
/// take that character for the mark.
#[must_use]
pub fn marked(mut text: String) -> String {
    if text.starts_with('\u{feff}') {
        text.insert(0, '\u{feff}');
    }
    text
}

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

    /// This dialect as [`Any`](std::any::Any), for a program that treats
    /// some kinds of dialect specially, such as those a grammar defines.
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        None
    }

    /// Parse source text. Every input is accepted; problems become
    /// [`Diagnostic`]s on the result. A leading byte order mark is not
    /// text (see [`text_start`]); ranges are offsets into all of `source`.
    fn parse(&self, source: &str) -> Box<dyn Parsed>;

    /// The schemas of what the dialect writes into the graph. The first is
    /// its primary schema, whose HTML backend renders its documents. A
    /// dialect with none has no HTML of its own: its nodes are rendered by
    /// the schemas that declare their kinds, or as their children.
    fn schemas(&self) -> &'static [&'static Schema] {
        &[]
    }

    /// The dialect's emitter, which writes a graph as its text, if it has
    /// one.
    fn emitter(&self) -> Option<&'static dyn Emitter> {
        None
    }

    /// An emitter that writes a graph as text that reads naturally, if the
    /// dialect has one: where [`Dialect::emitter`] writes an escape so the
    /// text reads back exactly, it writes what a person would. What it
    /// writes so is reported with [`emit::Emission::change`].
    fn readable_emitter(&self) -> Option<&'static dyn Emitter> {
        None
    }

    /// Read `input` a piece of about `size` bytes at a time (see
    /// [`stream`]), if the dialect can. One that can has documents made of
    /// top-level nodes that do not depend on each other and embeds no
    /// other dialect, so that each piece lowered, resolved and written on
    /// its own gives what the whole input would.
    fn stream<'r>(
        &self,
        input: Box<dyn std::io::Read + 'r>,
        size: usize,
    ) -> Option<Box<dyn stream::Stream + 'r>> {
        let _ = (input, size);
        None
    }
}

/// A run of a document's content that is lowered on its own: some of its
/// top-level nodes, or some of the children of one of them. A document
/// rendered or written a part at a time needs the Human IR and the graph of
/// one part in memory, not of all of it (see [`pipeline::html_by_parts`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// The top-level nodes in the part.
    pub roots: Range<usize>,
    /// Set when the part is one top-level node, `roots.start`, with only
    /// these of its children.
    pub children: Option<Range<usize>>,
}

impl Part {
    /// The whole document.
    #[must_use]
    pub fn whole() -> Self {
        Self {
            roots: 0..usize::MAX,
            children: None,
        }
    }
}

/// Split a document's top-level nodes into parts of about `size` source
/// bytes, in order and without gaps. A top-level node longer than that is a
/// part by itself or, if it has no more than its attributes and children to
/// lower, one part for each run of its children. There is always at least
/// one part, so an empty document has an empty one.
#[must_use]
pub fn parts_of<N: SyntaxNode>(roots: &[N], size: usize) -> Vec<Part> {
    /// Ranges of `nodes`, each long enough to span `size` bytes.
    fn runs<N: SyntaxNode>(nodes: &[N], size: usize) -> Vec<Range<usize>> {
        let mut runs = Vec::new();
        let (mut start, mut length) = (0, 0);
        for (index, node) in nodes.iter().enumerate() {
            let own = node.span().len();
            // A long node starts a run, so that it is a run by itself.
            if own > size && start < index {
                runs.push(start..index);
                (start, length) = (index, 0);
            }
            length += own;
            if length >= size {
                runs.push(start..index + 1);
                (start, length) = (index + 1, 0);
            }
        }
        if start < nodes.len() || runs.is_empty() {
            runs.push(start..nodes.len());
        }
        runs
    }
    let mut parts = Vec::new();
    for run in runs(roots, size) {
        if let [root] = &roots[run.clone()]
            && root.span().len() > size
            && root.children().len() > 1
            && matches!(root.form(), Form::Node { literal: None, .. })
            && root.embedded().is_none()
            && root.links().is_empty()
        {
            parts.extend(
                runs(root.children(), size)
                    .into_iter()
                    .map(|children| Part {
                        roots: run.clone(),
                        children: Some(children),
                    }),
            );
        } else {
            parts.push(Part {
                roots: run,
                children: None,
            });
        }
    }
    parts
}

/// `parts` with the parts of each split top-level node joined again, for a
/// reader that needs top-level nodes whole.
#[must_use]
pub fn whole_roots(parts: Vec<Part>) -> Vec<Part> {
    let mut whole: Vec<Part> = Vec::with_capacity(parts.len());
    for part in parts {
        if part.children.is_some() && whole.last().is_some_and(|last| last.roots == part.roots) {
            continue;
        }
        whole.push(Part {
            roots: part.roots,
            children: None,
        });
    }
    whole
}

/// A parsed document of some dialect.
pub trait Parsed {
    /// An indented outline of the syntax tree: one line per node with its
    /// kind, source byte range and data.
    fn outline(&self) -> String;

    /// Problems found while parsing, in source order.
    fn diagnostics(&self) -> Vec<Diagnostic>;

    /// Lower to Human IR tied to `basis`. `source_len` is the byte length of
    /// the source the document was parsed from. `embed` lowers regions
    /// written in other dialects.
    ///
    /// # Errors
    ///
    /// Fails if a node's range lies outside the source.
    fn lower(
        &self,
        basis: SourceBasis,
        source_len: u64,
        embed: &EmbedLower<'_>,
    ) -> Result<HirDocument, HirError>;

    /// The document in parts of about `size` source bytes (see
    /// [`parts_of`]), each lowered by [`Parsed::lower_part`]. A dialect that
    /// does not say otherwise gives the whole document as one part.
    fn parts(&self, size: usize) -> Vec<Part> {
        let _ = size;
        vec![Part::whole()]
    }

    /// As [`Parsed::lower`], for one of [`Parsed::parts`]. A shared node is
    /// in every part that reaches it.
    ///
    /// # Errors
    ///
    /// As [`Parsed::lower`].
    fn lower_part(
        &self,
        part: &Part,
        basis: SourceBasis,
        source_len: u64,
        embed: &EmbedLower<'_>,
    ) -> Result<HirDocument, HirError> {
        let _ = part;
        self.lower(basis, source_len, embed)
    }

    /// Write the document back in its own dialect's canonical form, if the
    /// dialect has one.
    fn canonical(&self) -> Option<String> {
        None
    }

    /// Work with an effect that the document calls for, such as evaluating
    /// its chess positions. Liminal does not do the work: a runner outside
    /// it does (see `liminal-effect`). `embed` asks the same of regions
    /// written in other dialects.
    fn requests(&self, embed: &EmbedRequests<'_>) -> Vec<Request> {
        let _ = embed;
        Vec::new()
    }
}

/// The dialects a program knows.
#[derive(Default, Clone)]
pub struct Registry {
    dialects: Vec<&'static dyn Dialect>,
    /// Every schema of the registered dialects, once each, in registration
    /// order.
    schemas: Vec<&'static Schema>,
    /// The schema that declares each kind, and its declaration there.
    by_kind: BTreeMap<&'static str, (&'static Schema, &'static schema::KindDecl)>,
    fallback: Option<&'static dyn Dialect>,
}

impl std::fmt::Debug for Registry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Registry")
            .field(
                "dialects",
                &self.dialects.iter().map(|d| d.id()).collect::<Vec<_>>(),
            )
            .field(
                "schemas",
                &self.schemas.iter().map(|s| s.id).collect::<Vec<_>>(),
            )
            .field("fallback", &self.fallback.map(Dialect::id))
            .finish_non_exhaustive()
    }
}

impl Registry {
    /// An empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a dialect. Earlier dialects win when two claim the same name.
    ///
    /// # Panics
    ///
    /// If one of the dialect's schemas declares a kind that a different
    /// schema (by id) already declares. That is a programming error.
    pub fn register(&mut self, dialect: &'static dyn Dialect) {
        self.dialects.push(dialect);
        for &schema in dialect.schemas() {
            if self.schemas.iter().any(|known| known.id == schema.id) {
                continue;
            }
            for decl in schema.kinds {
                if let Some((existing, _)) = self.by_kind.get(decl.name) {
                    assert!(
                        existing.id == schema.id,
                        "kind {:?} is declared by both {} and {}",
                        decl.name,
                        existing.id,
                        schema.id
                    );
                }
                // The first declaration, as `Schema::kind` finds it.
                let first = schema.kind(decl.name).unwrap_or(decl);
                self.by_kind.insert(decl.name, (schema, first));
            }
            self.schemas.push(schema);
        }
    }

    /// Add a dialect that may clash with those known, such as one a
    /// project defines: refused, with why, if a known dialect has its id,
    /// one of its extensions, or a kind of its schemas. A schema it shares
    /// with a known dialect, the same one, such as `prose@1`, is no clash.
    ///
    /// # Errors
    ///
    /// Says what `dialect` clashes with.
    pub fn try_register(&mut self, dialect: &'static dyn Dialect) -> Result<(), String> {
        let id = dialect.id();
        if let Some(known) = self.dialects.iter().find(|d| d.id() == id) {
            return Err(format!("{} is already a dialect", known.id()));
        }
        for extension in dialect.extensions() {
            if let Some(known) = self.for_file_name(&format!("file.{extension}")) {
                return Err(format!(
                    "files ending .{extension} are already read as {}",
                    known.id()
                ));
            }
        }
        for &schema in dialect.schemas() {
            if self
                .schemas
                .iter()
                .any(|known| std::ptr::eq(*known, schema))
            {
                continue;
            }
            if self.schemas.iter().any(|known| known.id == schema.id) {
                return Err(format!("the schema {} is already known", schema.id));
            }
            for decl in schema.kinds {
                if let Some((known, _)) = self.by_kind.get(decl.name) {
                    return Err(format!(
                        "the kind {} is already declared by {}",
                        decl.name, known.id
                    ));
                }
            }
        }
        self.register(dialect);
        Ok(())
    }

    /// Read files no dialect claims with `dialect`.
    pub fn set_fallback(&mut self, dialect: &'static dyn Dialect) {
        self.fallback = Some(dialect);
    }

    /// The dialect for files no dialect claims, if one is set.
    #[must_use]
    pub fn fallback(&self) -> Option<&'static dyn Dialect> {
        self.fallback
    }

    /// The dialect that claims a file name's extension, or else the
    /// fallback dialect. The flag says whether it fell back.
    #[must_use]
    pub fn for_file_name_or_fallback(&self, name: &str) -> Option<(&'static dyn Dialect, bool)> {
        match self.for_file_name(name) {
            Some(dialect) => Some((dialect, false)),
            None => self.fallback.map(|dialect| (dialect, true)),
        }
    }

    /// Every schema of the registered dialects, once each.
    #[must_use]
    pub fn schemas(&self) -> &[&'static Schema] {
        &self.schemas
    }

    /// The schema that declares `kind`.
    #[must_use]
    pub fn schema_for_kind(&self, kind: &str) -> Option<&'static Schema> {
        self.by_kind.get(kind).map(|&(schema, _)| schema)
    }

    /// The declaration of `kind` in the schema that declares it: what
    /// `schema_for_kind(kind)?.kind(kind)` finds, with one lookup.
    #[must_use]
    pub fn kind_decl(&self, kind: &str) -> Option<&'static schema::KindDecl> {
        self.by_kind.get(kind).map(|&(_, decl)| decl)
    }

    /// A dialect's primary schema: the first of its schemas.
    #[must_use]
    pub fn primary_schema(&self, dialect: &dyn Dialect) -> Option<&'static Schema> {
        dialect.schemas().first().copied()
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

    /// The effect requests of an embedded region. Regions nested deeper
    /// than [`MAX_EMBED_DEPTH`] ask for nothing.
    #[must_use]
    pub fn requests_embedded(&self, name: &str, text: &str) -> Vec<Request> {
        self.requests_embedded_at(name, text, 1)
    }

    fn requests_embedded_at(&self, name: &str, text: &str, depth: usize) -> Vec<Request> {
        if depth > MAX_EMBED_DEPTH {
            return Vec::new();
        }
        self.for_embed_name(name).map_or_else(Vec::new, |dialect| {
            dialect
                .parse(text)
                .requests(&|inner, body| self.requests_embedded_at(inner, body, depth + 1))
        })
    }

    /// Lower a parsed document of the host source, with its embedded
    /// regions lowered by the dialects that claim them. Returns the Human
    /// IR and the diagnostics the dialects of the regions found, at ranges
    /// of the host source, in source order.
    ///
    /// # Errors
    ///
    /// As [`Parsed::lower`].
    pub fn lower_document(
        &self,
        parsed: &dyn Parsed,
        basis: SourceBasis,
        source_len: u64,
    ) -> Result<(HirDocument, Vec<Diagnostic>), HirError> {
        self.lower_part(parsed, &Part::whole(), basis, source_len)
    }

    /// As [`Registry::lower_document`], for one part of the document.
    ///
    /// # Errors
    ///
    /// As [`Parsed::lower_part`].
    pub fn lower_part(
        &self,
        parsed: &dyn Parsed,
        part: &Part,
        basis: SourceBasis,
        source_len: u64,
    ) -> Result<(HirDocument, Vec<Diagnostic>), HirError> {
        let (hir, diagnostics) = self.lower_at(parsed, part, basis, source_len, 1);
        Ok((hir?, diagnostics))
    }

    /// Lower an embedded region with the dialect that claims `name`. The
    /// result's ranges, and those of its diagnostics, are offsets into
    /// `text`. `None` when no dialect claims `name`. Regions nested deeper
    /// than [`MAX_EMBED_DEPTH`] are not lowered and report nothing.
    #[must_use]
    pub fn lower_embedded(&self, name: &str, text: &str, basis: &SourceBasis) -> Option<Guest> {
        self.lower_embedded_at(name, text, basis, 1)
    }

    fn lower_embedded_at(
        &self,
        name: &str,
        text: &str,
        basis: &SourceBasis,
        depth: usize,
    ) -> Option<Guest> {
        if depth > MAX_EMBED_DEPTH {
            return None;
        }
        let parsed = self.for_embed_name(name)?.parse(text);
        let (hir, nested) = self.lower_at(
            &*parsed,
            &Part::whole(),
            basis.clone(),
            text.len() as u64,
            depth + 1,
        );
        Some(Guest {
            hir: hir.ok(),
            diagnostics: in_source_order(parsed.diagnostics(), nested),
        })
    }

    /// Lower a part of `parsed`, whose embedded regions are at `depth`, and collect
    /// those regions' diagnostics at ranges of `parsed`'s source.
    fn lower_at(
        &self,
        parsed: &dyn Parsed,
        part: &Part,
        basis: SourceBasis,
        source_len: u64,
        depth: usize,
    ) -> (Result<HirDocument, HirError>, Vec<Diagnostic>) {
        let embedded = std::cell::RefCell::new(Vec::new());
        let hir = parsed.lower_part(part, basis, source_len, &|name, text, basis, to_host| {
            let guest = self.lower_embedded_at(name, text, basis, depth)?;
            embedded
                .borrow_mut()
                .extend(guest.diagnostics.into_iter().map(|diagnostic| Diagnostic {
                    range: to_host(diagnostic.range),
                    ..diagnostic
                }));
            guest.hir
        });
        (hir, embedded.into_inner())
    }
}

/// A document's own diagnostics merged with those of its embedded regions:
/// each embedded one goes before the first of the document's own that
/// starts after it. Each list keeps its order.
#[must_use]
pub fn in_source_order(own: Vec<Diagnostic>, embedded: Vec<Diagnostic>) -> Vec<Diagnostic> {
    if embedded.is_empty() {
        return own;
    }
    let mut all = Vec::with_capacity(own.len() + embedded.len());
    let mut embedded = embedded.into_iter().peekable();
    for diagnostic in own {
        while let Some(guest) = embedded.next_if(|guest| guest.range.start < diagnostic.range.start)
        {
            all.push(guest);
        }
        all.push(diagnostic);
    }
    all.extend(embedded);
    all
}

/// How one syntax node appears in Human IR: this is a dialect's schema.
#[derive(Debug)]
pub enum Form<'a> {
    /// Plain text: a literal item.
    Literal(&'a str),
    /// A node construction named `name`, with its data as attributes. If
    /// `literal` is given it becomes the node's first child, a literal item.
    Node {
        /// The schema kind, such as `heading` or `chess.move`.
        name: &'static str,
        /// The node's own data.
        attributes: Vec<(&'static str, HirValue)>,
        /// Verbatim text the node carries, such as a code block's code.
        literal: Option<&'a str>,
    },
}

/// A relation from a syntax node to a shared node: one that exists once per
/// document however many nodes point at it, such as a chess position reached
/// by several games.
#[derive(Debug)]
pub struct Link {
    /// The relation's kind, such as `chess.position-after`.
    pub relation: &'static str,
    /// The shared node's kind, such as `chess.position`.
    pub name: &'static str,
    /// What makes the shared node the same node: equal keys, one node.
    pub key: String,
    /// The shared node's data.
    pub attributes: Vec<(&'static str, HirValue)>,
}

/// The names under which lowering writes [`AuthorAttributes`]. No
/// dialect's [`SyntaxNode::form`] writes them.
pub mod author {
    /// The author's id for a node, such as Markdown's `{#db-choice}`. It
    /// becomes the node's explicit, durable identity.
    pub const ID: &str = "id";
    /// The author's classes for a node, a list of strings, such as
    /// Markdown's `{.decision}`. A class says what the node means; it never
    /// changes the node's kind.
    pub const CLASS: &str = "class";
    /// The prefix of each of the author's key-value pairs: `{status=done}`
    /// becomes `attr.status`, a string. The prefix keeps them apart from
    /// the attributes a kind has itself, such as a heading's `level`.
    pub const PREFIX: &str = "attr.";

    /// Whether `name` is one of the author's attributes: [`ID`],
    /// [`CLASS`] or a pair under [`PREFIX`].
    #[must_use]
    pub fn is_author(name: &str) -> bool {
        name == ID || name == CLASS || name.starts_with(PREFIX)
    }
}

/// What an author wrote about a node beyond its syntax, such as Markdown's
/// `{#id .class key=value}`. Lowering writes it after the node's own
/// attributes: a non-empty id as [`author::ID`], the classes as
/// [`author::CLASS`], and each pair as [`author::PREFIX`] plus its key. A
/// pair whose key would not make an identifier is left out.
#[derive(Debug, Clone, Copy)]
pub struct AuthorAttributes<'a> {
    /// The id, if one was written.
    pub id: Option<&'a str>,
    /// The classes, in the order written, without repeats.
    pub classes: &'a [String],
    /// The key-value pairs; each key at most once.
    pub pairs: &'a [(String, String)],
}

impl AuthorAttributes<'_> {
    /// Write these into a node's `attributes`.
    fn lower_into(self, attributes: &mut BTreeMap<String, HirValue>) {
        debug_assert!(
            !attributes.contains_key(author::ID)
                && !attributes.contains_key(author::CLASS)
                && !attributes
                    .keys()
                    .any(|name| name.starts_with(author::PREFIX)),
            "form() wrote an author attribute"
        );
        if let Some(id) = self.id.filter(|id| !id.is_empty()) {
            attributes.insert(author::ID.to_owned(), HirValue::String(id.to_owned()));
        }
        if !self.classes.is_empty() {
            attributes.insert(
                author::CLASS.to_owned(),
                HirValue::List(
                    self.classes
                        .iter()
                        .map(|class| HirValue::String(class.clone()))
                        .collect(),
                ),
            );
        }
        for (key, value) in self.pairs {
            let name = format!("{}{key}", author::PREFIX);
            if liminal_hir::is_ident(&name) {
                attributes.insert(name, HirValue::String(value.clone()));
            }
        }
    }
}

/// A region of a node that is written in another dialect.
#[derive(Debug)]
pub struct Embedded<'a> {
    /// The name the region is embedded under, such as `pgn`.
    pub name: &'a str,
    /// The region's text.
    pub text: &'a str,
    /// `(offset in text, offset in source)` at the start of each line of the
    /// text, in order. It maps the guest's ranges back to the host's source.
    pub lines: &'a [(usize, usize)],
}

/// A node of a dialect's syntax tree, as lowering sees it.
pub trait SyntaxNode: Sized {
    /// Byte range in the source.
    fn span(&self) -> Range<usize>;
    /// Ordered children.
    fn children(&self) -> &[Self];
    /// How the node appears in Human IR.
    fn form(&self) -> Form<'_>;
    /// Relations from this node to shared nodes.
    fn links(&self) -> Vec<Link> {
        Vec::new()
    }
    /// The part of this node written in another dialect, if any.
    fn embedded(&self) -> Option<Embedded<'_>> {
        None
    }
    /// What the author wrote about this node beyond its syntax, if
    /// anything.
    fn author_attributes(&self) -> Option<AuthorAttributes<'_>> {
        None
    }
}

mod lowering {
    use std::collections::{BTreeMap, HashMap, HashSet};
    use std::ops::Range;

    use liminal_hir::{
        Annotation, AnnotationKind, HirDocument, HirError, HirId, HirItem, HirItemKind,
        HirReference, HirValue, SourceBasis, SourceMap, SourceRange, validate_source_map,
    };

    use liminal_hir::reserved;

    use super::{EmbedLower, Embedded, Form, SyntaxNode};
    use crate::limits::MAX_NESTING;

    /// The deepest node [`Lowering::node`] descends into. Parsers cap their
    /// nesting, so this is only a guard.
    const MAX_LOWERING_DEPTH: usize = 4 * MAX_NESTING;

    pub(super) struct Lowering<'a> {
        pub(super) items: Vec<HirItem>,
        pub(super) annotations: Vec<Annotation>,
        pub(super) roots: Vec<HirId>,
        /// Shared nodes by their `id` attribute.
        shared: HashMap<String, HirId>,
        basis: &'a SourceBasis,
        embed: &'a EmbedLower<'a>,
        /// How many nodes [`Lowering::node`] is inside.
        depth: usize,
    }

    /// A range of an embedded region's text as a range of the host's
    /// source: mapped through the region's lines and kept inside `host`,
    /// the range of the node that holds the region.
    fn to_host(embedded: &Embedded<'_>, host: SourceRange, range: SourceRange) -> SourceRange {
        let at = |position: u64| -> u64 {
            let position = usize::try_from(position).unwrap_or(usize::MAX);
            let after = embedded.lines.partition_point(|line| line.0 <= position);
            let mapped = match after.checked_sub(1).and_then(|i| embedded.lines.get(i)) {
                Some(&(text_at, source_at)) => source_at + (position - text_at),
                None => position,
            };
            (mapped as u64).clamp(host.start, host.end)
        };
        let start = at(range.start);
        let end = if range.end > range.start {
            (at(range.end - 1) + 1).clamp(start, host.end)
        } else {
            start
        };
        SourceRange { start, end }
    }

    fn next_id(items: &[HirItem]) -> HirId {
        HirId(u32::try_from(items.len()).unwrap_or(u32::MAX))
    }

    impl<'a> Lowering<'a> {
        pub(super) fn new(basis: &'a SourceBasis, embed: &'a EmbedLower<'a>) -> Self {
            Self {
                items: Vec::new(),
                annotations: Vec::new(),
                roots: Vec::new(),
                shared: HashMap::new(),
                basis,
                embed,
                depth: 0,
            }
        }

        fn push(&mut self, range: SourceRange, kind: HirItemKind) -> HirId {
            let id = next_id(&self.items);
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

        /// The shared node with this id, made on first use as a root.
        fn shared_node(
            &mut self,
            range: SourceRange,
            name: &str,
            key: &str,
            attributes: Vec<(&'static str, HirValue)>,
        ) -> HirId {
            let shared_id = format!("{name}:{key}");
            if let Some(&id) = self.shared.get(&shared_id) {
                return id;
            }
            let id = self.push(
                range,
                HirItemKind::NodeConstruction {
                    name: name.to_owned(),
                },
            );
            let item = &mut self.items[id.0 as usize];
            item.attributes = attributes
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value))
                .collect();
            item.attributes
                .insert("id".to_owned(), HirValue::String(shared_id.clone()));
            item.attributes
                .insert(reserved::SHARED.to_owned(), HirValue::Bool(true));
            self.shared.insert(shared_id, id);
            self.roots.push(id);
            id
        }

        pub(super) fn node<N: SyntaxNode>(&mut self, node: &N) -> HirId {
            self.node_with(node, node.children())
        }

        /// As [`Lowering::node`], with `below`, some of the node's children,
        /// in place of them all.
        pub(super) fn node_with<N: SyntaxNode>(&mut self, node: &N, below: &[N]) -> HirId {
            let span = node.span();
            let range = SourceRange {
                start: span.start as u64,
                end: span.end as u64,
            };
            let literal_item = |value: &str| HirItemKind::Literal {
                value: value.to_owned(),
            };
            let (name, attributes, literal) = match node.form() {
                Form::Literal(value) => return self.push(range, literal_item(value)),
                Form::Node {
                    name,
                    attributes,
                    literal,
                } => (name, attributes, literal),
            };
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
            self.depth += 1;
            if self.depth <= MAX_LOWERING_DEPTH {
                for child in below {
                    children.push(self.node(child));
                }
            }
            self.depth -= 1;
            let mut embedded_as = None;
            if let Some(embedded) = node.embedded()
                && let Some(guest) = (self.embed)(
                    embedded.name,
                    embedded.text,
                    self.basis,
                    &|guest: Range<usize>| {
                        let mapped = to_host(
                            &embedded,
                            range,
                            SourceRange {
                                start: guest.start as u64,
                                end: guest.end as u64,
                            },
                        );
                        usize::try_from(mapped.start).unwrap_or(usize::MAX)
                            ..usize::try_from(mapped.end).unwrap_or(usize::MAX)
                    },
                )
            {
                embedded_as = Some(embedded.name.to_owned());
                children.extend(self.graft(guest, &embedded, range));
            }
            for link in node.links() {
                let target = self.shared_node(range, link.name, &link.key, link.attributes);
                children.push(self.push(
                    range,
                    HirItemKind::RelationConstruction {
                        source: HirReference::Resolved(id),
                        kind: link.relation.to_owned(),
                        target: HirReference::Resolved(target),
                    },
                ));
            }
            let item = &mut self.items[id.0 as usize];
            item.children = children;
            item.attributes = attributes
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value))
                .collect();
            // After the assignment above, which replaces the attributes.
            if let Some(author) = node.author_attributes() {
                author.lower_into(&mut item.attributes);
            }
            if let Some(name) = embedded_as {
                item.attributes
                    .insert(reserved::EMBEDDED.to_owned(), HirValue::String(name));
            }
            id
        }

        /// Take a guest document, lowered from an embedded region, into this
        /// one. Its items get new ids and host source ranges; a shared node
        /// the host already has is reused. Returns the guest's roots that
        /// belong under the host node.
        #[allow(clippy::too_many_lines, clippy::items_after_statements)]
        fn graft(
            &mut self,
            guest: HirDocument,
            embedded: &Embedded<'_>,
            host: SourceRange,
        ) -> Vec<HirId> {
            let map_range = |range: SourceRange| to_host(embedded, host, range);

            // First pass: decide each guest item's id in the host.
            let guest_root_set: HashSet<HirId> = guest.roots.iter().copied().collect();
            let mut ids = Vec::with_capacity(guest.items.len());
            let mut reused = vec![false; guest.items.len()];
            let mut next = self.items.len();
            for (index, item) in guest.items.iter().enumerate() {
                let existing = match item.attributes.get("id") {
                    Some(HirValue::String(id)) if guest_root_set.contains(&item.id) => {
                        self.shared.get(id).copied()
                    }
                    _ => None,
                };
                if let Some(id) = existing {
                    ids.push(id);
                    reused[index] = true;
                } else {
                    ids.push(HirId(u32::try_from(next).unwrap_or(u32::MAX)));
                    next += 1;
                }
            }
            let remap = |id: HirId| ids.get(id.0 as usize).copied().unwrap_or(id);
            let reference = |reference: HirReference| match reference {
                HirReference::Resolved(id) => HirReference::Resolved(remap(id)),
                other @ HirReference::Unresolved(_) => other,
            };
            fn remap_value(value: HirValue, remap: &dyn Fn(HirId) -> HirId) -> HirValue {
                match value {
                    HirValue::Reference(HirReference::Resolved(id)) => {
                        HirValue::Reference(HirReference::Resolved(remap(id)))
                    }
                    HirValue::List(values) => {
                        HirValue::List(values.into_iter().map(|v| remap_value(v, remap)).collect())
                    }
                    other => other,
                }
            }

            let guest_roots = guest.roots.clone();
            for (index, item) in guest.items.into_iter().enumerate() {
                if reused[index] {
                    continue;
                }
                let kind = match item.kind {
                    HirItemKind::RelationConstruction {
                        source,
                        kind,
                        target,
                    } => HirItemKind::RelationConstruction {
                        source: reference(source),
                        kind,
                        target: reference(target),
                    },
                    HirItemKind::AttributeAssignment {
                        owner,
                        name,
                        value: assigned,
                    } => HirItemKind::AttributeAssignment {
                        owner: owner.map(remap),
                        name,
                        value: remap_value(assigned, &remap),
                    },
                    HirItemKind::Reference { target } => HirItemKind::Reference {
                        target: reference(target),
                    },
                    HirItemKind::MacroInvocation { name, arguments } => {
                        HirItemKind::MacroInvocation {
                            name,
                            arguments: arguments
                                .into_iter()
                                .map(|v| remap_value(v, &remap))
                                .collect(),
                        }
                    }
                    other => other,
                };
                let id = ids[index];
                if let Some(HirValue::String(shared_id)) = item.attributes.get("id")
                    && guest_root_set.contains(&item.id)
                {
                    self.shared.insert(shared_id.clone(), id);
                }
                self.items.push(HirItem {
                    id,
                    range: map_range(item.range),
                    kind,
                    attributes: item
                        .attributes
                        .into_iter()
                        .map(|(key, v)| (key, remap_value(v, &remap)))
                        .collect(),
                    children: item.children.into_iter().map(remap).collect(),
                });
            }
            for annotation in guest.source_map.annotations {
                let kept = annotation
                    .hir
                    .is_none_or(|id| !reused.get(id.0 as usize).copied().unwrap_or(false));
                if kept {
                    self.annotations.push(Annotation {
                        kind: annotation.kind,
                        range: map_range(annotation.range),
                        hir: annotation.hir.map(remap),
                    });
                }
            }

            // A guest's shared nodes stay roots; the rest go under the host.
            let mut under_host = Vec::new();
            for root in guest_roots {
                let index = root.0 as usize;
                let id = remap(root);
                let is_shared = self
                    .items
                    .get(id.0 as usize)
                    .and_then(|item| item.attributes.get("id"))
                    .is_some_and(|value| {
                        matches!(value, HirValue::String(s) if self.shared.get(s) == Some(&id))
                    });
                if is_shared {
                    if !reused.get(index).copied().unwrap_or(false) {
                        self.roots.push(id);
                    }
                } else {
                    under_host.push(id);
                }
            }
            under_host
        }

        pub(super) fn finish(self, source_len: u64) -> Result<HirDocument, HirError> {
            let Lowering {
                mut items,
                mut annotations,
                roots,
                basis,
                ..
            } = self;
            // The document is held whole from here on, without the slack of
            // the growing vectors.
            items.shrink_to_fit();
            annotations.shrink_to_fit();
            annotations.sort_by_key(|a| (a.range.start, a.range.end, a.kind, a.hir));
            let source_map = SourceMap {
                basis: basis.clone(),
                annotations,
            };
            validate_source_map(&source_map, source_len)?;
            Ok(HirDocument {
                basis: basis.clone(),
                roots,
                items,
                source_map,
            })
        }
    }
}

/// Human IR for a document with none of its content, tied to `basis`: the
/// document alone, as resolving gives it.
///
/// # Errors
///
/// None in practice: as [`lower_tree`] for no nodes.
pub fn lower_nothing(basis: &SourceBasis, source_len: u64) -> Result<HirDocument, HirError> {
    lowering::Lowering::new(basis, &no_embed).finish(source_len)
}

/// Lower a syntax tree to Human IR. Each node becomes one item (two when it
/// carries literal text), in document order, with its exact source range.
/// A node's [`Link`]s become relations to shared nodes, and its
/// [`Embedded`] region is lowered by `embed` and placed under it.
///
/// # Errors
///
/// Fails if a node's range lies outside the source.
#[allow(clippy::needless_pass_by_value)] // public signature kept
pub fn lower_tree<N: SyntaxNode>(
    roots: &[N],
    basis: SourceBasis,
    source_len: u64,
    embed: &EmbedLower<'_>,
) -> Result<HirDocument, HirError> {
    lower_tree_part(roots, &Part::whole(), basis, source_len, embed)
}

/// As [`lower_tree`], for one of the parts [`parts_of`] makes of `roots`.
///
/// # Errors
///
/// As [`lower_tree`].
#[allow(clippy::needless_pass_by_value)] // as `lower_tree`
pub fn lower_tree_part<N: SyntaxNode>(
    roots: &[N],
    part: &Part,
    basis: SourceBasis,
    source_len: u64,
    embed: &EmbedLower<'_>,
) -> Result<HirDocument, HirError> {
    fn within<T>(list: &[T], range: &Range<usize>) -> Range<usize> {
        let end = range.end.min(list.len());
        range.start.min(end)..end
    }
    let mut lowering = lowering::Lowering::new(&basis, embed);
    for root in &roots[within(roots, &part.roots)] {
        let below = root.children();
        let below = match &part.children {
            Some(children) => &below[within(below, children)],
            None => below,
        };
        let id = lowering.node_with(root, below);
        lowering.roots.push(id);
    }
    lowering.finish(source_len)
}

#[cfg(test)]
mod tests {
    use super::{
        AuthorAttributes, Form, HirValue, SourceBasis, SyntaxNode, lower_tree, marked, no_embed,
        text_start,
    };

    /// A one-node syntax tree whose node carries author attributes.
    struct Noted {
        own: Vec<(&'static str, HirValue)>,
        id: Option<&'static str>,
        classes: Vec<String>,
        pairs: Vec<(String, String)>,
    }

    impl SyntaxNode for Noted {
        fn span(&self) -> std::ops::Range<usize> {
            0..1
        }

        fn children(&self) -> &[Self] {
            &[]
        }

        fn form(&self) -> Form<'_> {
            Form::Node {
                name: "heading",
                attributes: self.own.clone(),
                literal: None,
            }
        }

        fn author_attributes(&self) -> Option<AuthorAttributes<'_>> {
            Some(AuthorAttributes {
                id: self.id,
                classes: &self.classes,
                pairs: &self.pairs,
            })
        }
    }

    fn lowered(node: &Noted) -> std::collections::BTreeMap<String, HirValue> {
        let basis = SourceBasis {
            source: liminal_id::SourceId::from_name("doc"),
            content_hash: liminal_id::ContentHash::of(b"x"),
        };
        let hir = lower_tree(std::slice::from_ref(node), basis, 1, &no_embed).unwrap();
        hir.items[0].attributes.clone()
    }

    #[test]
    fn author_attributes_lower_to_id_class_and_attr_pairs() {
        let pair = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        let attributes = lowered(&Noted {
            own: vec![("level", HirValue::Integer(2))],
            id: Some("db-choice"),
            classes: vec!["decision".to_owned(), "big".to_owned()],
            pairs: vec![
                pair("status", "accepted"),
                pair("level", "3"),
                pair("liminal.shared", "true"),
                pair(":k", "1"),
            ],
        });
        let string = |s: &str| HirValue::String(s.to_owned());
        let expected = std::collections::BTreeMap::from([
            ("level".to_owned(), HirValue::Integer(2)),
            ("id".to_owned(), string("db-choice")),
            (
                "class".to_owned(),
                HirValue::List(vec![string("decision"), string("big")]),
            ),
            ("attr.status".to_owned(), string("accepted")),
            ("attr.level".to_owned(), string("3")),
            ("attr.liminal.shared".to_owned(), string("true")),
            ("attr.:k".to_owned(), string("1")),
        ]);
        assert_eq!(attributes, expected);
    }

    #[test]
    fn empty_author_attributes_write_nothing() {
        let attributes = lowered(&Noted {
            own: Vec::new(),
            id: Some(""),
            classes: Vec::new(),
            pairs: Vec::new(),
        });
        assert!(attributes.is_empty(), "{attributes:?}");
    }

    #[test]
    fn a_pattern_ending_in_a_star_matches_by_prefix() {
        use crate::schema::name_matches;
        assert!(name_matches("*", "anything"));
        assert!(name_matches("attr.*", "attr.status"));
        assert!(name_matches("attr.*", "attr."));
        assert!(!name_matches("attr.*", "attributes"));
        assert!(name_matches("level", "level"));
        assert!(!name_matches("level", "levels"));
    }

    #[test]
    fn one_leading_byte_order_mark_is_skipped_and_written_back() {
        assert_eq!(text_start("\u{feff}a"), 3);
        assert_eq!(text_start("\u{feff}\u{feff}a"), 3, "only one");
        assert_eq!(text_start("a\u{feff}"), 0, "only leading");
        assert_eq!(marked("a".into()), "a");
        assert_eq!(marked("\u{feff}a".into()), "\u{feff}\u{feff}a");
        let text = marked("\u{feff}a".into());
        assert_eq!(&text[text_start(&text)..], "\u{feff}a", "reads back");
    }
}
