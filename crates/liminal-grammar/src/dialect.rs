//! A grammar as a Liminal dialect: its files are documents in the graph,
//! with top-level nodes for its items, or what their document templates
//! make, HTML for a site, an emitter that writes them back, and
//! diagnostics from its parser and the IR checker.
//!
//! A dialect lives as long as the program: [`intern`] keeps one per
//! grammar text, so reading the same grammar twice costs nothing and an
//! edited grammar is a new dialect beside the old.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::ops::Range;
use std::sync::{Mutex, PoisonError};

use liminal_dialect::emit::{Coverage, Covered, Emission, Emitter};
use liminal_dialect::html::{HtmlAttributes, HtmlBackend, Page, escape_html};
use liminal_dialect::schema::{AttrDecl, AttrType, KindDecl, Role, Schema};
use liminal_dialect::view::NodeRef;
use liminal_dialect::{
    AuthorAttributes, Code, Diagnostic, Dialect, EmbedLower, Form, HirDocument, HirError, HirValue,
    Parsed, SourceBasis, SyntaxNode, lower_tree,
};
use regex_automata::{Anchored, Input};

use crate::GrammarProblem;
use crate::compile::{FieldType, Grammar, UNKNOWN};
use crate::graph::Made;
use crate::lex::lex;
use crate::read::ItemKind;
use crate::syntax::Class;

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// The names a grammar's graph uses, made once.
struct Names {
    grammar: Grammar,
    language: &'static str,
    /// `language.rule`, by rule id, for the rules an item can be.
    kinds: Vec<Option<&'static str>>,
    text: &'static str,
    unparsed: &'static str,
    /// Field names, by field id.
    fields: Vec<&'static str>,
    /// The kinds document templates make, by their place among them.
    doc_kinds: Vec<&'static str>,
    /// The attribute names of the kinds of the language's own that
    /// document templates make.
    doc_attributes: HashMap<String, &'static str>,
}

impl Names {
    fn is_own(&self, node: NodeRef<'_>) -> bool {
        node.is(self.text)
            || node.is(self.unparsed)
            || self.kinds.iter().flatten().any(|k| node.is(k))
            || self
                .grammar
                .doc_kinds
                .iter()
                .zip(&self.doc_kinds)
                .any(|(kind, name)| kind.prose.is_none() && node.is(name))
    }

    /// Whether `node` is an item whose rule defines a function or data.
    fn defines(&self, node: NodeRef<'_>) -> bool {
        self.kinds.iter().enumerate().any(|(rule, kind)| {
            kind.is_some_and(|k| node.is(k)) && self.grammar.rules[rule].defines
        })
    }
}

/// A language a grammar file defines, as a dialect.
pub struct GrammarDialect {
    names: &'static Names,
    id: &'static str,
    summary: &'static str,
    extensions: &'static [&'static str],
    schemas: &'static [&'static Schema],
    emitter: &'static GrammarEmitter,
}

impl std::fmt::Debug for GrammarDialect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GrammarDialect")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

static INTERNED: Mutex<Option<HashMap<String, &'static GrammarDialect>>> = Mutex::new(None);

/// The most grammar texts kept, and their bytes together: each lives as
/// long as the program, so a session that reads a grammar after each of
/// many edits is bounded.
const MAX_INTERNED: usize = 256;
const MAX_INTERNED_BYTES: usize = 64 << 20;

/// The dialect of the grammar `text`: made the first time this text is
/// given, then the same one.
///
/// # Errors
///
/// What is wrong with the grammar, at byte ranges of `text`.
pub fn intern(text: &str) -> Result<&'static GrammarDialect, Vec<GrammarProblem>> {
    {
        let map = INTERNED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = map.as_ref().and_then(|m| m.get(text)) {
            return Ok(found);
        }
    }
    let grammar = Grammar::load(text)?;
    let mut map = INTERNED.lock().unwrap_or_else(PoisonError::into_inner);
    let kept = map.get_or_insert_with(HashMap::new);
    if let Some(found) = kept.get(text) {
        return Ok(found);
    }
    let bytes: usize = kept.keys().map(String::len).sum();
    if kept.len() >= MAX_INTERNED || bytes + text.len() > MAX_INTERNED_BYTES {
        return Err(vec![GrammarProblem::new(
            0..0,
            format!(
                "Liminal has read {} grammars since it started, as many as it keeps; restart it to read this one",
                kept.len()
            ),
        )]);
    }
    let dialect = GrammarDialect::make(grammar);
    kept.insert(text.to_owned(), dialect);
    Ok(dialect)
}

