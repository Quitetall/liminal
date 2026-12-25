//! Document templates: what a construct is in the document graph, written
//! after `->`. [`compile`] checks one against its rule and the kinds it may
//! make; [`Filler`] fills them in for the nodes of one file, into [`Made`]
//! nodes and text, which the grammar's dialect lowers to the graph.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use liminal_dialect::HirValue;
use liminal_dialect::limits::MAX_NESTING;
use liminal_dialect::schema::{AttrType, KindDecl, name_matches};
use liminal_hir::is_ident;
use liminal_ir::Sexpr;
use liminal_ir::sexpr::SexprKind;
use liminal_prose::kinds;

use crate::GrammarProblem;
use crate::compile::Grammar;
use crate::lex::Tok;
use crate::lower::{Cond, FieldRef, TplCompiler};
use crate::tree::{Item as TreeItem, Tree, Value};

/// Prose kinds a grammar does not make: raw HTML, front matter, and the
/// parts of footnotes, which are numbered and checked together.
const NOT_MADE: &[&str] = &[
    kinds::HTML_BLOCK,
    kinds::HTML_INLINE,
    kinds::FRONT_MATTER,
    kinds::FOOTNOTE_REFERENCE,
    kinds::FOOTNOTE_DEFINITION,
    kinds::FOOTNOTES,
];

/// How deep filling templates in may recurse: nodes inside nodes, and the
/// parts of their templates.
const MAX_FILL_DEPTH: usize = 4 * crate::MAX_LEVELS;

/// A kind a document template makes.
#[derive(Debug, Clone)]
pub(crate) struct DocKind {
    /// Its name in the graph: a prose kind's, or `LANGUAGE.NAME`.
    pub name: String,
    /// A prose kind's declaration; `None` for a kind of the language's own.
    pub prose: Option<&'static KindDecl>,
    /// The attributes templates give a kind of the language's own, but the
    /// author's, with their types.
    pub attributes: Vec<(String, AttrType)>,
    /// Whether templates give a kind of the language's own an id, classes
    /// or `attr.` pairs.
    pub author: bool,
}

/// Where a value written `:name VALUE` goes.
#[derive(Debug, Clone)]
pub(crate) enum Slot {
    /// One of the kind's own attributes, of this type.
    Own(String, AttrType),
    /// The author's id: the node's durable identity.
    Id,
    /// The author's classes.
    Class,
    /// An author's pair, `attr.NAME`.
    Pair(String),
}

/// A part of a document template, where it makes nodes and text.
#[derive(Debug, Clone)]
pub(crate) enum G {
    /// `(KIND :name VALUE … CHILD …)`.
    Node {
        kind: u16,
        attributes: Vec<(Slot, V)>,
        children: Vec<G>,
    },
    /// What a field read: a token's text, a node's document.
    Hole(FieldRef),
    /// `"text"`.
    Text(String),
    /// A value, as text: `(@join …)`, `(@lower …)`, `(@trim …)`,
    /// `(@words …)`, `(@use …)`, `$@text`.
    Value(V),
    /// `(@pair NAME VALUE)`: the pair `attr.NAME` of the node around it.
    Pair(V, V),
    /// `(@define NAME VALUE)`: what `(@use NAME)` gives later in the file.
    Define(V, V),
    If(Cond, Vec<G>, Vec<G>),
    Each(FieldRef, Vec<G>),
    At(FieldRef, Vec<G>),
}

/// A part of a document template that gives a value.
#[derive(Debug, Clone)]
pub(crate) enum V {
    /// The text a field read, or the value its one node's template gives.
    Hole(FieldRef),
    /// `$field...`: a list, the text or value of each thing it read.
    Each(FieldRef),
    Str(String),
    Int(i64),
    Bool(bool),
    List(Vec<V>),
    Join(Vec<V>),
    Lower(Box<V>),
    /// `(@trim V "chars")`: the text without these characters at its ends.
    Trim(Box<V>, String),
    /// `(@words V)`: the words of the text, one space between each.
    Words(Box<V>),
    /// What a name was defined as, with the message if it was not.
    Use(Box<V>, Option<String>),
    /// `$@text`: the construct's text.
    Text,
    /// `$@line`: the construct's line.
    Line,
    If(Cond, Option<Box<V>>, Option<Box<V>>),
}

/// What a value is, as far as a template says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ty {
    Text,
    List,
    Int,
    Bool,
}

fn ty_of(v: &V) -> Ty {
    match v {
        V::Hole(_)
        | V::Str(_)
        | V::Join(_)
        | V::Lower(_)
        | V::Trim(..)
        | V::Words(_)
        | V::Use(..)
        | V::Text => Ty::Text,
        V::Each(_) | V::List(_) => Ty::List,
        V::Int(_) | V::Line => Ty::Int,
        V::Bool(_) => Ty::Bool,
        V::If(_, a, b) => a.as_deref().or(b.as_deref()).map_or(Ty::Text, ty_of),
    }
}

fn type_name(ty: AttrType) -> &'static str {
    match ty {
        AttrType::Bool => "true or false",
        AttrType::Integer => "a whole number",
        AttrType::String => "text",
        AttrType::StringList => "a list",
        AttrType::Any => "any value",
    }
}

/// A document template, compiled.
#[derive(Debug, Clone)]
pub(crate) struct GraphTpl {
    pub parts: Vec<G>,
    /// What the template gives where its node is used as a value, if it
    /// gives one: a hole, text or a value form, alone.
    value: Option<V>,
    /// How deep its parts nest.
    pub depth: usize,
}

