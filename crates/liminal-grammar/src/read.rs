//! Reading a file of a grammar's language: its items, the graph's
//! top-level nodes, its problems, and its IR, checked.

use std::ops::Range;

use liminal_dialect::{Code, Diagnostic, HirValue};
use liminal_ir::{Checked, Kind as ProblemKind, Options, Sexpr, Unit};

use crate::compile::{FieldType, Grammar, Kind, RUNTIME_BASE};
use crate::graph::{Filler, Made};
use crate::lex::{Tok, lex};
use crate::lower::Lowerer;
use crate::syntax::Class;
use crate::tree::{Item as TreeItem, Tree, Value};
use crate::vm;

/// What a top-level node of a file is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemKind {
    /// An item that reads, a node of this rule.
    Rule(String),
    /// Comments and blank lines between items.
    Text,
    /// Text that does not read as an item.
    Unparsed,
}

/// A top-level node: whole lines of the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// What it is.
    pub kind: ItemKind,
    /// The bytes it holds.
    pub span: Range<usize>,
    /// What its fields read, for the graph.
    pub attributes: Vec<(String, HirValue)>,
    /// What its rule's document template makes of it, if the rule has
    /// one: the item is then these nodes and this text in the graph.
    pub document: Option<Vec<Made>>,
}

/// A file read.
#[derive(Debug)]
pub struct Reading {
    /// Its top-level nodes, which together hold all of its text (but a
    /// leading byte order mark).
    pub items: Vec<Item>,
    /// What is wrong with it, in source order.
    pub diagnostics: Vec<Diagnostic>,
    /// Its IR, checked; problems in it are among the diagnostics.
    pub checked: Checked,
}

/// Places of the items that read, while reading.
struct Read {
    rule: u16,
    node: Option<u32>,
    values: Vec<Value>,
    span: Range<usize>,
    document: Option<Vec<Made>>,
}

impl Grammar {
    /// Read `source`, a file of this grammar's language. Lines are
    /// numbered from 1, as `source` numbers them.
    #[must_use]
    pub fn read(&self, source: &str) -> Reading {
        let lines = crate::Lines::new(source);
        let line_of = |at: usize| lines.line_of(at);
        self.read_with_lines(source, &line_of)
    }

    /// As [`Grammar::read`], with the line a byte offset is on given by
    /// `line_of`: what a program reports, a failed `assert` for one.
    #[must_use]
    pub fn read_with_lines(
        &self,
        source: &str,
        line_of: &(dyn Fn(usize) -> u64 + Sync),
    ) -> Reading {
        let start = liminal_dialect::text_start(source);
        let (tokens, lexed) = lex(self, source, start);
        let mut diagnostics: Vec<Diagnostic> = lexed
            .into_iter()
            .map(|(range, message)| Diagnostic::new(Code::CodeSyntax, range, message))
            .collect();
        let mut tree = Tree::default();
        let mut parsed: Vec<Read> = Vec::new();
        let mut unparsed: Vec<Range<usize>> = Vec::new();
        let skipped = self.hidden_kinds | self.item_skip;
        let skip = |k: Kind| k < 64 && skipped & (1 << k) != 0;
        let mut pos = 0;
        loop {
            while tokens.get(pos).is_some_and(|t| skip(t.kind)) {
                pos += 1;
            }
            if pos >= tokens.len() {
                break;
            }
            let begin = pos;
            match vm::run(self, &tokens, source, pos) {
                Ok((end, caps)) => {
                    let end = end.max(begin + 1);
                    let values = tree.add(&caps, &tokens, self, source.len());
                    let span = tokens[begin].start..last_end(&tokens, begin, end, &skip);
                    let (rule, node) =
                        match values.iter().find(|v| matches!(v.item, TreeItem::Node(_))) {
                            Some(Value {
                                item: TreeItem::Node(n),
                                ..
                            }) => (tree.nodes[*n as usize].rule, Some(*n)),
                            _ => (u16::MAX, None),
                        };
                    parsed.push(Read {
                        rule,
                        node,
                        values,
                        span,
                        document: None,
                    });
                    pos = end;
                }
                Err(failure) => {
                    let at = tokens.get(failure.at);
                    // The end of the text is said where the last token
                    // ends, not on the empty lines after it.
                    let end = tokens.last().map_or(source.len(), |t| t.end);
                    let range = at.map_or(end..end, |t| t.start..t.end);
                    // Text nothing reads, and a token that is a mistake
                    // wherever it is, were said already, by the lexer.
                    if at.is_none_or(|t| {
                        t.kind != crate::compile::UNKNOWN
                            && self.kind_class(t.kind) != Some(Class::Error)
                    }) {
                        diagnostics.push(Diagnostic::new(Code::CodeSyntax, range, failure.message));
                    }
                    let resume = self.recover_at(&tokens, source, failure.at.max(begin + 1));
                    let span = tokens[begin].start..last_end(&tokens, begin, resume, &skip);
                    unparsed.push(span);
                    pos = resume;
                }
            }
        }
        // What the items that read are in the document.
        for (range, message, code) in self.documents(&tree, &tokens, source, &mut parsed, line_of) {
            diagnostics.push(Diagnostic::new(code, range, message));
        }
        let checked = self.check(&tree, &tokens, source, &parsed, line_of, &mut diagnostics);
        diagnostics.sort_by_key(|d| (d.range.start, d.range.end));
        let items = self.items(source, start, &tree, &tokens, &mut parsed, &unparsed);
        Reading {
            items,
            diagnostics,
            checked,
        }
    }

