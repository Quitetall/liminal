//! `tessel@1`: a small programming language made for Liminal, and the
//! dialect that reads it.
//!
//! Tessel exists to show a language that is born a Liminal dialect: its
//! files are documents in the graph like any other, and its code compiles,
//! through C, into a program alongside C, Rust and Lean (see `lim make`).
//!
//! # The language
//!
//! ```text
//! -- A comment runs to the end of the line.
//! extern fn rust_square(x)          -- written in another language
//!
//! fn gcd(a, b) = if b == 0 then a else gcd(b, a % b)
//!
//! export fn collatz(n) {            -- `export`: C, Rust and Lean may call it
//!   let steps = 0
//!   while n != 1 {
//!     n = if n % 2 == 0 then n / 2 else 3 * n + 1
//!     steps = steps + 1
//!   }
//!   steps                           -- a block's last line is its value
//! }
//!
//! fn main() {
//!   for i in 1..4 { i |> rust_square |> print }   -- `x |> f(y)` is `f(x, y)`
//!   assert(gcd(12, 18) == 6)
//!   0                               -- the exit status
//! }
//! ```
//!
//! Every value is a 64-bit signed integer; arithmetic wraps, and division by
//! zero stops the program. Comparisons give 0 or 1, and any value other than
//! 0 is true. `if` always has an `else`, so it always has a value. `print`
//! writes a value on a line of its own and gives it back; `assert` stops the
//! program if its value is 0.
//!
//! # In the graph
//!
//! A file is a run of top-level nodes that together hold all of its text:
//! `tessel.function` (attributes `name`, `params`, `exported`),
//! `tessel.extern` (`name`, `params`), `tessel.text` for the comments and
//! blank lines between them, and `tessel.unparsed` for text that does not
//! read as an item. Each carries its source as its literal, so the emitter
//! writes the file back byte for byte.

mod c;
mod check;
mod emit;
mod html;
mod syntax;

use std::fmt::Write as _;
use std::ops::Range;

use liminal_dialect::emit::Emitter;
use liminal_dialect::schema::{AttrDecl, AttrType, KindDecl, Role, Schema};
use liminal_dialect::{
    Diagnostic, Dialect, EmbedLower, Form, HirDocument, HirError, HirValue, Parsed, SourceBasis,
    SyntaxNode, lower_tree,
};

pub use emit::{TESSEL_EMITTER, TesselEmitter};
pub use html::{TESSEL_HTML, TesselHtml};

use crate::syntax::ItemKind;

/// The kinds `tessel@1` writes.
pub mod kinds {
    /// A function: `name`, `params`, `exported`; its source is its literal.
    pub const FUNCTION: &str = "tessel.function";
    /// A function written in another language: `name`, `params`.
    pub const EXTERN: &str = "tessel.extern";
    /// Comments and blank lines between items.
    pub const TEXT: &str = "tessel.text";
    /// Text that does not read as an item.
    pub const UNPARSED: &str = "tessel.unparsed";
}

const fn attr(name: &'static str, ty: AttrType, required: bool) -> AttrDecl {
    AttrDecl { name, ty, required }
}

const fn kind(name: &'static str, attributes: &'static [AttrDecl]) -> KindDecl {
    KindDecl {
        name,
        attributes,
        literal: true,
        role: Role::Content,
        href: None,
    }
}

/// The `tessel@1` schema.
pub static TESSEL: Schema = Schema {
    id: "tessel@1",
    kinds: &[
        kind(
            kinds::FUNCTION,
            &[
                attr("name", AttrType::String, true),
                attr("params", AttrType::StringList, true),
                attr("exported", AttrType::Bool, true),
            ],
        ),
        kind(
            kinds::EXTERN,
            &[
                attr("name", AttrType::String, true),
                attr("params", AttrType::StringList, true),
            ],
        ),
        kind(kinds::TEXT, &[]),
        kind(kinds::UNPARSED, &[]),
    ],
    relations: &[],
    extensions: &[],
    html: &TESSEL_HTML,
};

static SCHEMAS: [&Schema; 1] = [&TESSEL];

/// The `tessel@1` dialect.
#[derive(Debug, Clone, Copy)]
pub struct Tessel;

