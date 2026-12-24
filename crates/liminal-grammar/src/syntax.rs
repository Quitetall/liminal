//! Reading a grammar file into its declarations: tokens, rules and their
//! templates, messages and the runtime. Nothing is resolved here; see
//! `compile`.

use std::ops::Range;

use liminal_ir::Sexpr;

use crate::GrammarProblem;

pub(crate) type Span = Range<usize>;

/// What a token is to the rules and to the IR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    /// Seen by the rules; an atom in the IR.
    Plain,
    /// Not seen by the rules.
    Skip,
    /// Not seen by the rules, and shown as a comment.
    Comment,
    /// A name in the IR.
    Name,
    /// A number in the IR.
    Number,
    /// A string in the IR, its escapes read.
    Str,
    /// A mistake wherever it is.
    Error,
}

pub(crate) struct TokenSpec {
    pub name: String,
    pub span: Span,
    pub pattern: String,
    pub pattern_span: Span,
    pub class: Class,
    pub description: Option<String>,
    pub message: Option<String>,
}

/// A parsing expression.
#[derive(Debug, Clone)]
pub(crate) enum Pat {
    Lit(String),
    Ref(String, Span),
    Eof,
    /// Items in order; those from the index on are committed to.
    Seq(Vec<Pat>, Option<usize>),
    Choice(Vec<Pat>),
    Opt(Box<Pat>),
    Star(Box<Pat>, Span),
    Plus(Box<Pat>, Span),
    Not(Box<Pat>),
    And(Box<Pat>),
    Field(String, Span, Box<Pat>),
    Fail(String),
    Expect(Box<Pat>, String),
    Sep(Box<Pat>, Box<Pat>, Span),
    Mode {
        skip: bool,
        tokens: Vec<(String, Span)>,
        inner: Box<Pat>,
    },
}

