//! Tessel to C.
//!
//! The C is GNU C11 (`gcc` and `clang` both take it): a block that has a
//! value is a statement expression, `({ … })`. Every value is an
//! `int64_t`. Arithmetic wraps on overflow, as two's complement does, and
//! dividing by zero stops the program with a message, so no Tessel program
//! has undefined behaviour in C. A function that is exported, or one named
//! `main`, keeps its name in C; the rest are `static` and get the prefix
//! `tessel_`, so they cannot clash with the other languages of a program.
//! `main`'s value is the program's exit status.

use std::fmt::Write as _;

use crate::check::Functions;
use crate::syntax::{BinOp, Block, Expr, Item, ItemKind, Name, Stmt};

/// The helpers every translated program starts with.
const PRELUDE: &str = r#"#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <inttypes.h>

static int64_t tessel_wrap_add(int64_t a, int64_t b) { return (int64_t)((uint64_t)a + (uint64_t)b); }
static int64_t tessel_wrap_sub(int64_t a, int64_t b) { return (int64_t)((uint64_t)a - (uint64_t)b); }
static int64_t tessel_wrap_mul(int64_t a, int64_t b) { return (int64_t)((uint64_t)a * (uint64_t)b); }
static int64_t tessel_div(int64_t a, int64_t b, int line) {
    if (b == 0) { fprintf(stderr, "tessel: division by zero on line %d\n", line); exit(70); }
    if (b == -1) { return tessel_wrap_sub(0, a); }
    return a / b;
}
static int64_t tessel_rem(int64_t a, int64_t b, int line) {
    if (b == 0) { fprintf(stderr, "tessel: division by zero on line %d\n", line); exit(70); }
    if (b == -1) { return 0; }
    return a % b;
}
static int64_t tessel_print(int64_t x) { printf("%" PRId64 "\n", x); fflush(stdout); return x; }
static int64_t tessel_assert(int64_t x, int line) {
    if (!x) { fprintf(stderr, "tessel: assertion failed on line %d\n", line); exit(70); }
    return x;
}
"#;

/// The C for `items`, which have been checked. `line_of` gives the line
/// number of a byte offset, for messages.
pub(crate) fn translate(
    items: &[Item],
    functions: &Functions,
    line_of: &dyn Fn(usize) -> usize,
) -> String {
    let mut out = String::from(PRELUDE);
    out.push('\n');
    let mut has_main = false;
    // Declarations first, so functions may call each other in any order.
    for item in items {
        match &item.kind {
            ItemKind::Fn { name, params, .. } => {
                has_main |= name.text == "main";
                let _ = writeln!(out, "{};", signature(name, params, functions, true));
            }
            ItemKind::Extern { name, params } => {
                let _ = writeln!(out, "{};", c_signature(&name.text, params.len()));
            }
            ItemKind::Unparsed => {}
        }
    }
    out.push('\n');
    let mut writer = Writer {
        functions,
        line_of,
        temp: 0,
    };
    for item in items {
        if let ItemKind::Fn {
            name, params, body, ..
        } = &item.kind
        {
            let _ = writeln!(out, "{} {{", signature(name, params, functions, false));
            out.push_str("    return ");
            writer.expr(body, &mut out);
            out.push_str(";\n}\n\n");
        }
    }
    if has_main {
        out.push_str("int main(void) { return (int)tessel_main(); }\n");
    }
    out
}

/// A function's name in C.
fn c_name(name: &str, functions: &Functions) -> String {
    match functions.by_name.get(name) {
        Some((_, true)) if name != "main" => name.to_owned(),
        _ => format!("tessel_{name}"),
    }
}

fn c_signature(name: &str, arity: usize) -> String {
    let params = if arity == 0 {
        "void".to_owned()
    } else {
        (0..arity).map(|_| "int64_t").collect::<Vec<_>>().join(", ")
    };
    format!("int64_t {name}({params})")
}

fn signature(name: &Name, params: &[Name], functions: &Functions, declaration: bool) -> String {
    let exported =
        matches!(functions.by_name.get(&name.text), Some((_, true))) && name.text != "main";
    let storage = if exported { "" } else { "static " };
    let list = if params.is_empty() {
        "void".to_owned()
    } else if declaration {
        params
            .iter()
            .map(|_| "int64_t")
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        params
            .iter()
            .map(|p| format!("int64_t v_{}", p.text))
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!("{storage}int64_t {}({list})", c_name(&name.text, functions))
}

struct Writer<'a> {
    functions: &'a Functions,
    line_of: &'a dyn Fn(usize) -> usize,
    temp: usize,
}

