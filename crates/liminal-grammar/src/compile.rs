//! A grammar file made ready to read with: names resolved, rules checked
//! and compiled to a program for the parser (`vm`), templates to their
//! instructions (`lower`).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};

use liminal_ir::{Sexpr, Unit};
use regex_automata::{Anchored, Input, meta};

use crate::GrammarProblem;
use crate::graph::{self, DocKind, GraphTpl};
use crate::lower::{Tpl, compile_template};
use crate::syntax::{self, Alt, Assoc, Body, Class, Pat, RESERVED, Span, Spec};

/// Where the runtime's text is placed in the span space of a check, so it
/// is told apart from the file being read.
pub(crate) const RUNTIME_BASE: usize = 1 << 48;

/// The most instructions a grammar compiles to. A repetition repeats its
/// pattern in the program, so repetitions inside repetitions double it.
const MAX_PROGRAM: usize = 1 << 20;

/// The largest grammar file read.
pub(crate) const MAX_GRAMMAR_BYTES: usize = 1 << 20;

/// The most rules a grammar has.
const MAX_RULES: usize = 4096;

/// The most steps compiling a grammar may take: its checks walk patterns,
/// and some walk them once for each rule.
const MAX_WORK: u64 = 20_000_000;

/// The stack a grammar is loaded on: room for the deepest patterns along
/// the longest chain of hidden rules, in an unoptimised build.
const LOAD_STACK: usize = 64 << 20;

/// How far a chain of hidden rules is followed to count what a rule reads
/// and find its fields.
const MAX_HIDDEN_CHAIN: usize = 64;

/// A token kind: a token of the grammar, or a quoted word of its rules.
pub(crate) type Kind = u16;

/// A character no token matches.
pub(crate) const UNKNOWN: Kind = Kind::MAX;

/// The fields `left` and `right` of an operator.
pub(crate) const LEFT: u16 = 0;
pub(crate) const RIGHT: u16 = 1;

/// One instruction of the parser's program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    /// The next token, if it is of this kind.
    Tok(Kind),
    /// The end of the text.
    Eof,
    /// Try what follows; if it fails, go on at the target instead.
    Choice(u32),
    /// What followed the last `Choice` read: drop it, go to the target.
    Commit(u32),
    /// As `Commit`, for a loop: keep the choice, from here.
    PartialCommit(u32),
    /// Drop the last choice and go back to where it was, then to the target.
    BackCommit(u32),
    /// Drop the last choice, then fail.
    FailTwice,
    /// Fail.
    Fail,
    /// Fail, with this message as the mistake if none is further on.
    Message(u16),
    /// Stop: this message is the mistake.
    Abort(u16),
    /// Stop: the furthest failure is the mistake.
    AbortFurthest,
    Call(u16),
    Return,
    /// The node being read has this template.
    Template(u16),
    FieldPush(u16),
    FieldPop,
    /// Tokens skipped from here: these on, those off.
    ModePush(u64, u64),
    ModePop,
    /// Failures from here are not what is expected.
    Quiet,
    Unquiet,
    PrecOpen,
    OperandEnd,
    Operator(u16),
    PrecClose,
    /// An operator: one level deeper.
    Level,
    /// Expected here: an operator.
    NoteOperator,
    /// The item has been read.
    End,
}

pub(crate) struct TokenDef {
    pub regex: meta::Regex,
    pub class: Class,
    pub description: String,
    pub message: Option<String>,
}

pub(crate) struct Literal {
    pub text: String,
    /// Written as a word: a keyword, shown as one.
    pub keyword: bool,
}

/// What a field of a rule is, for the graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldType {
    Bool,
    String,
    StringList,
}

pub(crate) struct Rule {
    pub name: String,
    pub hidden: bool,
    pub operators: bool,
    pub entry: u32,
    /// The fields a node of the rule carries into the graph.
    pub attributes: Vec<(u16, FieldType)>,
    /// Whether its templates define a function or data, which gets an
    /// anchor on its page.
    pub defines: bool,
}

/// An operator of an operator table.
pub(crate) struct OpInfo {
    pub assoc: Assoc,
    pub prec: u16,
    pub template: u16,
    pub rule: u16,
}

/// A grammar, ready to read files of its language.
pub struct Grammar {
    pub(crate) text: String,
    pub(crate) language: String,
    pub(crate) version: String,
    pub(crate) summary: String,
    pub(crate) extensions: Vec<String>,
    pub(crate) tokens: Vec<TokenDef>,
    pub(crate) literals: Vec<Literal>,
    /// Kinds never seen by the rules: comments.
    pub(crate) hidden_kinds: u64,
    pub(crate) rules: Vec<Rule>,
    pub(crate) ops: Vec<OpInfo>,
    pub(crate) fields: Vec<String>,
    pub(crate) program: Vec<Op>,
    pub(crate) messages: Vec<String>,
    pub(crate) templates: Vec<Tpl>,
    /// The document template of each template's choice, if it has one.
    pub(crate) graphs: Vec<Option<GraphTpl>>,
    /// The kinds document templates make.
    pub(crate) doc_kinds: Vec<DocKind>,
    /// Whether the grammar's documents are prose: `schema prose`.
    pub(crate) prose: bool,
    /// Whether the language is code: it has IR templates or a runtime.
    /// A language without is a document language, whose files have no IR.
    pub(crate) code: bool,
    /// What `@use` finds in every file: `define NAME "text"`.
    pub(crate) defines: Vec<(String, String)>,
    pub(crate) item_skip: u64,
    pub(crate) recover: Vec<Kind>,
    pub(crate) unknown: String,
    pub(crate) overrides: HashMap<String, String>,
    pub(crate) runtime: Vec<Sexpr>,
    pub(crate) exposes: Option<Vec<String>>,
    /// The non-hidden rules an item can be.
    pub(crate) item_rules: Vec<u16>,
    /// How deep the deepest template nests.
    pub(crate) template_depth: usize,
    /// How deep the deepest document template nests.
    pub(crate) graph_depth: usize,
}

impl std::fmt::Debug for Grammar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Grammar")
            .field("id", &self.id())
            .field("rules", &self.rules.len())
            .finish_non_exhaustive()
    }
}

impl Grammar {
    /// Read a grammar file.
    ///
    /// # Errors
    ///
    /// What is wrong with it, at byte ranges of `text`.
    pub fn load(text: &str) -> Result<Self, Vec<GrammarProblem>> {
        // Reading and compiling recurse as deep as the grammar's patterns
        // and chains of hidden rules, which are bounded, but deeper than a
        // small stack: they run on a thread with room for them.
        let loaded = std::thread::scope(|scope| {
            std::thread::Builder::new()
                .name("liminal-grammar load".to_owned())
                .stack_size(LOAD_STACK)
                .spawn_scoped(scope, || Self::load_here(text))
                .ok()
                .map(std::thread::ScopedJoinHandle::join)
        });
        match loaded {
            Some(Ok(loaded)) => loaded,
            Some(Err(panic)) => std::panic::resume_unwind(panic),
            // No thread to be had: load here.
            None => Self::load_here(text),
        }
    }

