//! Nodes made from the parser's log: each with its rule, its template and
//! its values, in order. Operators are put together by precedence here.

use std::ops::Range;

use crate::compile::{Grammar, LEFT, RIGHT};
use crate::lex::Tok;
use crate::syntax::Assoc;
use crate::vm::Cap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Item {
    Node(u32),
    Token(u32),
}

/// Something a node read, and the field it was read as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Value {
    pub field: Option<u16>,
    pub item: Item,
}

#[derive(Debug, Clone)]
pub(crate) struct Node {
    pub rule: u16,
    pub template: Option<u16>,
    pub span: Range<usize>,
    pub values: Vec<Value>,
}

/// The nodes of one file.
#[derive(Debug, Default)]
pub(crate) struct Tree {
    pub nodes: Vec<Node>,
    /// How deep the deepest node is.
    pub depth: usize,
}

/// A node being made, or an operator table being read.
enum Frame {
    Node {
        rule: u16,
        field: Option<u16>,
        template: Option<u16>,
        values: Vec<Value>,
        at: usize,
        depth: usize,
    },
    Prec {
        field: Option<u16>,
        /// Values since the last operand or operator, and their depths.
        pending: Vec<(Value, usize)>,
        seq: Vec<Step>,
    },
}

enum Step {
    Operand(Value, usize),
    Op(u16, Vec<Value>),
}

impl Tree {
    pub(crate) fn span_of(&self, item: Item, tokens: &[Tok]) -> Range<usize> {
        match item {
            Item::Node(n) => self.nodes[n as usize].span.clone(),
            Item::Token(t) => {
                let t = tokens[t as usize];
                t.start..t.end
            }
        }
    }

    /// Make the nodes of one item's log; give its top-level values.
    #[allow(clippy::too_many_lines)] // One pass over the log.
    pub(crate) fn add(
        &mut self,
        caps: &[Cap],
        tokens: &[Tok],
        grammar: &Grammar,
        end: usize,
    ) -> Vec<Value> {
        let mut root: Vec<Value> = Vec::new();
        let mut stack: Vec<Frame> = Vec::new();
        let place = |at: u32| tokens.get(at as usize).map_or(end, |t| t.start);
        for cap in caps {
            match *cap {
                Cap::Open { rule, field, at } => stack.push(Frame::Node {
                    rule,
                    field,
                    template: None,
                    values: Vec::new(),
                    at: place(at),
                    depth: 0,
                }),
                Cap::Template(t) => {
                    if let Some(Frame::Node { template, .. }) = stack.last_mut() {
                        *template = Some(t);
                    }
                }
                Cap::Close { .. } => {
                    let Some(Frame::Node {
                        rule,
                        field,
                        template,
                        values,
                        at,
                        depth,
                    }) = stack.pop()
                    else {
                        continue;
                    };
                    let span = self.span_over(&values, tokens, at);
                    let id = u32::try_from(self.nodes.len()).unwrap_or(u32::MAX);
                    self.nodes.push(Node {
                        rule,
                        template,
                        span,
                        values,
                    });
                    self.depth = self.depth.max(depth + 1);
                    let value = Value {
                        field,
                        item: Item::Node(id),
                    };
                    push(&mut stack, &mut root, value, depth + 1);
                }
                Cap::Token { index, field } => {
                    let value = Value {
                        field,
                        item: Item::Token(index),
                    };
                    push(&mut stack, &mut root, value, 0);
                }
                Cap::PrecOpen { field } => stack.push(Frame::Prec {
                    field,
                    pending: Vec::new(),
                    seq: Vec::new(),
                }),
                Cap::OperandEnd => {
                    if let Some(Frame::Prec { pending, seq, .. }) = stack.last_mut() {
                        // An operand is one value (the grammar is checked
                        // for it); the brackets around it are not.
                        let meaningful = |v: &Value| match v.item {
                            Item::Node(_) => true,
                            Item::Token(t) => {
                                v.field.is_some() || !grammar.is_literal(tokens[t as usize].kind)
                            }
                        };
                        let at = pending.iter().rposition(|(v, _)| meaningful(v));
                        let (value, depth) = at.map_or(
                            (
                                Value {
                                    field: None,
                                    item: Item::Token(0),
                                },
                                0,
                            ),
                            |i| pending[i],
                        );
                        pending.clear();
                        seq.push(Step::Operand(value, depth));
                    }
                }
                Cap::PrecOp(op) => {
                    if let Some(Frame::Prec { pending, seq, .. }) = stack.last_mut() {
                        // What the operator itself read.
                        let values = pending.drain(..).map(|(v, _)| v).collect();
                        seq.push(Step::Op(op, values));
                    }
                }
                Cap::PrecClose => {
                    let Some(Frame::Prec { field, seq, .. }) = stack.pop() else {
                        continue;
                    };
                    let (value, depth) = self.fold(seq, grammar, tokens);
                    let value = Value { field, ..value };
                    push(&mut stack, &mut root, value, depth);
                }
            }
        }
        root
    }