pub(crate) struct Alt {
    pub pat: Pat,
    /// What it means as IR: the template after `=>`.
    pub template: Option<Sexpr>,
    /// What it is in the document: the template after `->`.
    pub graph: Option<Sexpr>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Assoc {
    Left,
    Right,
    Postfix,
}

pub(crate) struct Level {
    pub assoc: Assoc,
    pub ops: Vec<Alt>,
}

pub(crate) enum Body {
    Alts(Vec<Alt>),
    Operators { operand: Pat, levels: Vec<Level> },
}

pub(crate) struct RuleSpec {
    pub name: String,
    pub span: Span,
    pub body: Body,
}

#[derive(Default)]
pub(crate) struct Spec {
    pub language: Option<(String, Span)>,
    pub version: Option<(String, Span)>,
    pub summary: Option<String>,
    pub extensions: Vec<String>,
    pub items: Option<(String, Span)>,
    pub item_skip: Vec<(String, Span)>,
    pub recover: Vec<(String, Span)>,
    pub tokens: Vec<TokenSpec>,
    pub unknown: Option<String>,
    pub messages: Vec<(String, String, Span)>,
    pub builtins: Option<Vec<String>>,
    /// The runtime's IR text and where it starts in the file.
    pub runtime: Option<(String, usize)>,
    pub rules: Vec<RuleSpec>,
    /// The schema the document templates make nodes of, besides the
    /// language's own: `schema prose`.
    pub schema: Option<(String, Span)>,
    /// Names `@use` finds in every file: `define NAME "text"`.
    pub defines: Vec<(String, String, Span)>,
}

/// Words a rule or token may not be called, as they mean something in a
/// rule.
pub(crate) const RESERVED: [&str; 10] = [
    "left",
    "right",
    "postfix",
    "operators",
    "eof",
    "fail",
    "expect",
    "sep",
    "skip",
    "keep",
];

#[derive(Debug, Clone)]
enum T {
    Word(String),
    Str(String),
    Regex(String),
    Punct(&'static str),
    Template(Sexpr),
    /// A document template, after `->`.
    Graph(Sexpr),
    Runtime(String, usize),
}

#[derive(Debug, Clone)]
struct Tk {
    t: T,
    span: Span,
    /// The token starts a line, with nothing before it: a declaration.
    first: bool,
}

const PUNCT: [&str; 14] = [
    "=>", "->", "=", "|", "(", ")", "?", "*", "+", "!", "&", "~", ":", ",",
];

/// Read the declarations of `text`.
pub(crate) fn read(text: &str) -> (Spec, Vec<GrammarProblem>) {
    let (tokens, mut problems) = tokens(text);
    let mut spec = Spec::default();
    let mut at = 0;
    while at < tokens.len() {
        let end = tokens[at + 1..]
            .iter()
            .position(|t| t.first)
            .map_or(tokens.len(), |i| at + 1 + i);
        let mut d = Decl {
            tokens: &tokens[at..end],
            at: 0,
            problems: &mut problems,
            depth: 0,
        };
        d.declaration(&mut spec);
        at = end;
    }
    (spec, problems)
}

fn is_word_start(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')
}

/// The tokens of a grammar file.
#[allow(clippy::too_many_lines)] // One `match` over what a token starts with.
fn tokens(text: &str) -> (Vec<Tk>, Vec<GrammarProblem>) {
    let bytes = text.as_bytes();
    let mut out: Vec<Tk> = Vec::new();
    let mut problems = Vec::new();
    let mut i = 0;
    let mut line_start = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let start = i;
        let first = start == line_start;
        let t = match b {
            b'\n' => {
                i += 1;
                line_start = i;
                continue;
            }
            b' ' | b'\t' | b'\r' => {
                i += 1;
                continue;
            }
            b'#' => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'"' => {
                let (value, end) = string(text, i, &mut problems);
                i = end;
                T::Str(value)
            }
            b'/' => {
                i += 1;
                let mut value = String::new();
                loop {
                    let Some(ch) = text[i..].chars().next() else {
                        problems.push(GrammarProblem::new(
                            start..i,
                            "this pattern is never closed with `/`",
                        ));
                        break;
                    };
                    if ch == '\n' {
                        problems.push(GrammarProblem::new(
                            start..i,
                            "this pattern is never closed with `/` on its line",
                        ));
                        break;
                    }
                    i += ch.len_utf8();
                    match ch {
                        '/' => break,
                        '\\' if bytes.get(i) == Some(&b'/') => {
                            value.push('/');
                            i += 1;
                        }
                        _ => value.push(ch),
                    }
                }
                T::Regex(value)
            }
            b if is_word_start(b) => {
                while i < bytes.len() && is_word(bytes[i]) {
                    i += 1;
                }
                let word = &text[start..i];
                if first && word == "runtime" {
                    // The rest of the line and every line after it that
                    // starts with a space is IR.
                    let body_start = text[i..].find('\n').map_or(text.len(), |n| i + n + 1);
                    let mut end = body_start;
                    while end < text.len() {
                        let line_end = text[end..].find('\n').map_or(text.len(), |n| end + n + 1);
                        let line = &text[end..line_end];
                        let blank = line.trim().is_empty();
                        if !blank && !line.starts_with([' ', '\t']) {
                            break;
                        }
                        end = line_end;
                    }
                    let tail = text[i..body_start].trim();
                    if !tail.is_empty() && !tail.starts_with('#') {
                        problems.push(GrammarProblem::new(
                            i..body_start,
                            "the runtime starts on the next line",
                        ));
                    }
                    out.push(Tk {
                        t: T::Runtime(text[body_start..end].to_owned(), body_start),
                        span: start..i,
                        first,
                    });
                    i = end;
                    line_start = end;
                    continue;
                }
                T::Word(word.to_owned())
            }
            _ => {
                if let Some(p) = PUNCT.iter().find(|p| text[i..].starts_with(**p)) {
                    i += p.len();
                    if *p == "=>" || *p == "->" {
                        out.push(Tk {
                            t: T::Punct(p),
                            span: start..i,
                            first,
                        });
                        let (template, end) = template(text, i, p, &mut problems);
                        line_start = text[..end].rfind('\n').map_or(0, |n| n + 1);
                        if let Some(template) = template {
                            let span = template.span.clone();
                            out.push(Tk {
                                t: if *p == "=>" {
                                    T::Template(template)
                                } else {
                                    T::Graph(template)
                                },
                                span,
                                first: false,
                            });
                        }
                        i = end;
                        continue;
                    }
                    T::Punct(p)
                } else {
                    let ch = text[i..].chars().next().unwrap_or('\u{FFFD}');
                    i += ch.len_utf8();
                    problems.push(GrammarProblem::new(
                        start..i,
                        format!("`{ch}` has no meaning in a grammar file"),
                    ));
                    continue;
                }
            }
        };
        out.push(Tk {
            t,
            span: start..i,
            first,
        });
    }
    (out, problems)
}

/// The string that starts at `at` (a `"`), its escapes read, and where it
/// ends.
fn string(text: &str, at: usize, problems: &mut Vec<GrammarProblem>) -> (String, usize) {
    let mut i = at + 1;
    let mut value = String::new();
    loop {
        let Some(ch) = text[i..].chars().next() else {
            problems.push(GrammarProblem::new(
                at..i,
                "this string is never closed with `\"`",
            ));
            return (value, i);
        };
        if ch == '\n' {
            problems.push(GrammarProblem::new(
                at..i,
                "this string is never closed with `\"` on its line",
            ));
            return (value, i);
        }
        i += ch.len_utf8();
        match ch {
            '"' => return (value, i),
            '\\' => {
                let Some(next) = text[i..].chars().next() else {
                    continue;
                };
                i += next.len_utf8();
                match next {
                    'n' => value.push('\n'),
                    't' => value.push('\t'),
                    '\\' | '"' => value.push(next),
                    other => {
                        problems.push(GrammarProblem::new(
                            i - 1 - other.len_utf8()..i,
                            format!(
                                "`\\{other}` is not an escape: use `\\n`, `\\t`, `\\\\` or `\\\"`"
                            ),
                        ));
                    }
                }
            }
            _ => value.push(ch),
        }
    }
}

/// The template that follows `arrow` (`=>` or `->`) at `at`: one
/// s-expression, and where it ends.
fn template(
    text: &str,
    at: usize,
    arrow: &str,
    problems: &mut Vec<GrammarProblem>,
) -> (Option<Sexpr>, usize) {
    let bytes = text.as_bytes();
    let mut i = at;
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n') {
        i += 1;
    }
    let start = i;
    if bytes.get(i) == Some(&b'(') {
        let mut depth = 0usize;
        while i < bytes.len() {
            match bytes[i] {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        i += 1;
                        break;
                    }
                }
                b'"' => {
                    i += 1;
                    while i < bytes.len() && bytes[i] != b'"' {
                        if bytes[i] == b'\\' {
                            i += 1;
                        }
                        i += 1;
                    }
                }
                b'|' if bytes.get(i + 1) != Some(&b'|') => {
                    i += 1;
                    while i < bytes.len() && bytes[i] != b'|' {
                        if bytes[i] == b'\\' {
                            i += 1;
                        }
                        i += 1;
                    }
                }
                b'|' => i += 1,
                b';' => {
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                    continue;
                }
                _ => {}
            }
            i += 1;
        }
        if depth > 0 || i > bytes.len() {
            problems.push(GrammarProblem::new(
                start..start + 1,
                "this template is never closed with `)`",
            ));
            return (None, bytes.len());
        }
    } else {
        while i < bytes.len() && !matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n' | b'#') {
            i += 1;
        }
        if i == start {
            problems.push(GrammarProblem::new(
                start..start,
                format!("expected a template after `{arrow}`"),
            ));
            return (None, i);
        }
    }
    let i = i.min(bytes.len());
    let (mut items, read) = liminal_ir::sexpr::read(&text[start..i], start);
    problems.extend(
        read.into_iter()
            .map(|p| GrammarProblem::new(p.span, p.message)),
    );
    if items.len() != 1 {
        problems.push(GrammarProblem::new(
            start..i,
            "a template is one s-expression",
        ));
        return (None, i);
    }
    (items.pop(), i)
}