    fn load_here(text: &str) -> Result<Self, Vec<GrammarProblem>> {
        if text.len() > MAX_GRAMMAR_BYTES {
            return Err(vec![GrammarProblem::new(
                0..0,
                format!("a grammar file is at most {MAX_GRAMMAR_BYTES} bytes"),
            )]);
        }
        let (spec, mut problems) = syntax::read(text);
        let grammar = Compiler::new(text, &mut problems).compile(spec);
        if problems.is_empty() {
            grammar.ok_or_else(|| vec![GrammarProblem::new(0..0, "the grammar could not be read")])
        } else {
            problems.sort_by_key(|p| (p.span.start, p.span.end));
            Err(problems)
        }
    }

    /// `language@version`, such as `tessel@1`.
    #[must_use]
    pub fn id(&self) -> String {
        format!("{}@{}", self.language, self.version)
    }

    /// The language's name.
    #[must_use]
    pub fn language(&self) -> &str {
        &self.language
    }

    /// One line saying what the language is.
    #[must_use]
    pub fn summary(&self) -> &str {
        &self.summary
    }

    /// The file extensions it reads.
    #[must_use]
    pub fn extensions(&self) -> &[String] {
        &self.extensions
    }

    /// The grammar file's text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The words the language reserves.
    #[must_use]
    pub fn keywords(&self) -> Vec<&str> {
        self.literals
            .iter()
            .filter(|l| l.keyword)
            .map(|l| l.text.as_str())
            .collect()
    }

    pub(crate) fn kind_class(&self, kind: Kind) -> Option<Class> {
        self.tokens.get(usize::from(kind)).map(|t| t.class)
    }

    pub(crate) fn is_literal(&self, kind: Kind) -> bool {
        kind != UNKNOWN && usize::from(kind) >= self.tokens.len()
    }

    pub(crate) fn literal(&self, kind: Kind) -> Option<&Literal> {
        usize::from(kind)
            .checked_sub(self.tokens.len())
            .and_then(|i| self.literals.get(i))
    }

    /// How a kind is named in "expected …".
    pub(crate) fn describe_kind(&self, kind: Kind) -> String {
        if let Some(t) = self.tokens.get(usize::from(kind)) {
            t.description.clone()
        } else if let Some(l) = self.literal(kind) {
            format!("`{}`", l.text)
        } else {
            "something unknown".to_owned()
        }
    }

    pub(crate) fn field_id(&self, name: &str) -> Option<u16> {
        self.fields
            .iter()
            .position(|f| f == name)
            .and_then(|i| u16::try_from(i).ok())
    }

    pub(crate) fn exposes(&self) -> Option<Vec<&str>> {
        self.exposes
            .as_ref()
            .map(|names| names.iter().map(String::as_str).collect())
    }
}

/// What a pattern yields, as values of the node that reads it: at least,
/// and at most (`u32::MAX` for no limit); `None` if it never reads.
type Count = Option<(u32, u32)>;

struct Compiler<'p> {
    text: String,
    problems: &'p mut Vec<GrammarProblem>,
    tokens: Vec<TokenDef>,
    token_index: HashMap<String, Kind>,
    literals: Vec<Literal>,
    literal_index: HashMap<String, Kind>,
    rule_index: HashMap<String, u16>,
    rules: Vec<Rule>,
    fields: Vec<String>,
    program: Vec<Op>,
    messages: Vec<String>,
    templates: Vec<Tpl>,
    graphs: Vec<Option<GraphTpl>>,
    doc_kinds: Vec<DocKind>,
    /// The language's name, for the kinds of its own its templates make.
    language: String,
    /// Whether document templates may make prose kinds.
    prose: bool,
    /// Whether any choice has a document template: then a choice that
    /// reads several things needs no template, as its document is what
    /// it read.
    documents: bool,
    ops: Vec<OpInfo>,
    /// What each hidden rule reads, for counting and fields.
    hidden_bodies: HashMap<u16, Vec<Pat>>,
    /// Whether the program has grown past [`MAX_PROGRAM`].
    too_big: bool,
    /// What each hidden rule yields, counted once: rules that use each
    /// other twice over would be counted an exponential number of times.
    counted: RefCell<HashMap<(u16, bool), Count>>,
    /// The rules' names, by id, for templates.
    rule_names: Vec<String>,
    /// Steps taken by the checks, against [`MAX_WORK`].
    work: Cell<u64>,
}

impl<'p> Compiler<'p> {
    fn new(text: &str, problems: &'p mut Vec<GrammarProblem>) -> Self {
        Self {
            text: text.to_owned(),
            problems,
            tokens: Vec::new(),
            token_index: HashMap::new(),
            literals: Vec::new(),
            literal_index: HashMap::new(),
            rule_index: HashMap::new(),
            rules: Vec::new(),
            fields: vec!["left".to_owned(), "right".to_owned()],
            program: Vec::new(),
            messages: Vec::new(),
            templates: Vec::new(),
            graphs: Vec::new(),
            doc_kinds: Vec::new(),
            language: String::new(),
            prose: false,
            documents: false,
            ops: Vec::new(),
            hidden_bodies: HashMap::new(),
            too_big: false,
            counted: RefCell::new(HashMap::new()),
            rule_names: Vec::new(),
            work: Cell::new(0),
        }
    }

    fn problem(&mut self, span: Span, message: impl Into<String>) {
        self.problems.push(GrammarProblem::new(span, message));
    }