/// The value `parts` give where their node is used as one, if they give
/// one: a hole, text or a value form alone, or an `@if` whose branches
/// each are one or nothing.
fn as_value(parts: &[G]) -> Option<V> {
    match parts {
        [G::Hole(f)] => Some(V::Hole(*f)),
        [G::Text(t)] => Some(V::Str(t.clone())),
        [G::Value(v)] => Some(v.clone()),
        [G::If(cond, then, otherwise)] => {
            let branch = |parts: &[G]| match parts {
                [] => Some(None),
                parts => as_value(parts).map(|v| Some(Box::new(v))),
            };
            Some(V::If(cond.clone(), branch(then)?, branch(otherwise)?))
        }
        _ => None,
    }
}

/// How deep `parts` nest, with the values in them: what filling them in
/// recurses through.
fn depth_of(parts: &[G]) -> usize {
    parts
        .iter()
        .map(|p| match p {
            G::Node {
                attributes,
                children,
                ..
            } => {
                let values = attributes.iter().map(|(_, v)| value_depth(v)).max();
                1 + depth_of(children).max(values.unwrap_or(0))
            }
            G::Each(_, children) | G::At(_, children) => 1 + depth_of(children),
            G::If(_, a, b) => 1 + depth_of(a).max(depth_of(b)),
            G::Value(v) => 1 + value_depth(v),
            G::Pair(a, b) | G::Define(a, b) => 1 + value_depth(a).max(value_depth(b)),
            G::Hole(_) | G::Text(_) => 1,
        })
        .max()
        .unwrap_or(0)
}

/// How deep a value nests.
fn value_depth(v: &V) -> usize {
    match v {
        V::List(items) | V::Join(items) => 1 + items.iter().map(value_depth).max().unwrap_or(0),
        V::Lower(inner) | V::Trim(inner, _) | V::Words(inner) | V::Use(inner, _) => {
            1 + value_depth(inner)
        }
        V::If(_, a, b) => {
            let a = a.as_deref().map_or(0, value_depth);
            let b = b.as_deref().map_or(0, value_depth);
            1 + a.max(b)
        }
        V::Hole(_) | V::Each(_) | V::Str(_) | V::Int(_) | V::Bool(_) | V::Text | V::Line => 1,
    }
}

/// Compile `sexpr`, a document template of a rule whose fields are
/// `allowed`. Kinds it makes are added to `kinds`; `prose` says whether the
/// grammar makes prose kinds.
#[allow(clippy::too_many_arguments)] // What a template is checked against.
pub(crate) fn compile(
    sexpr: &Sexpr,
    allowed: &HashSet<String>,
    fields: &mut Vec<String>,
    rules: &[String],
    language: &str,
    prose: bool,
    kinds: &mut Vec<DocKind>,
) -> Result<GraphTpl, Vec<GrammarProblem>> {
    let mut c = GraphCompiler {
        t: TplCompiler {
            allowed,
            fields,
            rules,
            problems: Vec::new(),
            each: 0,
        },
        language,
        prose,
        kinds,
    };
    let parts = c.children(std::slice::from_ref(sexpr));
    if !c.t.problems.is_empty() {
        return Err(c.t.problems);
    }
    let value = as_value(&parts);
    let depth = depth_of(&parts).max(value.as_ref().map_or(0, value_depth));
    Ok(GraphTpl {
        parts,
        value,
        depth,
    })
}

struct GraphCompiler<'a, 'b> {
    t: TplCompiler<'a>,
    language: &'b str,
    prose: bool,
    kinds: &'b mut Vec<DocKind>,
}

impl GraphCompiler<'_, '_> {
    fn problem(&mut self, span: &Range<usize>, message: impl Into<String>) {
        self.t
            .problems
            .push(GrammarProblem::new(span.clone(), message));
    }

    fn children(&mut self, items: &[Sexpr]) -> Vec<G> {
        items.iter().filter_map(|s| self.child(s)).collect()
    }

    fn child(&mut self, s: &Sexpr) -> Option<G> {
        match &s.kind {
            SexprKind::Atom(text) => match text.as_str() {
                "$@text" => Some(G::Value(V::Text)),
                "$@line" => Some(G::Value(V::Line)),
                "$@fresh" => {
                    self.problem(
                        &s.span,
                        "`$@fresh` names code: a document has no use for it",
                    );
                    None
                }
                t if t.starts_with('$') => self.t.field(s).map(G::Hole),
                t => {
                    self.problem(
                        &s.span,
                        format!("text in a document template is written in quotes: `\"{t}\"`"),
                    );
                    None
                }
            },
            SexprKind::Str(bytes) => Some(G::Text(String::from_utf8_lossy(bytes).into_owned())),
            SexprKind::Name(_) => {
                self.problem(&s.span, "`|…|` names code: write text in quotes");
                None
            }
            SexprKind::List(items) => self.form(s, items),
        }
    }

