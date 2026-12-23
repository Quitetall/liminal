//! Tessel's tokens and syntax tree, and the parser that makes them.
//!
//! The parser accepts any text. What it cannot read becomes a diagnostic,
//! and the rest of the item is skipped up to the next line that starts an
//! item (`fn`, `export` or `extern` at the start of a line), so one mistake
//! does not hide the rest of the file. Nesting deeper than
//! [`MAX_NESTING`] is refused, so no input can exhaust the stack.

use std::ops::Range;

use liminal_dialect::limits::MAX_NESTING;
use liminal_dialect::{Code, Diagnostic};

/// A token's kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Tok {
    /// A decimal integer that fits in 64 bits.
    Int(i64),
    /// A name: a letter or `_`, then letters, digits and `_`.
    Ident(String),
    /// A keyword.
    Kw(Kw),
    /// Punctuation or an operator, as written.
    Punct(&'static str),
    /// The end of a line.
    Newline,
    /// A comment, from `--` to the end of the line.
    Comment,
    /// Anything else, which is an error.
    Bad,
}

/// Tessel's keywords.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kw {
    Fn,
    Export,
    Extern,
    Let,
    If,
    Then,
    Else,
    While,
    For,
    In,
}

impl Kw {
    fn of(word: &str) -> Option<Self> {
        Some(match word {
            "fn" => Self::Fn,
            "export" => Self::Export,
            "extern" => Self::Extern,
            "let" => Self::Let,
            "if" => Self::If,
            "then" => Self::Then,
            "else" => Self::Else,
            "while" => Self::While,
            "for" => Self::For,
            "in" => Self::In,
            _ => return None,
        })
    }

    /// Every keyword, as written.
    pub(crate) const ALL: [&'static str; 10] = [
        "fn", "export", "extern", "let", "if", "then", "else", "while", "for", "in",
    ];
}

/// A token and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Token {
    pub(crate) tok: Tok,
    pub(crate) span: Range<usize>,
}

/// Operators and punctuation, longest first.
const PUNCT: [&str; 23] = [
    "|>", "..", "==", "!=", "<=", ">=", "&&", "||", "(", ")", "{", "}", ",", ";", "=", "<", ">",
    "+", "-", "*", "/", "%", "!",
];

/// The tokens of `source` from byte `at`, with what is wrong with them.
pub(crate) fn lex(source: &str, at: usize) -> (Vec<Token>, Vec<Diagnostic>) {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut diagnostics = Vec::new();
    let mut i = at;
    while i < bytes.len() {
        let c = bytes[i];
        let start = i;
        let tok = match c {
            b' ' | b'\t' => {
                i += 1;
                continue;
            }
            b'\n' => {
                i += 1;
                Tok::Newline
            }
            b'\r' => {
                i += 1;
                if bytes.get(i) == Some(&b'\n') {
                    i += 1;
                }
                Tok::Newline
            }
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
                    // A node holds NUL as U+FFFD, so the file would not
                    // read back as written; in code, NUL has no meaning.
                    if bytes[i] == 0 {
                        diagnostics.push(Diagnostic {
                            code: Code::TesselSyntax,
                            range: i..i + 1,
                            message: "a NUL in a comment is read as U+FFFD".to_owned(),
                        });
                    }
                    i += 1;
                }
                Tok::Comment
            }
            b'0'..=b'9' => {
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let text = &source[start..i];
                match text.replace('_', "").parse::<i64>() {
                    Ok(value) if text.bytes().all(|b| b.is_ascii_digit() || b == b'_') => {
                        Tok::Int(value)
                    }
                    _ => {
                        diagnostics.push(Diagnostic {
                            code: Code::TesselSyntax,
                            range: start..i,
                            message: format!(
                                "`{text}` is not a number Tessel has: whole numbers from \
                                 -9223372036854775808 to 9223372036854775807, in decimal"
                            ),
                        });
                        Tok::Bad
                    }
                }
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let word = &source[start..i];
                Kw::of(word).map_or_else(|| Tok::Ident(word.to_owned()), Tok::Kw)
            }
            _ => {
                if let Some(p) = PUNCT.iter().find(|p| source[i..].starts_with(**p)) {
                    i += p.len();
                    Tok::Punct(p)
                } else {
                    let ch = source[i..].chars().next().unwrap_or('\u{FFFD}');
                    i += ch.len_utf8();
                    diagnostics.push(Diagnostic {
                        code: Code::TesselSyntax,
                        range: start..i,
                        message: format!("`{ch}` has no meaning in Tessel"),
                    });
                    Tok::Bad
                }
            }
        };
        tokens.push(Token {
            tok,
            span: start..i,
        });
    }
    (tokens, diagnostics)
}

