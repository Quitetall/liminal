//! The parser: runs a grammar's program over tokens, one item at a time.
//!
//! It is a parsing machine in the manner of `LPeg`: choices and calls go
//! on a stack of its own, not Rust's, and what it reads is a flat log of
//! captures that a failed choice cuts back. `tree` makes nodes of it.
//!
//! A rule that fails at a token fails there whatever called it, so each
//! failure is remembered for the item: a rule tried again where it failed
//! fails at once. Without this, rules that nest inside each other, such as
//! emphasis that may hold emphasis, try each other again for every way
//! the text around them was read, and a line of marks that never close
//! takes time exponential in its length.

use std::collections::HashSet;
use std::hash::{BuildHasherDefault, Hasher};

use crate::MAX_LEVELS;
use crate::compile::{Grammar, Kind, Op};
use crate::lex::Tok;

/// What the log records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cap {
    /// A node of a rule starts, as `field` of the node around it.
    Open {
        rule: u16,
        field: Option<u16>,
        at: u32,
    },
    Close {
        at: u32,
    },
    Token {
        index: u32,
        field: Option<u16>,
    },
    Template(u16),
    /// An operator table starts; what it makes is `field`.
    PrecOpen {
        field: Option<u16>,
    },
    OperandEnd,
    PrecOp(u16),
    PrecClose,
}

/// Why an item does not read: the token where, and what is wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Failure {
    pub at: usize,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Want {
    Kind(Kind),
    Eof,
    Operator,
    Message(String),
}

#[derive(Debug, Clone, Copy)]
enum Entry {
    Choice {
        alt: u32,
        pos: u32,
        caps: u32,
        mode: u64,
        quiet: u16,
        field: Option<u16>,
        calls: u16,
        extra: u16,
    },
    Call {
        ret: u32,
        rule: u16,
        field: Option<u16>,
        extra: u16,
        /// Where the rule was called, and how: what its failure is
        /// remembered by.
        key: Tried,
    },
    Field(Option<u16>),
    Mode(u64),
}

/// A rule called at a token, with the tokens skipped there and whether
/// what it expects is recorded: all a call's outcome, and the failures it
/// records, depend on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Tried {
    rule: u16,
    pos: u32,
    mode: u64,
    quiet: bool,
}

/// Mixes the small integers of a [`Tried`] into a hash, a multiply each.
#[derive(Default)]
struct Mix(u64);

impl Mix {
    fn add(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(26) ^ n).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

impl Hasher for Mix {
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.add(u64::from(byte));
        }
    }

    fn write_u8(&mut self, n: u8) {
        self.add(u64::from(n));
    }

    fn write_u16(&mut self, n: u16) {
        self.add(u64::from(n));
    }

    fn write_u32(&mut self, n: u32) {
        self.add(u64::from(n));
    }

    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }

    fn finish(&self) -> u64 {
        // The last multiply leaves the low bits, which pick the bucket,
        // weakest: fold the high ones in.
        self.0 ^ (self.0 >> 29)
    }
}

/// The most failures one item remembers. Remembering is only a saving:
/// past this, rules are tried again, as if nothing were remembered, and
/// the steps an item may take still bound it.
const MAX_REMEMBERED: usize = 1 << 20;

struct Machine<'a> {
    grammar: &'a Grammar,
    tokens: &'a [Tok],
    source: &'a str,
    pos: usize,
    mode: u64,
    quiet: u16,
    field: Option<u16>,
    calls: u16,
    extra: u16,
    caps: Vec<Cap>,
    stack: Vec<Entry>,
    furthest: usize,
    wants: Vec<Want>,
    /// The calls that failed.
    failed: HashSet<Tried, BuildHasherDefault<Mix>>,
}

/// Steps one item may take before it is refused as too costly to read.
const MAX_STEPS: u64 = 50_000_000;

