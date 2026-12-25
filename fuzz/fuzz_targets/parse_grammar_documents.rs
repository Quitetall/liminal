//! Grammar files that make documents: any text read by a prose grammar,
//! a grammar of records, and the BibTeX and Fountain grammars `lim`
//! carries (the first byte picks) parses and lowers to Human IR, whole and
//! in parts; its graph resolves, keeps to the grammar's schemas, and
//! renders. A file of records or of BibTeX with no diagnostic is written
//! back byte for byte, its nodes holding their source.

#![no_main]

use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use liminal_dialect::emit::convert;
use liminal_dialect::html::{Links, Page, render_into};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, schema};

/// Titles, lists, paragraphs with emphasis, spans that nest, and notes:
/// prose kinds, with an id and a class from the text.
const PROSE: &str = r##"
language fuzzprose 1
summary "Prose for fuzzing"
extensions fuzzprose
schema prose
token newline /\r\n|\n|\r/ "the end of the line"
token note /%[^\r\n]*/ comment
token title_mark /=[ \t]*/ "`=`"
token bullet_mark /-[ \t]*/ "`-`"
token word /[^*()\r\n%=\-][^*()\r\n%]*/ "text"
items _item skip newline
_item = title | bullets | para
title = title_mark ~ text:line -> (heading :level 1 :id (@lower $text) :class "title" $text)
bullets = items:bullet+ -> (list :ordered false :tight true $items...)
bullet = bullet_mark ~ text:line (newline | eof) -> (item (paragraph $text))
para = parts:line (parts:break parts:line)* -> (div :class "para" (paragraph $parts...))
break = newline &(word | "*" | "(") -> (soft-break)
line = (word | emph | group | "*" | "(" | ")")+
emph = "*" text:(word | group)+ "*" -> (emph $text...)
group = "(" inner:(word | group | emph)* ")" -> (span :class (@if $inner "full" "empty") $inner...)
"##;

/// Records of fields, with abbreviations the file defines and a few the
/// grammar does: kinds of the language's own, with pairs.
const RECORDS: &str = r##"
language fuzzrec 1
summary "Records for fuzzing"
extensions fuzzrec
define std "the standard"
token space /[ \t\r\n]+/ skip
token number /[0-9]+/ number "a number"
token word /[A-Za-z_.][A-Za-z0-9_.]*/ "a word"
unknown "`{text}` has no meaning here"
items _item
recover "@"
_item = abbrev | record
abbrev = "@abbrev" ~ name:word "=" value:value
  -> (abbrev :name (@lower $name) (@define (@lower $name) $value))
record = "@" kind:word "{" ~ key:(word | number) ("," fields:field)* ","? "}"
  -> (record :id $key :type (@lower $kind) :count 1 $fields...)
field = name:word "=" ~ value:value -> (@pair (@lower $name) $value)
value = parts:_piece ("#" ~ parts:_piece)* -> (@join $parts...)
_piece = braced | count | macro
braced = "{" text:_inner* "}" -> (@if $text $text "")
count = n:number -> $n
macro = name:word -> (@use (@lower $name) "`{text}` is not defined")
_inner = word | number | "," | "=" | "#" | "@" | _braces
_braces = "{" _inner* "}"
"##;

struct Fuzzed {
    registry: Registry,
    prose: &'static dyn Dialect,
    records: &'static dyn Dialect,
    bibtex: &'static dyn Dialect,
    fountain: &'static dyn Dialect,
}

fn fuzzed() -> &'static Fuzzed {
    static FUZZED: OnceLock<Fuzzed> = OnceLock::new();
    FUZZED.get_or_init(|| {
        let mut registry = liminal_workspace::dialects();
        let mut add = |grammar: &str| -> &'static dyn Dialect {
            let dialect = liminal_grammar::intern(grammar).expect("the grammar loads");
            registry
                .try_register(dialect)
                .expect("the grammar registers");
            dialect
        };
        let prose = add(PROSE);
        let records = add(RECORDS);
        Fuzzed {
            registry,
            prose,
            records,
            bibtex: liminal_grammar::bibtex(),
            fountain: liminal_grammar::fountain(),
        }
    })
}

fuzz_target!(|data: &[u8]| {
    let fuzzed = fuzzed();
    let (dialect, data) = match data.split_first() {
        Some((pick, rest)) => match pick % 4 {
            0 => (fuzzed.prose, rest),
            1 => (fuzzed.records, rest),
            2 => (fuzzed.bibtex, rest),
            _ => (fuzzed.fountain, rest),
        },
        None => (fuzzed.prose, data),
    };
    let text = liminal_fuzz::text(data);
    liminal_fuzz::parse_and_lower(dialect, &text);
    let lowered = liminal_fuzz::lower(dialect, &text);
    let Some(resolved) = liminal_fuzz::resolve(dialect, &text, &lowered.hir) else {
        return;
    };
    let view = GraphView::new(&resolved.graph).expect("a resolved graph has a view");
    let problems = schema::check(&view, dialect.schemas());
    assert!(
        problems.is_empty(),
        "the graph breaks its schemas: {problems:?}"
    );
    let document = liminal_fuzz::document(&view);
    let mut page = Page::new(&fuzzed.registry, Links::Verbatim).with_heading_ids();
    render_into(document, &mut page);
    let rendered = page.finish();
    assert!(rendered.unrendered.is_empty(), "{:?}", rendered.unrendered);
    let own = dialect.id() == fuzzed.records.id() || dialect.id() == fuzzed.bibtex.id();
    if own && lowered.diagnostics.is_empty() {
        let (written, losses) =
            convert(&fuzzed.registry, document, dialect).expect("the grammar has an emitter");
        assert!(losses.is_empty(), "{losses:?}");
        // A leading byte order mark is not text, so it is not written.
        assert!(
            written == *text || text.strip_prefix('\u{feff}') == Some(&*written),
            "written back as {written:?}"
        );
    }
});