impl Dialect for Tessel {
    fn id(&self) -> &'static str {
        "tessel@1"
    }

    fn summary(&self) -> &'static str {
        "Tessel, a small language made for Liminal: integer functions that compile to C"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["tessel"]
    }

    fn embed_names(&self) -> &'static [&'static str] {
        &["tessel"]
    }

    fn parse(&self, source: &str) -> Box<dyn Parsed> {
        Box::new(Document::new(source))
    }

    fn schemas(&self) -> &'static [&'static Schema] {
        &SCHEMAS
    }

    fn emitter(&self) -> Option<&'static dyn Emitter> {
        Some(&TESSEL_EMITTER)
    }
}

/// What a top-level node is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    Function {
        name: String,
        params: Vec<String>,
        exported: bool,
    },
    Extern {
        name: String,
        params: Vec<String>,
    },
    Text,
    Unparsed,
}

/// A top-level node: its kind, and the source it holds.
#[derive(Debug)]
struct Node {
    kind: Kind,
    span: Range<usize>,
    text: String,
}

impl SyntaxNode for Node {
    fn span(&self) -> Range<usize> {
        self.span.clone()
    }

    fn children(&self) -> &[Self] {
        &[]
    }

    fn form(&self) -> Form<'_> {
        let list = |names: &[String]| {
            HirValue::List(names.iter().cloned().map(HirValue::String).collect())
        };
        let (name, attributes) = match &self.kind {
            Kind::Function {
                name,
                params,
                exported,
            } => (
                kinds::FUNCTION,
                vec![
                    ("name", HirValue::String(name.clone())),
                    ("params", list(params)),
                    ("exported", HirValue::Bool(*exported)),
                ],
            ),
            Kind::Extern { name, params } => (
                kinds::EXTERN,
                vec![
                    ("name", HirValue::String(name.clone())),
                    ("params", list(params)),
                ],
            ),
            Kind::Text => (kinds::TEXT, Vec::new()),
            Kind::Unparsed => (kinds::UNPARSED, Vec::new()),
        };
        Form::Node {
            name,
            attributes,
            literal: Some(&self.text),
        }
    }
}

/// A parsed Tessel file.
struct Document {
    nodes: Vec<Node>,
    diagnostics: Vec<Diagnostic>,
    source_len: usize,
    canonical: String,
}

impl Document {
    fn new(source: &str) -> Self {
        let start = liminal_dialect::text_start(source);
        let (tokens, mut diagnostics) = syntax::lex(source, start);
        let (items, parsed) = syntax::parse(&tokens, source.len());
        diagnostics.extend(parsed);
        let (_, checked) = check::check(&items);
        diagnostics.extend(checked);
        diagnostics.sort_by_key(|d| (d.range.start, d.range.end));
        // Top-level nodes cover the whole text: each item runs to the end
        // of its last line, and what lies between items is text.
        let mut nodes = Vec::new();
        let mut at = start;
        for item in &items {
            let begin = line_start(source, item.span.start).max(at);
            if begin > at {
                nodes.push(node(source, Kind::Text, at..begin));
            }
            let end = line_end(source, item.span.end).max(begin);
            let kind = match &item.kind {
                ItemKind::Fn {
                    exported,
                    name,
                    params,
                    ..
                } => Kind::Function {
                    name: name.text.clone(),
                    params: params.iter().map(|p| p.text.clone()).collect(),
                    exported: *exported,
                },
                ItemKind::Extern { name, params } => Kind::Extern {
                    name: name.text.clone(),
                    params: params.iter().map(|p| p.text.clone()).collect(),
                },
                ItemKind::Unparsed => Kind::Unparsed,
            };
            nodes.push(node(source, kind, begin..end));
            at = end;
        }
        if at < source.len() {
            nodes.push(node(source, Kind::Text, at..source.len()));
        }
        Self {
            nodes,
            diagnostics,
            source_len: source.len(),
            canonical: liminal_dialect::marked(source[start..].to_owned()),
        }
    }
}

fn node(source: &str, kind: Kind, span: Range<usize>) -> Node {
    Node {
        kind,
        text: source[span.clone()].replace('\0', "\u{FFFD}"),
        span,
    }
}

/// The start of the line that holds byte `at`.
fn line_start(source: &str, at: usize) -> usize {
    source[..at].rfind(['\n', '\r']).map_or(0, |i| i + 1)
}