    #[allow(clippy::too_many_lines)] // The steps of compiling, in order.
    fn compile(mut self, spec: Spec) -> Option<Grammar> {
        let Some((language, language_span)) = spec.language.clone() else {
            self.problem(0..0, "a grammar starts with `language NAME VERSION`");
            return None;
        };
        if !valid_name(&language) || language.contains('-') {
            self.problem(
                language_span.clone(),
                "a language's name is letters, digits and `_`",
            );
        }
        let version = spec.version.clone().map_or_else(String::new, |v| v.0);
        self.language.clone_from(&language);
        match &spec.schema {
            Some((name, _)) if name == "prose" => self.prose = true,
            Some((name, span)) => self.problem(
                span.clone(),
                format!("`{name}` is not a schema a grammar can use: the one there is, is `prose`"),
            ),
            None => {}
        }
        self.documents = spec.rules.iter().any(|rule| match &rule.body {
            Body::Alts(alts) => alts.iter().any(|alt| alt.graph.is_some()),
            Body::Operators { .. } => false,
        });
        self.tokens_of(&spec);
        // Every quoted word in the rules, and those `recover` names.
        let mut words = Vec::new();
        for rule in &spec.rules {
            match &rule.body {
                Body::Alts(alts) => {
                    for alt in alts {
                        literals_of(&alt.pat, &mut words);
                    }
                }
                Body::Operators { operand, levels } => {
                    literals_of(operand, &mut words);
                    for level in levels {
                        for op in &level.ops {
                            literals_of(&op.pat, &mut words);
                        }
                    }
                }
            }
        }
        for (word, _) in &spec.recover {
            words.push(word.clone());
        }
        for word in words {
            self.intern_literal(&word);
        }
        if self.tokens.len() + self.literals.len() >= usize::from(UNKNOWN) {
            self.problem(0..0, "a grammar has fewer than 65535 tokens");
            return None;
        }
        // Rules: names first, so rules may use each other in any order.
        for rule in &spec.rules {
            if !valid_name(&rule.name) || RESERVED.contains(&rule.name.as_str()) {
                self.problem(
                    rule.span.clone(),
                    format!(
                        "`{}` cannot name a rule: use letters, digits, `_` and `-`, and none of {}",
                        rule.name,
                        RESERVED.join(", ")
                    ),
                );
                continue;
            }
            if matches!(rule.name.as_str(), "text" | "unparsed") {
                self.problem(
                    rule.span.clone(),
                    format!(
                        "`{}` names what lies between items; call the rule something else",
                        rule.name
                    ),
                );
            }
            if self.token_index.contains_key(&rule.name) {
                self.problem(
                    rule.span.clone(),
                    format!("`{}` is a token already", rule.name),
                );
                continue;
            }
            if self.rule_index.contains_key(&rule.name) {
                self.problem(
                    rule.span.clone(),
                    format!("`{}` is a rule twice", rule.name),
                );
                continue;
            }
            let id = u16::try_from(self.rules.len()).unwrap_or(u16::MAX);
            self.rule_index.insert(rule.name.clone(), id);
            self.rules.push(Rule {
                name: rule.name.clone(),
                hidden: rule.name.starts_with('_'),
                operators: matches!(rule.body, Body::Operators { .. }),
                entry: 0,
                attributes: Vec::new(),
                defines: false,
            });
        }
        for rule in &spec.rules {
            if let (Some(&id), Body::Alts(alts)) = (self.rule_index.get(&rule.name), &rule.body)
                && self.rules[usize::from(id)].hidden
            {
                self.hidden_bodies
                    .insert(id, alts.iter().map(|a| a.pat.clone()).collect());
            }
        }
        if self.rules.len() > MAX_RULES {
            self.problem(
                language_span.clone(),
                format!("a grammar has at most {MAX_RULES} rules"),
            );
            return None;
        }
        self.rule_names = self.rules.iter().map(|r| r.name.clone()).collect();
        let Some((items_name, items_span)) = spec.items.clone() else {
            self.problem(
                language_span,
                "a grammar says what its items are: `items RULE`",
            );
            return None;
        };
        let Some(&item_rule) = self.rule_index.get(&items_name) else {
            self.problem(items_span, format!("no rule `{items_name}`"));
            return None;
        };
        // Every reference resolves.
        for rule in &spec.rules {
            match &rule.body {
                Body::Alts(alts) => {
                    for alt in alts {
                        self.resolve(&alt.pat);
                    }
                }
                Body::Operators { operand, levels } => {
                    self.resolve(operand);
                    for level in levels {
                        for op in &level.ops {
                            self.resolve(&op.pat);
                        }
                    }
                }
            }
        }
        if !self.problems.is_empty() {
            return None;
        }
        let specs: BTreeMap<u16, &syntax::RuleSpec> = spec
            .rules
            .iter()
            .filter_map(|r| self.rule_index.get(&r.name).map(|&id| (id, r)))
            .collect();
        self.check_loops(&specs);
        if self.over() {
            self.problem(
                language_span.clone(),
                "the grammar is too large to check: split it, or name fewer rules",
            );
        }
        if !self.problems.is_empty() {
            return None;
        }
        // The program: the item, then each rule.
        self.program.push(Op::Call(item_rule));
        self.program.push(Op::End);
        for (&id, rule) in &specs {
            self.rules[usize::from(id)].entry = self.here();
            self.rule_code(id, rule);
        }
        if self.too_big {
            self.problem(
                language_span.clone(),
                format!("the rules make a parser of more than {MAX_PROGRAM} steps; a repetition inside a repetition, such as `(x+)+`, doubles it each time"),
            );
            return None;
        }
        for (&id, rule) in &specs {
            self.attributes(id, rule, &specs);
        }
        let item_rules = self.item_rules(item_rule, &specs);
        let mut item_skip = 0;
        for (name, span) in &spec.item_skip {
            match self.token_index.get(name) {
                Some(&k) => item_skip |= 1u64 << k,
                None => self.problem(span.clone(), format!("no token `{name}`")),
            }
        }
        let recover = spec
            .recover
            .iter()
            .filter_map(|(w, _)| self.literal_index.get(w).copied())
            .collect();
        let mut overrides = HashMap::new();
        for (key, message, _) in &spec.messages {
            overrides.insert(key.clone(), message.clone());
        }
        let runtime = self.runtime(&spec);
        let code = !runtime.is_empty()
            || spec.rules.iter().any(|rule| match &rule.body {
                Body::Alts(alts) => alts.iter().any(|alt| alt.template.is_some()),
                Body::Operators { .. } => true,
            });
        let hidden_kinds = self
            .tokens
            .iter()
            .enumerate()
            .filter(|(_, t)| t.class == Class::Comment)
            .fold(0u64, |bits, (i, _)| bits | (1 << i));
        if !self.problems.is_empty() {
            return None;
        }
        if self.over() {
            self.problem(
                language_span.clone(),
                "the grammar is too large to check: split it, or name fewer rules",
            );
            return None;
        }
        let template_depth = self.templates.iter().map(Tpl::depth).max().unwrap_or(0);
        let graph_depth = self
            .graphs
            .iter()
            .flatten()
            .map(|g| g.depth)
            .max()
            .unwrap_or(0);
        let mut defines = Vec::new();
        for (name, text, span) in &spec.defines {
            if defines.iter().any(|(n, _): &(String, String)| n == name) {
                self.problem(span.clone(), format!("`{name}` is defined twice"));
            }
            defines.push((name.clone(), text.clone()));
        }
        if !self.problems.is_empty() {
            return None;
        }
        Some(Grammar {
            text: self.text,
            language,
            version,
            summary: spec.summary.unwrap_or_default(),
            extensions: spec.extensions,
            tokens: self.tokens,
            literals: self.literals,
            hidden_kinds,
            rules: self.rules,
            ops: self.ops,
            fields: self.fields,
            program: self.program,
            messages: self.messages,
            templates: self.templates,
            graphs: self.graphs,
            doc_kinds: self.doc_kinds,
            prose: self.prose,
            code,
            defines,
            item_skip,
            recover,
            unknown: spec
                .unknown
                .unwrap_or_else(|| "`{text}` has no meaning here".to_owned()),
            overrides,
            runtime,
            exposes: spec.builtins,
            item_rules,
            template_depth,
            graph_depth,
        })
    }