/// One declaration's tokens being read.
struct Decl<'t, 'p> {
    tokens: &'t [Tk],
    at: usize,
    problems: &'p mut Vec<GrammarProblem>,
    /// How deep the pattern being read nests.
    depth: usize,
}

/// The deepest a pattern nests: brackets, calls and prefixes.
const MAX_PATTERN_DEPTH: usize = 64;

/// Why reading a declaration stopped.
struct Stop;

impl Decl<'_, '_> {
    fn peek(&self) -> Option<&T> {
        self.tokens.get(self.at).map(|t| &t.t)
    }

    fn span(&self) -> Span {
        self.tokens.get(self.at).map_or_else(
            || {
                let end = self.tokens.last().map_or(0, |t| t.span.end);
                end..end
            },
            |t| t.span.clone(),
        )
    }

    fn fail<X>(&mut self, message: impl Into<String>) -> Result<X, Stop> {
        let span = self.span();
        self.problems.push(GrammarProblem::new(span, message));
        Err(Stop)
    }

    fn word(&mut self, what: &str) -> Result<(String, Span), Stop> {
        if let Some(T::Word(w)) = self.peek() {
            let w = w.clone();
            let span = self.span();
            self.at += 1;
            Ok((w, span))
        } else {
            self.fail(format!("expected {what}"))
        }
    }

