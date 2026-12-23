//! The checker: what it accepts, what it gives backends, and what it
//! reports, at the place it came from.

use std::fmt::Write as _;

use liminal_ir::checked::{BinOp, ExprKind, Linkage, Stmt, Ty};
use liminal_ir::{Kind, SymbolKind, Type, check_text};

/// Check `text`; it must have no problems.
fn ok(text: &str) -> liminal_ir::Checked {
    let checked = check_text(text, "test");
    assert!(
        checked.problems.is_empty(),
        "{text}\n{:#?}",
        checked.problems
    );
    checked
}

/// The keys of the problems in `text`, and the text each points at.
fn problems(text: &str) -> Vec<(&'static str, String)> {
    check_text(text, "test")
        .problems
        .into_iter()
        .map(|p| (p.key, text[p.span].to_owned()))
        .collect()
}

#[track_caller]
fn has_problem(text: &str, key: &str, at: &str) {
    let found = problems(text);
    assert!(
        found.iter().any(|(k, t)| *k == key && t == at),
        "{text}: expected {key} at {at:?}, found {found:?}"
    );
}

const COLLATZ: &str = r#"
(import puts ((s ptr)) i32)
(func collatz export ((n i64)) i64
  (let steps 0)
  (while (ne n 1)
    (set n (if (eq (rem n 2) 0) (div n 2) (add (mul 3 n) 1)))
    (set steps (add steps 1)))
  steps)
(func main entry () i64
  (call puts "hi")
  (call collatz 27))
"#;

#[test]
fn a_program_checks() {
    let checked = ok(COLLATZ);
    let module = &checked.module;
    assert_eq!(module.functions.len(), 3);
    let collatz = module.function("collatz").unwrap();
    assert_eq!(collatz.linkage, Linkage::Export);
    assert_eq!(collatz.sig.params, [Type::I64]);
    assert_eq!(collatz.sig.ret, Some(Type::I64));
    let body = collatz.body.as_ref().unwrap();
    assert_eq!(body.locals.len(), 2, "the parameter and `steps`");
    assert_eq!(body.locals[1].ty, Type::I64);
    let value = body.block.value.as_ref().unwrap();
    assert_eq!(value.kind, ExprKind::Local(1));
    assert_eq!(module.entry().unwrap().name, "main");
    assert_eq!(module.strings, [b"hi\0".to_vec()]);
    assert_eq!(module.function("puts").unwrap().linkage, Linkage::Import);
    assert_eq!(checked.exports().count(), 1);
    assert_eq!(checked.imports().count(), 1);
}

#[test]
fn numbers_take_the_type_they_are_used_as() {
    let checked = ok("(func f ((x u8) (y f32)) bool (&& (lt x 200) (gt y 1)))");
    let body = checked.module.functions[0].body.as_ref().unwrap();
    let ExprKind::And(a, b) = &body.block.value.as_ref().unwrap().kind else {
        panic!("an `&&`");
    };
    let ExprKind::Binary(BinOp::Lt, _, two_hundred) = &a.kind else {
        panic!("a `lt`");
    };
    assert_eq!(two_hundred.ty, Ty::Value(Type::U8));
    assert_eq!(two_hundred.kind, ExprKind::Int(200));
    let ExprKind::Binary(BinOp::Gt, _, one) = &b.kind else {
        panic!("a `gt`");
    };
    assert_eq!(one.kind, ExprKind::Float(1.0));
    // With nothing to go by, an integer is i64 and a float f64.
    let checked = ok("(func f () f64 (let a 1) (let b 1.5) b)");
    let locals = &checked.module.functions[0].body.as_ref().unwrap().locals;
    assert_eq!((locals[0].ty, locals[1].ty), (Type::I64, Type::F64));
    // Negative numbers are two's complement, sign-extended.
    let checked = ok("(func f () i8 -1)");
    let value = &checked.module.functions[0]
        .body
        .as_ref()
        .unwrap()
        .block
        .value;
    assert_eq!(value.as_ref().unwrap().kind, ExprKind::Int(u64::MAX));
    ok("(func f () u64 0xffff_ffff_ffff_ffff)");
    ok("(func f () i64 (add 1_000 0b101))");
    // An integer where an `f32` is wanted is rounded to one, as a float
    // written there is: 2^24 + 1 is no `f32`.
    let checked = ok("(func f () f32 16777217)");
    let value = &checked.module.functions[0]
        .body
        .as_ref()
        .unwrap()
        .block
        .value;
    assert_eq!(value.as_ref().unwrap().kind, ExprKind::Float(16_777_216.0));
}