    fn tokens_of(&mut self, spec: &Spec) {
        for token in &spec.tokens {
            if !valid_name(&token.name) || RESERVED.contains(&token.name.as_str()) {
                self.problem(
                    token.span.clone(),
                    format!("`{}` cannot name a token", token.name),
                );
                continue;
            }
            if self.token_index.contains_key(&token.name) {
                self.problem(
                    token.span.clone(),
                    format!("`{}` is a token twice", token.name),
                );
                continue;
            }
            if self.tokens.len() >= 64 {
                self.problem(token.span.clone(), "a grammar has at most 64 tokens");
                continue;
            }
            let built = meta::Regex::builder()
                .configure(
                    meta::Config::new()
                        .nfa_size_limit(Some(1 << 20))
                        .hybrid_cache_capacity(1 << 21),
                )
                .build(&token.pattern);
            let regex = match built {
                Ok(regex) => regex,
                Err(e) => {
                    self.problem(
                        token.pattern_span.clone(),
                        format!("this pattern does not read: {e}"),
                    );
                    continue;
                }
            };
            if regex.is_match(Input::new("").anchored(Anchored::Yes)) {
                self.problem(
                    token.pattern_span.clone(),
                    "this pattern matches no text at all; a token is never empty",
                );
                continue;
            }
            let kind = Kind::try_from(self.tokens.len()).unwrap_or(0);
            self.token_index.insert(token.name.clone(), kind);
            let description = token.description.clone().unwrap_or_else(|| {
                let article = if token.name.starts_with(['a', 'e', 'i', 'o', 'u']) {
                    "an"
                } else {
                    "a"
                };
                format!("{article} {}", token.name)
            });
            self.tokens.push(TokenDef {
                regex,
                class: token.class,
                description,
                message: token.message.clone(),
            });
        }
    }

    fn intern_literal(&mut self, text: &str) -> Kind {
        if let Some(&k) = self.literal_index.get(text) {
            return k;
        }
        let keyword = self.tokens.iter().any(|t| {
            t.class == Class::Name
                && t.regex
                    .search(&Input::new(text).anchored(Anchored::Yes))
                    .is_some_and(|m| m.end() == text.len())
        });
        let kind = Kind::try_from(self.tokens.len() + self.literals.len()).unwrap_or(UNKNOWN);
        self.literal_index.insert(text.to_owned(), kind);
        self.literals.push(Literal {
            text: text.to_owned(),
            keyword,
        });
        kind
    }

    fn field(&mut self, name: &str) -> u16 {
        if let Some(i) = self.fields.iter().position(|f| f == name) {
            return u16::try_from(i).unwrap_or(0);
        }
        self.fields.push(name.to_owned());
        u16::try_from(self.fields.len() - 1).unwrap_or(0)
    }

    fn resolve(&mut self, pat: &Pat) {
        let mut stack = vec![pat];
        while let Some(p) = stack.pop() {
            match p {
                Pat::Ref(name, span) => {
                    if let Some(&k) = self.token_index.get(name) {
                        let class = self.tokens[usize::from(k)].class;
                        if matches!(class, Class::Skip | Class::Comment) {
                            self.problem(
                                span.clone(),
                                format!(
                                    "`{name}` is never seen by the rules; it is a {} token",
                                    if class == Class::Skip {
                                        "skip"
                                    } else {
                                        "comment"
                                    }
                                ),
                            );
                        }
                    } else if !self.rule_index.contains_key(name) {
                        self.problem(span.clone(), format!("no rule or token `{name}`"));
                    }
                }
                Pat::Field(name, span, inner) => {
                    if !valid_field(name) || name == "it" {
                        self.problem(
                            span.clone(),
                            format!("`{name}` cannot name a field: use letters, digits and `_`, and not `it`"),
                        );
                    }
                    stack.push(inner);
                }
                Pat::Mode { tokens, inner, .. } => {
                    for (name, span) in tokens {
                        if !self.token_index.contains_key(name) {
                            self.problem(span.clone(), format!("no token `{name}`"));
                        }
                    }
                    stack.push(inner);
                }
                Pat::Seq(items, _) | Pat::Choice(items) => stack.extend(items),
                Pat::Opt(inner)
                | Pat::Star(inner, _)
                | Pat::Plus(inner, _)
                | Pat::Not(inner)
                | Pat::And(inner)
                | Pat::Expect(inner, _) => stack.push(inner),
                Pat::Sep(a, b, _) => {
                    stack.push(a);
                    stack.push(b);
                }
                Pat::Lit(..) | Pat::Eof | Pat::Fail(..) => {}
            }
        }
    }