impl GrammarDialect {
    fn make(grammar: Grammar) -> &'static Self {
        let language = leak(grammar.language.clone());
        let mut kinds = vec![None; grammar.rules.len()];
        for &rule in &grammar.item_rules {
            let name = &grammar.rules[usize::from(rule)].name;
            kinds[usize::from(rule)] = Some(leak(format!("{language}.{name}")));
        }
        let fields = grammar.fields.iter().map(|f| leak(f.clone())).collect();
        let doc_kinds = grammar
            .doc_kinds
            .iter()
            .map(|kind| {
                kind.prose
                    .map_or_else(|| leak(kind.name.clone()), |decl| decl.name)
            })
            .collect();
        let mut doc_attributes = HashMap::new();
        for kind in &grammar.doc_kinds {
            for (name, _) in &kind.attributes {
                doc_attributes
                    .entry(name.clone())
                    .or_insert_with(|| leak(name.clone()));
            }
        }
        let names: &'static Names = Box::leak(Box::new(Names {
            text: leak(format!("{language}.text")),
            unparsed: leak(format!("{language}.unparsed")),
            language,
            kinds,
            fields,
            doc_kinds,
            doc_attributes,
            grammar,
        }));
        let (decls, covered) = own_kinds(names);
        let id = leak(names.grammar.id());
        let html: &'static GrammarHtml = Box::leak(Box::new(GrammarHtml { names }));
        let schema: &'static Schema = Box::leak(Box::new(Schema {
            id,
            kinds: Box::leak(decls.into_boxed_slice()),
            relations: &[],
            extensions: &[],
            html,
        }));
        let schemas: &'static [&'static Schema] = if names.grammar.prose {
            Box::leak(Box::new([schema, &liminal_prose::PROSE]))
        } else {
            Box::leak(Box::new([schema]))
        };
        let coverage: &'static Coverage = Box::leak(Box::new(Coverage {
            dialect: id,
            kinds: Box::leak(covered.into_boxed_slice()),
        }));
        let emitter: &'static GrammarEmitter =
            Box::leak(Box::new(GrammarEmitter { names, coverage }));
        let extensions: Vec<&'static str> = names
            .grammar
            .extensions
            .iter()
            .map(|e| leak(e.clone()))
            .collect();
        Box::leak(Box::new(Self {
            names,
            id,
            summary: leak(names.grammar.summary.clone()),
            extensions: Box::leak(extensions.into_boxed_slice()),
            schemas,
            emitter,
        }))
    }

    /// The grammar it reads by.
    #[must_use]
    pub fn grammar(&self) -> &'static Grammar {
        &self.names.grammar
    }

    /// `dialect`, if a grammar defines it.
    #[must_use]
    pub fn of(dialect: &'static dyn Dialect) -> Option<&'static Self> {
        dialect.as_any()?.downcast_ref::<Self>()
    }
}

