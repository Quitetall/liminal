//! Templates: the IR a construct means, with holes for what it read.
//! [`compile_template`] checks one against its rule; [`Lowerer`] fills
//! them in, node by node, into s-expressions the IR checker reads.

use std::collections::HashSet;
use std::ops::Range;

use liminal_ir::Sexpr;
use liminal_ir::sexpr::SexprKind;

use crate::GrammarProblem;
use crate::compile::Grammar;
use crate::lex::Tok;
use crate::syntax::Class;
use crate::tree::{Item, Tree, Value};

/// How deep making IR may recurse: nodes inside nodes, and the parts of
/// their templates. The IR it makes is checked to
/// [`liminal_ir::MAX_CHECK_DEPTH`] levels.
const MAX_LOWER_DEPTH: usize = 4 * liminal_ir::MAX_CHECK_DEPTH;

/// Which values a hole takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldRef {
    Named(u16),
    /// The value `@each` is at.
    It,
}

#[derive(Debug, Clone)]
pub(crate) enum Cond {
    Has(FieldRef),
    Eq(FieldRef, String),
    LastIs(FieldRef, u16),
    Not(Box<Cond>),
}

#[derive(Debug, Clone)]
pub(crate) enum Part {
    Atom(String),
    Str(Vec<u8>),
    Name(String),
    List(Vec<Part>),
    Hole(FieldRef, bool),
    Fresh,
    Text,
    Line,
    If(Cond, Vec<Part>, Vec<Part>),
    Each(FieldRef, Vec<Part>),
    At(FieldRef, Vec<Part>),
}

/// A compiled template.
#[derive(Debug, Clone)]
pub(crate) struct Tpl {
    parts: Vec<Part>,
    /// How deep its parts nest.
    depth: usize,
}

/// How deep `parts` nest, lists and forms alike.
fn depth_of(parts: &[Part]) -> usize {
    parts
        .iter()
        .map(|p| match p {
            Part::List(inner) | Part::Each(_, inner) | Part::At(_, inner) => 1 + depth_of(inner),
            Part::If(_, a, b) => 1 + depth_of(a).max(depth_of(b)),
            _ => 0,
        })
        .max()
        .unwrap_or(0)
}

impl Tpl {
    pub(crate) fn empty() -> Self {
        Self {
            parts: Vec::new(),
            depth: 0,
        }
    }

    /// How deep its parts nest.
    pub(crate) fn depth(&self) -> usize {
        self.depth
    }

    /// Whether it defines a function or data (not an import).
    pub(crate) fn defines(&self) -> bool {
        let Some(Part::List(items)) = self.parts.first() else {
            return false;
        };
        match items.first() {
            Some(Part::Atom(head)) if head == "func" => true,
            Some(Part::Atom(head)) if head == "global" => !items
                .iter()
                .any(|p| matches!(p, Part::Atom(a) if a == "import")),
            _ => false,
        }
    }
}

/// Compile `sexpr`, a template of a rule whose fields are `allowed`.
/// `rules` are the grammar's rule names, by id; `fields` its field names,
/// to which new ones are added.
pub(crate) fn compile_template(
    sexpr: &Sexpr,
    allowed: &HashSet<String>,
    fields: &mut Vec<String>,
    rules: &[String],
) -> Result<Tpl, Vec<GrammarProblem>> {
    let mut c = TplCompiler {
        allowed,
        fields,
        rules,
        problems: Vec::new(),
        each: 0,
    };
    let parts = c.parts(std::slice::from_ref(sexpr));
    if c.problems.is_empty() {
        let depth = depth_of(&parts);
        Ok(Tpl { parts, depth })
    } else {
        Err(c.problems)
    }
}

/// Reads templates' fields and tests; document templates use it too.
pub(crate) struct TplCompiler<'a> {
    pub allowed: &'a HashSet<String>,
    pub fields: &'a mut Vec<String>,
    pub rules: &'a [String],
    pub problems: Vec<GrammarProblem>,
    /// How many `@each` are open: `$it` is only inside one.
    pub each: usize,
}