    fn form(&mut self, s: &Sexpr, items: &[Sexpr]) -> Option<G> {
        match s.head() {
            Some(h @ ("@if" | "@unless")) => {
                if !(3..=4).contains(&items.len()) {
                    self.problem(&s.span, format!("`{h}` is `({h} TEST THEN [ELSE])`"));
                    return None;
                }
                let cond = self.t.cond(&items[1])?;
                let then = self.children(&items[2..3]);
                let otherwise = self.children(&items[3..]);
                Some(if h == "@if" {
                    G::If(cond, then, otherwise)
                } else {
                    G::If(cond, otherwise, then)
                })
            }
            Some(h @ ("@each" | "@at")) => {
                if items.len() < 3 {
                    self.problem(&s.span, format!("`{h}` is `({h} $field TEMPLATE…)`"));
                    return None;
                }
                let f = self.t.field(&items[1])?;
                if h == "@each" {
                    self.t.each += 1;
                }
                let body = self.children(&items[2..]);
                if h == "@each" {
                    self.t.each -= 1;
                    Some(G::Each(f, body))
                } else {
                    Some(G::At(f, body))
                }
            }
            Some(h @ ("@pair" | "@define")) => {
                if items.len() != 3 {
                    self.problem(&s.span, format!("`{h}` is `({h} NAME VALUE)`"));
                    return None;
                }
                let name = self.value(&items[1])?;
                let value = self.value(&items[2])?;
                for (part, what) in [(&name, "name"), (&value, "value")] {
                    if ty_of(part) != Ty::Text {
                        self.problem(&s.span, format!("the {what} of `{h}` is text"));
                        return None;
                    }
                }
                Some(if h == "@pair" {
                    G::Pair(name, value)
                } else {
                    G::Define(name, value)
                })
            }
            Some("@join" | "@lower" | "@trim" | "@words" | "@use") => self.value(s).map(G::Value),
            Some(h) if h.starts_with('@') => {
                self.problem(
                    &s.span,
                    format!(
                        "`{h}` is not a form of a document template: use `@if`, `@unless`, `@each`, `@at`, `@pair`, `@define`, `@join`, `@lower`, `@trim`, `@words` or `@use`"
                    ),
                );
                None
            }
            Some(h) if !h.starts_with(['$', ':']) => self.node(s, items),
            _ => {
                self.problem(
                    &s.span,
                    "a node starts with its kind, such as `(paragraph …)`",
                );
                None
            }
        }
    }

    fn node(&mut self, s: &Sexpr, items: &[Sexpr]) -> Option<G> {
        let head = items[0].as_atom().unwrap_or_default();
        let kind = self.kind(head, &items[0].span)?;
        let mut attributes = Vec::new();
        let mut children = Vec::new();
        let mut written: HashSet<String> = HashSet::new();
        let mut i = 1;
        while i < items.len() {
            let item = &items[i];
            let Some(name) = item.as_atom().and_then(|a| a.strip_prefix(':')) else {
                if let Some(g) = self.child(item) {
                    children.push(g);
                }
                i += 1;
                continue;
            };
            let Some(value) = items.get(i + 1) else {
                self.problem(&item.span, format!("`:{name}` is followed by its value"));
                break;
            };
            i += 2;
            if !written.insert(name.to_owned()) {
                self.problem(&item.span, format!("`:{name}` is written twice"));
                continue;
            }
            let Some(value) = self.value(value) else {
                continue;
            };
            if let Some(slot) = self.slot(kind, name, &value, &item.span) {
                attributes.push((slot, value));
            }
        }
        if let Some(decl) = self.kinds[usize::from(kind)].prose {
            for attribute in decl.attributes.iter().filter(|a| a.required) {
                if !written.contains(attribute.name) {
                    self.problem(
                        &s.span,
                        format!("a `{}` is given `:{}`", decl.name, attribute.name),
                    );
                }
            }
            if decl.literal
                && children
                    .iter()
                    .any(|c| matches!(c, G::Node { .. } | G::Pair(..)))
            {
                self.problem(&s.span, format!("a `{}` holds text only", decl.name));
            }
        }
        Some(G::Node {
            kind,
            attributes,
            children,
        })
    }

    /// The kind `head` names: a prose kind, if the grammar makes them, or
    /// one of the language's own.
    fn kind(&mut self, head: &str, span: &Range<usize>) -> Option<u16> {
        let prose_kind = liminal_prose::PROSE.kind(head);
        let (name, prose) = match prose_kind {
            Some(decl) if self.prose => {
                if NOT_MADE.contains(&head) {
                    self.problem(
                        span,
                        format!("a grammar does not make `{head}`: raw HTML, front matter and footnotes come only from the dialects that read them"),
                    );
                    return None;
                }
                (head.to_owned(), Some(decl))
            }
            Some(_) => {
                self.problem(
                    span,
                    format!("`{head}` is a kind of the prose schema: say `schema prose` to make it, or name a kind of the language's own"),
                );
                return None;
            }
            None => {
                let valid = head.starts_with(|c: char| c.is_ascii_alphabetic())
                    && head
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
                if !valid || matches!(head, "text" | "unparsed") {
                    self.problem(
                        span,
                        format!(
                            "`{head}` cannot name a kind: use letters, digits, `_` and `-`, and not `text` or `unparsed`"
                        ),
                    );
                    return None;
                }
                (format!("{}.{head}", self.language), None)
            }
        };
        let index = if let Some(index) = self.kinds.iter().position(|k| k.name == name) {
            index
        } else {
            self.kinds.push(DocKind {
                name,
                prose,
                attributes: Vec::new(),
                author: false,
            });
            self.kinds.len() - 1
        };
        u16::try_from(index).ok()
    }