    /// Refuse a loop that can read nothing, and a rule that can reach
    /// itself before reading anything: either would never end.
    fn check_loops(&mut self, specs: &BTreeMap<u16, &syntax::RuleSpec>) {
        // Which rules can read nothing, to a fixed point.
        let mut nullable = vec![false; self.rules.len()];
        loop {
            let mut changed = false;
            for (&id, rule) in specs {
                if nullable[usize::from(id)] {
                    continue;
                }
                let can = match &rule.body {
                    Body::Alts(alts) => alts.iter().any(|a| self.nullable(&a.pat, &nullable)),
                    Body::Operators { operand, .. } => self.nullable(operand, &nullable),
                };
                if can {
                    nullable[usize::from(id)] = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        // Loops whose body can read nothing.
        let mut loops = Vec::new();
        for rule in specs.values() {
            let mut stack: Vec<&Pat> = match &rule.body {
                Body::Alts(alts) => alts.iter().map(|a| &a.pat).collect(),
                Body::Operators { operand, levels } => std::iter::once(operand)
                    .chain(levels.iter().flat_map(|l| l.ops.iter().map(|o| &o.pat)))
                    .collect(),
            };
            while let Some(p) = stack.pop() {
                match p {
                    Pat::Star(inner, span) | Pat::Plus(inner, span) => {
                        if self.nullable(inner, &nullable) {
                            loops.push(span.clone());
                        }
                        stack.push(inner);
                    }
                    Pat::Sep(a, _, span) => {
                        if self.nullable(a, &nullable) {
                            loops.push(span.clone());
                        }
                        stack.push(a);
                    }
                    Pat::Seq(items, _) | Pat::Choice(items) => stack.extend(items),
                    Pat::Opt(inner)
                    | Pat::Not(inner)
                    | Pat::And(inner)
                    | Pat::Expect(inner, _)
                    | Pat::Field(_, _, inner)
                    | Pat::Mode { inner, .. } => stack.push(inner),
                    Pat::Lit(..) | Pat::Ref(..) | Pat::Eof | Pat::Fail(..) => {}
                }
            }
        }
        for span in loops {
            self.problem(
                span,
                "this repeats something that can read nothing, so it would repeat forever",
            );
        }
        // Rules each rule may call before reading anything.
        let mut first: Vec<Vec<u16>> = vec![Vec::new(); self.rules.len()];
        for (&id, rule) in specs {
            let pats: Vec<&Pat> = match &rule.body {
                Body::Alts(alts) => alts.iter().map(|a| &a.pat).collect(),
                Body::Operators { operand, .. } => vec![operand],
            };
            for p in pats {
                self.first_calls(p, &nullable, &mut first[usize::from(id)]);
            }
        }
        for (&id, rule) in specs {
            // Can `id` reach itself through first calls?
            let mut seen = HashSet::new();
            let mut stack = first[usize::from(id)].clone();
            while let Some(r) = stack.pop() {
                if !self.tick() {
                    break;
                }
                if r == id {
                    self.problem(
                        rule.span.clone(),
                        format!("`{}` can come back to itself before reading anything, which never ends: read something first, or use `operators`", rule.name),
                    );
                    break;
                }
                if seen.insert(r) {
                    stack.extend(first[usize::from(r)].iter().copied());
                }
            }
        }
    }

    /// One step of work; `false` once there have been too many.
    fn tick(&self) -> bool {
        let work = self.work.get() + 1;
        self.work.set(work);
        work <= MAX_WORK
    }

    fn over(&self) -> bool {
        self.work.get() > MAX_WORK
    }

    fn nullable(&self, pat: &Pat, rules: &[bool]) -> bool {
        if !self.tick() {
            return false;
        }
        match pat {
            Pat::Lit(..) | Pat::Fail(..) => false,
            Pat::Ref(name, _) => self
                .rule_index
                .get(name)
                .is_some_and(|&r| rules[usize::from(r)]),
            Pat::Eof | Pat::Opt(_) | Pat::Star(..) | Pat::Not(_) | Pat::And(_) | Pat::Sep(..) => {
                true
            }
            Pat::Seq(items, _) => items.iter().all(|p| self.nullable(p, rules)),
            Pat::Choice(items) => items.iter().any(|p| self.nullable(p, rules)),
            Pat::Plus(inner, _)
            | Pat::Field(_, _, inner)
            | Pat::Expect(inner, _)
            | Pat::Mode { inner, .. } => self.nullable(inner, rules),
        }
    }

    fn first_calls(&self, pat: &Pat, nullable: &[bool], out: &mut Vec<u16>) {
        if !self.tick() {
            return;
        }
        match pat {
            Pat::Ref(name, _) => {
                if let Some(&r) = self.rule_index.get(name) {
                    out.push(r);
                }
            }
            Pat::Seq(items, _) => {
                for p in items {
                    self.first_calls(p, nullable, out);
                    if !self.nullable(p, nullable) {
                        break;
                    }
                }
            }
            Pat::Choice(items) => {
                for p in items {
                    self.first_calls(p, nullable, out);
                }
            }
            Pat::Opt(inner)
            | Pat::Star(inner, _)
            | Pat::Plus(inner, _)
            | Pat::Not(inner)
            | Pat::And(inner)
            | Pat::Field(_, _, inner)
            | Pat::Expect(inner, _)
            | Pat::Mode { inner, .. } => self.first_calls(inner, nullable, out),
            Pat::Sep(a, _, _) => self.first_calls(a, nullable, out),
            Pat::Lit(..) | Pat::Eof | Pat::Fail(..) => {}
        }
    }

    fn here(&self) -> u32 {
        u32::try_from(self.program.len()).unwrap_or(u32::MAX)
    }

    fn emit(&mut self, op: Op) -> usize {
        if self.program.len() >= MAX_PROGRAM {
            // The grammar is refused; nothing more is needed of the program.
            self.too_big = true;
            return self.program.len() - 1;
        }
        self.program.push(op);
        self.program.len() - 1
    }

    /// Point the jump at `at` to `target`.
    fn patch(&mut self, at: usize, target: u32) {
        self.program[at] = match self.program[at] {
            Op::Choice(_) => Op::Choice(target),
            Op::Commit(_) => Op::Commit(target),
            Op::PartialCommit(_) => Op::PartialCommit(target),
            Op::BackCommit(_) => Op::BackCommit(target),
            other => other,
        };
    }

    fn message(&mut self, text: &str) -> u16 {
        if let Some(i) = self.messages.iter().position(|m| m == text) {
            return u16::try_from(i).unwrap_or(0);
        }
        self.messages.push(text.to_owned());
        u16::try_from(self.messages.len() - 1).unwrap_or(0)
    }

    fn rule_code(&mut self, id: u16, spec: &syntax::RuleSpec) {
        match &spec.body {
            Body::Alts(alts) => {
                let hidden = self.rules[usize::from(id)].hidden;
                let mut ends = Vec::new();
                for (i, alt) in alts.iter().enumerate() {
                    let last = i + 1 == alts.len();
                    let choice = (!last).then(|| self.emit(Op::Choice(0)));
                    self.pat(&alt.pat);
                    self.alt_template(id, hidden, alt);
                    if let Some(choice) = choice {
                        ends.push(self.emit(Op::Commit(0)));
                        let next = self.here();
                        self.patch(choice, next);
                    }
                }
                let end = self.here();
                for at in ends {
                    self.patch(at, end);
                }
                self.emit(Op::Return);
            }
            Body::Operators { operand, levels } => self.operators_code(id, spec, operand, levels),
        }
    }

    /// An operator table: an operand, then operators and their operands,
    /// put together by precedence when the tree is made.
    fn operators_code(
        &mut self,
        id: u16,
        spec: &syntax::RuleSpec,
        operand: &Pat,
        levels: &[syntax::Level],
    ) {
        if self.count(operand, false, &mut Vec::new()) != Some((1, 1)) {
            self.problem(
                spec.span.clone(),
                "an operator's operand reads one value: a rule, or a token",
            );
        }
        self.emit(Op::PrecOpen);
        self.pat(operand);
        self.emit(Op::OperandEnd);
        let exit = self.emit(Op::Choice(0));
        let top = self.here();
        self.emit(Op::Quiet);
        let all: Vec<(u16, Assoc, &Alt)> = levels
            .iter()
            .enumerate()
            .flat_map(|(prec, level)| {
                level
                    .ops
                    .iter()
                    .map(move |op| (u16::try_from(prec).unwrap_or(0), level.assoc, op))
            })
            .collect();
        let mut ends = Vec::new();
        for (i, (prec, assoc, alt)) in all.iter().enumerate() {
            let last = i + 1 == all.len();
            let choice = (!last).then(|| self.emit(Op::Choice(0)));
            // Quiet until the operator's first token reads: a
            // failure to read an operator is "an operator".
            match &alt.pat {
                Pat::Seq(items, cut) if !items.is_empty() => {
                    self.pat(&items[0]);
                    self.emit(Op::Unquiet);
                    let rest = items[1..].to_vec();
                    self.pat(&Pat::Seq(rest, cut.map(|c| c.saturating_sub(1))));
                }
                other => {
                    self.pat(other);
                    self.emit(Op::Unquiet);
                }
            }
            let template = alt
                .template
                .as_ref()
                .map_or(0, |t| self.template(id, t, &alt.pat, true));
            let op = u16::try_from(self.ops.len()).unwrap_or(0);
            self.ops.push(OpInfo {
                assoc: *assoc,
                prec: *prec,
                template,
                rule: id,
            });
            self.emit(Op::Operator(op));
            self.emit(Op::Level);
            if *assoc != Assoc::Postfix {
                // After an operator, its operand must follow.
                let abort = self.emit(Op::Choice(0));
                self.pat(operand);
                self.emit(Op::OperandEnd);
                let ok = self.emit(Op::Commit(0));
                let at = self.here();
                self.patch(abort, at);
                self.emit(Op::AbortFurthest);
                let after = self.here();
                self.patch(ok, after);
            }
            if let Some(choice) = choice {
                ends.push(self.emit(Op::Commit(0)));
                let next = self.here();
                self.patch(choice, next);
            }
        }
        let next = self.here();
        for at in ends {
            self.patch(at, next);
        }
        self.emit(Op::PartialCommit(top));
        let out = self.here();
        self.patch(exit, out);
        self.emit(Op::NoteOperator);
        self.emit(Op::PrecClose);
        self.emit(Op::Return);
    }

    fn alt_template(&mut self, rule: u16, hidden: bool, alt: &Alt) {
        if hidden && (alt.template.is_some() || alt.graph.is_some()) {
            self.problem(
                alt.span.clone(),
                "a rule whose name starts with `_` makes no node, so it has no template",
            );
            return;
        }
        if let Some(graph) = &alt.graph {
            let id = if let Some(t) = &alt.template {
                self.template(rule, t, &alt.pat, false)
            } else {
                self.templates.push(Tpl::empty());
                self.graphs.push(None);
                u16::try_from(self.templates.len() - 1).unwrap_or(0)
            };
            self.graph(id, graph, &alt.pat);
            self.emit(Op::Template(id));
            return;
        }
        match &alt.template {
            Some(t) => {
                let id = self.template(rule, t, &alt.pat, false);
                self.emit(Op::Template(id));
            }
            None if !hidden
                && !self.documents
                && !matches!(
                    self.count(&alt.pat, false, &mut Vec::new()),
                    Some((1, 1)) | None
                ) =>
            {
                let name = self.rules[usize::from(rule)].name.clone();
                self.problem(
                    alt.span.clone(),
                    format!("give this choice of `{name}` a template with `=>`: it does not read just one thing"),
                );
            }
            None => {}
        }
    }

    fn template(&mut self, rule: u16, sexpr: &Sexpr, pat: &Pat, operator: bool) -> u16 {
        let mut allowed = HashSet::new();
        self.fields_in(pat, &mut allowed, &mut HashSet::new(), 0);
        if operator {
            allowed.insert("left".to_owned());
            allowed.insert("right".to_owned());
        }
        let compiled = compile_template(sexpr, &allowed, &mut self.fields, &self.rule_names);
        let tpl = match compiled {
            Ok(tpl) => tpl,
            Err(problems) => {
                self.problems.extend(problems);
                Tpl::empty()
            }
        };
        if tpl.defines() {
            self.rules[usize::from(rule)].defines = true;
        }
        self.templates.push(tpl);
        self.graphs.push(None);
        u16::try_from(self.templates.len() - 1).unwrap_or(0)
    }

    /// Compile the document template of the choice whose template is `id`.
    fn graph(&mut self, id: u16, sexpr: &Sexpr, pat: &Pat) {
        let mut allowed = HashSet::new();
        self.fields_in(pat, &mut allowed, &mut HashSet::new(), 0);
        let compiled = graph::compile(
            sexpr,
            &allowed,
            &mut self.fields,
            &self.rule_names,
            &self.language,
            self.prose,
            &mut self.doc_kinds,
        );
        match compiled {
            Ok(tpl) => self.graphs[usize::from(id)] = Some(tpl),
            Err(problems) => self.problems.extend(problems),
        }
    }

    #[allow(clippy::too_many_lines)] // One arm per kind of pattern.
    fn pat(&mut self, pat: &Pat) {
        if self.too_big {
            return;
        }
        match pat {
            Pat::Lit(text) => {
                let k = self.literal_index.get(text).copied().unwrap_or(UNKNOWN);
                self.emit(Op::Tok(k));
            }
            Pat::Ref(name, _) => {
                if let Some(&k) = self.token_index.get(name) {
                    self.emit(Op::Tok(k));
                } else if let Some(&r) = self.rule_index.get(name) {
                    self.emit(Op::Call(r));
                }
            }
            Pat::Eof => {
                self.emit(Op::Eof);
            }
            Pat::Seq(items, cut) => {
                let split = cut.unwrap_or(items.len()).min(items.len());
                for p in &items[..split] {
                    self.pat(p);
                }
                if cut.is_some() {
                    let abort = self.emit(Op::Choice(0));
                    for p in &items[split..] {
                        self.pat(p);
                    }
                    let ok = self.emit(Op::Commit(0));
                    let at = self.here();
                    self.patch(abort, at);
                    self.emit(Op::AbortFurthest);
                    let after = self.here();
                    self.patch(ok, after);
                }
            }
            Pat::Choice(items) => {
                let mut ends = Vec::new();
                for (i, p) in items.iter().enumerate() {
                    let last = i + 1 == items.len();
                    let choice = (!last).then(|| self.emit(Op::Choice(0)));
                    self.pat(p);
                    if let Some(choice) = choice {
                        ends.push(self.emit(Op::Commit(0)));
                        let next = self.here();
                        self.patch(choice, next);
                    }
                }
                let end = self.here();
                for at in ends {
                    self.patch(at, end);
                }
            }
            Pat::Opt(inner) => {
                let choice = self.emit(Op::Choice(0));
                self.pat(inner);
                let commit = self.emit(Op::Commit(0));
                let end = self.here();
                self.patch(choice, end);
                self.patch(commit, end);
            }
            Pat::Star(inner, _) => {
                let choice = self.emit(Op::Choice(0));
                let top = self.here();
                self.pat(inner);
                self.emit(Op::PartialCommit(top));
                let end = self.here();
                self.patch(choice, end);
            }
            Pat::Plus(inner, span) => {
                self.pat(inner);
                self.pat(&Pat::Star(inner.clone(), span.clone()));
            }
            Pat::Not(inner) => {
                let choice = self.emit(Op::Choice(0));
                self.emit(Op::Quiet);
                self.pat(inner);
                self.emit(Op::FailTwice);
                let end = self.here();
                self.patch(choice, end);
            }
            Pat::And(inner) => {
                let choice = self.emit(Op::Choice(0));
                self.emit(Op::Quiet);
                self.pat(inner);
                let back = self.emit(Op::BackCommit(0));
                let fail = self.here();
                self.emit(Op::Fail);
                let end = self.here();
                self.patch(choice, fail);
                self.patch(back, end);
            }
            Pat::Field(name, _, inner) => {
                let id = self.field(name);
                self.emit(Op::FieldPush(id));
                self.pat(inner);
                self.emit(Op::FieldPop);
            }
            Pat::Fail(message) => {
                let m = self.message(message);
                self.emit(Op::Message(m));
            }
            Pat::Expect(inner, message) => {
                let m = self.message(message);
                let choice = self.emit(Op::Choice(0));
                self.pat(inner);
                let commit = self.emit(Op::Commit(0));
                let abort = self.here();
                self.emit(Op::Abort(m));
                let end = self.here();
                self.patch(choice, abort);
                self.patch(commit, end);
            }
            Pat::Sep(item, between, span) => {
                let rest = Pat::Star(
                    Box::new(Pat::Seq(vec![(**between).clone(), (**item).clone()], None)),
                    span.clone(),
                );
                let whole = Pat::Opt(Box::new(Pat::Seq(vec![(**item).clone(), rest], None)));
                self.pat(&whole);
            }
            Pat::Mode {
                skip,
                tokens,
                inner,
            } => {
                let bits = tokens
                    .iter()
                    .filter_map(|(n, _)| self.token_index.get(n))
                    .fold(0u64, |b, &k| b | (1 << k));
                let (on, off) = if *skip { (bits, 0) } else { (0, bits) };
                self.emit(Op::ModePush(on, off));
                self.pat(inner);
                self.emit(Op::ModePop);
            }
        }
    }

    /// How many values `pat` yields (see [`Count`]).
    fn count(&self, pat: &Pat, in_field: bool, visiting: &mut Vec<u16>) -> Count {
        if !self.tick() {
            return None;
        }
        let add = |a: (u32, u32), b: (u32, u32)| (a.0.saturating_add(b.0), a.1.saturating_add(b.1));
        match pat {
            Pat::Lit(..) => Some(if in_field { (1, 1) } else { (0, 0) }),
            Pat::Eof | Pat::Not(_) | Pat::And(_) => Some((0, 0)),
            Pat::Fail(..) => None,
            Pat::Ref(name, _) => {
                if self.token_index.contains_key(name) {
                    return Some((1, 1));
                }
                let &r = self.rule_index.get(name)?;
                let rule = &self.rules[usize::from(r)];
                if !rule.hidden || rule.operators {
                    return Some((1, 1));
                }
                if let Some(&known) = self.counted.borrow().get(&(r, in_field)) {
                    return known;
                }
                if visiting.contains(&r) || visiting.len() > MAX_HIDDEN_CHAIN {
                    return Some((0, u32::MAX));
                }
                visiting.push(r);
                let counted = self.hidden_bodies.get(&r).and_then(|pats| {
                    pats.iter()
                        .filter_map(|p| self.count(p, in_field, visiting))
                        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
                });
                visiting.pop();
                self.counted.borrow_mut().insert((r, in_field), counted);
                counted
            }
            Pat::Seq(items, _) => {
                let mut total = (0, 0);
                for p in items {
                    total = add(total, self.count(p, in_field, visiting)?);
                }
                Some(total)
            }
            Pat::Choice(items) => items
                .iter()
                .filter_map(|p| self.count(p, in_field, visiting))
                .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))),
            Pat::Opt(inner) => self.count(inner, in_field, visiting).map(|(_, hi)| (0, hi)),
            Pat::Star(inner, _) => self
                .count(inner, in_field, visiting)
                .map(|(_, hi)| (0, if hi == 0 { 0 } else { u32::MAX })),
            Pat::Plus(inner, _) => self
                .count(inner, in_field, visiting)
                .map(|(lo, hi)| (lo, if hi == 0 { 0 } else { u32::MAX })),
            Pat::Field(_, _, inner) => self.count(inner, true, visiting),
            Pat::Expect(inner, _) | Pat::Mode { inner, .. } => {
                self.count(inner, in_field, visiting)
            }
            Pat::Sep(item, _, _) => self
                .count(item, in_field, visiting)
                .map(|(_, hi)| (0, if hi == 0 { 0 } else { u32::MAX })),
        }
    }