impl TplCompiler<'_> {
    /// The field `s` names: `$name`, `$name...` or `$it`.
    pub(crate) fn field(&mut self, s: &Sexpr) -> Option<FieldRef> {
        let Some(text) = s.as_atom() else {
            self.problems.push(GrammarProblem::new(
                s.span.clone(),
                "expected a field: `$name`",
            ));
            return None;
        };
        let name = text.strip_prefix('$').unwrap_or("");
        let name = name.strip_suffix("...").unwrap_or(name);
        if name == "it" {
            if self.each == 0 {
                self.problems.push(GrammarProblem::new(
                    s.span.clone(),
                    "`$it` is the value `@each` is at; there is no `@each` around it",
                ));
                return None;
            }
            return Some(FieldRef::It);
        }
        if name.is_empty() || !self.allowed.contains(name) {
            let mut known: Vec<&String> = self.allowed.iter().collect();
            known.sort();
            let known = if known.is_empty() {
                "it reads no fields".to_owned()
            } else {
                format!(
                    "its fields are {}",
                    known
                        .iter()
                        .map(|k| format!("`${k}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            self.problems.push(GrammarProblem::new(
                s.span.clone(),
                format!("`{text}` is not a field of this rule; {known}"),
            ));
            return None;
        }
        let id = if let Some(i) = self.fields.iter().position(|f| f == name) {
            i
        } else {
            self.fields.push(name.to_owned());
            self.fields.len() - 1
        };
        Some(FieldRef::Named(u16::try_from(id).unwrap_or(0)))
    }

    /// The test `s` is: `$field`, `(@eq …)`, `(@last-is …)` or `(@not …)`.
    pub(crate) fn cond(&mut self, s: &Sexpr) -> Option<Cond> {
        if s.as_atom().is_some_and(|a| a.starts_with('$')) {
            return self.field(s).map(Cond::Has);
        }
        let items = s.as_list().unwrap_or_default();
        match s.head() {
            Some("@eq") if items.len() == 3 => {
                let f = self.field(&items[1])?;
                if let SexprKind::Str(bytes) = &items[2].kind {
                    Some(Cond::Eq(f, String::from_utf8_lossy(bytes).into_owned()))
                } else {
                    self.problems.push(GrammarProblem::new(
                        items[2].span.clone(),
                        "`@eq` compares with a string: `(@eq $name \"main\")`",
                    ));
                    None
                }
            }
            Some("@last-is") if items.len() == 3 => {
                let f = self.field(&items[1])?;
                let rule = items[2].as_atom().unwrap_or_default();
                if let Some(r) = self.rules.iter().position(|r| r == rule) {
                    Some(Cond::LastIs(f, u16::try_from(r).unwrap_or(0)))
                } else {
                    self.problems.push(GrammarProblem::new(
                        items[2].span.clone(),
                        format!("no rule `{rule}`"),
                    ));
                    None
                }
            }
            Some("@not") if items.len() == 2 => {
                self.cond(&items[1]).map(|c| Cond::Not(Box::new(c)))
            }
            _ => {
                self.problems.push(GrammarProblem::new(
                    s.span.clone(),
                    "expected a test: `$field`, `(@eq $field \"text\")`, `(@last-is $field rule)` or `(@not …)`",
                ));
                None
            }
        }
    }

    fn parts(&mut self, items: &[Sexpr]) -> Vec<Part> {
        let mut out = Vec::new();
        for s in items {
            if let Some(p) = self.part(s) {
                out.push(p);
            }
        }
        out
    }

    fn part(&mut self, s: &Sexpr) -> Option<Part> {
        match &s.kind {
            SexprKind::Atom(text) => Some(match text.as_str() {
                "$@fresh" => Part::Fresh,
                "$@text" => Part::Text,
                "$@line" => Part::Line,
                t if t.starts_with('$') => {
                    let splice = t.ends_with("...");
                    Part::Hole(self.field(s)?, splice)
                }
                t => Part::Atom(t.to_owned()),
            }),
            SexprKind::Str(bytes) => Some(Part::Str(bytes.clone())),
            SexprKind::Name(text) => Some(Part::Name(text.clone())),
            SexprKind::List(items) => {
                let head = s.head();
                match head {
                    Some(h @ ("@if" | "@unless")) => {
                        if !(3..=4).contains(&items.len()) {
                            self.problems.push(GrammarProblem::new(
                                s.span.clone(),
                                format!("`{h}` is `({h} TEST THEN [ELSE])`"),
                            ));
                            return None;
                        }
                        let cond = self.cond(&items[1])?;
                        let then = self.parts(&items[2..3]);
                        let otherwise = self.parts(&items[3..]);
                        Some(if h == "@if" {
                            Part::If(cond, then, otherwise)
                        } else {
                            Part::If(cond, otherwise, then)
                        })
                    }
                    Some(h @ ("@each" | "@at")) => {
                        if items.len() < 3 {
                            self.problems.push(GrammarProblem::new(
                                s.span.clone(),
                                format!("`{h}` is `({h} $field TEMPLATE…)`"),
                            ));
                            return None;
                        }
                        let f = self.field(&items[1])?;
                        if h == "@each" {
                            self.each += 1;
                        }
                        let body = self.parts(&items[2..]);
                        if h == "@each" {
                            self.each -= 1;
                            Some(Part::Each(f, body))
                        } else {
                            Some(Part::At(f, body))
                        }
                    }
                    Some(h) if h.starts_with('@') => {
                        self.problems.push(GrammarProblem::new(
                            s.span.clone(),
                            format!("`{h}` is not a template form: use `@if`, `@unless`, `@each` or `@at`"),
                        ));
                        None
                    }
                    _ => Some(Part::List(self.parts(items))),
                }
            }
        }
    }
}

/// Fills templates in for the nodes of one file.
pub(crate) struct Lowerer<'a> {
    pub grammar: &'a Grammar,
    pub tree: &'a Tree,
    pub tokens: &'a [Tok],
    pub source: &'a str,
    pub line_of: &'a dyn Fn(usize) -> u64,
    pub fresh: u32,
    /// Places where the grammar gives no meaning to what was read.
    pub problems: Vec<(Range<usize>, String)>,
    /// How many more parts of IR may be made: templates that use a value
    /// twice, inside each other, would otherwise make IR exponential in
    /// the file.
    pub budget: usize,
    /// How deep making IR has recursed.
    pub depth: usize,
    /// How deep the lists of the IR being made nest.
    pub lists: usize,
    /// Whether making IR stopped, at a limit: the IR is incomplete.
    pub stopped: bool,
}