    /// Where `:name VALUE` goes on a node of `kind`, checked.
    fn slot(&mut self, kind: u16, name: &str, value: &V, span: &Range<usize>) -> Option<Slot> {
        let ty = ty_of(value);
        if !is_ident(name) || name.starts_with("liminal.") || name.contains(':') {
            self.problem(span, format!("`:{name}` cannot name an attribute"));
            return None;
        }
        let slot = match name {
            "id" => Slot::Id,
            "class" => Slot::Class,
            _ => match name.strip_prefix("attr.") {
                Some(key) => Slot::Pair(key.to_owned()),
                None => Slot::Own(name.to_owned(), AttrType::Any),
            },
        };
        let author_type = match slot {
            Slot::Id | Slot::Pair(_) => Some(AttrType::String),
            Slot::Class => Some(AttrType::StringList),
            Slot::Own(..) => None,
        };
        let kind = &mut self.kinds[usize::from(kind)];
        let declared = match (kind.prose, author_type) {
            (Some(decl), _) => {
                let Some(attribute) = decl.attributes.iter().find(|a| name_matches(a.name, name))
                else {
                    let name_of = decl.name;
                    self.problem(span, format!("a `{name_of}` has no attribute `{name}`"));
                    return None;
                };
                attribute.ty
            }
            (None, Some(ty)) => {
                kind.author = true;
                ty
            }
            (None, None) => {
                let inferred = match ty {
                    Ty::Text => AttrType::String,
                    Ty::List => AttrType::StringList,
                    Ty::Int => AttrType::Integer,
                    Ty::Bool => AttrType::Bool,
                };
                if let Some((_, known)) = kind.attributes.iter().find(|(n, _)| n == name) {
                    if *known != inferred {
                        let known = type_name(*known);
                        self.problem(
                            span,
                            format!(
                                "`:{name}` is {} here and {known} in another template",
                                type_name(inferred)
                            ),
                        );
                        return None;
                    }
                } else {
                    kind.attributes.push((name.to_owned(), inferred));
                }
                inferred
            }
        };
        let fits = match declared {
            AttrType::Any => true,
            AttrType::String => matches!(ty, Ty::Text | Ty::Int),
            AttrType::StringList => matches!(ty, Ty::Text | Ty::List),
            AttrType::Integer => match value {
                V::Str(text) => text.parse::<i64>().is_ok(),
                _ => matches!(ty, Ty::Int | Ty::Text),
            },
            AttrType::Bool => match value {
                V::Str(text) => matches!(text.as_str(), "true" | "false"),
                _ => matches!(ty, Ty::Bool | Ty::Text),
            },
        };
        if !fits {
            self.problem(span, format!("`:{name}` is {}", type_name(declared)));
            return None;
        }
        Some(match slot {
            Slot::Own(name, _) => Slot::Own(name, declared),
            other => other,
        })
    }

    fn value(&mut self, s: &Sexpr) -> Option<V> {
        match &s.kind {
            SexprKind::Atom(text) => Some(match text.as_str() {
                "$@text" => V::Text,
                "$@line" => V::Line,
                "true" => V::Bool(true),
                "false" => V::Bool(false),
                t if t.starts_with('$') => {
                    let f = self.t.field(s)?;
                    if t.ends_with("...") {
                        V::Each(f)
                    } else {
                        V::Hole(f)
                    }
                }
                t => t
                    .parse::<i64>()
                    .map_or_else(|_| V::Str(t.to_owned()), V::Int),
            }),
            SexprKind::Str(bytes) => Some(V::Str(String::from_utf8_lossy(bytes).into_owned())),
            SexprKind::Name(_) => {
                self.problem(&s.span, "`|…|` names code: write text in quotes");
                None
            }
            SexprKind::List(items) => match s.head() {
                Some("@join") => Some(V::Join(
                    items[1..].iter().filter_map(|i| self.value(i)).collect(),
                )),
                Some("@lower") if items.len() == 2 => {
                    Some(V::Lower(Box::new(self.value(&items[1])?)))
                }
                Some("@words") if items.len() == 2 => {
                    Some(V::Words(Box::new(self.value(&items[1])?)))
                }
                Some("@trim") => {
                    let chars = match items.get(2).map(|c| &c.kind) {
                        Some(SexprKind::Str(bytes)) if items.len() == 3 && !bytes.is_empty() => {
                            String::from_utf8_lossy(bytes).into_owned()
                        }
                        _ => {
                            self.problem(
                                &s.span,
                                "`@trim` is `(@trim VALUE \"characters\")`: the value without those characters at its ends",
                            );
                            return None;
                        }
                    };
                    Some(V::Trim(Box::new(self.value(&items[1])?), chars))
                }
                Some("@use") if (2..=3).contains(&items.len()) => {
                    let name = self.value(&items[1])?;
                    let message = match items.get(2).map(|m| &m.kind) {
                        None => None,
                        Some(SexprKind::Str(bytes)) => {
                            Some(String::from_utf8_lossy(bytes).into_owned())
                        }
                        Some(_) => {
                            self.problem(
                                &items[2].span,
                                "`@use` is `(@use NAME [\"message\"])`; the message may say `{text}`",
                            );
                            return None;
                        }
                    };
                    Some(V::Use(Box::new(name), message))
                }
                Some(h @ ("@if" | "@unless")) if (3..=4).contains(&items.len()) => {
                    let cond = self.t.cond(&items[1])?;
                    let then = Some(Box::new(self.value(&items[2])?));
                    let otherwise = match items.get(3) {
                        Some(item) => Some(Box::new(self.value(item)?)),
                        None => None,
                    };
                    Some(if h == "@if" {
                        V::If(cond, then, otherwise)
                    } else {
                        V::If(cond, otherwise, then)
                    })
                }
                Some(h) if h.starts_with('@') => {
                    self.problem(
                        &s.span,
                        format!("`{h}` gives no value here: use `@join`, `@lower`, `@trim`, `@words`, `@use`, `@if` or `@unless`"),
                    );
                    None
                }
                _ => Some(V::List(
                    items.iter().filter_map(|i| self.value(i)).collect(),
                )),
            },
        }
    }
}

/// What a document template made: a node of the document, or text.
#[derive(Debug, Clone, PartialEq)]
pub enum Made {
    /// A node.
    Node(MadeNode),
    /// Text, a literal of the graph.
    Text {
        /// The text.
        text: String,
        /// Where it was read.
        span: Range<usize>,
    },
}

