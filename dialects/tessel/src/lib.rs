//! `tessel@1`: a small programming language made for Liminal, and the
//! dialect that reads it.
//!
//! Tessel is defined by a grammar file, [`GRAMMAR`]
//! (`dialects/tessel/tessel.grammar`): its tokens, its rules, and the IR
//! each construct means. Liminal reads it as it reads any language a
//! grammar defines; this crate gives it a name and keeps it built in.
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

use liminal_dialect::emit::Emitter;
use liminal_dialect::schema::Schema;
use liminal_dialect::{Dialect, Parsed};
use liminal_grammar::GrammarDialect;

/// Tessel's grammar file.
pub const GRAMMAR: &str = include_str!("../tessel.grammar");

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

/// The dialect [`GRAMMAR`] defines.
///
/// # Panics
///
/// If the grammar does not load, which its tests rule out.
#[must_use]
pub fn dialect() -> &'static GrammarDialect {
    match liminal_grammar::intern(GRAMMAR) {
        Ok(dialect) => dialect,
        Err(problems) => panic!("tessel.grammar does not load: {problems:?}"),
    }
}

/// The `tessel@1` dialect.
#[derive(Debug, Clone, Copy)]
pub struct Tessel;

impl Dialect for Tessel {
    fn id(&self) -> &'static str {
        dialect().id()
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        dialect().as_any()
    }

    fn summary(&self) -> &'static str {
        dialect().summary()
    }

    fn extensions(&self) -> &'static [&'static str] {
        dialect().extensions()
    }

    fn embed_names(&self) -> &'static [&'static str] {
        dialect().embed_names()
    }

    fn parse(&self, source: &str) -> Box<dyn Parsed> {
        dialect().parse(source)
    }

    fn schemas(&self) -> &'static [&'static Schema] {
        dialect().schemas()
    }

    fn emitter(&self) -> Option<&'static dyn Emitter> {
        dialect().emitter()
    }
}

/// The words Tessel reserves.
#[must_use]
pub fn keywords() -> Vec<&'static str> {
    dialect().grammar().keywords()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "-- numbers\nextern fn sq(x)\n\nfn gcd(a, b) = if b == 0 then a else gcd(b, a % b)\n\nexport fn collatz(n) {\n  let steps = 0\n  while n != 1 {\n    n = if n % 2 == 0 then n / 2 else 3 * n + 1\n    steps = steps + 1\n  }\n  steps\n}\n\nfn main() {\n  for i in 1..4 { i |> sq |> print }\n  assert(gcd(12, 18) == 6)\n  0\n}\n";

    #[test]
    fn the_dialect_is_tessel() {
        assert_eq!(Tessel.id(), "tessel@1");
        assert_eq!(Tessel.extensions(), ["tessel"]);
        assert!(keywords().contains(&"fn"));
        let kinds: Vec<&str> = Tessel.schemas()[0].kinds.iter().map(|k| k.name).collect();
        for kind in [kinds::FUNCTION, kinds::EXTERN, kinds::TEXT, kinds::UNPARSED] {
            assert!(kinds.contains(&kind), "{kinds:?}");
        }
    }

    #[test]
    fn a_program_reads_without_problems_and_outlines() {
        let parsed = Tessel.parse(SAMPLE);
        assert_eq!(parsed.diagnostics(), Vec::new());
        let outline = parsed.outline();
        assert!(
            outline.contains("tessel.function exported=true name=\"collatz\" params=[\"n\"]"),
            "{outline}"
        );
        assert!(
            outline.contains("tessel.extern name=\"sq\" params=[\"x\"]"),
            "{outline}"
        );
    }
}
