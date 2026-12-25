//! Languages defined in grammar files, read at run time.
//!
//! A grammar file says what a language's text is made of, how it reads,
//! and what each construct means as Liminal's IR (`liminal-ir`). `lim`
//! reads it when it starts or when the file changes: making or changing a
//! language needs no build of `lim`. [`Grammar::load`] reads one;
//! [`Grammar::read`] reads a file of its language into graph nodes,
//! problems and a checked IR module, which a backend compiles.
//! [`dialect::intern`] makes a [`liminal_dialect::Dialect`] of it.
//!
//! # The format (`grammar@1`)
//!
//! A declaration starts at the start of a line; lines that start with a
//! space continue it. `#` starts a comment.
//!
//! ```text
//! language tessel 1                       # its name and version: tessel@1
//! summary "Tessel, a small language"
//! extensions tessel                       # the files it reads
//!
//! token space /[ \t]+/ skip               # not seen by the rules
//! token comment /--[^\r\n]*/ comment      # not seen, and shown as a comment
//! token newline /\r\n|\n|\r/ "the end of the line"
//! token number /[0-9]+/ number            # becomes an IR number
//! token name /[A-Za-z_][A-Za-z0-9_]*/ name "a name"   # an IR name
//! token bad /[0-9]+[a-z]+/ error "`{text}` is not a number"
//! unknown "`{text}` has no meaning here"  # a character no token matches
//!
//! items _item skip newline                # a file is items, newlines between
//! recover "fn"                            # after a mistake, read on from the next line that starts so
//! ```
//!
//! Tokens are regular expressions. At each place the longest match wins;
//! a quoted word written in a rule (`"fn"`, `"=="`) is a token too, and
//! wins a tie, so `fn` is a keyword and `fnord` a name.
//!
//! Rules are parsing expressions, tried in order:
//!
//! ```text
//! function = exported:"export"? "fn" ~ name:name _params body:block
//!   => (func $name (@if $exported export) ((@each $params ($it i64))) i64 $body)
//! ```
//!
//! - `"text"` a token written so; `name` a token or a rule; `eof` the end;
//! - `a b` one after the other; `a | b` the first that reads; `(a b)`;
//! - `a?` `a*` `a+`; `!a` and `&a` look ahead without reading;
//! - `field:a` names what `a` reads, for templates and the graph;
//! - `~` commits: if what follows does not read, that is the mistake,
//!   and no other choice is tried;
//! - `expect(a, "message")`: `a`, or the message is the mistake;
//!   `fail("message")` is a mistake here, unless a choice after reads;
//!   messages may say `{found}` (what is there instead) and `{field}`;
//! - `sep(a, ",")`: any number of `a`, separated; `skip(newline, a)` reads
//!   `a` with newlines not seen, and `keep(newline, a)` with them seen.
//!
//! A rule whose name starts with `_` makes no node: what it reads belongs
//! to the rule that used it. An operator table reads operators by
//! precedence, loosest first:
//!
//! ```text
//! expr = operators _unary
//!   left "+" => (add $left $right) | "-" => (sub $left $right)
//!   left "*" => (mul $left $right)
//!   postfix "|>" fn:name => (call $fn $left)
//! ```
//!
//! After `=>` comes a template: the IR the construct means, with holes.
//! `$field` is what the field read (a token becomes a name, a number or a
//! string, as its token says; a node becomes its own template); `$field...`
//! all of them; `(@each $field T)` gives `T` for each, as `$it`;
//! `(@if C A [B])` and `(@unless C A [B])` test `$field` (read at all),
//! `(@eq $field "text")` and `(@last-is $field rule)`; `(@at $field T)`
//! puts `T` at the field's place in the source; `$@fresh` is a name no
//! source can use, `$@text` the construct's text and `$@line` its line.
//! A choice with no template means what the one thing it read means.
//!
//! The rest:
//!
//! ```text
//! message unknown-function "no function `{name}`"   # the checker's words, in the language's
//! builtins print                          # runtime names the language's files see
//! runtime                                 # IR every file of the language has
//!   (func print ((x i64)) i64 x)
//! ```
//!
//! # Documents
//!
//! After `->` comes a document template: what the construct is in the
//! document graph. A grammar with document templates and no IR templates
//! is a document language, whose files are not code.
//!
//! ```text
//! schema prose                            # its templates make prose@1 kinds
//! define jan "January"                    # what (@use jan) gives in every file
//!
//! scene = "." ~ text:line -> (heading :level 2 :class "scene" $text)
//! entry = "@" type:word "{" ~ key:word fields:field* "}"
//!   -> (entry :id $key :type (@lower $type) $fields...)
//! field = name:word "=" value:value -> (@pair (@lower $name) $value)
//! ```
//!
//! - `(KIND :name VALUE … CHILD …)` is a node. `KIND` is a prose kind, if
//!   the grammar says `schema prose`, or one of the language's own,
//!   `LANGUAGE.KIND`. A node of the language's own holds the text it was
//!   read from, and has attributes but no children; it renders as code.
//! - `:id`, `:class` and `:attr.KEY` are what an author writes about a
//!   node: its durable id, its classes, its pairs. Other names are the
//!   kind's own attributes: a prose kind's must be declared by `prose@1`,
//!   with their types; a kind of the language's own gets them from its
//!   templates.
//! - A child is `$field` (what the field read: a token's text, a node's
//!   document), `"text"`, a node, or a value as text.
//! - A value is `$field` (the text the field read, or the value its one
//!   node's template gives), `$field...` (a list), `"text"`, a number,
//!   `true` or `false`, `(@join V…)`, `(@lower V)`, `(@trim V "chars")`
//!   (V without those characters at its ends), `(@words V)` (V's words,
//!   one space between each), `(@use NAME
//!   ["message"])` (what `@define` or `define` made `NAME`, or a problem),
//!   `$@text` or `$@line`.
//! - `(@pair NAME VALUE)` gives the node around it the pair `attr.NAME`;
//!   `(@define NAME VALUE)` defines `NAME` for what follows in the file.
//!   `@if`, `@unless`, `@each` and `@at` are as in IR templates.
//! - A rule with no document template is what it read, in order: its
//!   tokens' text and its nodes' documents. A template that is only a
//!   value, such as `-> $text` or `-> (@if $text $text "")`, gives that
//!   value where its node is one.
//!
//! In a prose document the blank lines and comments between items are no
//! part of it. An item with no document template is a node of the
//! language's own, as in a language of code.
//!
//! # Limits
//!
//! Reading keeps no recursion of its own, and nesting deeper than
//! [`MAX_LEVELS`] (a rule inside a rule, or an operator) is refused, so no
//! text exhausts the stack. A document nests nodes at most
//! [`liminal_dialect::limits::MAX_NESTING`] deep; what is deeper is kept as
//! text and children, not nodes.