/// The kinds of a grammar's own schema, and what its emitter writes.
fn own_kinds(names: &'static Names) -> (Vec<KindDecl>, Vec<Covered>) {
    // The kinds of the language's own, with their attributes: those of
    // the items that have no document template, and those document
    // templates make. One name may be both; an attribute both give
    // with different types may be either.
    let mut own: Vec<(&'static str, Vec<AttrDecl>)> = Vec::new();
    for (rule, kind) in names.kinds.iter().enumerate() {
        let Some(kind) = kind else { continue };
        let attributes = own_kind(&mut own, kind);
        for &(field, ty) in &names.grammar.rules[rule].attributes {
            declare(
                attributes,
                AttrDecl {
                    name: names.fields[usize::from(field)],
                    ty: match ty {
                        FieldType::Bool => AttrType::Bool,
                        FieldType::String => AttrType::String,
                        FieldType::StringList => AttrType::StringList,
                    },
                    required: ty != FieldType::String,
                },
            );
        }
    }
    for (kind, name) in names.grammar.doc_kinds.iter().zip(&names.doc_kinds) {
        if kind.prose.is_some() {
            continue;
        }
        let attributes = own_kind(&mut own, name);
        for (attribute, ty) in &kind.attributes {
            declare(
                attributes,
                AttrDecl {
                    name: names.doc_attributes[attribute],
                    ty: *ty,
                    required: false,
                },
            );
        }
        if kind.author {
            for attribute in AUTHOR {
                declare(attributes, *attribute);
            }
        }
    }
    let mut decls = Vec::new();
    let mut covered = Vec::new();
    for (kind, attributes) in own {
        decls.push(content_kind(kind, Box::leak(attributes.into_boxed_slice())));
        covered.push(Covered {
            kind,
            attributes: &["*"],
        });
    }
    for kind in [names.text, names.unparsed] {
        decls.push(content_kind(kind, &[]));
        covered.push(Covered {
            kind,
            attributes: &[],
        });
    }
    covered.push(Covered {
        kind: "literal",
        attributes: &[],
    });
    (decls, covered)
}

/// The attributes an author may give a kind of a language's own.
const AUTHOR: &[AttrDecl] = &[
    AttrDecl {
        name: "id",
        ty: AttrType::String,
        required: false,
    },
    AttrDecl {
        name: "class",
        ty: AttrType::StringList,
        required: false,
    },
    AttrDecl {
        name: "attr.*",
        ty: AttrType::String,
        required: false,
    },
];

/// The attributes of `kind` among the kinds of a language's own, made
/// empty the first time.
fn own_kind<'a>(
    own: &'a mut Vec<(&'static str, Vec<AttrDecl>)>,
    kind: &'static str,
) -> &'a mut Vec<AttrDecl> {
    let at = if let Some(at) = own.iter().position(|(k, _)| *k == kind) {
        at
    } else {
        own.push((kind, Vec::new()));
        own.len() - 1
    };
    &mut own[at].1
}

/// Declare `attribute` among `attributes`. Declared twice with different
/// types, it may be either, and need not be there.
fn declare(attributes: &mut Vec<AttrDecl>, attribute: AttrDecl) {
    match attributes.iter_mut().find(|a| a.name == attribute.name) {
        Some(known) if known.ty != attribute.ty => {
            known.ty = AttrType::Any;
            known.required = false;
        }
        Some(known) => known.required &= attribute.required,
        None => attributes.push(attribute),
    }
}

const fn content_kind(name: &'static str, attributes: &'static [AttrDecl]) -> KindDecl {
    KindDecl {
        name,
        attributes,
        literal: true,
        role: Role::Content,
        href: None,
    }
}

impl Dialect for GrammarDialect {
    fn id(&self) -> &'static str {
        self.id
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn summary(&self) -> &'static str {
        self.summary
    }

    fn extensions(&self) -> &'static [&'static str] {
        self.extensions
    }

    fn embed_names(&self) -> &'static [&'static str] {
        std::slice::from_ref(&self.names.language)
    }

    fn parse(&self, source: &str) -> Box<dyn Parsed> {
        Box::new(Document::new(self.names, source))
    }

    fn schemas(&self) -> &'static [&'static Schema] {
        self.schemas
    }

    fn emitter(&self) -> Option<&'static dyn Emitter> {
        Some(self.emitter)
    }
}

