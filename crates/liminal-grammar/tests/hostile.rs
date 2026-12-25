//! Grammars, and files of their languages, made to exhaust: each is refused
//! with a problem, in bounded time and stack.

use std::fmt::Write as _;

use liminal_grammar::Grammar;

/// Run `f` on a thread with a small stack, as a caller might have.
fn small_stack<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn_scoped(scope, f)
            .expect("spawn")
            .join()
            .expect("no stack overflow")
    })
}

fn load_problems(text: &str) -> Vec<String> {
    match Grammar::load(text) {
        Ok(_) => Vec::new(),
        Err(problems) => problems.into_iter().map(|p| p.message).collect(),
    }
}

#[test]
fn repetitions_inside_repetitions_are_refused_not_exponential() {
    let pattern = format!("{}\"1\"{}", "(".repeat(30), ")+".repeat(30));
    let grammar =
        format!("language toy 1\ntoken number /[0-9]+/ number\nitems item\nitem = {pattern}\n");
    let problems = load_problems(&grammar);
    assert!(
        problems
            .iter()
            .any(|m| m.contains("a repetition inside a repetition")),
        "{problems:?}"
    );
}

#[test]
fn deeply_nested_patterns_are_refused_not_a_stack_overflow() {
    let pattern = format!("{}\"a\"{}", "(".repeat(10_000), ")".repeat(10_000));
    let grammar = format!("language toy 1\nitems item\nitem = {pattern}\n");
    let problems = small_stack(|| load_problems(&grammar));
    assert!(
        problems.iter().any(|m| m.contains("nested deeper than")),
        "{problems:?}"
    );
    let prefixes = format!(
        "language toy 1\nitems item\nitem = {}\"a\"\n",
        "!".repeat(10_000)
    );
    let problems = small_stack(|| load_problems(&prefixes));
    assert!(
        problems.iter().any(|m| m.contains("nested deeper than")),
        "{problems:?}"
    );
}

const DOUBLING: &str = "language dup 1
token space /[ \\t\\r\\n]+/ skip
token number /[0-9]+/ number \"a number\"
items item
item = \"fn\" body:e => (func main entry () i64 $body)
e = \"(\" inner:e \")\" => (add $inner $inner)
  | n:number => $n
";

#[test]
fn templates_that_double_are_stopped_at_a_budget() {
    let grammar = Grammar::load(DOUBLING).expect("the grammar loads");
    // Each level doubles: 2^40 parts.
    let source = format!("fn {}1{}\n", "(".repeat(40), ")".repeat(40));
    let found = small_stack(|| grammar.read(&source).diagnostics);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains("more IR"), "{found:?}");
    // A few levels are fine.
    let source = format!("fn {}1{}\n", "(".repeat(5), ")".repeat(5));
    assert_eq!(grammar.read(&source).diagnostics, Vec::new());
}

#[test]
fn templates_that_nest_deep_are_stopped_at_a_depth() {
    let deep = "(add 0 ".repeat(8) + "$inner" + &")".repeat(8);
    let grammar = DOUBLING.replace("(add $inner $inner)", &deep);
    let grammar = Grammar::load(&grammar).expect("the grammar loads");
    let source = format!("fn {}1{}\n", "(".repeat(300), ")".repeat(300));
    let found = small_stack(|| grammar.read(&source).diagnostics);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains("nests deeper"), "{found:?}");
}

#[test]
fn stacked_repetition_marks_are_refused() {
    let grammar = format!(
        "language toy 1\nitems item\nitem = \"a\"{}\n",
        "?".repeat(100_000)
    );
    let problems = small_stack(|| load_problems(&grammar));
    assert!(
        problems.iter().any(|m| m.contains("at most two")),
        "{problems:?}"
    );
}

/// Hidden rules that each use the next twice: walking them as paths
/// would take 2^60 steps.
#[test]
fn hidden_rules_used_twice_over_are_walked_once() {
    let mut grammar = String::from(
        "language toy 1\ntoken number /[0-9]+/ number\nitems item\nitem = \"x\" v:_r0 => (func main entry () i64 0)\n",
    );
    for i in 0..60 {
        let _ = writeln!(grammar, "_r{i} = _r{} _r{}", i + 1, i + 1);
    }
    grammar.push_str("_r60 = n:number\n");
    let started = std::time::Instant::now();
    let _ = small_stack(|| load_problems(&grammar));
    assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
}

/// `@each` and `@if` inside each other recurse as lists do, and text
/// costs its bytes.
#[test]
fn template_forms_and_text_count_against_the_limits() {
    let forms = "(@if $inner ".repeat(30) + "$inner" + &")".repeat(30);
    let grammar = DOUBLING.replace("(add $inner $inner)", &forms);
    let grammar = Grammar::load(&grammar).expect("the grammar loads");
    let source = format!("fn {}1{}\n", "(".repeat(500), ")".repeat(500));
    let found = small_stack(|| grammar.read(&source).diagnostics);
    assert!(
        found.iter().any(|d| d.message.contains("nests deeper")),
        "{found:?}"
    );
    let texts = DOUBLING.replace("(add $inner $inner)", "(do $@text $@text $inner $inner)");
    let texts = Grammar::load(&texts).expect("the grammar loads");
    let source = format!("fn {}1{}\n", "(".repeat(30), ")".repeat(30));
    let found = small_stack(|| texts.read(&source).diagnostics);
    assert!(
        found.iter().any(|d| d.message.contains("more IR")),
        "{found:?}"
    );
}

