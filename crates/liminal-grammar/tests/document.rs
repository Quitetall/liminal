//! Document templates (`->`): a grammar whose files are documents, made of
//! prose kinds or of kinds of the language's own, read, rendered, written
//! back and refused where the templates are wrong.

use liminal_dialect::emit::convert;
use liminal_dialect::view::GraphView;
use liminal_dialect::{Code, Dialect, Registry, pipeline};
use liminal_grammar::Grammar;

/// Memo: a small markup of titles, lists and paragraphs, with emphasis
/// and notes that are no part of the document.
const MEMO: &str = r#"
language memo 1
summary "Memo: titles, lists and paragraphs"
extensions memo
schema prose

token newline /\r\n|\n|\r/ "the end of the line"
token note /%[^\r\n]*/ comment
token title_mark /=[ \t]*/ "`=`"
token bullet_mark /-[ \t]*/ "`-`"
token word /[^*\r\n%=\-][^*\r\n%]*/ "text"
unknown "`{text}` has no meaning in a memo"

items _item skip newline

_item = title | bullets | para

title = title_mark ~ text:line -> (heading :level 1 :id (@lower $text) $text)
bullets = items:bullet+ -> (list :ordered false :tight true $items...)
bullet = bullet_mark ~ text:line (newline | eof) -> (item (paragraph $text))
para = parts:line (parts:break parts:line)* -> (div :class "memo" (paragraph $parts...))
break = newline &word -> (soft-break)
line = (word | emph)+
emph = "*" ~ text:word "*" -> (emph $text)
"#;

/// Rec: records of named fields, with abbreviations defined in the file.
const REC: &str = r#"
language rec 1
summary "Rec: records of fields"
extensions rec
define std "the standard"

token space /[ \t\r\n]+/ skip
token word /[A-Za-z0-9_.]+/ "a word"
unknown "`{text}` has no meaning here"

items _item

_item = abbrev | record

abbrev = "@abbrev" ~ name:word "=" value:braced
  -> (abbrev :name $name (@define (@lower $name) $value))
record = "@" kind:word "{" ~ key:word fields:field* "}"
  -> (record :id $key :type (@lower $kind) $fields...)
field = name:word "=" ~ (value:braced | value:macro) -> (@pair (@lower $name) $value)
braced = "{" text:word* "}" -> (@if $text $text "")
macro = name:word -> (@use (@lower $name) "no abbreviation `{text}`")
"#;

fn dialect(grammar: &str) -> &'static dyn Dialect {
    match liminal_grammar::intern(grammar) {
        Ok(dialect) => dialect,
        Err(problems) => panic!("{problems:?}"),
    }
}

fn registry(dialect: &'static dyn Dialect) -> Registry {
    let mut registry = Registry::new();
    registry.register(dialect);
    registry
}

fn load_problems(text: &str) -> Vec<String> {
    match Grammar::load(text) {
        Ok(_) => Vec::new(),
        Err(problems) => problems.into_iter().map(|p| p.message).collect(),
    }
}

const MEMO_FILE: &str =
    "= Plans\nSome *bold* words\non two lines.\n\n- first\n- second\n% a note\n";