/// A binary operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BinOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

impl BinOp {
    fn of(p: &str) -> Option<(Self, u8)> {
        Some(match p {
            "||" => (Self::Or, 1),
            "&&" => (Self::And, 2),
            "==" => (Self::Eq, 3),
            "!=" => (Self::Ne, 3),
            "<" => (Self::Lt, 4),
            "<=" => (Self::Le, 4),
            ">" => (Self::Gt, 4),
            ">=" => (Self::Ge, 4),
            "+" => (Self::Add, 5),
            "-" => (Self::Sub, 5),
            "*" => (Self::Mul, 6),
            "/" => (Self::Div, 6),
            "%" => (Self::Rem, 6),
            _ => return None,
        })
    }
}

/// An expression. Every value is a 64-bit signed integer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Expr {
    Int(i64),
    Var(Name),
    Call {
        name: Name,
        args: Vec<Expr>,
    },
    Neg(Box<Expr>),
    Not(Box<Expr>),
    /// An operator, its operands, and where the operator is written.
    Binary(BinOp, Box<Expr>, Box<Expr>, usize),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    Block(Block),
}

/// A name and where it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Name {
    pub(crate) text: String,
    pub(crate) span: Range<usize>,
}

/// Statements, then the value of the block, if it has one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Block {
    pub(crate) stmts: Vec<Stmt>,
    pub(crate) value: Option<Box<Expr>>,
}

/// A statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stmt {
    Let(Name, Expr),
    Assign(Name, Expr),
    While(Expr, Block),
    For {
        var: Name,
        from: Expr,
        to: Expr,
        body: Block,
    },
    Expr(Expr),
}

/// A top-level item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ItemKind {
    /// `[export] fn name(params) = expr` or `... { block }`.
    Fn {
        exported: bool,
        name: Name,
        params: Vec<Name>,
        body: Expr,
    },
    /// `extern fn name(params)`: a function written in another language.
    Extern { name: Name, params: Vec<Name> },
    /// Text that does not read as an item.
    Unparsed,
}

/// A top-level item and the source it spans, from its first token to its
/// last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Item {
    pub(crate) kind: ItemKind,
    pub(crate) span: Range<usize>,
}

/// Why parsing stopped.
struct Stop;

struct Parser<'t> {
    tokens: &'t [Token],
    at: usize,
    depth: usize,
    /// How deep in parentheses: newlines there do not end anything.
    parens: usize,
    diagnostics: Vec<Diagnostic>,
    end: usize,
}

/// Parse the tokens of a file into items.
pub(crate) fn parse(tokens: &[Token], end: usize) -> (Vec<Item>, Vec<Diagnostic>) {
    let mut parser = Parser {
        tokens,
        at: 0,
        depth: 0,
        parens: 0,
        diagnostics: Vec::new(),
        end,
    };
    let mut items = Vec::new();
    loop {
        parser.skip_trivia();
        let Some(first) = parser.peek() else {
            break;
        };
        let start = first.span.start;
        let begin = parser.at;
        let kind = if let Ok(kind) = parser.item() {
            kind
        } else {
            parser.recover(begin);
            ItemKind::Unparsed
        };
        let last = parser.tokens[..parser.at]
            .iter()
            .rev()
            .find(|t| !matches!(t.tok, Tok::Newline | Tok::Comment))
            .map_or(start, |t| t.span.end);
        items.push(Item {
            kind,
            span: start..last.max(start),
        });
        if parser.at == begin {
            // Never stall: an item takes at least one token.
            parser.at += 1;
        }
    }
    (items, parser.diagnostics)
}