    /// The names of the fields `pat` reads, through hidden rules: each
    /// hidden rule once (`seen`), to a chain `depth` deep.
    fn fields_in(
        &self,
        pat: &Pat,
        out: &mut HashSet<String>,
        seen: &mut HashSet<u16>,
        depth: usize,
    ) {
        if !self.tick() {
            return;
        }
        match pat {
            Pat::Field(name, _, inner) => {
                out.insert(name.clone());
                self.fields_in(inner, out, seen, depth);
            }
            Pat::Ref(name, _) => {
                if let Some(&r) = self.rule_index.get(name)
                    && depth < MAX_HIDDEN_CHAIN
                    && let Some(pats) = self.hidden_bodies.get(&r)
                    && seen.insert(r)
                {
                    for p in pats {
                        self.fields_in(p, out, seen, depth + 1);
                    }
                }
            }
            Pat::Seq(items, _) | Pat::Choice(items) => {
                for p in items {
                    self.fields_in(p, out, seen, depth);
                }
            }
            Pat::Opt(i)
            | Pat::Star(i, _)
            | Pat::Plus(i, _)
            | Pat::Not(i)
            | Pat::And(i)
            | Pat::Expect(i, _)
            | Pat::Mode { inner: i, .. } => self.fields_in(i, out, seen, depth),
            Pat::Sep(a, b, _) => {
                self.fields_in(a, out, seen, depth);
                self.fields_in(b, out, seen, depth);
            }
            Pat::Lit(..) | Pat::Eof | Pat::Fail(..) => {}
        }
    }