    fn string(&mut self, what: &str) -> Result<String, Stop> {
        if let Some(T::Str(s)) = self.peek() {
            let s = s.clone();
            self.at += 1;
            Ok(s)
        } else {
            self.fail(format!("expected {what}, in quotes"))
        }
    }

    fn punct(&mut self, p: &str) -> bool {
        if matches!(self.peek(), Some(T::Punct(q)) if *q == p) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn at_punct(&self, p: &str) -> bool {
        matches!(self.peek(), Some(T::Punct(q)) if *q == p)
    }

    fn expect_punct(&mut self, p: &str) -> Result<(), Stop> {
        if self.punct(p) {
            Ok(())
        } else {
            self.fail(format!("expected `{p}`"))
        }
    }

    fn done(&mut self) {
        if self.at < self.tokens.len() {
            let span =
                self.tokens[self.at].span.start..self.tokens.last().map_or(0, |t| t.span.end);
            self.problems.push(GrammarProblem::new(
                span,
                "this is more than the declaration takes",
            ));
        }
    }

    fn declaration(&mut self, spec: &mut Spec) {
        let Some(first) = self.tokens.first() else {
            return;
        };
        let head = match &first.t {
            T::Word(w) => w.clone(),
            T::Runtime(text, at) => {
                if spec.runtime.is_some() {
                    self.problems.push(GrammarProblem::new(
                        first.span.clone(),
                        "a grammar has one runtime",
                    ));
                }
                spec.runtime = Some((text.clone(), *at));
                self.at = 1;
                self.done();
                return;
            }
            _ => {
                self.problems.push(GrammarProblem::new(
                    first.span.clone(),
                    "a declaration starts with a word: `language`, `token`, a rule's name, …",
                ));
                return;
            }
        };
        self.at = 1;
        let result = match head.as_str() {
            "language" => self.language(spec),
            "summary" => self.string("the summary").map(|s| spec.summary = Some(s)),
            "extensions" => {
                while let Some(T::Word(w)) = self.peek() {
                    spec.extensions.push(w.to_ascii_lowercase());
                    self.at += 1;
                }
                Ok(())
            }
            "token" => self.token(spec),
            "unknown" => self
                .string("the message for a character no token matches")
                .map(|s| spec.unknown = Some(s)),
            "items" => self.items(spec),
            "recover" => {
                while let Some(T::Str(s)) = self.peek() {
                    let span = self.span();
                    spec.recover.push((s.clone(), span));
                    self.at += 1;
                }
                Ok(())
            }
            "message" => {
                let start = first.span.clone();
                self.word("the key of a problem, such as `unknown-function`")
                    .and_then(|(key, _)| {
                        self.string("the message").map(|m| {
                            spec.messages.push((key, m, start));
                        })
                    })
            }
            "schema" if !self.at_punct("=") => {
                self.word("the schema, such as `prose`")
                    .map(|(name, span)| {
                        if spec.schema.is_some() {
                            self.problems.push(GrammarProblem::new(
                                span.clone(),
                                "a grammar names one schema besides its own",
                            ));
                        }
                        spec.schema = Some((name, span));
                    })
            }
            "define" if !self.at_punct("=") => {
                let start = first.span.clone();
                self.word("the name it defines").and_then(|(name, _)| {
                    self.string("what the name stands for").map(|text| {
                        spec.defines.push((name, text, start));
                    })
                })
            }
            "builtins" => {
                let names = spec.builtins.get_or_insert_with(Vec::new);
                while let Some(T::Word(w)) = self.peek() {
                    names.push(w.clone());
                    self.at += 1;
                }
                Ok(())
            }
            _ => self.rule(spec, head, first.span.clone()),
        };
        if result.is_ok() {
            self.done();
        }
    }

    fn language(&mut self, spec: &mut Spec) -> Result<(), Stop> {
        let name = self.word("the language's name")?;
        let version = self.word("the language's version, such as `1`")?;
        spec.language = Some(name);
        spec.version = Some(version);
        Ok(())
    }

    fn items(&mut self, spec: &mut Spec) -> Result<(), Stop> {
        spec.items = Some(self.word("the rule each item is")?);
        if let Some(T::Word(w)) = self.peek()
            && w == "skip"
        {
            self.at += 1;
            while let Some(T::Word(w)) = self.peek() {
                let span = self.span();
                spec.item_skip.push((w.clone(), span));
                self.at += 1;
            }
        }
        Ok(())
    }

    fn token(&mut self, spec: &mut Spec) -> Result<(), Stop> {
        let (name, span) = self.word("the token's name")?;
        let (pattern, pattern_span) = if let Some(T::Regex(r)) = self.peek() {
            let r = r.clone();
            let s = self.span();
            self.at += 1;
            (r, s)
        } else {
            return self.fail("expected the token's pattern, between slashes: `/[0-9]+/`");
        };
        let mut class = Class::Plain;
        if let Some(T::Word(w)) = self.peek() {
            class = match w.as_str() {
                "skip" => Class::Skip,
                "comment" => Class::Comment,
                "name" => Class::Name,
                "number" => Class::Number,
                "string" => Class::Str,
                "error" => Class::Error,
                "plain" => Class::Plain,
                other => {
                    let other = other.to_owned();
                    return self.fail(format!(
                        "`{other}` is not a kind of token: use skip, comment, name, number, string, error or plain"
                    ));
                }
            };
            self.at += 1;
        }
        let mut message = None;
        let mut description = None;
        if class == Class::Error {
            message = Some(self.string("the message for this mistake")?);
        } else if let Some(T::Str(s)) = self.peek() {
            description = Some(s.clone());
            self.at += 1;
        }
        spec.tokens.push(TokenSpec {
            name,
            span,
            pattern,
            pattern_span,
            class,
            description,
            message,
        });
        Ok(())
    }

    fn rule(&mut self, spec: &mut Spec, name: String, span: Span) -> Result<(), Stop> {
        if !self.punct("=") {
            return self.fail(format!(
                "`{name}` is not a declaration; a rule is written `{name} = …`"
            ));
        }
        let body = if matches!(self.peek(), Some(T::Word(w)) if w == "operators") {
            self.at += 1;
            let operand = self.seq(true)?;
            let mut levels = Vec::new();
            while let Some(T::Word(w)) = self.peek() {
                let assoc = match w.as_str() {
                    "left" => Assoc::Left,
                    "right" => Assoc::Right,
                    "postfix" => Assoc::Postfix,
                    _ => break,
                };
                self.at += 1;
                let mut ops = vec![self.alt(true)?];
                while self.punct("|") {
                    ops.push(self.alt(true)?);
                }
                for op in &ops {
                    if op.template.is_none() {
                        self.problems.push(GrammarProblem::new(
                            op.span.clone(),
                            "an operator needs a template: `=> (…)`",
                        ));
                    }
                    if op.graph.is_some() {
                        self.problems.push(GrammarProblem::new(
                            op.span.clone(),
                            "an operator means code: it has no document template after `->`",
                        ));
                    }
                }
                levels.push(Level { assoc, ops });
            }
            if levels.is_empty() {
                return self.fail("expected `left`, `right` or `postfix` and an operator");
            }
            Body::Operators { operand, levels }
        } else {
            let mut alts = vec![self.alt(false)?];
            while self.punct("|") {
                alts.push(self.alt(false)?);
            }
            Body::Alts(alts)
        };
        spec.rules.push(RuleSpec { name, span, body });
        Ok(())
    }

    fn alt(&mut self, in_operators: bool) -> Result<Alt, Stop> {
        let start = self.span().start;
        let pat = self.seq(in_operators)?;
        let end = self.tokens[..self.at].last().map_or(start, |t| t.span.end);
        let mut template = None;
        let mut graph = None;
        loop {
            let arrow = if self.punct("=>") {
                "=>"
            } else if self.punct("->") {
                "->"
            } else {
                break;
            };
            let read = match self.peek() {
                Some(T::Template(t) | T::Graph(t)) => t.clone(),
                // The template could not be read; that is reported.
                _ => return Err(Stop),
            };
            let slot = if arrow == "=>" {
                &mut template
            } else {
                &mut graph
            };
            if slot.is_some() {
                return self.fail(format!("a choice has one template after `{arrow}`"));
            }
            *slot = Some(read);
            self.at += 1;
        }
        Ok(Alt {
            pat,
            template,
            graph,
            span: start..end.max(start),
        })
    }

    /// A choice without templates, inside parentheses or a call.
    fn choice(&mut self) -> Result<Pat, Stop> {
        let mut alts = vec![self.seq(false)?];
        while self.punct("|") {
            alts.push(self.seq(false)?);
        }
        Ok(if alts.len() == 1 {
            alts.pop().unwrap_or(Pat::Seq(Vec::new(), None))
        } else {
            Pat::Choice(alts)
        })
    }

    fn seq(&mut self, in_operators: bool) -> Result<Pat, Stop> {
        let mut items = Vec::new();
        let mut cut = None;
        loop {
            match self.peek() {
                None | Some(T::Punct("|" | ")" | "," | "=>" | "->")) => break,
                Some(T::Word(w))
                    if in_operators && matches!(w.as_str(), "left" | "right" | "postfix") =>
                {
                    break;
                }
                Some(T::Punct("~")) => {
                    if cut.is_some() {
                        return self.fail("a sequence commits once: one `~`");
                    }
                    self.at += 1;
                    cut = Some(items.len());
                }
                _ => items.push(self.item()?),
            }
        }
        if items.is_empty() {
            return self.fail("expected something to read: a token, a rule, `\"text\"`, …");
        }
        Ok(if items.len() == 1 && cut.is_none() {
            items.pop().unwrap_or(Pat::Seq(Vec::new(), None))
        } else {
            Pat::Seq(items, cut)
        })
    }

    fn item(&mut self) -> Result<Pat, Stop> {
        if let Some(T::Word(w)) = self.peek()
            && matches!(
                self.tokens.get(self.at + 1).map(|t| &t.t),
                Some(T::Punct(":"))
            )
        {
            let w = w.clone();
            let span = self.span();
            self.at += 2;
            let inner = self.unary()?;
            return Ok(Pat::Field(w, span, Box::new(inner)));
        }
        self.unary()
    }

    fn unary(&mut self) -> Result<Pat, Stop> {
        // Every level of a pattern passes here, so its depth is bounded
        // here, before the reader recurses into it.
        if self.depth >= MAX_PATTERN_DEPTH {
            return self.fail(format!(
                "patterns nested deeper than {MAX_PATTERN_DEPTH} levels are not read; name a part as a rule of its own"
            ));
        }
        self.depth += 1;
        let read = self.unary_here();
        self.depth -= 1;
        read
    }

    fn unary_here(&mut self) -> Result<Pat, Stop> {
        if self.punct("!") {
            return Ok(Pat::Not(Box::new(self.unary()?)));
        }
        if self.punct("&") {
            return Ok(Pat::And(Box::new(self.unary()?)));
        }
        let start = self.span().start;
        let mut p = self.primary()?;
        let mut wraps = 0;
        loop {
            let end = self.span().end;
            if matches!(self.peek(), Some(T::Punct("?" | "*" | "+"))) {
                // More than two in a row means nothing more, and each is a
                // level of the pattern.
                wraps += 1;
                if wraps > 2 {
                    return self.fail("a pattern takes at most two of `?`, `*` and `+` in a row");
                }
            }
            if self.punct("?") {
                p = Pat::Opt(Box::new(p));
            } else if self.punct("*") {
                p = Pat::Star(Box::new(p), start..end);
            } else if self.punct("+") {
                p = Pat::Plus(Box::new(p), start..end);
            } else {
                break;
            }
        }
        Ok(p)
    }

    fn primary(&mut self) -> Result<Pat, Stop> {
        let span = self.span();
        match self.peek().cloned() {
            Some(T::Str(s)) => {
                self.at += 1;
                if s.is_empty() {
                    self.problems
                        .push(GrammarProblem::new(span.clone(), "a token is never empty"));
                }
                Ok(Pat::Lit(s))
            }
            Some(T::Punct("(")) => {
                self.at += 1;
                let inner = self.choice()?;
                self.expect_punct(")")?;
                Ok(inner)
            }
            Some(T::Word(w)) => {
                self.at += 1;
                let call = matches!(self.peek(), Some(T::Punct("(")));
                match w.as_str() {
                    "eof" => Ok(Pat::Eof),
                    "fail" if call => {
                        self.at += 1;
                        let message = self.string("the message")?;
                        self.expect_punct(")")?;
                        Ok(Pat::Fail(message))
                    }
                    "expect" if call => {
                        self.at += 1;
                        let inner = self.choice()?;
                        self.expect_punct(",")?;
                        let message = self.string("the message")?;
                        self.expect_punct(")")?;
                        Ok(Pat::Expect(Box::new(inner), message))
                    }
                    "sep" if call => {
                        self.at += 1;
                        let inner = self.choice()?;
                        self.expect_punct(",")?;
                        let between = self.choice()?;
                        self.expect_punct(")")?;
                        Ok(Pat::Sep(Box::new(inner), Box::new(between), span))
                    }
                    "skip" | "keep" if call => {
                        self.at += 1;
                        let mut tokens = vec![self.word("the name of a token")?];
                        while !self.punct(",") {
                            tokens.push(self.word("the name of a token, or `,`")?);
                        }
                        let inner = self.choice()?;
                        self.expect_punct(")")?;
                        Ok(Pat::Mode {
                            skip: w == "skip",
                            tokens,
                            inner: Box::new(inner),
                        })
                    }
                    "fail" | "expect" | "sep" | "skip" | "keep" => {
                        self.at -= 1;
                        self.fail(format!("`{w}` is written `{w}(…)`"))
                    }
                    _ => Ok(Pat::Ref(w, span)),
                }
            }
            Some(T::Punct(p)) => self.fail(format!("`{p}` cannot start what a rule reads")),
            Some(T::Template(_)) => self.fail("a template follows `=>` only"),
            Some(T::Graph(_)) => self.fail("a document template follows `->` only"),
            Some(T::Regex(_)) => self.fail("a pattern belongs in a `token` declaration"),
            Some(T::Runtime(..)) | None => self.fail("expected something to read"),
        }
    }
}