#[test]
fn numbers_that_do_not_fit() {
    has_problem("(func f () u8 256)", "number-range", "256");
    has_problem(
        "(func f () i64 9223372036854775808)",
        "number-range",
        "9223372036854775808",
    );
    has_problem("(func f () i64 12abc)", "bad-number", "12abc");
    has_problem("(func f () i64 1.5)", "type-mismatch", "1.5");
    has_problem("(func f () bool 1)", "type-mismatch", "1");
}

#[test]
fn names() {
    has_problem("(func f () i64 y)", "unknown-variable", "y");
    has_problem(
        "(func g () i64 1) (func f () i64 g)",
        "unknown-variable-function",
        "g",
    );
    has_problem("(func f () i64 (call g))", "unknown-function", "g");
    has_problem("(func f ((x i64)) i64 (call f))", "arity", "f");
    has_problem("(func f () i64 1) (func f () i64 2)", "duplicate", "f");
    has_problem("(func f ((x i64) (x i64)) i64 x)", "duplicate-param", "x");
    has_problem(
        "(func f () i64 (let x 1) (let x 2) x)",
        "duplicate-local",
        "x",
    );
    has_problem("(func f () i64 (set y 1) 0)", "unknown-variable", "y");
    // A local is seen from its `let` to the end of its block.
    has_problem("(func f () i64 (do (let x 1)) x)", "unknown-variable", "x");
    has_problem("(func f () i64 (let x x) x)", "unknown-variable", "x");
    // An inner block may use a name again.
    ok("(func f ((x i64)) i64 (let x 2) (do (let x 3) x))");
}

#[test]
fn the_arity_message_counts_values() {
    let checked = check_text("(func f ((x i64)) i64 (call f))", "test");
    assert_eq!(
        checked.problems[0].message,
        "`f` takes 1 value, and is given 0"
    );
    assert_eq!(
        checked.problems[0].message_with("`{name}` wants {expected}, has {given}"),
        "`f` wants 1, has 0"
    );
}

#[test]
fn types_must_agree() {
    has_problem("(func f ((x i32)) i64 x)", "type-mismatch", "x");
    has_problem(
        "(func f ((x i64) (y f64)) i64 (add x y))",
        "type-mismatch",
        "y",
    );
    has_problem("(func f ((b bool)) bool (add b b))", "op-type", "(add b b)");
    has_problem("(func f ((x f64)) f64 (shl x 1))", "op-type", "(shl x 1)");
    has_problem("(func f ((x i64)) i64 (if x 1 2))", "type-mismatch", "x");
    has_problem(
        "(func f ((p ptr)) f64 (cast f64 p))",
        "bad-cast",
        "(cast f64 p)",
    );
    has_problem(
        "(func g () void) (func f () i64 (call g))",
        "no-value",
        "(call g)",
    );
    has_problem("(func f () i64 (let x 1))", "no-value", "(let x 1)");
    ok("(func f ((x f64)) i32 (cast i32 x))");
    ok("(func f ((p ptr)) bool (eq (cast i64 p) 0))");
    ok("(func f ((x i64)) i64 (i64 x))");
}

#[test]
fn if_and_blocks_give_values() {
    ok("(func f ((c bool)) i64 (if c 1 (do (let y 2) y)))");
    ok("(func f ((c bool)) i64 (if i64 c 1 2))");
    // Without `else`, `if` gives nothing.
    has_problem("(func f ((c bool)) i64 (if c 1))", "no-value", "(if c 1)");
    // A branch that returns gives no value and needs none.
    ok("(func f ((c bool)) i64 (if c (return 1) 2))");
    ok("(func f ((c bool)) i64 (if c (return 1) (return 2)))");
}