/// A node of a file's graph: an item, the text between items, or what a
/// document template made.
#[derive(Debug)]
struct Node {
    /// Its kind; `None` for text, a literal.
    kind: Option<&'static str>,
    attributes: Vec<(&'static str, HirValue)>,
    /// What the author wrote about it: an id, classes, pairs.
    id: Option<String>,
    classes: Vec<String>,
    pairs: Vec<(String, String)>,
    span: Range<usize>,
    /// The text it holds: a literal's, or a kind's that holds text.
    text: Option<String>,
    /// Whether the text is the source it was read from: a node of the
    /// language's own.
    own: bool,
    children: Vec<Node>,
}

impl Node {
    /// A node that holds the text it was read from, with no children.
    fn holding(
        kind: &'static str,
        attributes: Vec<(&'static str, HirValue)>,
        span: Range<usize>,
        text: String,
    ) -> Self {
        Self {
            kind: Some(kind),
            attributes,
            id: None,
            classes: Vec::new(),
            pairs: Vec::new(),
            span,
            text: Some(text),
            own: true,
            children: Vec::new(),
        }
    }

    /// The node of what a document template made.
    fn made(names: &Names, made: Made) -> Self {
        match made {
            Made::Text { text, span } => Self {
                kind: None,
                attributes: Vec::new(),
                id: None,
                classes: Vec::new(),
                pairs: Vec::new(),
                span,
                text: Some(text),
                own: false,
                children: Vec::new(),
            },
            Made::Node(node) => {
                let decl = &names.grammar.doc_kinds[usize::from(node.index)];
                let attributes = node
                    .attributes
                    .into_iter()
                    .filter_map(|(name, value)| {
                        let name = match decl.prose {
                            Some(prose) => prose
                                .attributes
                                .iter()
                                .find(|a| a.name == name)
                                .map(|a| a.name),
                            None => names.doc_attributes.get(&name).copied(),
                        };
                        name.map(|name| (name, value))
                    })
                    .collect();
                Self {
                    kind: Some(names.doc_kinds[usize::from(node.index)]),
                    attributes,
                    id: node.id,
                    classes: node.classes,
                    pairs: node.pairs,
                    span: node.span,
                    text: node.literal,
                    own: node.own,
                    children: node
                        .children
                        .into_iter()
                        .map(|child| Self::made(names, child))
                        .collect(),
                }
            }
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
        match self.kind {
            None => Form::Literal(self.text.as_deref().unwrap_or("")),
            Some(name) => Form::Node {
                name,
                attributes: self.attributes.clone(),
                literal: self.text.as_deref(),
            },
        }
    }

    fn author_attributes(&self) -> Option<AuthorAttributes<'_>> {
        (self.id.is_some() || !self.classes.is_empty() || !self.pairs.is_empty()).then_some(
            AuthorAttributes {
                id: self.id.as_deref(),
                classes: &self.classes,
                pairs: &self.pairs,
            },
        )
    }
}

/// A file of a grammar's language, read.
struct Document {
    nodes: Vec<Node>,
    diagnostics: Vec<Diagnostic>,
    source_len: usize,
    canonical: String,
}

impl Document {
    fn new(names: &'static Names, source: &str) -> Self {
        let reading = names.grammar.read(source);
        let prose = names.grammar.prose;
        let mut nodes = Vec::new();
        for item in reading.items {
            if let Some(made) = item.document {
                for made in made {
                    // Text between a document's blocks is no part of it.
                    if prose && matches!(&made, Made::Text { text, .. } if text.trim().is_empty()) {
                        continue;
                    }
                    nodes.push(Node::made(names, made));
                }
                continue;
            }
            // Blank lines and comments between a document's items are no
            // part of it.
            if prose && item.kind == ItemKind::Text {
                continue;
            }
            nodes.push({
                let kind = match &item.kind {
                    ItemKind::Rule(rule) => names
                        .grammar
                        .rules
                        .iter()
                        .position(|r| &r.name == rule)
                        .and_then(|r| names.kinds[r])
                        .unwrap_or(names.text),
                    ItemKind::Text => names.text,
                    ItemKind::Unparsed => names.unparsed,
                };
                let attributes = item
                    .attributes
                    .into_iter()
                    .filter_map(|(name, value)| {
                        names
                            .fields
                            .iter()
                            .find(|f| **f == name)
                            .map(|f| (*f, value))
                    })
                    .collect();
                let text = source[item.span.clone()].replace('\0', "\u{FFFD}");
                Node::holding(kind, attributes, item.span, text)
            });
        }
        let start = liminal_dialect::text_start(source);
        Self {
            nodes,
            diagnostics: reading.diagnostics,
            source_len: source.len(),
            canonical: liminal_dialect::marked(source[start..].to_owned()),
        }
    }
}

fn outline_value(value: &HirValue, out: &mut String) {
    match value {
        HirValue::String(s) => {
            let _ = write!(out, "{s:?}");
        }
        HirValue::Bool(b) => {
            let _ = write!(out, "{b}");
        }
        HirValue::Integer(i) => {
            let _ = write!(out, "{i}");
        }
        HirValue::List(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                outline_value(item, out);
            }
            out.push(']');
        }
        other => {
            let _ = write!(out, "{other:?}");
        }
    }
}

impl Parsed for Document {
    fn outline(&self) -> String {
        fn walk(node: &Node, depth: usize, out: &mut String) {
            let _ = write!(out, "{:indent$}", "", indent = 2 * depth);
            let Some(kind) = node.kind else {
                let text = node.text.as_deref().unwrap_or("");
                let _ = writeln!(out, "{text:?} {}..{}", node.span.start, node.span.end);
                return;
            };
            out.push_str(kind);
            if let Some(id) = &node.id {
                let _ = write!(out, " id={id:?}");
            }
            if !node.classes.is_empty() {
                let _ = write!(out, " class={:?}", node.classes);
            }
            for (name, value) in &node.attributes {
                let _ = write!(out, " {name}=");
                outline_value(value, out);
            }
            for (key, value) in &node.pairs {
                let _ = write!(out, " attr.{key}={value:?}");
            }
            let _ = write!(out, " {}..{}", node.span.start, node.span.end);
            // A node of the language's own holds the text it was read
            // from, which its line already places.
            match &node.text {
                Some(text) if !node.own => {
                    let _ = writeln!(out, " {text:?}");
                }
                _ => out.push('\n'),
            }
            for child in &node.children {
                walk(child, depth + 1, out);
            }
        }
        let mut out = String::new();
        let _ = writeln!(out, "document 0..{}", self.source_len);
        for node in &self.nodes {
            walk(node, 1, &mut out);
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

    fn canonical(&self) -> Option<String> {
        Some(self.canonical.clone())
    }
}

/// HTML for a grammar's graph: each item's code in a `<pre>`, with its
/// keywords, numbers, strings and comments marked, and the name an item
/// defines given an id on a page of its own, so other pages can link to it.
struct GrammarHtml {
    names: &'static Names,
}

impl std::fmt::Debug for GrammarHtml {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GrammarHtml")
            .field("language", &self.names.language)
            .finish()
    }
}

const DOCUMENT: &str = "document";

impl GrammarHtml {
    fn highlight(&self, text: &str, defines: Option<(&str, bool)>, out: &mut String) {
        let grammar = &self.names.grammar;
        let language = self.names.language;
        let (tokens, _) = lex(grammar, text, 0);
        let mut at = 0;
        let mut named = false;
        for token in tokens {
            escape_html(&text[at..token.start], out);
            let raw = &text[token.start..token.end];
            at = token.end;
            let class = if token.kind == UNKNOWN {
                None
            } else if let Some(literal) = grammar.literal(token.kind) {
                literal.keyword.then_some("keyword")
            } else {
                match grammar.kind_class(token.kind) {
                    Some(Class::Number) => Some("number"),
                    Some(Class::Comment) => Some("comment"),
                    Some(Class::Str) => Some("string"),
                    Some(Class::Name) if !named && defines.is_some_and(|(d, _)| d == raw) => {
                        named = true;
                        let _ = write!(out, "<span class=\"{language}-name\"");
                        if let Some((_, true)) = defines {
                            let _ = write!(out, " id=\"{language}-");
                            escape_html(raw, out);
                            out.push('"');
                        }
                        out.push('>');
                        escape_html(raw, out);
                        out.push_str("</span>");
                        continue;
                    }
                    _ => None,
                }
            };
            match class {
                Some(class) => {
                    let _ = write!(out, "<span class=\"{language}-{class}\">");
                    escape_html(raw, out);
                    out.push_str("</span>");
                }
                None => escape_html(raw, out),
            }
        }
        escape_html(&text[at..], out);
    }
}

impl HtmlBackend for GrammarHtml {
    /// Nothing here warns.
    fn may_warn(&self, _: NodeRef<'_>) -> bool {
        false
    }