/// A line asked of every node costs no scan of the file before it.
#[test]
fn lines_of_many_nodes_cost_no_scan_each() {
    let grammar = DOUBLING.replace("(add $inner $inner)", "(add $inner $@line)");
    let grammar = Grammar::load(&grammar).expect("the grammar loads");
    let mut source = String::new();
    for _ in 0..2_000 {
        source.push_str("-- nothing\n");
    }
    // Many items, each far into the file.
    let items: String = (0..2_000).map(|_| "fn (((1)))\n").collect();
    source.push_str(&items);
    let started = std::time::Instant::now();
    let _ = grammar.read(&source);
    assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
}

/// Hidden rules nested as deep as they may go, each with patterns as deep
/// as they may go, load on any stack.
#[test]
fn deep_patterns_along_long_chains_load_on_a_small_stack() {
    let mut grammar = String::from(
        "language toy 1\ntoken number /[0-9]+/ number\nitems item\nitem = \"x\" v:_r0 => (func main entry () i64 0)\n",
    );
    let deep = |next: &str| format!("{}{next}{}", "(".repeat(60), ")".repeat(60));
    for i in 0..70 {
        let _ = writeln!(grammar, "_r{i} = {}", deep(&format!("_r{}", i + 1)));
    }
    grammar.push_str("_r70 = n:number\n");
    // Loaded or refused, but not a stack overflow (`small_stack` joins).
    let problems = small_stack(|| load_problems(&grammar));
    assert!(problems.iter().all(|m| !m.is_empty()), "{problems:?}");
}

/// A grammar of many rules, each used by many others, is checked within a
/// bound, or refused as too large to check.
#[test]
fn many_rules_each_used_by_many_are_checked_within_a_bound() {
    let mut grammar = String::from(
        "language toy 1\ntoken number /[0-9]+/ number\nitems item\nitem = \"x\" v:_r0 => (func main entry () i64 0)\n",
    );
    let rules = 3_000;
    for i in 0..rules {
        // Each rule may read nothing, then calls every later rule among
        // the next few: first calls, nullability and counts all multiply.
        let calls: Vec<String> = (1..=8)
            .map(|k| format!("_r{}?", (i + k).min(rules)))
            .collect();
        let _ = writeln!(grammar, "_r{i} = {}", calls.join(" "));
    }
    let _ = writeln!(grammar, "_r{rules} = n:number");
    let started = std::time::Instant::now();
    let _ = small_stack(|| load_problems(&grammar));
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
}

/// More rules than a grammar may have are refused.
#[test]
fn too_many_rules_are_refused() {
    let mut grammar = String::from(
        "language toy 1\ntoken number /[0-9]+/ number\nitems item\nitem = n:number => (func main entry () i64 0)\n",
    );
    for i in 0..5_000 {
        let _ = writeln!(grammar, "_r{i} = number");
    }
    let problems = load_problems(&grammar);
    assert!(
        problems.iter().any(|p| p.contains("at most 4096 rules")),
        "{problems:?}"
    );
}

/// A document template that uses what it read twice, inside itself.
const DOUBLING_DOCUMENT: &str = r#"language toy 1
schema prose
token space /[ \t\r\n]+/ skip
token word /[a-z]+/
items x
x = "(" inner:(x | word) ")" -> (span $inner $inner)
"#;

#[test]
fn document_templates_that_double_are_stopped_at_a_budget() {
    let grammar = Grammar::load(DOUBLING_DOCUMENT).expect("the grammar loads");
    let source = format!("{}a{}", "(".repeat(40), ")".repeat(40));
    let started = std::time::Instant::now();
    let reading = small_stack(|| grammar.read(&source));
    assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
    let messages: Vec<&str> = reading
        .diagnostics
        .iter()
        .map(|d| d.message.as_str())
        .collect();
    assert!(
        messages.contains(&"the grammar's document templates make more for this file than is kept"),
        "{messages:?}"
    );
}

/// The line asked of every made node costs no scan of the file before it,
/// and a file of many items is read in time linear in it.
#[test]
fn documents_of_many_items_cost_no_scan_each() {
    let grammar = Grammar::load(
        "language toy 1\nschema prose\ntoken newline /\\n/\ntoken word /[a-z ]+/\nitems x skip newline\nx = w:word -> (div :attr.line $@line (paragraph $w))\n",
    )
    .expect("the grammar loads");
    let source: String = (0..20_000).map(|_| "some words here\n").collect();
    let started = std::time::Instant::now();
    let reading = grammar.read(&source);
    assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
    assert!(
        reading.diagnostics.is_empty(),
        "{:?}",
        &reading.diagnostics[..1]
    );
    assert_eq!(reading.items.len(), 20_000);
}