/// A block that ends in a statement where a value is wanted is said once,
/// at the statement, not again at the `do` that holds it.
#[test]
fn a_block_without_a_value_is_said_once() {
    for (text, at) in [
        ("(func f () i64 (do (let x 1)))", "(let x 1)"),
        (
            "(func f ((c bool)) i64 (if c (do (while c)) 1))",
            "(while c)",
        ),
        ("(func f () i64 (do))", "(do)"),
    ] {
        assert_eq!(problems(text), [("no-value", at.to_owned())], "{text}");
    }
}

#[test]
fn loops_and_returns() {
    ok("(func f () i64 (let i 0) (while true (set i (add i 1)) (if (gt i 10) (break))) i)");
    has_problem("(func f () void (break))", "outside-loop", "(break)");
    has_problem("(func f () void (return 1))", "return-value", "1");
    has_problem("(func f () i64 (return))", "missing-value", "(return)");
    ok("(func f () i64 (return 3))");
}

#[test]
fn caller_line_is_filled_in() {
    let text = "(func fail ((line i64 caller-line)) void)\n(func f () void\n\n  (call fail))";
    let checked = ok(text);
    let body = checked.module.function("f").unwrap().body.as_ref().unwrap();
    let Stmt::Expr(call) = &body.block.stmts[0] else {
        panic!("a call");
    };
    let ExprKind::Call { args, .. } = &call.kind else {
        panic!("a call");
    };
    assert_eq!(args[0].kind, ExprKind::Int(4), "the call is on line 4");
    // The line is not counted among the values a caller passes.
    has_problem(
        "(func fail ((line i64 caller-line)) void) (func f () void (call fail 1))",
        "arity",
        "fail",
    );
}