mod compile;
mod dialect;
mod graph;
mod lex;
mod lower;
mod read;
mod syntax;
mod tree;
mod vm;

use std::ops::Range;

pub use compile::Grammar;
pub use dialect::{GrammarDialect, GrammarFile, intern};
pub use graph::{Made, MadeNode};
pub use read::{Item, ItemKind, Reading};

/// The grammar of interface files, `interface@1`.
pub const INTERFACE_GRAMMAR: &str = include_str!("../languages/interface.grammar");

/// The dialect of interface files, `interface@1` (`.iface`): the functions
/// a part of a program in another language defines, with their types, as
/// the IR's `provide` items, so that calls to them are checked before
/// anything is compiled.
///
/// # Panics
///
/// If its grammar, which is part of Liminal, does not load: a bug its
/// tests catch.
#[must_use]
pub fn interface() -> &'static GrammarDialect {
    match intern(INTERFACE_GRAMMAR) {
        Ok(dialect) => dialect,
        Err(problems) => panic!("the interface grammar does not load: {problems:?}"),
    }
}

/// The grammar of BibTeX files, `bibtex@1`.
pub const BIBTEX_GRAMMAR: &str = include_str!("../languages/bibtex.grammar");

/// The dialect of BibTeX files, `bibtex@1` (`.bib`): the references a
/// document cites, each entry a `bibtex.entry` whose id is its key, with
/// its type and its fields as pairs. A document language, written as a
/// grammar file.
///
/// # Panics
///
/// If its grammar, which is part of Liminal, does not load: a bug its
/// tests catch.
#[must_use]
pub fn bibtex() -> &'static GrammarDialect {
    match intern(BIBTEX_GRAMMAR) {
        Ok(dialect) => dialect,
        Err(problems) => panic!("the BibTeX grammar does not load: {problems:?}"),
    }
}

/// The grammar of Fountain screenplays, `fountain@1`.
pub const FOUNTAIN_GRAMMAR: &str = include_str!("../languages/fountain.grammar");

/// The dialect of Fountain screenplays, `fountain@1` (`.fountain`): scene
/// headings, action, dialogue and transitions as prose, so a screenplay
/// renders, converts and is queried as Markdown is. A document language,
/// written as a grammar file.
///
/// # Panics
///
/// If its grammar, which is part of Liminal, does not load: a bug its
/// tests catch.
#[must_use]
pub fn fountain() -> &'static GrammarDialect {
    match intern(FOUNTAIN_GRAMMAR) {
        Ok(dialect) => dialect,
        Err(problems) => panic!("the Fountain grammar does not load: {problems:?}"),
    }
}

/// The deepest nesting a file is read to: rules that make nodes or read
/// operators, inside each other, and operators applied.
pub const MAX_LEVELS: usize = 512;

/// Where the lines of a text start, to find the line of a byte offset in
/// time logarithmic in the text, not linear.
#[derive(Debug, Clone)]
pub struct Lines {
    newlines: Vec<usize>,
}

impl Lines {
    /// The lines of `text`, which end at each `\n`.
    #[must_use]
    pub fn new(text: &str) -> Self {
        Self {
            newlines: text
                .bytes()
                .enumerate()
                .filter(|&(_, b)| b == b'\n')
                .map(|(i, _)| i)
                .collect(),
        }
    }

    /// The line, from 1, that byte `at` is on.
    #[must_use]
    pub fn line_of(&self, at: usize) -> u64 {
        1 + self.newlines.partition_point(|&nl| nl < at) as u64
    }
}

/// Something wrong with a grammar file, at a byte range of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrammarProblem {
    /// Where.
    pub span: Range<usize>,
    /// What is wrong, in one sentence.
    pub message: String,
}

impl GrammarProblem {
    pub(crate) fn new(span: Range<usize>, message: impl Into<String>) -> Self {
        Self {
            span,
            message: message.into(),
        }
    }
}