/// A node a document template made.
#[derive(Debug, Clone, PartialEq)]
pub struct MadeNode {
    /// Its kind: a prose kind's name, or `LANGUAGE.NAME`.
    pub kind: String,
    /// The kind's place among the grammar's document kinds.
    pub(crate) index: u16,
    /// Whether the kind is the language's own. Such a node holds the text
    /// it was read from as its literal, and no children.
    pub own: bool,
    /// Its attributes, but the author's.
    pub attributes: Vec<(String, HirValue)>,
    /// The author's id: the node's durable identity.
    pub id: Option<String>,
    /// The author's classes.
    pub classes: Vec<String>,
    /// The author's pairs, `attr.KEY`, by key.
    pub pairs: Vec<(String, String)>,
    /// The text a kind that holds text carries: a code block's code, or
    /// what a node of the language's own was read from.
    pub literal: Option<String>,
    /// Where it was read.
    pub span: Range<usize>,
    /// Its children.
    pub children: Vec<Made>,
}

/// A value while templates are filled in.
#[derive(Debug, Clone)]
enum Val {
    Text(String),
    List(Vec<String>),
    Int(i64),
    Bool(bool),
}

impl Val {
    fn into_text(self) -> String {
        match self {
            Self::Text(text) => text,
            Self::List(items) => items.concat(),
            Self::Int(n) => n.to_string(),
            Self::Bool(b) => b.to_string(),
        }
    }
}

/// What filling a template in gives the node around it.
enum Piece {
    Made(Made),
    /// An author's pair, from `@pair`: key, value, and where.
    Pair(String, String, Range<usize>),
}

/// Push `made` onto `out`, joining text to text before it.
fn push_made(out: &mut Vec<Made>, made: Made) {
    if let Made::Text { text, span } = &made
        && let Some(Made::Text {
            text: before,
            span: before_span,
        }) = out.last_mut()
    {
        before.push_str(text);
        before_span.start = before_span.start.min(span.start);
        before_span.end = before_span.end.max(span.end);
        return;
    }
    out.push(made);
}

/// Fills document templates in for the nodes of one file.
pub(crate) struct Filler<'a> {
    pub grammar: &'a Grammar,
    pub tree: &'a Tree,
    pub tokens: &'a [Tok],
    pub source: &'a str,
    pub line_of: &'a dyn Fn(usize) -> u64,
    /// What `@use` finds: the grammar's `define`s, then the file's.
    pub defines: HashMap<String, String>,
    /// What is wrong, where.
    pub problems: Vec<(Range<usize>, String)>,
    /// Names `@use` found no definition of, where, and the message.
    pub undefined: Vec<(Range<usize>, String)>,
    /// How many more steps filling in may take: templates that use a value
    /// twice, inside each other, would otherwise make a document
    /// exponential in the file.
    pub budget: usize,
    /// How deep filling in has recursed.
    pub depth: usize,
    /// How many made nodes the one being made is inside.
    pub nesting: usize,
    /// Whether filling in stopped, at a limit.
    pub stopped: bool,
    /// Whether the nesting limit was said.
    pub deep_said: bool,
}

impl<'a> Filler<'a> {
    fn problem(&mut self, span: &Range<usize>, message: impl Into<String>) {
        self.problems.push((span.clone(), message.into()));
    }

    fn spend(&mut self, span: &Range<usize>, cost: usize) -> bool {
        if self.stopped {
            return false;
        }
        if self.budget < cost {
            self.stop(
                span,
                "the grammar's document templates make more for this file than is kept",
            );
            return false;
        }
        self.budget -= cost;
        true
    }

    fn deeper(&mut self, span: &Range<usize>) -> bool {
        if self.stopped {
            return false;
        }
        if self.depth >= MAX_FILL_DEPTH {
            self.stop(span, "the grammar's document templates nest too deep here");
            return false;
        }
        self.depth += 1;
        true
    }

    fn stop(&mut self, span: &Range<usize>, message: &str) {
        self.stopped = true;
        self.problem(span, message);
    }

    fn text(&self, span: Range<usize>) -> String {
        self.source[span].replace('\0', "\u{FFFD}")
    }

    fn values(&self, node: u32, field: FieldRef, it: Option<Value>) -> Vec<Value> {
        match field {
            FieldRef::It => it.into_iter().collect(),
            FieldRef::Named(f) => self.tree.nodes[node as usize]
                .values
                .iter()
                .filter(|v| v.field == Some(f))
                .copied()
                .collect(),
        }
    }

    fn test(&self, cond: &Cond, node: u32, it: Option<Value>) -> bool {
        match cond {
            Cond::Has(f) => !self.values(node, *f, it).is_empty(),
            Cond::Eq(f, text) => self.values(node, *f, it).first().is_some_and(|v| {
                &self.source[self.tree.span_of(v.item, self.tokens)] == text.as_str()
            }),
            Cond::LastIs(f, rule) => self.values(node, *f, it).last().is_some_and(
                |v| matches!(v.item, TreeItem::Node(n) if self.tree.nodes[n as usize].rule == *rule),
            ),
            Cond::Not(inner) => !self.test(inner, node, it),
        }
    }

    /// The document of one item, whose node is `node`.
    pub(crate) fn item(&mut self, node: u32) -> Vec<Made> {
        let mut out = Vec::new();
        for piece in self.node(node) {
            match piece {
                Piece::Made(made) => push_made(&mut out, made),
                Piece::Pair(key, _, span) => self.problem(
                    &span,
                    format!("`(@pair {key} …)` gives an attribute, and no node here holds it"),
                ),
            }
        }
        out
    }