    /// The fields of a rule that carry into the graph, and their types.
    fn attributes(
        &mut self,
        id: u16,
        spec: &syntax::RuleSpec,
        specs: &BTreeMap<u16, &syntax::RuleSpec>,
    ) {
        if self.rules[usize::from(id)].hidden {
            return;
        }
        // field → (literal, token, node, repeated)
        let mut found: BTreeMap<String, (bool, bool, bool, bool)> = BTreeMap::new();
        let mut seen = HashSet::new();
        let pats: Vec<&Pat> = match &spec.body {
            Body::Alts(alts) => alts.iter().map(|a| &a.pat).collect(),
            Body::Operators { .. } => Vec::new(),
        };
        for p in pats {
            self.field_kinds(p, None, false, specs, (&mut seen, 0), &mut found);
        }
        let mut attributes = Vec::new();
        for (name, (literal, token, node, repeated)) in found {
            if node || !(literal || token) {
                continue;
            }
            let ty = if token {
                if repeated {
                    FieldType::StringList
                } else {
                    FieldType::String
                }
            } else {
                FieldType::Bool
            };
            let f = self.field(&name);
            attributes.push((f, ty));
        }
        self.rules[usize::from(id)].attributes = attributes;
    }

    #[allow(clippy::type_complexity)]
    fn field_kinds(
        &self,
        pat: &Pat,
        field: Option<&str>,
        repeated: bool,
        specs: &BTreeMap<u16, &syntax::RuleSpec>,
        (seen, depth): (&mut HashSet<(u16, Option<String>, bool)>, usize),
        found: &mut BTreeMap<String, (bool, bool, bool, bool)>,
    ) {
        if !self.tick() {
            return;
        }
        let mut note = |name: &str, lit: bool, tok: bool, node: bool| {
            let e = found.entry(name.to_owned()).or_default();
            e.0 |= lit;
            e.1 |= tok;
            e.2 |= node;
            e.3 |= repeated;
        };
        match pat {
            Pat::Lit(..) => {
                if let Some(f) = field {
                    note(f, true, false, false);
                }
            }
            Pat::Ref(name, _) => {
                if self.token_index.contains_key(name) {
                    if let Some(f) = field {
                        note(f, false, true, false);
                    }
                } else if let Some(&r) = self.rule_index.get(name) {
                    let rule = &self.rules[usize::from(r)];
                    if rule.hidden && !rule.operators {
                        // Each hidden rule once in each place it may be.
                        if depth >= MAX_HIDDEN_CHAIN
                            || !seen.insert((r, field.map(str::to_owned), repeated))
                        {
                            return;
                        }
                        if let Some(spec) = specs.get(&r)
                            && let Body::Alts(alts) = &spec.body
                        {
                            for a in alts {
                                self.field_kinds(
                                    &a.pat,
                                    field,
                                    repeated,
                                    specs,
                                    (&mut *seen, depth + 1),
                                    found,
                                );
                            }
                        }
                    } else if let Some(f) = field {
                        note(f, false, false, true);
                    }
                }
            }
            Pat::Field(name, _, inner) => {
                self.field_kinds(
                    inner,
                    Some(name),
                    repeated,
                    specs,
                    (&mut *seen, depth),
                    found,
                );
            }
            Pat::Seq(items, _) | Pat::Choice(items) => {
                for p in items {
                    self.field_kinds(p, field, repeated, specs, (&mut *seen, depth), found);
                }
            }
            Pat::Star(inner, _) | Pat::Plus(inner, _) => {
                self.field_kinds(inner, field, true, specs, (&mut *seen, depth), found);
            }
            Pat::Sep(a, b, _) => {
                self.field_kinds(a, field, true, specs, (&mut *seen, depth), found);
                self.field_kinds(b, field, true, specs, (&mut *seen, depth), found);
            }
            Pat::Opt(inner) | Pat::Expect(inner, _) | Pat::Mode { inner, .. } => {
                self.field_kinds(inner, field, repeated, specs, (&mut *seen, depth), found);
            }
            Pat::Not(_) | Pat::And(_) | Pat::Eof | Pat::Fail(..) => {}
        }
    }