    fn node(&self, node: NodeRef<'_>, page: &mut Page<'_>) {
        let text = node.own_literal().unwrap_or("");
        // A page of its own has the document as the parent of its nodes;
        // an embedded region's parent is the host's code block, whose page
        // may hold other regions with the same names.
        let own = node.parent().is_some_and(|p| p.is(DOCUMENT));
        let defines = node
            .str_attr("name")
            .map(|name| (name, own && self.names.defines(node)));
        let language = self.names.language;
        // A document's blank lines and comments show nothing, and in any
        // language the blank lines between items show nothing either.
        if node.is(self.names.text) && (self.names.grammar.prose || text.trim().is_empty()) {
            return;
        }
        let mut attributes = HtmlAttributes::of(node);
        attributes.classes.insert(0, Cow::Borrowed(language));
        page.out.push_str("<pre");
        attributes.write(&mut page.out);
        let _ = write!(page.out, "><code class=\"language-{language}\">");
        self.highlight(text, defines, &mut page.out);
        page.out.push_str("</code></pre>\n");
    }

    fn ids(&self, nodes: &[NodeRef<'_>], page: &Page<'_>) -> Vec<String> {
        let mut ids: Vec<String> = nodes
            .iter()
            .filter(|n| self.names.defines(**n) && n.parent().is_some_and(|p| p.is(DOCUMENT)))
            .filter_map(|n| n.str_attr("name"))
            .map(|name| format!("{}-{name}", self.names.language))
            .collect();
        // The ids an author gives: a record's, or a prose node's, at any
        // depth, as a prose page gives them.
        ids.extend(liminal_prose::PROSE.html.ids(nodes, page));
        ids
    }
}

/// Writes a graph in a grammar's language: its own nodes as the text they
/// hold, others as comments, if the language has comments of a line.
struct GrammarEmitter {
    names: &'static Names,
    coverage: &'static Coverage,
}

impl std::fmt::Debug for GrammarEmitter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GrammarEmitter")
            .field("language", &self.names.language)
            .finish_non_exhaustive()
    }
}

impl GrammarEmitter {
    /// Whether the language reads `text` as one comment: a comment token
    /// from its start, and after it at most tokens the rules never see.
    fn is_one_comment(&self, text: &str) -> bool {
        let grammar = &self.names.grammar;
        let (tokens, problems) = lex(grammar, text, 0);
        problems.is_empty()
            && matches!(tokens.as_slice(), [only] if only.start == 0
                && grammar.kind_class(only.kind) == Some(Class::Comment))
    }