    /// What a node makes: its document template filled in, or, without
    /// one, what it read, in order.
    fn node(&mut self, n: u32) -> Vec<Piece> {
        let tree: &'a Tree = self.tree;
        let grammar: &'a Grammar = self.grammar;
        let node = &tree.nodes[n as usize];
        let span = node.span.clone();
        let mut out = Vec::new();
        if !self.spend(&span, 1) || !self.deeper(&span) {
            return out;
        }
        match node
            .template
            .and_then(|t| grammar.graphs[usize::from(t)].as_ref())
        {
            Some(tpl) => self.parts(&tpl.parts, n, None, &span, &mut out),
            None => {
                for v in &node.values {
                    self.value_pieces(*v, &mut out);
                }
            }
        }
        self.depth -= 1;
        out
    }

    fn value_pieces(&mut self, v: Value, out: &mut Vec<Piece>) {
        match v.item {
            TreeItem::Node(n) => out.extend(self.node(n)),
            TreeItem::Token(t) => {
                let tok = self.tokens[t as usize];
                let span = tok.start..tok.end;
                if self.spend(&span, 1 + span.len()) {
                    let text = self.text(span.clone());
                    out.push(Piece::Made(Made::Text { text, span }));
                }
            }
        }
    }

    fn parts(
        &mut self,
        parts: &[G],
        node: u32,
        it: Option<Value>,
        span: &Range<usize>,
        out: &mut Vec<Piece>,
    ) {
        if !self.deeper(span) {
            return;
        }
        for part in parts {
            let cost = 1 + match part {
                G::Text(text) => text.len(),
                G::Hole(_) | G::If(..) | G::Each(..) | G::At(..) => {
                    self.tree.nodes[node as usize].values.len()
                }
                _ => 0,
            };
            if !self.spend(span, cost) {
                break;
            }
            match part {
                G::Node {
                    kind,
                    attributes,
                    children,
                } => out.extend(self.make(*kind, attributes, children, node, it, span)),
                G::Hole(f) => {
                    for v in self.values(node, *f, it) {
                        self.value_pieces(v, out);
                    }
                }
                G::Text(text) => out.push(Piece::Made(Made::Text {
                    text: text.clone(),
                    span: span.clone(),
                })),
                G::Value(v) => {
                    if let Some(value) = self.compute(v, node, it, span) {
                        let text = value.into_text();
                        if !text.is_empty() {
                            out.push(Piece::Made(Made::Text {
                                text,
                                span: span.clone(),
                            }));
                        }
                    }
                }
                G::Pair(key, value) => {
                    let (Some(key), Some(value)) = (
                        self.compute(key, node, it, span),
                        self.compute(value, node, it, span),
                    ) else {
                        continue;
                    };
                    let key = key.into_text();
                    if is_ident(&format!("attr.{key}")) && !key.contains(':') {
                        out.push(Piece::Pair(key, value.into_text(), span.clone()));
                    } else {
                        self.problem(span, format!("`{key}` cannot name an attribute"));
                    }
                }
                G::Define(name, value) => {
                    if let (Some(name), Some(value)) = (
                        self.compute(name, node, it, span),
                        self.compute(value, node, it, span),
                    ) {
                        let (name, value) = (name.into_text(), value.into_text());
                        if self.spend(span, name.len() + value.len()) {
                            self.defines.insert(name, value);
                        }
                    }
                }
                G::If(cond, then, otherwise) => {
                    let branch = if self.test(cond, node, it) {
                        then
                    } else {
                        otherwise
                    };
                    self.parts(branch, node, it, span, out);
                }
                G::Each(f, body) => {
                    for v in self.values(node, *f, it) {
                        self.parts(body, node, Some(v), span, out);
                    }
                }
                G::At(f, body) => {
                    let at = self
                        .values(node, *f, it)
                        .first()
                        .map_or_else(|| span.clone(), |v| self.tree.span_of(v.item, self.tokens));
                    self.parts(body, node, it, &at, out);
                }
            }
        }
        self.depth -= 1;
    }

    /// A node of `kind`, or, deeper than nodes nest, what is in it.
    #[allow(clippy::too_many_arguments)] // A node, and where it is made.
    fn make(
        &mut self,
        kind: u16,
        attributes: &[(Slot, V)],
        children: &[G],
        node: u32,
        it: Option<Value>,
        span: &Range<usize>,
    ) -> Vec<Piece> {
        let grammar: &'a Grammar = self.grammar;
        let decl = &grammar.doc_kinds[usize::from(kind)];
        let mut inner = Vec::new();
        if self.nesting >= MAX_NESTING {
            if !self.deep_said {
                self.deep_said = true;
                self.problem(
                    span,
                    "the document the grammar makes here nests deeper than 128 levels; what is deeper is kept, but not as nodes",
                );
            }
            self.parts(children, node, it, span, &mut inner);
            return inner;
        }
        self.nesting += 1;
        self.parts(children, node, it, span, &mut inner);
        self.nesting -= 1;
        let own = decl.prose.is_none();
        let mut made = MadeNode {
            kind: decl.name.clone(),
            index: kind,
            own,
            attributes: Vec::new(),
            id: None,
            classes: Vec::new(),
            pairs: Vec::new(),
            literal: None,
            span: span.clone(),
            children: Vec::new(),
        };
        let short = decl.name.rsplit('.').next().unwrap_or(&decl.name);
        for (slot, v) in attributes {
            match self.compute(v, node, it, span) {
                Some(value) => self.set(&mut made, short, slot, value, span),
                None => {
                    if let (Some(prose), Slot::Own(name, ty)) = (decl.prose, slot)
                        && prose
                            .attributes
                            .iter()
                            .any(|a| a.required && a.name == name)
                    {
                        self.problem(
                            span,
                            format!(
                                "this `{short}` reads no `{name}`; it is given {}",
                                type_name(*ty)
                            ),
                        );
                        made.attributes.push((name.clone(), zero(*ty)));
                    }
                }
            }
        }
        self.take(&mut made, decl, inner, span);
        made.pairs.sort();
        vec![Piece::Made(Made::Node(made))]
    }