impl<'t> Parser<'t> {
    fn peek(&self) -> Option<&'t Token> {
        self.tokens.get(self.at)
    }

    fn peek_tok(&self) -> Option<&'t Tok> {
        self.peek().map(|t| &t.tok)
    }

    /// Where the next token starts, or the end of the source.
    fn here(&self) -> Range<usize> {
        self.peek().map_or(self.end..self.end, |t| t.span.clone())
    }

    fn fail<T>(&mut self, message: impl Into<String>) -> Result<T, Stop> {
        let range = self.here();
        self.diagnostics.push(Diagnostic {
            code: Code::TesselSyntax,
            range,
            message: message.into(),
        });
        Err(Stop)
    }

    fn skip_trivia(&mut self) {
        while matches!(self.peek_tok(), Some(Tok::Newline | Tok::Comment)) {
            self.at += 1;
        }
    }

    /// Skip comments, and newlines inside parentheses.
    fn skip_insignificant(&mut self) {
        while let Some(tok) = self.peek_tok() {
            match tok {
                Tok::Comment => self.at += 1,
                Tok::Newline if self.parens > 0 => self.at += 1,
                _ => break,
            }
        }
    }

    fn eat_punct(&mut self, p: &str) -> bool {
        self.skip_insignificant();
        if matches!(self.peek_tok(), Some(Tok::Punct(q)) if *q == p) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn eat_kw(&mut self, kw: Kw) -> bool {
        self.skip_insignificant();
        if self.peek_tok() == Some(&Tok::Kw(kw)) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn expect_punct(&mut self, p: &str) -> Result<(), Stop> {
        if self.eat_punct(p) {
            Ok(())
        } else {
            let found = self.describe_next();
            self.fail(format!("expected `{p}`, found {found}"))
        }
    }

    fn describe_next(&self) -> String {
        match self.peek_tok() {
            None => "the end of the text".to_owned(),
            Some(Tok::Newline) => "the end of the line".to_owned(),
            Some(Tok::Int(n)) => format!("`{n}`"),
            Some(Tok::Ident(name)) => format!("`{name}`"),
            Some(Tok::Kw(kw)) => format!("`{}`", Kw::ALL[*kw as usize]),
            Some(Tok::Punct(p)) => format!("`{p}`"),
            Some(Tok::Comment) => "a comment".to_owned(),
            Some(Tok::Bad) => "something Tessel cannot read".to_owned(),
        }
    }

    fn name(&mut self, what: &str) -> Result<Name, Stop> {
        self.skip_insignificant();
        if let Some(Token {
            tok: Tok::Ident(text),
            span,
        }) = self.peek()
        {
            self.at += 1;
            Ok(Name {
                text: text.clone(),
                span: span.clone(),
            })
        } else {
            let found = self.describe_next();
            self.fail(format!("expected {what}, found {found}"))
        }
    }

    /// Skip to the next line that starts an item.
    fn recover(&mut self, begin: usize) {
        if self.at == begin {
            self.at += 1;
        }
        while self.at < self.tokens.len() {
            let after_newline = self.at == 0
                || matches!(self.tokens[self.at - 1].tok, Tok::Newline) && self.line_start(self.at);
            if after_newline
                && matches!(
                    self.tokens[self.at].tok,
                    Tok::Kw(Kw::Fn | Kw::Export | Kw::Extern)
                )
            {
                break;
            }
            self.at += 1;
        }
        self.parens = 0;
        self.depth = 0;
    }

    /// Whether the token at `index` is the first on its line and starts it,
    /// with no space before it.
    fn line_start(&self, index: usize) -> bool {
        let prev = &self.tokens[index - 1];
        prev.span.end == self.tokens[index].span.start
    }

    fn item(&mut self) -> Result<ItemKind, Stop> {
        let exported = self.eat_kw(Kw::Export);
        if self.eat_kw(Kw::Extern) {
            if exported {
                return self.fail("`export extern` says two opposite things: choose one");
            }
            if !self.eat_kw(Kw::Fn) {
                let found = self.describe_next();
                return self.fail(format!("expected `fn` after `extern`, found {found}"));
            }
            let name = self.name("the name of a function")?;
            let params = self.params()?;
            self.end_of_item()?;
            return Ok(ItemKind::Extern { name, params });
        }
        if !self.eat_kw(Kw::Fn) {
            let found = self.describe_next();
            return self.fail(format!(
                "expected a function (`fn`, `export fn` or `extern fn`), found {found}"
            ));
        }
        let name = self.name("the name of a function")?;
        let params = self.params()?;
        let body = if self.eat_punct("=") {
            self.expr()?
        } else if self.eat_punct("{") {
            Expr::Block(self.block_rest()?)
        } else {
            let found = self.describe_next();
            return self.fail(format!(
                "expected `=` or `{{` to start the body of `{}`, found {found}",
                name.text
            ));
        };
        self.end_of_item()?;
        Ok(ItemKind::Fn {
            exported,
            name,
            params,
            body,
        })
    }

    fn end_of_item(&mut self) -> Result<(), Stop> {
        self.skip_insignificant();
        match self.peek_tok() {
            None | Some(Tok::Newline) => Ok(()),
            _ => {
                let found = self.describe_next();
                self.fail(format!("expected the end of the line, found {found}"))
            }
        }
    }

    fn params(&mut self) -> Result<Vec<Name>, Stop> {
        self.expect_punct("(")?;
        self.parens += 1;
        let mut params = Vec::new();
        if !self.eat_punct(")") {
            loop {
                params.push(self.name("a parameter name")?);
                if self.eat_punct(")") {
                    break;
                }
                self.expect_punct(",")?;
            }
        }
        self.parens -= 1;
        Ok(params)
    }

    fn deeper(&mut self) -> Result<(), Stop> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return self.fail(format!(
                "nesting deeper than {MAX_NESTING} levels is not read"
            ));
        }
        Ok(())
    }

    /// The statements and value of a block whose `{` is read.
    fn block_rest(&mut self) -> Result<Block, Stop> {
        self.deeper()?;
        let saved = self.parens;
        self.parens = 0;
        let mut stmts = Vec::new();
        let mut value: Option<Box<Expr>> = None;
        loop {
            while matches!(
                self.peek_tok(),
                Some(Tok::Newline | Tok::Comment | Tok::Punct(";"))
            ) {
                self.at += 1;
            }
            if self.eat_punct("}") {
                break;
            }
            if self.peek().is_none() {
                return self.fail("this block has no `}`");
            }
            if let Some(old) = value.take() {
                stmts.push(Stmt::Expr(*old));
            }
            match self.stmt()? {
                Stmt::Expr(expr) => value = Some(Box::new(expr)),
                stmt => stmts.push(stmt),
            }
            self.skip_insignificant();
            if let Some(Tok::Newline | Tok::Punct(";" | "}")) = self.peek_tok() {
            } else {
                let found = self.describe_next();
                return self.fail(format!("expected the end of the statement, found {found}"));
            }
        }
        self.parens = saved;
        self.depth -= 1;
        Ok(Block { stmts, value })
    }

    fn stmt(&mut self) -> Result<Stmt, Stop> {
        self.skip_insignificant();
        if self.eat_kw(Kw::Let) {
            let name = self.name("a variable name")?;
            self.expect_punct("=")?;
            return Ok(Stmt::Let(name, self.expr()?));
        }
        if self.eat_kw(Kw::While) {
            let cond = self.expr()?;
            self.expect_punct("{")?;
            return Ok(Stmt::While(cond, self.block_rest()?));
        }
        if self.eat_kw(Kw::For) {
            let var = self.name("a variable name")?;
            if !self.eat_kw(Kw::In) {
                let found = self.describe_next();
                return self.fail(format!("expected `in`, found {found}"));
            }
            let from = self.expr()?;
            self.expect_punct("..")?;
            let to = self.expr()?;
            self.expect_punct("{")?;
            let body = self.block_rest()?;
            return Ok(Stmt::For {
                var,
                from,
                to,
                body,
            });
        }
        // `name = expr` is an assignment; anything else is an expression.
        if let (Some(Tok::Ident(_)), Some(Tok::Punct("="))) = (
            self.peek_tok(),
            self.tokens.get(self.at + 1).map(|t| &t.tok),
        ) {
            let name = self.name("a variable name")?;
            self.at += 1;
            return Ok(Stmt::Assign(name, self.expr()?));
        }
        Ok(Stmt::Expr(self.expr()?))
    }

    fn expr(&mut self) -> Result<Expr, Stop> {
        self.deeper()?;
        let expr = self.binary(0)?;
        self.depth -= 1;
        Ok(expr)
    }

    /// Operators of precedence above `min`, left to right, then `|>`, the
    /// loosest of all.
    ///
    /// Each operator makes the tree one level deeper on its left, so each
    /// counts toward [`MAX_NESTING`], as a bracket does: a chain of a
    /// million `+` would otherwise be a tree the checker, the C writer and
    /// `Drop` walk a million levels deep.
    fn binary(&mut self, min: u8) -> Result<Expr, Stop> {
        let mut left = self.unary()?;
        let mut levels = 0;
        let result = self.chain(min, &mut left, &mut levels);
        self.depth -= levels;
        result.map(|()| left)
    }

    fn chain(&mut self, min: u8, left: &mut Expr, levels: &mut usize) -> Result<(), Stop> {
        loop {
            self.skip_insignificant();
            let Some(Tok::Punct(p)) = self.peek_tok() else {
                break;
            };
            if *p == "|>" && min == 0 {
                self.deeper()?;
                *levels += 1;
                self.at += 1;
                self.skip_newlines_after_operator();
                let name = self.name("a function name after `|>`")?;
                let mut args = vec![std::mem::replace(left, Expr::Int(0))];
                if self.eat_punct("(") {
                    args.extend(self.args_rest()?);
                }
                *left = Expr::Call { name, args };
                continue;
            }
            let Some((op, prec)) = BinOp::of(p) else {
                break;
            };
            if prec <= min {
                break;
            }
            self.deeper()?;
            *levels += 1;
            let at = self.here().start;
            self.at += 1;
            self.skip_newlines_after_operator();
            let right = self.binary(prec)?;
            let old = std::mem::replace(left, Expr::Int(0));
            *left = Expr::Binary(op, Box::new(old), Box::new(right), at);
        }
        Ok(())
    }

    /// A line may end with an operator and go on on the next.
    fn skip_newlines_after_operator(&mut self) {
        while matches!(self.peek_tok(), Some(Tok::Newline | Tok::Comment)) {
            self.at += 1;
        }
    }

    fn unary(&mut self) -> Result<Expr, Stop> {
        self.deeper()?;
        let expr = if self.eat_punct("-") {
            Expr::Neg(Box::new(self.unary()?))
        } else if self.eat_punct("!") {
            Expr::Not(Box::new(self.unary()?))
        } else {
            self.primary()?
        };
        self.depth -= 1;
        Ok(expr)
    }

    fn args_rest(&mut self) -> Result<Vec<Expr>, Stop> {
        self.parens += 1;
        let mut args = Vec::new();
        if !self.eat_punct(")") {
            loop {
                args.push(self.expr()?);
                if self.eat_punct(")") {
                    break;
                }
                self.expect_punct(",")?;
            }
        }
        self.parens -= 1;
        Ok(args)
    }

    fn primary(&mut self) -> Result<Expr, Stop> {
        self.skip_insignificant();
        let Some(token) = self.peek() else {
            return self.fail("expected a value, found the end of the text");
        };
        match &token.tok {
            Tok::Int(n) => {
                self.at += 1;
                Ok(Expr::Int(*n))
            }
            Tok::Ident(_) => {
                let name = self.name("a name")?;
                if self.eat_punct("(") {
                    let args = self.args_rest()?;
                    Ok(Expr::Call { name, args })
                } else {
                    Ok(Expr::Var(name))
                }
            }
            Tok::Punct("(") => {
                self.at += 1;
                self.parens += 1;
                let inner = self.expr()?;
                self.expect_punct(")")?;
                self.parens -= 1;
                Ok(inner)
            }
            Tok::Punct("{") => {
                self.at += 1;
                Ok(Expr::Block(self.block_rest()?))
            }
            Tok::Kw(Kw::If) => {
                self.at += 1;
                self.if_rest()
            }
            _ => {
                let found = self.describe_next();
                self.fail(format!("expected a value, found {found}"))
            }
        }
    }

    /// `if c then a else b`, or `if c { … } else { … }`; an `else` may start
    /// the next line.
    /// Each `else if` is a level deeper, and counts toward [`MAX_NESTING`].
    fn if_rest(&mut self) -> Result<Expr, Stop> {
        self.deeper()?;
        let expr = self.if_inner()?;
        self.depth -= 1;
        Ok(expr)
    }

    fn if_inner(&mut self) -> Result<Expr, Stop> {
        let cond = self.expr()?;
        let then = if self.eat_kw(Kw::Then) {
            self.skip_newlines_after_operator();
            self.expr()?
        } else if self.eat_punct("{") {
            Expr::Block(self.block_rest()?)
        } else {
            let found = self.describe_next();
            return self.fail(format!(
                "expected `then` or `{{` after the condition, found {found}"
            ));
        };
        let mark = self.at;
        self.skip_newlines_after_operator();
        if !self.eat_kw(Kw::Else) {
            self.at = mark;
            return self.fail("an `if` needs an `else`: every `if` in Tessel has a value");
        }
        self.skip_newlines_after_operator();
        let otherwise = if self.eat_kw(Kw::If) {
            self.if_rest()?
        } else {
            self.expr()?
        };
        Ok(Expr::If(
            Box::new(cond),
            Box::new(then),
            Box::new(otherwise),
        ))
    }
}