/// Read one item from token `start`: the token after it, and the log.
pub(crate) fn run(
    grammar: &Grammar,
    tokens: &[Tok],
    source: &str,
    start: usize,
) -> Result<(usize, Vec<Cap>), Failure> {
    let mut m = Machine {
        grammar,
        tokens,
        source,
        pos: start,
        mode: 0,
        quiet: 0,
        field: None,
        calls: 0,
        extra: 0,
        caps: Vec::new(),
        stack: Vec::new(),
        furthest: start,
        wants: Vec::new(),
        failed: HashSet::default(),
    };
    m.run()
}

fn as_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl Machine<'_> {
    /// The next token the rules see from `at`.
    fn next(&self, at: usize) -> usize {
        let skipped = self.grammar.hidden_kinds | self.mode;
        let mut p = at;
        while let Some(t) = self.tokens.get(p) {
            if t.kind < 64 && skipped & (1 << t.kind) != 0 {
                p += 1;
            } else {
                break;
            }
        }
        p
    }

    fn record(&mut self, at: usize, want: Want) {
        if self.quiet > 0 {
            return;
        }
        if at > self.furthest || self.wants.is_empty() {
            self.furthest = at;
            self.wants = vec![want];
        } else if at == self.furthest && !self.wants.contains(&want) {
            self.wants.push(want);
        }
    }

    /// What is at token `at`, for "found …".
    fn found(&self, at: usize) -> String {
        let Some(t) = self.tokens.get(at) else {
            return "the end of the text".to_owned();
        };
        let text = &self.source[t.start..t.end];
        if text.trim().is_empty() {
            self.grammar.describe_kind(t.kind)
        } else {
            format!("`{text}`")
        }
    }

    /// The text of `field` in the node being read, if it has read it.
    fn field_text(&self, field: u16) -> Option<String> {
        let mut depth = 0usize;
        let mut found = None;
        for cap in self.caps.iter().rev() {
            match *cap {
                Cap::Close { .. } => depth += 1,
                Cap::Open { .. } => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                Cap::Token { index, field: f } if depth == 0 && f == Some(field) => {
                    let t = self.tokens[index as usize];
                    found = Some(self.source[t.start..t.end].to_owned());
                }
                _ => {}
            }
        }
        found
    }

    /// `message` with `{found}` and the fields it names filled in.
    fn fill(&self, message: &str, at: usize) -> String {
        let mut out = String::new();
        let mut rest = message;
        while let Some(open) = rest.find('{') {
            out.push_str(&rest[..open]);
            let after = &rest[open + 1..];
            let key_len = after
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(after.len());
            let key = &after[..key_len];
            if after[key_len..].starts_with('}') && !key.is_empty() {
                let value = if key == "found" {
                    Some(self.found(at))
                } else {
                    self.grammar.field_id(key).and_then(|f| self.field_text(f))
                };
                if let Some(value) = value {
                    out.push_str(&value);
                    rest = &after[key_len + 1..];
                    continue;
                }
            }
            out.push('{');
            rest = after;
        }
        out.push_str(rest);
        out
    }

    /// The mistake: the furthest failure.
    fn furthest_failure(&self) -> Failure {
        let at = self.furthest;
        if let Some(Want::Message(m)) = self.wants.iter().find(|w| matches!(w, Want::Message(_))) {
            return Failure {
                at,
                message: m.clone(),
            };
        }
        let mut names: Vec<String> = Vec::new();
        for want in &self.wants {
            let name = match want {
                Want::Kind(k) => self.grammar.describe_kind(*k),
                Want::Eof => "the end of the text".to_owned(),
                Want::Operator => "an operator".to_owned(),
                Want::Message(_) => continue,
            };
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let expected = match names.len() {
            0 => "something else".to_owned(),
            1 => names[0].clone(),
            n => format!("{} or {}", names[..n - 1].join(", "), names[n - 1]),
        };
        Failure {
            at,
            message: format!("expected {expected}, found {}", self.found(at)),
        }
    }

    fn abort(&self, message: String) -> Failure {
        Failure {
            at: self.next(self.pos),
            message,
        }
    }

    /// Back to the last choice; `false` if there is none. Each call it
    /// leaves has failed, and is remembered.
    fn fail(&mut self, pc: &mut usize) -> bool {
        while let Some(entry) = self.stack.pop() {
            if let Entry::Call { key, .. } = entry {
                if self.failed.len() < MAX_REMEMBERED {
                    self.failed.insert(key);
                }
                continue;
            }
            if let Entry::Choice {
                alt,
                pos,
                caps,
                mode,
                quiet,
                field,
                calls,
                extra,
            } = entry
            {
                self.pos = pos as usize;
                self.caps.truncate(caps as usize);
                self.mode = mode;
                self.quiet = quiet;
                self.field = field;
                self.calls = calls;
                self.extra = extra;
                *pc = alt as usize;
                return true;
            }
        }
        false
    }

    fn deeper(&self) -> Result<(), Failure> {
        if usize::from(self.calls) + usize::from(self.extra) > MAX_LEVELS {
            return Err(self.abort(format!(
                "nesting deeper than {MAX_LEVELS} levels is not read"
            )));
        }
        Ok(())
    }

    fn is_level(&self, rule: u16) -> bool {
        let r = &self.grammar.rules[usize::from(rule)];
        !r.hidden || r.operators
    }

    fn is_node_rule(&self, rule: u16) -> bool {
        let r = &self.grammar.rules[usize::from(rule)];
        !r.hidden && !r.operators
    }

    #[allow(clippy::too_many_lines)] // One `match` over the instructions.
    fn run(&mut self) -> Result<(usize, Vec<Cap>), Failure> {
        let program = &self.grammar.program;
        let mut pc = 0usize;
        let mut steps = 0u64;
        let limit = MAX_STEPS.min(1_000_000 + 2_000 * self.tokens.len() as u64);
        loop {
            steps += 1;
            if steps > limit {
                return Err(self.abort("this takes too long to read".to_owned()));
            }
            let mut failed = false;
            match program[pc] {
                Op::Tok(kind) => {
                    let p = self.next(self.pos);
                    if self.tokens.get(p).is_some_and(|t| t.kind == kind) {
                        self.caps.push(Cap::Token {
                            index: as_u32(p),
                            field: self.field,
                        });
                        self.pos = p + 1;
                        pc += 1;
                    } else {
                        self.record(p, Want::Kind(kind));
                        failed = true;
                    }
                }
                Op::Eof => {
                    let p = self.next(self.pos);
                    if p >= self.tokens.len() {
                        self.pos = p;
                        pc += 1;
                    } else {
                        self.record(p, Want::Eof);
                        failed = true;
                    }
                }
                Op::Choice(alt) => {
                    self.stack.push(Entry::Choice {
                        alt,
                        pos: as_u32(self.pos),
                        caps: as_u32(self.caps.len()),
                        mode: self.mode,
                        quiet: self.quiet,
                        field: self.field,
                        calls: self.calls,
                        extra: self.extra,
                    });
                    pc += 1;
                }
                Op::Commit(target) => {
                    self.stack.pop();
                    pc = target as usize;
                }
                Op::PartialCommit(target) => {
                    if let Some(Entry::Choice { alt, pos, caps, .. }) = self.stack.last_mut() {
                        if *pos as usize == self.pos {
                            // An iteration that read nothing ends the loop.
                            let out = *alt as usize;
                            self.stack.pop();
                            pc = out;
                        } else {
                            *pos = as_u32(self.pos);
                            *caps = as_u32(self.caps.len());
                            pc = target as usize;
                        }
                    } else {
                        pc = target as usize;
                    }
                }
                Op::BackCommit(target) => {
                    if let Some(Entry::Choice {
                        pos,
                        caps,
                        mode,
                        quiet,
                        field,
                        ..
                    }) = self.stack.pop()
                    {
                        self.pos = pos as usize;
                        self.caps.truncate(caps as usize);
                        self.mode = mode;
                        self.quiet = quiet;
                        self.field = field;
                    }
                    pc = target as usize;
                }
                Op::FailTwice => {
                    self.stack.pop();
                    failed = true;
                }
                Op::Fail => failed = true,
                Op::Message(m) => {
                    let at = self.next(self.pos);
                    let message = self.fill(&self.grammar.messages[usize::from(m)], at);
                    self.record(at, Want::Message(message));
                    failed = true;
                }
                Op::Abort(m) => {
                    let at = self.next(self.pos);
                    return Err(Failure {
                        at,
                        message: self.fill(&self.grammar.messages[usize::from(m)], at),
                    });
                }
                Op::AbortFurthest => return Err(self.furthest_failure()),
                Op::Call(rule) => {
                    let key = Tried {
                        rule,
                        pos: as_u32(self.pos),
                        mode: self.mode,
                        quiet: self.quiet > 0,
                    };
                    // It failed here before and would again. What it
                    // expects was recorded then; a message it would fill
                    // in differently now comes after the one recorded at
                    // its token, and only the first is reported.
                    if self.failed.contains(&key) {
                        if !self.fail(&mut pc) {
                            return Err(self.furthest_failure());
                        }
                        continue;
                    }
                    // A rule that makes a node, or reads operators, is a
                    // level; a hidden rule is a part of the one it is in.
                    if self.is_level(rule) {
                        self.calls += 1;
                        self.deeper()?;
                    }
                    self.stack.push(Entry::Call {
                        ret: as_u32(pc + 1),
                        rule,
                        field: self.field,
                        extra: self.extra,
                        key,
                    });
                    if self.is_node_rule(rule) {
                        self.caps.push(Cap::Open {
                            rule,
                            field: self.field,
                            at: as_u32(self.next(self.pos)),
                        });
                        self.field = None;
                    }
                    pc = self.grammar.rules[usize::from(rule)].entry as usize;
                }
                Op::Return => {
                    let Some(Entry::Call {
                        ret,
                        rule,
                        field,
                        extra,
                        ..
                    }) = self.stack.pop()
                    else {
                        unreachable!("a return without a call");
                    };
                    if self.is_node_rule(rule) {
                        self.caps.push(Cap::Close {
                            at: as_u32(self.pos),
                        });
                    }
                    self.field = field;
                    self.extra = extra;
                    if self.is_level(rule) {
                        self.calls -= 1;
                    }
                    pc = ret as usize;
                }
                Op::Template(t) => {
                    self.caps.push(Cap::Template(t));
                    pc += 1;
                }
                Op::FieldPush(f) => {
                    self.stack.push(Entry::Field(self.field));
                    self.field = Some(f);
                    pc += 1;
                }
                Op::FieldPop | Op::PrecClose => {
                    if program[pc] == Op::PrecClose {
                        self.caps.push(Cap::PrecClose);
                    }
                    if let Some(Entry::Field(old)) = self.stack.pop() {
                        self.field = old;
                    }
                    pc += 1;
                }
                Op::ModePush(on, off) => {
                    self.stack.push(Entry::Mode(self.mode));
                    self.mode = (self.mode | on) & !off;
                    pc += 1;
                }
                Op::ModePop => {
                    if let Some(Entry::Mode(old)) = self.stack.pop() {
                        self.mode = old;
                    }
                    pc += 1;
                }
                Op::Quiet => {
                    self.quiet += 1;
                    pc += 1;
                }
                Op::Unquiet => {
                    self.quiet = self.quiet.saturating_sub(1);
                    pc += 1;
                }
                Op::PrecOpen => {
                    self.caps.push(Cap::PrecOpen { field: self.field });
                    self.stack.push(Entry::Field(self.field));
                    self.field = None;
                    pc += 1;
                }
                Op::OperandEnd => {
                    self.caps.push(Cap::OperandEnd);
                    pc += 1;
                }
                Op::Operator(op) => {
                    self.caps.push(Cap::PrecOp(op));
                    pc += 1;
                }
                Op::Level => {
                    self.extra += 1;
                    self.deeper()?;
                    pc += 1;
                }
                Op::NoteOperator => {
                    let at = self.next(self.pos);
                    self.record(at, Want::Operator);
                    pc += 1;
                }
                Op::End => return Ok((self.pos, std::mem::take(&mut self.caps))),
            }
            if failed && !self.fail(&mut pc) {
                return Err(self.furthest_failure());
            }
        }
    }
}