/// The end of the line that holds byte `at`, after its line ending.
fn line_end(source: &str, at: usize) -> usize {
    let bytes = source.as_bytes();
    let mut i = at;
    while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
        i += 1;
    }
    match bytes.get(i) {
        Some(b'\r') if bytes.get(i + 1) == Some(&b'\n') => i + 2,
        Some(_) => i + 1,
        None => i,
    }
}

impl Parsed for Document {
    fn outline(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "document 0..{}", self.source_len);
        for node in &self.nodes {
            let span = &node.span;
            let _ = match &node.kind {
                Kind::Function {
                    name,
                    params,
                    exported,
                } => writeln!(
                    out,
                    "  {}fn {name}({}) {}..{}",
                    if *exported { "export " } else { "" },
                    params.join(", "),
                    span.start,
                    span.end
                ),
                Kind::Extern { name, params } => writeln!(
                    out,
                    "  extern fn {name}({}) {}..{}",
                    params.join(", "),
                    span.start,
                    span.end
                ),
                Kind::Text => writeln!(out, "  text {}..{}", span.start, span.end),
                Kind::Unparsed => writeln!(out, "  unparsed {}..{}", span.start, span.end),
            };
        }
        out
    }

    fn diagnostics(&self) -> Vec<Diagnostic> {
        self.diagnostics.clone()
    }

    fn lower(
        &self,
        basis: SourceBasis,
        source_len: u64,
        embed: &EmbedLower<'_>,
    ) -> Result<HirDocument, HirError> {
        lower_tree(&self.nodes, basis, source_len, embed)
    }

    fn canonical(&self) -> Option<String> {
        Some(self.canonical.clone())
    }
}

/// Tessel source translated to C, or the problems that stop it.
///
/// # Errors
///
/// The diagnostics of `source`, at byte ranges into it, if it has any.
pub fn to_c(source: &str) -> Result<String, Vec<Diagnostic>> {
    to_c_with_lines(source, &|line| line)
}

/// As [`to_c`], with the line numbers the program reports (a failed
/// `assert`, a division by zero) given by `line`, which maps a 1-based line
/// of `source` to the line to report: where it came from, when `source`
/// was put together from several places.
///
/// # Errors
///
/// As [`to_c`].
pub fn to_c_with_lines(
    source: &str,
    line: &dyn Fn(usize) -> usize,
) -> Result<String, Vec<Diagnostic>> {
    let start = liminal_dialect::text_start(source);
    let (tokens, mut diagnostics) = syntax::lex(source, start);
    let (items, parsed) = syntax::parse(&tokens, source.len());
    diagnostics.extend(parsed);
    let (functions, checked) = check::check(&items);
    diagnostics.extend(checked);
    if !diagnostics.is_empty() {
        diagnostics.sort_by_key(|d| (d.range.start, d.range.end));
        return Err(diagnostics);
    }
    let line_of = |at: usize| line(1 + source[..at].matches('\n').count());
    Ok(c::translate(&items, &functions, &line_of))
}