    /// The IR of the items that read, and the runtime's, checked, with
    /// what is wrong added to `diagnostics`. A language with no IR
    /// templates and no runtime is a document language: its files are not
    /// code.
    fn check(
        &self,
        tree: &Tree,
        tokens: &[Tok],
        source: &str,
        parsed: &[Read],
        line_of: &(dyn Fn(usize) -> u64 + Sync),
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Checked {
        let (module_items, lowering) = if self.code {
            self.lower_all(tree, tokens, source, parsed, line_of)
        } else {
            (Vec::new(), Vec::new())
        };
        for (range, message) in lowering {
            diagnostics.push(Diagnostic::new(Code::CodeSyntax, range, message));
        }
        let exposes = self.exposes();
        let units = [
            Unit {
                items: &self.runtime,
                builtin: true,
                exposes: exposes.as_deref(),
            },
            Unit {
                items: &module_items,
                builtin: false,
                exposes: None,
            },
        ];
        let checked = liminal_ir::check(
            &units,
            &Options {
                name: self.language.clone(),
                line_of,
            },
        );
        for problem in &checked.problems {
            diagnostics.push(self.diagnostic(problem, source.len()));
        }
        checked
    }

    /// Fill in the document templates of the items that read, in order, so
    /// that what `@define` defines is there for `@use` after it. Gives what
    /// is wrong, with its code.
    fn documents(
        &self,
        tree: &Tree,
        tokens: &[Tok],
        source: &str,
        parsed: &mut [Read],
        line_of: &(dyn Fn(usize) -> u64 + Sync),
    ) -> Vec<(Range<usize>, String, Code)> {
        let has = |read: &Read| {
            read.node.is_some_and(|n| {
                tree.nodes[n as usize]
                    .template
                    .is_some_and(|t| self.graphs[usize::from(t)].is_some())
            })
        };
        if !parsed.iter().any(has) {
            return Vec::new();
        }
        let run = |parsed: &mut [Read]| {
            let mut filler = Filler {
                grammar: self,
                tree,
                tokens,
                source,
                line_of,
                defines: self.defines.iter().cloned().collect(),
                problems: Vec::new(),
                undefined: Vec::new(),
                budget: (1 << 20) + 64 * source.len(),
                depth: 0,
                nesting: 0,
                stopped: false,
                deep_said: false,
            };
            for read in parsed.iter_mut() {
                if filler.stopped {
                    break;
                }
                if has(read)
                    && let Some(n) = read.node
                {
                    read.document = Some(filler.item(n));
                }
            }
            let mut problems: Vec<(Range<usize>, String, Code)> = filler
                .problems
                .into_iter()
                .map(|(range, message)| (range, message, Code::CodeSyntax))
                .collect();
            problems.extend(
                filler
                    .undefined
                    .into_iter()
                    .map(|(range, message)| (range, message, Code::CodeCheck)),
            );
            problems
        };
        // Templates are filled in by recursion, as deep as the tree times
        // the templates; a deep document is made on a thread with room.
        if tree.depth.saturating_mul(self.graph_depth + 2) > 96 {
            let deep = std::thread::scope(|scope| {
                std::thread::Builder::new()
                    .stack_size(256 << 20)
                    .spawn_scoped(scope, || run(parsed))
                    .ok()
                    .map(std::thread::ScopedJoinHandle::join)
            });
            if let Some(Ok(problems)) = deep {
                return problems;
            }
            return vec![(
                0..0,
                "the document of this file nests too deep to make".to_owned(),
                Code::CodeSyntax,
            )];
        }
        run(parsed)
    }

    /// Where reading goes on after a mistake: the first token from `from`
    /// that starts a line and is one `recover` names.
    fn recover_at(&self, tokens: &[Tok], source: &str, from: usize) -> usize {
        let line_start =
            |t: &Tok| t.start == 0 || matches!(source.as_bytes()[t.start - 1], b'\n' | b'\r');
        let mut p = from;
        while let Some(t) = tokens.get(p) {
            let wanted = if self.recover.is_empty() {
                true
            } else {
                self.recover.contains(&t.kind)
            };
            if wanted && line_start(t) {
                break;
            }
            p += 1;
        }
        p
    }

    fn lower_all(
        &self,
        tree: &Tree,
        tokens: &[Tok],
        source: &str,
        parsed: &[Read],
        line_of: &(dyn Fn(usize) -> u64 + Sync),
    ) -> (Vec<Sexpr>, Vec<(Range<usize>, String)>) {
        let run = || {
            let mut lowerer = Lowerer {
                grammar: self,
                tree,
                tokens,
                source,
                line_of,
                fresh: 0,
                problems: Vec::new(),
                budget: (1 << 20) + 64 * source.len(),
                depth: 0,
                lists: 0,
                stopped: false,
            };
            let mut out = Vec::new();
            for read in parsed {
                for value in &read.values {
                    lowerer.value(*value, &mut out);
                }
            }
            // IR made up to a limit is incomplete: it is not checked, so
            // the limit is the one problem said.
            if lowerer.stopped {
                out.clear();
            }
            (out, lowerer.problems)
        };
        // Templates are filled in by recursion, as deep as the tree times
        // the templates; deep IR is made on a thread with room for it.
        if tree.depth.saturating_mul(self.template_depth + 2) > 96 {
            let deep = std::thread::scope(|scope| {
                std::thread::Builder::new()
                    .stack_size(256 << 20)
                    .spawn_scoped(scope, run)
                    .ok()
                    .map(std::thread::ScopedJoinHandle::join)
            });
            if let Some(Ok(result)) = deep {
                return result;
            }
        }
        run()
    }

    /// A problem the checker found, in the language's words.
    fn diagnostic(&self, problem: &liminal_ir::Problem, len: usize) -> Diagnostic {
        let message = match self.overrides.get(problem.key) {
            Some(template) => problem.message_with(template),
            None => problem.message.clone(),
        };
        if problem.span.start >= RUNTIME_BASE {
            return Diagnostic::new(
                Code::CodeCheck,
                len..len,
                format!("in the language's runtime: {message}"),
            );
        }
        match problem.kind {
            ProblemKind::Check => Diagnostic::new(Code::CodeCheck, problem.span.clone(), message),
            ProblemKind::Syntax => Diagnostic::new(
                Code::CodeSyntax,
                problem.span.clone(),
                format!("the grammar makes IR here that does not read: {message}"),
            ),
        }
    }

    /// The top-level nodes: each item on whole lines, and the text between.
    fn items(
        &self,
        source: &str,
        start: usize,
        tree: &Tree,
        tokens: &[Tok],
        parsed: &mut [Read],
        unparsed: &[Range<usize>],
    ) -> Vec<Item> {
        let mut all: Vec<(Range<usize>, Option<&mut Read>)> = parsed
            .iter_mut()
            .map(|r| (r.span.clone(), Some(r)))
            .chain(unparsed.iter().map(|s| (s.clone(), None)))
            .collect();
        all.sort_by_key(|(span, _)| span.start);
        let mut items = Vec::new();
        let mut at = start;
        for (span, read) in all {
            let begin = line_start(source, span.start).max(at);
            if begin > at {
                items.push(Item {
                    kind: ItemKind::Text,
                    span: at..begin,
                    attributes: Vec::new(),
                    document: None,
                });
            }
            let end = line_end(source, span.end).max(begin);
            let (kind, attributes, document) = match read {
                Some(read) if read.rule != u16::MAX => {
                    let rule = &self.rules[usize::from(read.rule)];
                    let attributes = read
                        .node
                        .map_or_else(Vec::new, |n| self.attributes(tree, tokens, source, n));
                    let mut document = read.document.take();
                    // A node of the language's own that is all the item is
                    // holds the item's whole lines, so the file is written
                    // back as it was.
                    if let Some([Made::Node(node)]) = document.as_deref_mut()
                        && node.own
                    {
                        node.span = begin..end;
                        node.literal = Some(source[begin..end].replace('\0', "\u{FFFD}"));
                    }
                    (ItemKind::Rule(rule.name.clone()), attributes, document)
                }
                Some(_) => (ItemKind::Text, Vec::new(), None),
                None => (ItemKind::Unparsed, Vec::new(), None),
            };
            items.push(Item {
                kind,
                span: begin..end,
                attributes,
                document,
            });
            at = end;
        }
        if at < source.len() {
            items.push(Item {
                kind: ItemKind::Text,
                span: at..source.len(),
                attributes: Vec::new(),
                document: None,
            });
        }
        items
    }

    fn attributes(
        &self,
        tree: &Tree,
        tokens: &[Tok],
        source: &str,
        node: u32,
    ) -> Vec<(String, HirValue)> {
        let n = &tree.nodes[node as usize];
        let rule = &self.rules[usize::from(n.rule)];
        let text = |v: &Value| source[tree.span_of(v.item, tokens)].replace('\0', "\u{FFFD}");
        rule.attributes
            .iter()
            .filter_map(|&(field, ty)| {
                let values: Vec<&Value> =
                    n.values.iter().filter(|v| v.field == Some(field)).collect();
                let value = match ty {
                    FieldType::Bool => HirValue::Bool(!values.is_empty()),
                    FieldType::String => HirValue::String(text(values.first()?)),
                    FieldType::StringList => {
                        HirValue::List(values.iter().map(|v| HirValue::String(text(v))).collect())
                    }
                };
                Some((self.fields[usize::from(field)].clone(), value))
            })
            .collect()
    }
}

/// Where the last token of `begin..end` that the rules see ends.
fn last_end(tokens: &[Tok], begin: usize, end: usize, skip: &dyn Fn(Kind) -> bool) -> usize {
    let end = end.min(tokens.len());
    tokens[begin..end]
        .iter()
        .rev()
        .find(|t| !skip(t.kind))
        .map_or(tokens[begin].end, |t| t.end)
}

/// The start of the line that holds byte `at`.
fn line_start(source: &str, at: usize) -> usize {
    source[..at].rfind(['\n', '\r']).map_or(0, |i| i + 1)
}

/// The end of the line that holds byte `at`, after its line ending.
fn line_end(source: &str, at: usize) -> usize {
    let bytes = source.as_bytes();
    let mut i = at;
    while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
        i += 1;
    }
    match bytes.get(i) {
        Some(b'\r') if bytes.get(i + 1) == Some(&b'\n') => i + 2,
        Some(_) => i + 1,
        None => i,
    }
}