    /// How a line of text is made a comment: a mark it starts with, such
    /// that the language's comment token reads the whole line.
    fn comment_mark(&self) -> Option<&'static str> {
        let grammar = &self.names.grammar;
        let comment = grammar.tokens.iter().find(|t| t.class == Class::Comment)?;
        ["--", "#", "//", ";", "%", "'"].into_iter().find(|mark| {
            let probe = format!("{mark} any words: (a, b) {{c}} \"d\" -- # //");
            comment
                .regex
                .search(&Input::new(&probe).anchored(Anchored::Yes))
                .is_some_and(|m| m.end() == probe.len())
        })
    }
}

impl Emitter for GrammarEmitter {
    fn coverage(&self) -> &'static Coverage {
        self.coverage
    }

    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>) {
        let mark = self.comment_mark();
        for node in out.content_children(document) {
            if self.names.is_own(node) {
                out.text.push_str(node.own_literal().unwrap_or(""));
                continue;
            }
            // Without comments, text of another graph has no place here;
            // the coverage check reports it lost.
            let Some(mark) = mark else { continue };
            let text = node.text();
            if !out.text.is_empty() && !out.text.ends_with('\n') {
                out.text.push('\n');
            }
            // Every line ending ends a comment, so each piece gets its own
            // mark, and is written only if the language reads it back as a
            // comment and nothing else: no text of another graph can end
            // one and become code. A line that would is left out, and the
            // coverage check reports it lost.
            for line in text.split(['\n', '\r']).filter(|line| !line.is_empty()) {
                let comment = format!("{mark} {line}");
                if self.is_one_comment(&comment) {
                    out.text.push_str(&comment);
                    out.text.push('\n');
                }
            }
        }
    }

    fn by_parts(&self) -> bool {
        true
    }
}

// ---- `grammar@1`: grammar files themselves ----

/// The kind of a grammar file's one node.
const GRAMMAR_FILE: &str = "grammar.file";

static GRAMMAR_SCHEMA: Schema = Schema {
    id: "grammar@1",
    kinds: &[KindDecl {
        name: GRAMMAR_FILE,
        attributes: &[AttrDecl {
            name: "language",
            ty: AttrType::String,
            required: false,
        }],
        literal: true,
        role: Role::Content,
        href: None,
    }],
    relations: &[],
    extensions: &[],
    html: &GRAMMAR_FILE_HTML,
};

static GRAMMAR_SCHEMAS: [&Schema; 1] = [&GRAMMAR_SCHEMA];

/// `grammar@1`: grammar files, which define languages. A file is one node
/// that holds its text; its problems are L0142 diagnostics.
#[derive(Debug, Clone, Copy)]
pub struct GrammarFile;

impl Dialect for GrammarFile {
    fn id(&self) -> &'static str {
        "grammar@1"
    }

    fn summary(&self) -> &'static str {
        "Grammar files, which define a language: its tokens, its rules, and the IR its constructs mean"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["grammar"]
    }

    fn embed_names(&self) -> &'static [&'static str] {
        &["grammar"]
    }

    fn parse(&self, source: &str) -> Box<dyn Parsed> {
        Box::new(FileDocument::new(source))
    }

    fn schemas(&self) -> &'static [&'static Schema] {
        &GRAMMAR_SCHEMAS
    }

    fn emitter(&self) -> Option<&'static dyn Emitter> {
        Some(&GRAMMAR_FILE_EMITTER)
    }
}

