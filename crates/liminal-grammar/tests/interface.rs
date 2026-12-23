//! Interface files: the functions another language defines, read as the
//! IR's `provide` items.

use liminal_dialect::Dialect as _;
use liminal_ir::Type;

#[test]
fn the_grammar_loads_and_describes_functions() {
    let dialect = liminal_grammar::interface();
    assert_eq!(dialect.id(), "interface@1");
    let reading = dialect.grammar().read(
        "# twice.rs\nfn twice(x: i64) -> i64\n\nfn report(value: f64, count: u32)\nfn stop(code: i32) -> never\nfn tick()\n",
    );
    assert!(reading.diagnostics.is_empty(), "{:?}", reading.diagnostics);
    let provides = &reading.checked.provides;
    let names: Vec<&str> = provides.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["twice", "report", "stop", "tick"]);
    assert_eq!(provides[0].sig.params, [Type::I64]);
    assert_eq!(provides[0].sig.ret, Some(Type::I64));
    assert_eq!(provides[1].sig.params, [Type::F64, Type::U32]);
    assert_eq!(provides[1].sig.ret, None);
    assert!(provides[2].noreturn);
    assert_eq!(provides[3].sig.params, []);
    assert_eq!(reading.checked.module.functions.len(), 0);
}

#[test]
fn mistakes_are_diagnostics() {
    let dialect = liminal_grammar::interface();
    for (text, said) in [
        (
            "fn f(x) -> i64\n",
            "expected `:` and the type of `x`, found `)`",
        ),
        (
            "fn f(x: int) -> i64\n",
            "expected the type of `x`, such as `i64`, found `int`",
        ),
        (
            "fn f(x: i64) -> \n",
            "expected the type of the value, such as `i64`, or `never`",
        ),
        ("f(x: i64)\n", "expected `fn` and a function, found `f`"),
        (
            "fn f(x: i64) i64\n",
            "expected the end of the line, found `i64`",
        ),
    ] {
        let reading = dialect.grammar().read(text);
        let messages: Vec<&str> = reading
            .diagnostics
            .iter()
            .map(|d| d.message.as_str())
            .collect();
        assert!(
            messages.iter().any(|m| m.contains(said)),
            "{text:?}: {messages:?}"
        );
    }
}

#[test]
fn one_mistake_does_not_hide_the_next_function() {
    let reading = liminal_grammar::interface()
        .grammar()
        .read("fn f(x: int)\nfn g(y: i32) -> i32\n");
    assert_eq!(reading.diagnostics.len(), 1, "{:?}", reading.diagnostics);
    assert_eq!(reading.checked.provides.len(), 1);
    assert_eq!(reading.checked.provides[0].name, "g");
}