    fn span_over(&self, values: &[Value], tokens: &[Tok], at: usize) -> Range<usize> {
        let mut span: Option<Range<usize>> = None;
        for v in values {
            let s = self.span_of(v.item, tokens);
            span = Some(match span {
                None => s,
                Some(old) => old.start.min(s.start)..old.end.max(s.end),
            });
        }
        span.unwrap_or(at..at)
    }

    /// Operands and operators, put together by precedence.
    fn fold(&mut self, seq: Vec<Step>, grammar: &Grammar, tokens: &[Tok]) -> (Value, usize) {
        let mut out: Vec<(Value, usize)> = Vec::new();
        let mut ops: Vec<(u16, Vec<Value>)> = Vec::new();
        for step in seq {
            match step {
                Step::Operand(v, d) => out.push((v, d)),
                Step::Op(op, values) => {
                    let info = &grammar.ops[usize::from(op)];
                    while let Some((top, _)) = ops.last() {
                        let top_prec = grammar.ops[usize::from(*top)].prec;
                        let reduce = match info.assoc {
                            Assoc::Left | Assoc::Postfix => top_prec >= info.prec,
                            Assoc::Right => top_prec > info.prec,
                        };
                        if !reduce {
                            break;
                        }
                        let (top, top_values) = ops.pop().unwrap_or_default();
                        self.reduce(top, top_values, &mut out, grammar, tokens);
                    }
                    if info.assoc == Assoc::Postfix {
                        let (left, d) = out.pop().unwrap_or((
                            Value {
                                field: None,
                                item: Item::Token(0),
                            },
                            0,
                        ));
                        let mut all = values;
                        all.push(Value {
                            field: Some(LEFT),
                            item: left.item,
                        });
                        out.push(self.make(op, all, d, grammar, tokens));
                    } else {
                        ops.push((op, values));
                    }
                }
            }
        }
        while let Some((op, values)) = ops.pop() {
            self.reduce(op, values, &mut out, grammar, tokens);
        }
        out.pop().unwrap_or((
            Value {
                field: None,
                item: Item::Token(0),
            },
            0,
        ))
    }

    fn reduce(
        &mut self,
        op: u16,
        values: Vec<Value>,
        out: &mut Vec<(Value, usize)>,
        grammar: &Grammar,
        tokens: &[Tok],
    ) {
        let (Some((right, rd)), Some((left, ld))) = (out.pop(), out.pop()) else {
            return;
        };
        let mut all = values;
        all.push(Value {
            field: Some(LEFT),
            item: left.item,
        });
        all.push(Value {
            field: Some(RIGHT),
            item: right.item,
        });
        out.push(self.make(op, all, ld.max(rd), grammar, tokens));
    }

    fn make(
        &mut self,
        op: u16,
        values: Vec<Value>,
        depth: usize,
        grammar: &Grammar,
        tokens: &[Tok],
    ) -> (Value, usize) {
        let info = &grammar.ops[usize::from(op)];
        let span = self.span_over(&values, tokens, 0);
        let id = u32::try_from(self.nodes.len()).unwrap_or(u32::MAX);
        self.nodes.push(Node {
            rule: info.rule,
            template: Some(info.template),
            span,
            values,
        });
        self.depth = self.depth.max(depth + 1);
        (
            Value {
                field: None,
                item: Item::Node(id),
            },
            depth + 1,
        )
    }
}

/// Put `value` in the frame being made, or at the top.
fn push(stack: &mut [Frame], root: &mut Vec<Value>, value: Value, depth: usize) {
    match stack.last_mut() {
        Some(Frame::Node {
            values, depth: d, ..
        }) => {
            values.push(value);
            *d = (*d).max(depth);
        }
        Some(Frame::Prec { pending, .. }) => pending.push((value, depth)),
        None => root.push(value),
    }
}