struct FileDocument {
    node: Node,
    diagnostics: Vec<Diagnostic>,
    canonical: String,
}

impl FileDocument {
    fn new(source: &str) -> Self {
        let start = liminal_dialect::text_start(source);
        // Checked, not kept: a grammar file being written is a new text at
        // every change, and only a grammar a project uses is kept.
        let diagnostics = match Grammar::load(source) {
            Ok(_) => Vec::new(),
            Err(problems) => problems
                .into_iter()
                .map(|p| Diagnostic::new(Code::Grammar, p.span, p.message))
                .collect(),
        };
        let language = source.lines().find_map(|line| {
            let rest = line.strip_prefix("language ")?;
            rest.split_whitespace().next().map(str::to_owned)
        });
        let attributes =
            language.map_or_else(Vec::new, |l| vec![("language", HirValue::String(l))]);
        Self {
            node: Node::holding(
                GRAMMAR_FILE,
                attributes,
                start..source.len(),
                source[start..].replace('\0', "\u{FFFD}"),
            ),
            diagnostics,
            canonical: liminal_dialect::marked(source[start..].to_owned()),
        }
    }
}

impl Parsed for FileDocument {
    fn outline(&self) -> String {
        format!(
            "document 0..{}\n  {} {}..{}\n",
            self.node.span.end, GRAMMAR_FILE, self.node.span.start, self.node.span.end
        )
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
        lower_tree(std::slice::from_ref(&self.node), basis, source_len, embed)
    }

    fn canonical(&self) -> Option<String> {
        Some(self.canonical.clone())
    }
}

#[derive(Debug)]
struct GrammarFileHtml;

static GRAMMAR_FILE_HTML: GrammarFileHtml = GrammarFileHtml;

impl HtmlBackend for GrammarFileHtml {
    /// Nothing here warns.
    fn may_warn(&self, _: NodeRef<'_>) -> bool {
        false
    }

    fn node(&self, node: NodeRef<'_>, page: &mut Page<'_>) {
        page.out
            .push_str("<pre class=\"grammar\"><code class=\"language-grammar\">");
        escape_html(node.own_literal().unwrap_or(""), &mut page.out);
        page.out.push_str("</code></pre>\n");
    }
}

#[derive(Debug)]
struct GrammarFileEmitter;

static GRAMMAR_FILE_EMITTER: GrammarFileEmitter = GrammarFileEmitter;

static GRAMMAR_FILE_COVERAGE: Coverage = Coverage {
    dialect: "grammar@1",
    kinds: &[
        Covered {
            kind: GRAMMAR_FILE,
            attributes: &["*"],
        },
        Covered {
            kind: "literal",
            attributes: &[],
        },
    ],
};

impl Emitter for GrammarFileEmitter {
    fn coverage(&self) -> &'static Coverage {
        &GRAMMAR_FILE_COVERAGE
    }

    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>) {
        for node in out.content_children(document) {
            if node.is(GRAMMAR_FILE) {
                out.text.push_str(node.own_literal().unwrap_or(""));
            } else {
                for line in node.text().split(['\n', '\r']).filter(|l| !l.is_empty()) {
                    out.text.push_str("# ");
                    out.text.push_str(line);
                    out.text.push('\n');
                }
            }
        }
    }

    fn by_parts(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text of another graph is written as comments only where the
    /// language reads the line back as one comment, so none becomes code.
    #[test]
    fn a_comment_is_written_only_if_it_reads_back_as_one() {
        let dialect = intern(
            "language hash 1\ntoken space /[ \\t]+/ skip\ntoken comment /#[^!\\r\\n]*/ comment\ntoken name /[a-z]+/ name\nitems item\nitem = name\n",
        )
        .expect("the grammar loads");
        let emitter = dialect.emitter;
        assert_eq!(emitter.comment_mark(), Some("#"));
        assert!(emitter.is_one_comment("# a b c"));
        assert!(!emitter.is_one_comment("# a ! b"), "`!` ends this comment");
        assert!(
            !emitter.is_one_comment("# a\0b"),
            "a NUL does not read back"
        );
    }
}