impl Writer<'_> {
    fn expr(&mut self, expr: &Expr, out: &mut String) {
        match expr {
            Expr::Int(n) => {
                if *n == i64::MIN {
                    out.push_str("INT64_MIN");
                } else {
                    let _ = write!(out, "INT64_C({n})");
                }
            }
            Expr::Var(name) => {
                let _ = write!(out, "v_{}", name.text);
            }
            Expr::Call { name, args } => {
                let line = (self.line_of)(name.span.start);
                match name.text.as_str() {
                    "print" => out.push_str("tessel_print("),
                    "assert" => out.push_str("tessel_assert("),
                    other => {
                        out.push_str(&c_name(other, self.functions));
                        out.push('(');
                    }
                }
                for (i, arg) in args.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    self.expr(arg, out);
                }
                if name.text == "assert" {
                    let _ = write!(out, ", {line}");
                }
                out.push(')');
            }
            Expr::Neg(inner) => {
                out.push_str("tessel_wrap_sub(0, ");
                self.expr(inner, out);
                out.push(')');
            }
            Expr::Not(inner) => {
                out.push_str("(int64_t)(");
                self.expr(inner, out);
                out.push_str(" == 0)");
            }
            Expr::Binary(op, a, b, at) => self.binary(*op, a, b, *at, out),
            Expr::If(c, a, b) => {
                out.push_str("((");
                self.expr(c, out);
                out.push_str(") != 0 ? (");
                self.expr(a, out);
                out.push_str(") : (");
                self.expr(b, out);
                out.push_str("))");
            }
            Expr::Block(block) => self.block(block, out),
        }
    }

    fn binary(&mut self, op: BinOp, a: &Expr, b: &Expr, at: usize, out: &mut String) {
        let call = |name: &str| format!("{name}(");
        let (open, mid, close) = match op {
            BinOp::Add => (call("tessel_wrap_add"), ", ", ")".to_owned()),
            BinOp::Sub => (call("tessel_wrap_sub"), ", ", ")".to_owned()),
            BinOp::Mul => (call("tessel_wrap_mul"), ", ", ")".to_owned()),
            BinOp::Div | BinOp::Rem => {
                let line = (self.line_of)(at);
                let name = if op == BinOp::Div {
                    "tessel_div"
                } else {
                    "tessel_rem"
                };
                (call(name), ", ", format!(", {line})"))
            }
            BinOp::Or => (
                "(int64_t)((".to_owned(),
                ") != 0 || (",
                ") != 0)".to_owned(),
            ),
            BinOp::And => (
                "(int64_t)((".to_owned(),
                ") != 0 && (",
                ") != 0)".to_owned(),
            ),
            BinOp::Eq => ("(int64_t)((".to_owned(), ") == (", "))".to_owned()),
            BinOp::Ne => ("(int64_t)((".to_owned(), ") != (", "))".to_owned()),
            BinOp::Lt => ("(int64_t)((".to_owned(), ") < (", "))".to_owned()),
            BinOp::Le => ("(int64_t)((".to_owned(), ") <= (", "))".to_owned()),
            BinOp::Gt => ("(int64_t)((".to_owned(), ") > (", "))".to_owned()),
            BinOp::Ge => ("(int64_t)((".to_owned(), ") >= (", "))".to_owned()),
        };
        out.push_str(&open);
        self.expr(a, out);
        out.push_str(mid);
        self.expr(b, out);
        out.push_str(&close);
    }

    fn block(&mut self, block: &Block, out: &mut String) {
        out.push_str("({ ");
        for stmt in &block.stmts {
            self.stmt(stmt, out);
        }
        match &block.value {
            Some(value) => {
                out.push_str("(int64_t)(");
                self.expr(value, out);
                out.push_str("); })");
            }
            None => out.push_str("INT64_C(0); })"),
        }
    }

    /// A block used as a statement: its value is not needed.
    fn body(&mut self, block: &Block, out: &mut String) {
        out.push_str("{ ");
        for stmt in &block.stmts {
            self.stmt(stmt, out);
        }
        if let Some(value) = &block.value {
            out.push_str("(void)(");
            self.expr(value, out);
            out.push_str("); ");
        }
        out.push_str("} ");
    }

    fn stmt(&mut self, stmt: &Stmt, out: &mut String) {
        match stmt {
            Stmt::Let(name, value) => {
                let _ = write!(out, "int64_t v_{} = ", name.text);
                self.expr(value, out);
                out.push_str("; ");
            }
            Stmt::Assign(name, value) => {
                let _ = write!(out, "v_{} = ", name.text);
                self.expr(value, out);
                out.push_str("; ");
            }
            Stmt::While(cond, body) => {
                out.push_str("while ((");
                self.expr(cond, out);
                out.push_str(") != 0) ");
                self.body(body, out);
            }
            Stmt::For {
                var,
                from,
                to,
                body,
            } => {
                self.temp += 1;
                let end = format!("tessel_end_{}", self.temp);
                let _ = write!(out, "for (int64_t v_{v} = ", v = var.text);
                self.expr(from, out);
                let _ = write!(out, ", {end} = ");
                self.expr(to, out);
                let _ = write!(out, "; v_{v} < {end}; v_{v}++) ", v = var.text);
                self.body(body, out);
            }
            Stmt::Expr(expr) => {
                out.push_str("(void)(");
                self.expr(expr, out);
                out.push_str("); ");
            }
        }
    }
}