/// The words Tessel reserves.
#[must_use]
pub fn keywords() -> &'static [&'static str] {
    &syntax::Kw::ALL
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "-- numbers\nextern fn sq(x)\n\nfn gcd(a, b) = if b == 0 then a else gcd(b, a % b)\n\nexport fn collatz(n) {\n  let steps = 0\n  while n != 1 {\n    n = if n % 2 == 0 then n / 2 else 3 * n + 1\n    steps = steps + 1\n  }\n  steps\n}\n\nfn main() {\n  for i in 1..4 { i |> sq |> print }\n  assert(gcd(12, 18) == 6)\n  0\n}\n";

    #[test]
    fn a_program_reads_without_problems() {
        let document = Document::new(SAMPLE);
        assert_eq!(document.diagnostics, Vec::new());
        let kinds: Vec<&str> = document
            .nodes
            .iter()
            .map(|n| match &n.kind {
                Kind::Function { name, .. } | Kind::Extern { name, .. } => name.as_str(),
                Kind::Text => "text",
                Kind::Unparsed => "unparsed",
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "text", "sq", "text", "gcd", "text", "collatz", "text", "main"
            ]
        );
    }

    #[test]
    fn the_nodes_hold_all_the_text() {
        for source in [
            SAMPLE,
            "",
            "fn",
            "fn f() = (\n",
            "\u{feff}fn f() = 1",
            "x\r\nfn g() = 2\r\n",
        ] {
            let document = Document::new(source);
            let joined: String = document.nodes.iter().map(|n| n.text.as_str()).collect();
            assert_eq!(
                joined,
                &source[liminal_dialect::text_start(source)..],
                "{source:?}"
            );
        }
    }

    #[test]
    fn mistakes_are_diagnostics() {
        let cases = [
            ("fn f() = g(1)\n", "no function `g`"),
            ("fn f(x) = y\n", "`y` is not a variable here"),
            ("fn f(x) = f()\n", "`f` takes 1 value, and is given 0"),
            ("fn f() = if 1 then 2\n", "an `if` needs an `else`"),
            ("fn f() = 1\nfn f() = 2\n", "`f` is defined twice"),
            (
                "fn f() = 99999999999999999999\n",
                "is not a number Tessel has",
            ),
            ("fn f() = 1 $ 2\n", "`$` has no meaning in Tessel"),
            ("export fn int() = 1\n", "a word C reserves"),
        ];
        for (source, expected) in cases {
            let messages: Vec<String> = Document::new(source)
                .diagnostics
                .into_iter()
                .map(|d| d.message)
                .collect();
            assert!(
                messages.iter().any(|m| m.contains(expected)),
                "{source:?}: {messages:?}"
            );
        }
    }

    /// A node holds a NUL as U+FFFD, so a file with one does not read back
    /// byte for byte: every NUL is a diagnostic, in a comment too, so that
    /// `lim convert` refuses to write it back as if nothing were lost. One
    /// in a comment was silently replaced (found by the `parse_tessel`
    /// fuzz target).
    #[test]
    fn a_nul_is_a_diagnostic_wherever_it_is() {
        for (source, at) in [("-- a\0b\n", 4), ("fn f() = 1\0\n", 10), ("\0", 0)] {
            let found: Vec<(Range<usize>, String)> = Document::new(source)
                .diagnostics
                .into_iter()
                .map(|d| (d.range, d.message))
                .collect();
            assert!(
                found.iter().any(|(range, _)| *range == (at..at + 1)),
                "{source:?}: {found:?}"
            );
        }
    }

    #[test]
    fn one_mistake_does_not_hide_the_next_function() {
        let document = Document::new("fn broken( = 1\nfn fine() = 2\n");
        assert_eq!(document.diagnostics.len(), 1, "{:?}", document.diagnostics);
        assert!(
            document
                .nodes
                .iter()
                .any(|n| matches!(&n.kind, Kind::Function { name, .. } if name == "fine"))
        );
    }

    #[test]
    fn deep_nesting_is_refused_not_a_stack_overflow() {
        let deep = format!("fn f() = {}1{}\n", "(".repeat(100_000), ")".repeat(100_000));
        let result = std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn(move || Document::new(&deep).diagnostics.len())
            .expect("spawn")
            .join()
            .expect("no stack overflow");
        assert!(result >= 1);
    }

    #[test]
    fn long_chains_are_refused_not_a_stack_overflow() {
        for deep in [
            format!("fn f() = 1{}\n", " + 1".repeat(200_000)),
            format!("fn f(x) = x{}\n", " |> f".repeat(200_000)),
            format!("fn f() = {}0\n", "if 1 then 1 else ".repeat(200_000)),
        ] {
            let found = std::thread::Builder::new()
                .stack_size(1 << 20)
                .spawn(move || {
                    let document = Document::new(&deep);
                    let refused = document
                        .diagnostics
                        .iter()
                        .any(|d| d.message.contains("nesting"));
                    (refused, to_c(&deep).is_err())
                })
                .expect("spawn")
                .join()
                .expect("no stack overflow");
            assert_eq!(found, (true, true));
        }
    }

    #[test]
    fn translation_to_c() {
        let c = to_c(SAMPLE).expect("translates");
        assert!(c.contains("int64_t collatz(int64_t v_n)"), "{c}");
        assert!(
            c.contains("static int64_t tessel_gcd(int64_t v_a, int64_t v_b)"),
            "{c}"
        );
        assert!(c.contains("int64_t sq(int64_t);"), "{c}");
        assert!(
            c.contains("int main(void) { return (int)tessel_main(); }"),
            "{c}"
        );
        assert!(to_c("fn f() = g()\n").is_err());
    }
}