#[test]
fn a_prose_grammar_reads_its_files_as_prose() {
    let memo = dialect(MEMO);
    let parsed = memo.parse(MEMO_FILE);
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    assert_eq!(
        parsed.outline(),
        "document 0..67
  heading id=\"plans\" level=1 0..7
    \"Plans\" 2..7
  div class=[\"memo\"] 8..39
    paragraph 8..39
      \"Some \" 8..13
      emph 13..19
        \"bold\" 14..18
      \" words\" 19..25
      soft-break 25..26
      \"on two lines.\" 26..39
  list ordered=false tight=true 41..58
    item 41..49
      paragraph 41..49
        \"first\" 43..48
    item 49..58
      paragraph 49..58
        \"second\" 51..57
"
    );
    let page = pipeline::html(&registry(memo), memo, "plans.memo", MEMO_FILE).expect("html");
    assert!(page.unrendered.is_empty(), "{:?}", page.unrendered);
    assert_eq!(
        page.html,
        "<h1 id=\"plans\">Plans</h1>\n<div class=\"memo\">\n<p>Some <em>bold</em> words\non two lines.</p>\n</div>\n<ul>\n<li>first</li>\n<li>second</li>\n</ul>\n"
    );
}

#[test]
fn a_grammar_of_records_defines_and_uses_names_and_writes_its_files_back() {
    let rec = dialect(REC);
    let file = "@abbrev acm = {ACM Press}\n@book{knuth84 publisher = acm title = {The TeXbook}\n  note = std}\n@book{x title = nope edition = {}}\n";
    let parsed = rec.parse(file);
    let problems: Vec<(Code, &str)> = parsed
        .diagnostics()
        .iter()
        .map(|d| (d.code, &file[d.range.clone()]))
        .collect();
    assert_eq!(problems, [(Code::CodeCheck, "nope")]);
    let diagnostics = parsed.diagnostics();
    assert_eq!(diagnostics[0].message, "no abbreviation `nope`");
    assert_eq!(
        parsed.outline(),
        "document 0..127
  rec.abbrev name=\"acm\" 0..26
  rec.record id=\"knuth84\" type=\"book\" attr.note=\"the standard\" attr.publisher=\"ACM Press\" attr.title=\"The TeXbook\" 26..92
  rec.record id=\"x\" type=\"book\" attr.edition=\"\" attr.title=\"nope\" 92..127
"
    );
    // Each record holds its lines, so the file is written back as it was.
    let registry = registry(rec);
    let resolved = pipeline::graph(&registry, rec, "refs.rec", file).expect("graph");
    let view = GraphView::new(&resolved.graph).expect("view");
    let document = view.documents().next().expect("a document");
    let (text, losses) = convert(&registry, document, rec).expect("an emitter");
    assert!(losses.is_empty(), "{losses:?}");
    assert_eq!(text, file);
    let page = pipeline::html(&registry, rec, "refs.rec", file).expect("html");
    assert!(
        page.html
            .contains("<pre id=\"knuth84\" class=\"rec\" data-note=\"the standard\""),
        "{}",
        page.html
    );
}

#[test]
fn a_prose_grammar_is_written_as_markdown() {
    let memo = dialect(MEMO);
    let mut registry = registry(memo);
    registry.register(&liminal_commonmark::Gfmx);
    let resolved = pipeline::graph(&registry, memo, "plans.memo", MEMO_FILE).expect("graph");
    let view = GraphView::new(&resolved.graph).expect("view");
    let document = view.documents().next().expect("a document");
    let (text, losses) =
        convert(&registry, document, &liminal_commonmark::Gfmx).expect("an emitter");
    assert!(losses.is_empty(), "{losses:?}");
    assert_eq!(
        text,
        "# Plans {#plans}\n\n::: {.memo}\nSome *bold* words\non two lines.\n:::\n\n- first\n- second\n"
    );
}

#[test]
fn document_templates_that_are_wrong_are_refused_when_the_grammar_loads() {
    let head = "language t 1\ntoken word /[a-z]+/\nitems x\n";
    let cases = [
        (
            "x = w:word -> (paragraph $w)",
            "`paragraph` is a kind of the prose schema: say `schema prose` to make it, or name a kind of the language's own",
        ),
        (
            "schema prose\nx = w:word -> (heading $w)",
            "a `heading` is given `:level`",
        ),
        (
            "schema prose\nx = w:word -> (heading :level \"two\" $w)",
            "`:level` is a whole number",
        ),
        (
            "schema prose\nx = w:word -> (paragraph :class \"c\" $w)",
            "a `paragraph` has no attribute `class`",
        ),
        (
            "schema prose\nx = w:word -> (html-block $w)",
            "a grammar does not make `html-block`: raw HTML, front matter and footnotes come only from the dialects that read them",
        ),
        (
            "schema prose\nx = w:word -> (paragraph hello)",
            "text in a document template is written in quotes: `\"hello\"`",
        ),
        (
            "schema prose\nx = w:word -> (code :x 1 $w)",
            "a `code` has no attribute `x`",
        ),
        (
            "x = _y\n_y = w:word -> (thing $w)",
            "a rule whose name starts with `_` makes no node, so it has no template",
        ),
        (
            "x = w:word -> (@nope $w)",
            "`@nope` is not a form of a document template: use `@if`, `@unless`, `@each`, `@at`, `@pair`, `@define`, `@join`, `@lower`, `@trim`, `@words` or `@use`",
        ),
        (
            "x = a | b\na = w:word -> (thing :n 1)\nb = \"z\" w:word -> (thing :n \"one\")",
            "`:n` is text here and a whole number in another template",
        ),
        (
            "x = w:word -> (text $w)",
            "`text` cannot name a kind: use letters, digits, `_` and `-`, and not `text` or `unparsed`",
        ),
        (
            "x = w:word -> (thing :liminal.x 1)",
            "`:liminal.x` cannot name an attribute",
        ),
        (
            "schema html\nx = w:word -> (thing $w)",
            "`html` is not a schema a grammar can use: the one there is, is `prose`",
        ),
        (
            "define a \"1\"\ndefine a \"2\"\nx = w:word -> (thing :n $w)",
            "`a` is defined twice",
        ),
        (
            "x = w:word -> (thing :n $v)",
            "`$v` is not a field of this rule; its fields are `$w`",
        ),
        ("x = w:word -> (thing) => (call $w)", ""),
    ];
    for (rules, expected) in cases {
        let problems = load_problems(&format!("{head}{rules}\n"));
        if expected.is_empty() {
            assert!(problems.is_empty(), "{rules}: {problems:?}");
        } else {
            assert!(
                problems.iter().any(|p| p == expected),
                "{rules}: {problems:?}"
            );
        }
    }
}

#[test]
fn what_a_template_makes_where_nothing_holds_it_is_said() {
    let grammar = "language t 1\ntoken space /[ ]+/ skip\ntoken word /[a-z]+/\nitems x\nx = n:word -> (@pair $n $n)\n";
    let reading = Grammar::load(grammar).expect("loads").read("a");
    let messages: Vec<&str> = reading
        .diagnostics
        .iter()
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(
        messages,
        ["`(@pair a …)` gives an attribute, and no node here holds it"]
    );
    let grammar = "language t 1\ntoken word /[a-z]+/\nitems x\nx = n:word -> (thing $n)\n";
    let reading = Grammar::load(grammar).expect("loads").read("a");
    let messages: Vec<&str> = reading
        .diagnostics
        .iter()
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(
        messages,
        ["a `thing` holds the text it was read from; what is made inside it is left out"]
    );
}

#[test]
fn a_document_nested_deeper_than_nodes_nest_keeps_its_text() {
    let grammar = "language t 1\nschema prose\ntoken word /[a-z]+/\nitems x\nx = \"(\" inner:(x | word) \")\" -> (span $inner)\n";
    let dialect = dialect(grammar);
    let depth = 300;
    let file = format!("{}a{}", "(".repeat(depth), ")".repeat(depth));
    let parsed = dialect.parse(&file);
    let messages: Vec<String> = parsed
        .diagnostics()
        .into_iter()
        .map(|d| d.message)
        .collect();
    assert_eq!(
        messages,
        [
            "the document the grammar makes here nests deeper than 128 levels; what is deeper is kept, but not as nodes"
        ]
    );
    let page = pipeline::html(&registry(dialect), dialect, "deep.t", &file).expect("html");
    assert_eq!(page.html.matches("<span>").count(), 128);
    assert!(page.html.contains(">a<"), "{}", page.html);
}

#[test]
fn a_grammar_of_code_keeps_its_items_and_its_ir() {
    let grammar = "language t 1\ntoken space /[ \\n]+/ skip\ntoken name /[a-z]+/ name\nitems f\nf = \"fn\" ~ name:name -> (thing :name $name) => (func $name () i64 0)\n";
    let reading = Grammar::load(grammar)
        .expect("loads")
        .read("fn one\nfn two\n");
    assert!(reading.diagnostics.is_empty(), "{:?}", reading.diagnostics);
    let names: Vec<&str> = reading
        .checked
        .module
        .functions
        .iter()
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(names, ["one", "two"]);
    assert!(reading.items.iter().all(|item| item.document.is_some()));
}