#[test]
fn memory() {
    let checked = ok("
(struct pair (tag u8) (value f64))
(global table (array pair 4) export)
(func f ((i i64)) f64
  (let p (index (addr table) pair i))
  (store f64 (field p pair value) 1.5)
  (let buf (stack (array u8 32)))
  (store u8 (offset buf 3) 65)
  (load f64 (field p pair value)))
");
    let table = &checked.module.globals[0];
    assert_eq!((table.size, table.align), (64, 8));
    let body = checked.module.functions[0].body.as_ref().unwrap();
    assert_eq!(body.slots[0].size, 32);
    has_problem(
        "(struct s (x i64)) (func f ((p ptr)) ptr (field p s y))",
        "unknown-field",
        "y",
    );
    has_problem("(struct s (x s))", "struct-cycle", "(struct s (x s))");
    has_problem("(func f () ptr (stack nothing))", "unknown-type", "nothing");
}

#[test]
fn symbols_c_can_see() {
    has_problem("(func int export () i64 1)", "c-reserved", "int");
    has_problem("(import my-fn () void)", "not-c-name", "my-fn");
    has_problem("(func f entry ((x i64)) i64 x)", "entry-params", "f");
    has_problem(
        "(func f entry () i64 0) (func g entry () i64 0)",
        "duplicate-entry",
        "g",
    );
    // Internal names may be anything.
    ok("(func tessel.div ((a i64)) i64 a) (func main entry () i64 (call tessel.div 1))");
}

#[test]
fn provided_functions_are_described_not_called() {
    let checked = ok("(provide rust_square ((x i64)) i64)");
    assert_eq!(checked.provides[0].name, "rust_square");
    assert_eq!(checked.provides[0].sig.params, [Type::I64]);
    has_problem(
        "(provide sq ((x i64)) i64) (func f () i64 (call sq 2))",
        "call-provided",
        "sq",
    );
}

#[test]
fn definitions_and_uses_are_found() {
    let text = "(func g ((a i64)) i64 a)\n(func f () i64 (let x 1) (call g x))";
    let checked = ok(text);
    let at =
        |needle: &str, nth: usize| text.match_indices(needle).nth(nth).map(|(i, _)| i).unwrap();
    let g = checked.symbol_at(at("g x", 0)).unwrap();
    assert_eq!((g.name.as_str(), g.kind), ("g", SymbolKind::Function));
    assert_eq!(g.detail, "fn g(a: i64) -> i64");
    assert_eq!(&text[g.span.clone()], "g");
    let x = checked.symbol_at(at("x))", 0)).unwrap();
    assert_eq!((x.kind, x.detail.as_str()), (SymbolKind::Local, "i64"));
}

#[test]
fn builtin_names_cannot_be_defined_again() {
    let (builtin, _) = liminal_ir::sexpr::read("(func print ((x i64)) i64 x)", 0);
    let (user, _) = liminal_ir::sexpr::read("(func print () i64 1)", 100);
    let checked = liminal_ir::check(
        &[
            liminal_ir::Unit {
                items: &builtin,
                builtin: true,
                exposes: None,
            },
            liminal_ir::Unit {
                items: &user,
                builtin: false,
                exposes: None,
            },
        ],
        &liminal_ir::Options {
            name: "t".to_owned(),
            line_of: &|_| 1,
        },
    );
    assert_eq!(checked.problems.len(), 1);
    assert_eq!(checked.problems[0].key, "builtin-redefined");
    assert_eq!(checked.problems[0].span, 106..111);
    assert!(!checked.problems[0].builtin);
}

#[test]
fn syntax_problems_are_syntax() {
    let checked = check_text("(func f () i64 (frob 1))", "t");
    assert_eq!(checked.problems[0].kind, Kind::Syntax);
    let checked = check_text("(func f () i64 \"x", "t");
    assert!(checked.problems.iter().any(|p| p.kind == Kind::Syntax));
}

#[test]
fn hostile_nesting_stays_on_the_stack() {
    // The reader refuses lists deeper than it allows; up to that depth the
    // checker's recursion fits on a small stack.
    let depth = liminal_ir::sexpr::MAX_DEPTH - 4;
    let text = format!(
        "(func f () i64 {}1{})",
        "(add 1 ".repeat(depth),
        ")".repeat(depth)
    );
    let count = std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || check_text(&text, "t").problems.len())
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn hostile_types_and_globals_are_refused_not_a_crash() {
    // Too large to lay out: reported, never allocated.
    has_problem(
        "(global g (array u8 1000000000000000) (bytes \"x\"))",
        "type-too-large",
        "(global g (array u8 1000000000000000) (bytes \"x\"))",
    );
    has_problem(
        "(func f () ptr (stack (array u8 2000000000)))",
        "stack-too-large",
        "(stack (array u8 2000000000))",
    );
    // A global starts as a constant, never as code.
    has_problem("(global g i64 (let x 1))", "init-const", "(let x 1)");
    has_problem("(global g i64 (call f))", "init-const", "(call f)");
    ok("(global g i64 (neg 5)) (global h u8 (u8 7)) (global s i64 (size i32))");
    // A big global that starts with a few bytes keeps only those.
    let checked = ok("(global g (array u8 1000000) (bytes \"ab\"))");
    assert_eq!(checked.module.globals[0].init.as_deref(), Some(&b"ab"[..]));
    // Every way `field` can miss a struct is reported.
    has_problem(
        "(func f ((p ptr)) ptr (field p (array u8 2) x))",
        "form",
        "(array u8 2)",
    );
    // A struct that fails is reported once and costs no more after that.
    let mut chain = String::from("(struct s0 (a s0))");
    for i in 1..60 {
        let _ = write!(chain, "(struct s{i} (a s{}) (b s{}))", i - 1, i - 1);
    }
    let checked = check_text(&chain, "t");
    assert_eq!(
        checked
            .problems
            .iter()
            .filter(|p| p.key == "struct-cycle")
            .count(),
        1
    );
}

#[test]
fn a_name_is_a_name_however_it_is_spelled() {
    // `|null|` is a variable, `|i64|` a function: never the IR's words.
    let checked = ok(
        "(func |i64| ((|null| i64)) i64 (let |true| (add |null| 1)) |true|)
         (func g () i64 (call |i64| 2))",
    );
    let f = checked
        .module
        .function("i64")
        .expect("a function called i64");
    assert_eq!(f.sig.params, [Type::I64]);
    // Written back, a name keeps its bars, and reads back as itself.
    let (items, problems) = liminal_ir::sexpr::read("(f |a\\|b| |x|)", 0);
    assert_eq!(problems, Vec::new());
    assert_eq!(items[0].to_string(), "(f |a\\|b| |x|)");
    assert_eq!(items[0].as_list().unwrap()[1].as_name(), Some("a|b"));
    has_problem("(func f () i64 |nope|)", "unknown-variable", "|nope|");
    // `||` is still the operator.
    ok("(func f ((|a| bool) (b bool)) bool (|| |a| b))");
}

#[test]
fn builtin_code_keeps_what_it_does_not_expose() {
    let runtime = "(import write ((fd i32) (p ptr) (n u64)) i64)
                   (func helper () i64 7)
                   (func print ((x i64)) i64 (call write 2 null 0) (call helper))";
    let (builtin, _) = liminal_ir::sexpr::read(runtime, 0);
    let run = |user: &str| {
        let (user, _) = liminal_ir::sexpr::read(user, 1000);
        liminal_ir::check(
            &[
                liminal_ir::Unit {
                    items: &builtin,
                    builtin: true,
                    exposes: Some(&["print"]),
                },
                liminal_ir::Unit {
                    items: &user,
                    builtin: false,
                    exposes: None,
                },
            ],
            &liminal_ir::Options {
                name: "t".to_owned(),
                line_of: &|_| 1,
            },
        )
    };
    // The file may have its own `write` and `helper`, named as its users
    // name things; the runtime still calls its own.
    let checked = run("(func |write| () i64 1) (func |helper| () i64 (call print (call |write|)))");
    assert_eq!(checked.problems, Vec::new());
    // A name written so cannot see the runtime's.
    let checked = run("(func f () i64 (call |helper|))");
    assert_eq!(checked.problems[0].key, "unknown-function");
    // An atom, as a grammar's templates write, can.
    let checked = run("(func |helper| () i64 1) (func f () i64 (call helper))");
    assert_eq!(checked.problems, Vec::new());
    let f = checked.module.function("f").expect("f");
    let value = f.body.as_ref().and_then(|b| b.block.value.as_deref());
    let Some(ExprKind::Call { func, .. }) = value.map(|v| &v.kind) else {
        panic!("f calls: {value:?}");
    };
    // The runtime was read from byte 0, the file from byte 1000.
    assert!(
        checked.module.functions[*func].span.start < 1000,
        "the runtime's helper"
    );
    // What is exposed is still built in.
    assert_eq!(
        run("(func print () i64 1)").problems[0].key,
        "builtin-redefined"
    );
    // And a symbol the runtime imports cannot be one the file imports too.
    let checked = run("(import write ((x i64)) i64)");
    assert_eq!(checked.problems[0].key, "runtime-symbol");
}

/// IR a program makes may nest deeper than its text form is read: it is
/// checked to `MAX_CHECK_DEPTH` levels, whatever the caller's stack, and
/// refused past it.
#[test]
fn deep_made_ir_is_checked_to_its_limit_then_refused() {
    use liminal_ir::Sexpr;
    fn nested(levels: usize) -> Sexpr {
        let mut e = Sexpr::atom("0", 0..1);
        for _ in 0..levels {
            e = Sexpr::list(
                vec![Sexpr::atom("add", 0..1), Sexpr::atom("1", 0..1), e],
                0..1,
            );
        }
        Sexpr::list(
            vec![
                Sexpr::atom("func", 0..1),
                Sexpr::atom("f", 0..1),
                Sexpr::list(Vec::new(), 0..1),
                Sexpr::atom("i64", 0..1),
                e,
            ],
            0..1,
        )
    }
    let check = |item: Sexpr| {
        std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn(move || {
                let items = [item];
                liminal_ir::check(
                    &[liminal_ir::Unit {
                        items: &items,
                        builtin: false,
                        exposes: None,
                    }],
                    &liminal_ir::Options {
                        name: "deep".to_owned(),
                        line_of: &|_| 1,
                    },
                )
                .problems
            })
            .expect("spawn")
            .join()
            .expect("no stack overflow")
    };
    let limit = liminal_ir::MAX_CHECK_DEPTH;
    assert_eq!(check(nested(limit - 2)), Vec::new());
    let refused = check(nested(limit));
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refused[0].key, "too-deep");
}