    /// The rules an item can be a node of.
    fn item_rules(&self, item: u16, specs: &BTreeMap<u16, &syntax::RuleSpec>) -> Vec<u16> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = vec![item];
        while let Some(r) = stack.pop() {
            if !seen.insert(r) {
                continue;
            }
            let rule = &self.rules[usize::from(r)];
            if !rule.hidden || rule.operators {
                out.push(r);
                continue;
            }
            let Some(spec) = specs.get(&r) else { continue };
            let Body::Alts(alts) = &spec.body else {
                continue;
            };
            let mut pats: Vec<&Pat> = alts.iter().map(|a| &a.pat).collect();
            while let Some(p) = pats.pop() {
                match p {
                    Pat::Ref(name, _) => {
                        if let Some(&r) = self.rule_index.get(name) {
                            stack.push(r);
                        }
                    }
                    Pat::Seq(items, _) | Pat::Choice(items) => pats.extend(items),
                    Pat::Opt(i)
                    | Pat::Star(i, _)
                    | Pat::Plus(i, _)
                    | Pat::Field(_, _, i)
                    | Pat::Expect(i, _)
                    | Pat::Mode { inner: i, .. } => pats.push(i),
                    Pat::Sep(a, b, _) => {
                        pats.push(a);
                        pats.push(b);
                    }
                    _ => {}
                }
            }
        }
        out.sort_unstable();
        out
    }

    /// The runtime, read and checked on its own.
    fn runtime(&mut self, spec: &Spec) -> Vec<Sexpr> {
        let Some((text, at)) = &spec.runtime else {
            return Vec::new();
        };
        let to_file = |span: &Span| {
            span.start.saturating_sub(RUNTIME_BASE) + at..span.end.saturating_sub(RUNTIME_BASE) + at
        };
        let (items, read) = liminal_ir::sexpr::read(text, RUNTIME_BASE);
        for p in read {
            self.problem(to_file(&p.span), format!("in the runtime: {}", p.message));
        }
        let exposes: Option<Vec<&str>> = spec
            .builtins
            .as_ref()
            .map(|b| b.iter().map(String::as_str).collect());
        let checked = liminal_ir::check(
            &[Unit {
                items: &items,
                builtin: true,
                exposes: exposes.as_deref(),
            }],
            &liminal_ir::Options {
                name: "runtime".to_owned(),
                line_of: &|_| 0,
            },
        );
        for p in checked.problems {
            self.problem(to_file(&p.span), format!("in the runtime: {}", p.message));
        }
        if let Some(builtins) = &spec.builtins {
            for name in builtins {
                if checked.module.function(name).is_none()
                    && !checked.module.globals.iter().any(|g| &g.name == name)
                {
                    self.problem(
                        to_file(&(RUNTIME_BASE..RUNTIME_BASE)),
                        format!("the runtime has no `{name}` to expose"),
                    );
                }
            }
        }
        items
    }
}

fn literals_of(pat: &Pat, out: &mut Vec<String>) {
    let mut stack = vec![pat];
    while let Some(p) = stack.pop() {
        match p {
            Pat::Lit(text) => out.push(text.clone()),
            Pat::Seq(items, _) | Pat::Choice(items) => stack.extend(items),
            Pat::Opt(i)
            | Pat::Star(i, _)
            | Pat::Plus(i, _)
            | Pat::Not(i)
            | Pat::And(i)
            | Pat::Field(_, _, i)
            | Pat::Expect(i, _)
            | Pat::Mode { inner: i, .. } => stack.push(i),
            Pat::Sep(a, b, _) => {
                stack.push(a);
                stack.push(b);
            }
            Pat::Ref(..) | Pat::Eof | Pat::Fail(..) => {}
        }
    }
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn valid_field(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