    /// Give `made`, a node of `decl`, what was made inside it: its pairs,
    /// and its children or the text it holds.
    fn take(
        &mut self,
        made: &mut MadeNode,
        decl: &DocKind,
        inner: Vec<Piece>,
        span: &Range<usize>,
    ) {
        let own = made.own;
        let short = decl.name.rsplit('.').next().unwrap_or(&decl.name);
        let pairs_allowed = decl.prose.is_none_or(|prose| {
            prose
                .attributes
                .iter()
                .any(|a| name_matches(a.name, "attr.x"))
        });
        let holds_text = decl.prose.is_some_and(|prose| prose.literal);
        let mut text = String::new();
        let mut left_out = false;
        for piece in inner {
            match piece {
                Piece::Pair(key, value, at) => {
                    if !pairs_allowed {
                        self.problem(
                            &at,
                            format!(
                                "a `{short}` has no pairs of the author's, such as `attr.{key}`"
                            ),
                        );
                    } else if made.pairs.iter().any(|(k, _)| *k == key) {
                        self.problem(&at, format!("`{key}` is given twice; the first is kept"));
                    } else {
                        made.pairs.push((key, value));
                    }
                }
                Piece::Made(Made::Text { text: t, .. }) if own && t.trim().is_empty() => {}
                Piece::Made(_) if own => left_out = true,
                Piece::Made(Made::Text { text: t, .. }) if holds_text => text.push_str(&t),
                Piece::Made(Made::Node(_)) if holds_text => left_out = true,
                Piece::Made(child) => push_made(&mut made.children, child),
            }
        }
        if left_out {
            self.problem(
                span,
                if own {
                    format!("a `{short}` holds the text it was read from; what is made inside it is left out")
                } else {
                    format!("a `{short}` holds text only; the nodes made inside it are left out")
                },
            );
        }
        if own {
            made.literal = Some(self.text(span.clone()));
        } else if holds_text {
            made.literal = Some(text);
        }
    }

    /// Give `made` `value` at `slot`, as the slot's type.
    fn set(
        &mut self,
        made: &mut MadeNode,
        kind: &str,
        slot: &Slot,
        value: Val,
        span: &Range<usize>,
    ) {
        match slot {
            Slot::Id => {
                let id = value.into_text();
                if !id.is_empty() {
                    made.id = Some(id);
                }
            }
            Slot::Class => {
                let classes = match value {
                    Val::List(items) => items,
                    other => other
                        .into_text()
                        .split_whitespace()
                        .map(str::to_owned)
                        .collect(),
                };
                for class in classes {
                    if !class.is_empty() && !made.classes.contains(&class) {
                        made.classes.push(class);
                    }
                }
            }
            Slot::Pair(key) => made.pairs.push((key.clone(), value.into_text())),
            Slot::Own(name, ty) => {
                let converted = match (ty, value) {
                    (AttrType::Integer | AttrType::Any, Val::Int(n)) => Some(HirValue::Integer(n)),
                    (AttrType::Integer, Val::Text(text)) => {
                        text.trim().parse::<i64>().ok().map(HirValue::Integer)
                    }
                    (AttrType::Bool | AttrType::Any, Val::Bool(b)) => Some(HirValue::Bool(b)),
                    (AttrType::Bool, Val::Text(text)) => match text.trim() {
                        "true" => Some(HirValue::Bool(true)),
                        "false" => Some(HirValue::Bool(false)),
                        _ => None,
                    },
                    (AttrType::StringList | AttrType::Any, Val::List(items)) => Some(
                        HirValue::List(items.into_iter().map(HirValue::String).collect()),
                    ),
                    (AttrType::StringList, other) => {
                        Some(HirValue::List(vec![HirValue::String(other.into_text())]))
                    }
                    (AttrType::String | AttrType::Any, other) => {
                        Some(HirValue::String(other.into_text()))
                    }
                    (AttrType::Integer | AttrType::Bool, _) => None,
                };
                if let Some(value) = converted {
                    made.attributes.push((name.clone(), value));
                } else {
                    self.problem(
                        span,
                        format!(
                            "this `{kind}`'s `{name}` is {}, and what it read is not",
                            type_name(*ty)
                        ),
                    );
                    let required = made_required(self.grammar, made, name);
                    if required {
                        made.attributes.push((name.clone(), zero(*ty)));
                    }
                }
            }
        }
    }

    /// The value `v` gives, each step and byte of it charged to the budget.
    fn compute(&mut self, v: &V, node: u32, it: Option<Value>, span: &Range<usize>) -> Option<Val> {
        if !self.spend(span, 1) || !self.deeper(span) {
            return None;
        }
        let value = self.computed(v, node, it, span);
        self.depth -= 1;
        value
    }

    /// The cost of looking among what `node` read for a field's values.
    fn scan(&self, node: u32) -> usize {
        self.tree.nodes[node as usize].values.len()
    }

    /// The text `inner` computes, made `shape` of it, at a cost of `per`
    /// for each of its bytes.
    fn shaped(
        &mut self,
        inner: &V,
        node: u32,
        it: Option<Value>,
        span: &Range<usize>,
        per: usize,
        shape: impl FnOnce(&str) -> String,
    ) -> Option<Val> {
        let text = self.compute(inner, node, it, span)?.into_text();
        if !self.spend(span, text.len().saturating_mul(per)) {
            return None;
        }
        Some(Val::Text(shape(&text)))
    }