/// What is wrong with `source`, read by `grammar` on a small stack in
/// less than ten seconds.
fn stopped(grammar: &str, source: &str) -> Vec<String> {
    let grammar = Grammar::load(grammar).expect("the grammar loads");
    let started = std::time::Instant::now();
    let reading = small_stack(|| grammar.read(source));
    assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
    reading.diagnostics.into_iter().map(|d| d.message).collect()
}

const OVER_BUDGET: &str = "the grammar's document templates make more for this file than is kept";

#[test]
fn names_defined_to_double_are_stopped_at_a_budget() {
    // Each item defines `a` as itself twice: 64 items would make 2^64 bytes.
    let grammar = "language toy 1\ntoken space /[ \\t\\r\\n]+/ skip\ndefine a \"x\"\nitems d\nd = \"d\" -> (thing (@define \"a\" (@join (@use \"a\") (@use \"a\"))))\n";
    let messages = stopped(grammar, &"d\n".repeat(64));
    assert!(messages.iter().any(|m| m == OVER_BUDGET), "{messages:?}");
}

#[test]
fn tests_of_a_field_in_each_of_its_values_are_charged() {
    // A test of `$items` for each of them would be quadratic in the file.
    let grammar = "language toy 1\nschema prose\ntoken space /[ \\t\\r\\n]+/ skip\ntoken word /[a-z]+/\nitems x\nx = items:word+ -> (div (@each $items (@join (@if $items \"a\"))))\n";
    let messages = stopped(grammar, &"w ".repeat(200_000));
    assert!(messages.iter().any(|m| m == OVER_BUDGET), "{messages:?}");
}

#[test]
fn values_nested_deep_in_deep_documents_fill_on_a_small_stack() {
    // Each `x` is a value: its text lowered as deep as a template nests,
    // over the value of the `x` inside it. Values filled in so recurse
    // through every level of the file.
    let value = format!("{}$inner{}", "(@lower ".repeat(500), ")".repeat(500));
    let grammar = format!(
        "language toy 1\nschema prose\ntoken word /[a-z]+/\nitems item\nitem = v:x -> (paragraph $v)\nx = \"(\" inner:(x | word) \")\" -> {value}\n"
    );
    let source = format!("{}a{}", "(".repeat(30), ")".repeat(30));
    let messages = stopped(&grammar, &source);
    assert!(messages.len() <= 1, "{messages:?}");
}

#[test]
fn messages_that_say_a_long_name_many_times_are_charged() {
    // Each use of a long name no one defined says it 10,000 times.
    let message = "{text}".repeat(10_000);
    let grammar = format!(
        "language toy 1\ntoken space /[ \\t\\r\\n]+/ skip\ntoken word /[a-z]+/\nitems d\nd = n:word -> (thing (@pair \"x\" (@use $n \"{message}\")))\n"
    );
    let name = "a".repeat(100_000);
    let source = format!("{name}\n").repeat(20);
    let messages = stopped(&grammar, &source);
    assert!(
        messages.iter().any(|m| m == OVER_BUDGET),
        "{} messages",
        messages.len()
    );
}

/// Emphasis that may hold emphasis, as in most markup: a line of marks
/// that never close is read in time near its length, not exponential in
/// the marks, so it is read, not refused as too costly. Twenty such marks
/// were once enough to refuse a line.
#[test]
fn marks_that_never_close_are_read_not_tried_exponentially() {
    let grammar = Grammar::load(
        "language marks 1
schema prose
token word /[a-z]+/
token space /[ ]+/
token newline /\\n/
items line skip newline
line = parts:_inline+ -> (paragraph $parts...)
_inline = both | bold | italic | underline | word | space | \"*\" | \"**\" | \"***\" | \"_\"
both = \"***\" parts:(!\"***\" _inline)+ \"***\" -> (strong (emph $parts...))
bold = \"**\" parts:(!\"**\" _inline)+ \"**\" -> (strong $parts...)
italic = \"*\" parts:(!\"*\" _inline)+ \"*\" -> (emph $parts...)
underline = \"_\" parts:(!\"_\" _inline)+ \"_\" -> (underline $parts...)
",
    )
    .expect("the grammar loads");
    // Each mark opens a span the marks after it are tried inside, a level
    // deeper; the spans that close nest less deep than a document may.
    for line in ["*a _b **c ***d ".repeat(100), "*_".repeat(100)] {
        let source = format!("{line}\n");
        let started = std::time::Instant::now();
        let reading = grammar.read(&source);
        assert_eq!(reading.diagnostics, Vec::new());
        assert_eq!(reading.items.len(), 1);
        assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
    }
    // Marks that close are spans still.
    let reading = grammar.read("*a* _b_ **c** ***d***\n");
    assert_eq!(reading.diagnostics, Vec::new());
}
