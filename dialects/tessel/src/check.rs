//! Names and arity: what a Tessel program refers to must exist, and calls
//! pass as many values as the function takes.

use std::collections::{HashMap, HashSet};

use liminal_dialect::{Code, Diagnostic};

use crate::syntax::{Block, Expr, Item, ItemKind, Name, Stmt};

/// Functions every program has, with how many values they take.
pub(crate) const BUILTINS: [(&str, usize); 2] = [("print", 1), ("assert", 1)];

/// Words C reserves, which an exported or external function cannot be
/// called, since the name is used as it is in C.
const C_RESERVED: [&str; 44] = [
    "auto",
    "break",
    "case",
    "char",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extern",
    "float",
    "for",
    "goto",
    "if",
    "inline",
    "int",
    "long",
    "register",
    "restrict",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "struct",
    "switch",
    "typedef",
    "union",
    "unsigned",
    "void",
    "volatile",
    "while",
    "bool",
    "true",
    "false",
    "alignas",
    "alignof",
    "nullptr",
    "typeof",
    "constexpr",
    "static_assert",
    "thread_local",
];

/// What each function name refers to.
pub(crate) struct Functions {
    /// Arity, and whether the name is used as it is in C (exported or
    /// external).
    pub(crate) by_name: HashMap<String, (usize, bool)>,
}

/// Check `items`: every name is defined once, every call fits.
pub(crate) fn check(items: &[Item]) -> (Functions, Vec<Diagnostic>) {
    let mut diagnostics = Vec::new();
    let mut by_name: HashMap<String, (usize, bool)> = HashMap::new();
    for item in items {
        let (name, params, as_is) = match &item.kind {
            ItemKind::Fn {
                exported,
                name,
                params,
                ..
            } => (name, params, *exported),
            ItemKind::Extern { name, params } => (name, params, true),
            ItemKind::Unparsed => continue,
        };
        if BUILTINS.iter().any(|(b, _)| *b == name.text) {
            diagnostics.push(Diagnostic {
                code: Code::TesselCheck,
                range: name.span.clone(),
                message: format!("`{}` is built in and cannot be defined again", name.text),
            });
            continue;
        }
        if by_name.contains_key(&name.text) {
            diagnostics.push(Diagnostic {
                code: Code::TesselCheck,
                range: name.span.clone(),
                message: format!("`{}` is defined twice", name.text),
            });
            continue;
        }
        if as_is && name.text != "main" && C_RESERVED.contains(&name.text.as_str()) {
            diagnostics.push(Diagnostic {
                code: Code::TesselCheck,
                range: name.span.clone(),
                message: format!(
                    "`{}` is a word C reserves, so it cannot name a function C sees",
                    name.text
                ),
            });
        }
        if name.text == "main" && !params.is_empty() {
            diagnostics.push(Diagnostic {
                code: Code::TesselCheck,
                range: name.span.clone(),
                message: "`main` takes no parameters".to_owned(),
            });
        }
        let mut seen = HashSet::new();
        for param in params {
            if !seen.insert(param.text.as_str()) {
                diagnostics.push(Diagnostic {
                    code: Code::TesselCheck,
                    range: param.span.clone(),
                    message: format!("`{}` is a parameter twice", param.text),
                });
            }
        }
        by_name.insert(name.text.clone(), (params.len(), as_is));
    }
    let functions = Functions { by_name };
    for item in items {
        if let ItemKind::Fn { params, body, .. } = &item.kind {
            let mut scopes = vec![
                params
                    .iter()
                    .map(|p| p.text.clone())
                    .collect::<HashSet<_>>(),
            ];
            Walk {
                functions: &functions,
                scopes: &mut scopes,
                diagnostics: &mut diagnostics,
            }
            .expr(body);
        }
    }
    (functions, diagnostics)
}

struct Walk<'a> {
    functions: &'a Functions,
    scopes: &'a mut Vec<HashSet<String>>,
    diagnostics: &'a mut Vec<Diagnostic>,
}

impl Walk<'_> {
    fn defined(&self, name: &str) -> bool {
        self.scopes.iter().any(|scope| scope.contains(name))
    }

    fn variable(&mut self, name: &Name) {
        if !self.defined(&name.text) {
            let hint = if self.functions.by_name.contains_key(&name.text) {
                format!("; to call it, write `{}(…)`", name.text)
            } else {
                String::new()
            };
            self.diagnostics.push(Diagnostic {
                code: Code::TesselCheck,
                range: name.span.clone(),
                message: format!("`{}` is not a variable here{hint}", name.text),
            });
        }
    }

    fn expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Int(_) => {}
            Expr::Var(name) => self.variable(name),
            Expr::Call { name, args } => {
                let arity = BUILTINS
                    .iter()
                    .find(|(b, _)| *b == name.text)
                    .map(|(_, n)| *n)
                    .or_else(|| self.functions.by_name.get(&name.text).map(|(n, _)| *n));
                match arity {
                    None => self.diagnostics.push(Diagnostic {
                        code: Code::TesselCheck,
                        range: name.span.clone(),
                        message: format!(
                            "no function `{}`; a function written in another language needs \
                             `extern fn {}(…)`",
                            name.text, name.text
                        ),
                    }),
                    Some(n) if n != args.len() => self.diagnostics.push(Diagnostic {
                        code: Code::TesselCheck,
                        range: name.span.clone(),
                        message: format!(
                            "`{}` takes {n} value{}, and is given {}",
                            name.text,
                            if n == 1 { "" } else { "s" },
                            args.len()
                        ),
                    }),
                    Some(_) => {}
                }
                for arg in args {
                    self.expr(arg);
                }
            }
            Expr::Neg(inner) | Expr::Not(inner) => self.expr(inner),
            Expr::Binary(_, a, b, _) => {
                self.expr(a);
                self.expr(b);
            }
            Expr::If(c, a, b) => {
                self.expr(c);
                self.expr(a);
                self.expr(b);
            }
            Expr::Block(block) => self.block(block, None),
        }
    }

    fn block(&mut self, block: &Block, var: Option<&Name>) {
        self.scopes
            .push(var.map(|v| v.text.clone()).into_iter().collect());
        for stmt in &block.stmts {
            match stmt {
                Stmt::Let(name, value) => {
                    self.expr(value);
                    let scope = self.scopes.last_mut().expect("a scope");
                    if !scope.insert(name.text.clone()) {
                        self.diagnostics.push(Diagnostic {
                            code: Code::TesselCheck,
                            range: name.span.clone(),
                            message: format!(
                                "`{}` is already a variable of this block; assign it with `{} = …`",
                                name.text, name.text
                            ),
                        });
                    }
                }
                Stmt::Assign(name, value) => {
                    self.variable(name);
                    self.expr(value);
                }
                Stmt::While(cond, body) => {
                    self.expr(cond);
                    self.block(body, None);
                }
                Stmt::For {
                    var,
                    from,
                    to,
                    body,
                } => {
                    self.expr(from);
                    self.expr(to);
                    self.block(body, Some(var));
                }
                Stmt::Expr(expr) => self.expr(expr),
            }
        }
        if let Some(value) = &block.value {
            self.expr(value);
        }
        self.scopes.pop();
    }
}