    /// `(@use NAME "message")`: what `name` computes to is defined as, or
    /// else the name itself, with the message, its `{text}` the name, as
    /// a problem at `span`.
    fn used(
        &mut self,
        name: &V,
        message: Option<&str>,
        node: u32,
        it: Option<Value>,
        span: &Range<usize>,
    ) -> Option<Val> {
        let name = self.compute(name, node, it, span)?.into_text();
        let defined = self.defines.get(&name).map_or(0, String::len);
        let message = message.unwrap_or("`{text}` is not defined");
        // The message as it is said: each `{text}` in it the name.
        let holes = message.matches("{text}").count();
        let said = message
            .len()
            .saturating_add(holes.saturating_mul(name.len()));
        if !self.spend(span, defined.max(said)) {
            return None;
        }
        Some(if let Some(text) = self.defines.get(&name) {
            Val::Text(text.clone())
        } else {
            let message = message.replace("{text}", &name);
            self.undefined.push((span.clone(), message));
            Val::Text(name)
        })
    }

    fn computed(
        &mut self,
        v: &V,
        node: u32,
        it: Option<Value>,
        span: &Range<usize>,
    ) -> Option<Val> {
        if matches!(v, V::Hole(_) | V::Each(_) | V::If(..)) && !self.spend(span, self.scan(node)) {
            return None;
        }
        Some(match v {
            V::Hole(f) => match self.values(node, *f, it).as_slice() {
                [] => return None,
                [one] => self.value_of(*one)?,
                [first, .., last] => {
                    let start = self.tree.span_of(first.item, self.tokens).start;
                    let end = self.tree.span_of(last.item, self.tokens).end;
                    if !self.spend(span, end.saturating_sub(start)) {
                        return None;
                    }
                    Val::Text(self.text(start..end))
                }
            },
            V::Each(f) => {
                let mut items = Vec::new();
                for value in self.values(node, *f, it) {
                    if let Some(value) = self.value_of(value) {
                        items.push(value.into_text());
                    }
                }
                Val::List(items)
            }
            V::Str(text) => {
                if !self.spend(span, text.len()) {
                    return None;
                }
                Val::Text(text.clone())
            }
            V::Int(n) => Val::Int(*n),
            V::Bool(b) => Val::Bool(*b),
            V::List(items) => {
                let mut out = Vec::new();
                for item in items {
                    match self.compute(item, node, it, span) {
                        Some(Val::List(inner)) => out.extend(inner),
                        Some(other) => out.push(other.into_text()),
                        None => {}
                    }
                }
                Val::List(out)
            }
            V::Join(items) => {
                let mut out = String::new();
                for item in items {
                    if let Some(value) = self.compute(item, node, it, span) {
                        let text = value.into_text();
                        if !self.spend(span, text.len()) {
                            return None;
                        }
                        out.push_str(&text);
                    }
                }
                Val::Text(out)
            }
            V::Lower(inner) => {
                return self.shaped(inner, node, it, span, 1, str::to_lowercase);
            }
            // Each end is tested against each character.
            V::Trim(inner, chars) => {
                return self.shaped(inner, node, it, span, chars.len(), |text| {
                    text.trim_matches(|c| chars.contains(c)).to_owned()
                });
            }
            V::Words(inner) => {
                return self.shaped(inner, node, it, span, 1, |text| {
                    text.split_whitespace().collect::<Vec<_>>().join(" ")
                });
            }
            V::Use(name, message) => return self.used(name, message.as_deref(), node, it, span),
            V::Text => {
                if !self.spend(span, span.len()) {
                    return None;
                }
                Val::Text(self.text(span.clone()))
            }
            V::Line => Val::Int(i64::try_from((self.line_of)(span.start)).unwrap_or(i64::MAX)),
            V::If(cond, then, otherwise) => {
                let branch = if self.test(cond, node, it) {
                    then
                } else {
                    otherwise
                };
                self.compute(branch.as_deref()?, node, it, span)?
            }
        })
    }

    /// The value of one thing a field read: the value its node's template
    /// gives, if the template gives one; otherwise the text it read.
    fn value_of(&mut self, v: Value) -> Option<Val> {
        let tree: &'a Tree = self.tree;
        let grammar: &'a Grammar = self.grammar;
        let span = tree.span_of(v.item, self.tokens);
        if let TreeItem::Node(n) = v.item {
            let node = &tree.nodes[n as usize];
            if let Some(value) = node
                .template
                .and_then(|t| grammar.graphs[usize::from(t)].as_ref())
                .and_then(|tpl| tpl.value.as_ref())
            {
                if !self.deeper(&span) {
                    return None;
                }
                let made = self.compute(value, n, None, &span);
                self.depth -= 1;
                return made;
            }
        }
        if !self.spend(&span, span.len()) {
            return None;
        }
        Some(Val::Text(self.text(span)))
    }
}

/// Whether `name` is an attribute a node of `made`'s prose kind must have.
fn made_required(grammar: &Grammar, made: &MadeNode, name: &str) -> bool {
    grammar.doc_kinds[usize::from(made.index)]
        .prose
        .is_some_and(|prose| {
            prose
                .attributes
                .iter()
                .any(|a| a.required && a.name == name)
        })
}

/// The value an attribute of type `ty` has when what should give it read
/// nothing it can take.
fn zero(ty: AttrType) -> HirValue {
    match ty {
        AttrType::Bool => HirValue::Bool(false),
        AttrType::Integer => HirValue::Integer(0),
        AttrType::StringList => HirValue::List(Vec::new()),
        AttrType::String | AttrType::Any => HirValue::String(String::new()),
    }
}