impl<'a> Lowerer<'a> {
    /// Do `cost` of the work of making IR (a step, or bytes), if the
    /// budget allows; stop if not.
    fn spend(&mut self, span: &Range<usize>, cost: usize) -> bool {
        if self.stopped {
            return false;
        }
        if self.budget < cost {
            self.stop(
                span,
                "the grammar's templates make more IR for this file than is checked".to_owned(),
            );
            return false;
        }
        self.budget -= cost;
        true
    }

    /// Go one step deeper in making IR, if the limit allows; stop if not.
    fn deeper(&mut self, span: &Range<usize>) -> bool {
        if self.stopped {
            return false;
        }
        if self.depth >= MAX_LOWER_DEPTH {
            self.stop(
                span,
                format!(
                    "the IR the grammar makes here nests deeper than {} levels",
                    liminal_ir::MAX_CHECK_DEPTH
                ),
            );
            return false;
        }
        self.depth += 1;
        true
    }

    fn stop(&mut self, span: &Range<usize>, message: String) {
        self.stopped = true;
        self.problems.push((span.clone(), message));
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

    fn text_of(&self, item: Item) -> &str {
        let span = self.tree.span_of(item, self.tokens);
        &self.source[span]
    }

    /// The IR of one value.
    pub(crate) fn value(&mut self, value: Value, out: &mut Vec<Sexpr>) {
        match value.item {
            Item::Node(n) => self.node(n, out),
            Item::Token(t) => {
                let tok = self.tokens[t as usize];
                let span = tok.start..tok.end;
                let text = &self.source[span.clone()];
                if !self.spend(&span, 1 + text.len()) {
                    return;
                }
                let sexpr = match self.grammar.kind_class(tok.kind) {
                    Some(Class::Name) => Sexpr::name(text, span),
                    Some(Class::Str) => Sexpr::string(unescape(text), span),
                    _ => Sexpr::atom(text, span),
                };
                out.push(sexpr);
            }
        }
    }

    /// The IR of a node: its template filled in, or, without one, the IR
    /// of the one thing it read.
    pub(crate) fn node(&mut self, node: u32, out: &mut Vec<Sexpr>) {
        let span = self.tree.nodes[node as usize].span.clone();
        if !self.spend(&span, 1) || !self.deeper(&span) {
            return;
        }
        self.node_here(node, out);
        self.depth -= 1;
    }

    fn node_here(&mut self, node: u32, out: &mut Vec<Sexpr>) {
        let n = &self.tree.nodes[node as usize];
        let Some(t) = n.template else {
            let meaningful: Vec<Value> = n
                .values
                .iter()
                .filter(|v| match v.item {
                    Item::Node(_) => true,
                    Item::Token(t) => {
                        v.field.is_some() || !self.grammar.is_literal(self.tokens[t as usize].kind)
                    }
                })
                .copied()
                .collect();
            if let [one] = meaningful.as_slice() {
                self.value(*one, out);
            } else {
                let name = &self.grammar.rules[usize::from(n.rule)].name;
                self.problems.push((
                    n.span.clone(),
                    format!("the grammar gives this `{name}` no meaning: it has no template"),
                ));
            }
            return;
        };
        // The grammar outlives the lowerer: its templates are borrowed, not
        // copied for each node.
        let grammar: &'a Grammar = self.grammar;
        let parts = &grammar.templates[usize::from(t)].parts;
        let mut fresh = None;
        let span = n.span.clone();
        self.parts(parts, node, None, &span, &mut fresh, out);
    }

    fn test(&self, cond: &Cond, node: u32, it: Option<Value>) -> bool {
        match cond {
            Cond::Has(f) => !self.values(node, *f, it).is_empty(),
            Cond::Eq(f, text) => self
                .values(node, *f, it)
                .first()
                .is_some_and(|v| self.text_of(v.item) == text),
            Cond::LastIs(f, rule) => self.values(node, *f, it).last().is_some_and(
                |v| matches!(v.item, Item::Node(n) if self.tree.nodes[n as usize].rule == *rule),
            ),
            Cond::Not(inner) => !self.test(inner, node, it),
        }
    }

    fn parts(
        &mut self,
        parts: &[Part],
        node: u32,
        it: Option<Value>,
        span: &Range<usize>,
        fresh: &mut Option<String>,
        out: &mut Vec<Sexpr>,
    ) {
        if !self.deeper(span) {
            return;
        }
        self.parts_here(parts, node, it, span, fresh, out);
        self.depth -= 1;
    }

    fn parts_here(
        &mut self,
        parts: &[Part],
        node: u32,
        it: Option<Value>,
        span: &Range<usize>,
        fresh: &mut Option<String>,
        out: &mut Vec<Sexpr>,
    ) {
        for part in parts {
            // Every part is work, what holds text costs its bytes, and what
            // looks a field up costs the values it looks through.
            let cost = 1 + match part {
                Part::Atom(text) | Part::Name(text) => text.len(),
                Part::Str(bytes) => bytes.len(),
                Part::Text => span.len(),
                Part::Hole(..) | Part::If(..) | Part::Each(..) | Part::At(..) => {
                    self.tree.nodes[node as usize].values.len()
                }
                _ => 0,
            };
            if !self.spend(span, cost) {
                return;
            }
            match part {
                Part::Atom(a) => out.push(Sexpr::atom(a.clone(), span.clone())),
                Part::Str(b) => out.push(Sexpr::string(b.clone(), span.clone())),
                Part::Name(n) => out.push(Sexpr::name(n.clone(), span.clone())),
                Part::List(items) => {
                    if self.lists >= liminal_ir::MAX_CHECK_DEPTH {
                        self.stop(
                            span,
                            format!(
                                "the IR the grammar makes here nests deeper than {} levels",
                                liminal_ir::MAX_CHECK_DEPTH
                            ),
                        );
                        return;
                    }
                    self.lists += 1;
                    let mut inner = Vec::new();
                    self.parts(items, node, it, span, fresh, &mut inner);
                    self.lists -= 1;
                    out.push(Sexpr::list(inner, span.clone()));
                }
                Part::Hole(f, splice) => {
                    let values = self.values(node, *f, it);
                    if !splice && values.is_empty() {
                        // A hole with nothing to fill it: what the rule did
                        // not read means nothing. Leave the place to the
                        // checker, which says what is missing.
                        continue;
                    }
                    for v in values {
                        self.value(v, out);
                    }
                }
                Part::Fresh => {
                    let name = fresh
                        .get_or_insert_with(|| {
                            self.fresh += 1;
                            format!("\u{0}{}", self.fresh)
                        })
                        .clone();
                    out.push(Sexpr::name(name, span.clone()));
                }
                Part::Text => {
                    let text = self.source[span.clone()].as_bytes().to_vec();
                    out.push(Sexpr::string(text, span.clone()));
                }
                Part::Line => {
                    out.push(Sexpr::atom(
                        (self.line_of)(span.start).to_string(),
                        span.clone(),
                    ));
                }
                Part::If(cond, then, otherwise) => {
                    let branch = if self.test(cond, node, it) {
                        then
                    } else {
                        otherwise
                    };
                    self.parts(branch, node, it, span, fresh, out);
                }
                Part::Each(f, body) => {
                    for v in self.values(node, *f, it) {
                        self.parts(body, node, Some(v), span, fresh, out);
                    }
                }
                Part::At(f, body) => {
                    let at = self
                        .values(node, *f, it)
                        .first()
                        .map_or_else(|| span.clone(), |v| self.tree.span_of(v.item, self.tokens));
                    self.parts(body, node, it, &at, fresh, out);
                }
            }
        }
    }
}

/// The bytes a string token stands for: its quotes off, its escapes read
/// as C reads them.
fn unescape(text: &str) -> Vec<u8> {
    let inner = text
        .strip_prefix(['"', '\''])
        .and_then(|t| t.strip_suffix(['"', '\'']))
        .unwrap_or(text);
    let bytes = inner.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        i += 1;
        if b != b'\\' || i >= bytes.len() {
            out.push(b);
            continue;
        }
        let e = bytes[i];
        i += 1;
        match e {
            b'n' => out.push(b'\n'),
            b't' => out.push(b'\t'),
            b'r' => out.push(b'\r'),
            b'0' => out.push(0),
            b'x' => {
                let hex = inner
                    .get(i..i + 2)
                    .and_then(|h| u8::from_str_radix(h, 16).ok());
                if let Some(v) = hex {
                    out.push(v);
                    i += 2;
                } else {
                    out.extend_from_slice(b"\\x");
                }
            }
            other => out.push(other),
        }
    }
    out
}
