//! Liminal's semantic IR: the code every language lowers to.
//!
//! A language Liminal compiles, whether written in Rust or in a grammar
//! file, turns each source file into a module of this IR. The checker
//! ([`check()`]) resolves its names and types, and reports what is wrong
//! in terms of the source the IR came from. Backends (`liminal-codegen`)
//! compile the checked module ([`checked::Module`]) to an object file.
//!
//! # The text form
//!
//! The IR is written as s-expressions ([`sexpr`]). A module is a run of
//! items:
//!
//! ```text
//! ; A comment runs to the end of the line.
//! (struct point (x f64) (y f64))           ; laid out as C lays it out
//! (global count i64 export 0)              ; data: export, internal (the default) or import
//! (global greeting (array u8 6) const (bytes "hello"))
//! (import puts ((s ptr)) i32)              ; a function from elsewhere
//! (import exit ((code i32)) void noreturn)
//! (provide rust_square ((x i64)) i64)      ; one another language defines (an interface)
//!
//! (func gcd ((a i64) (b i64)) i64          ; internal: seen only in this module
//!   (if (eq b 0) a (call gcd b (rem a b))))
//!
//! (func collatz export ((n i64)) i64       ; export: other modules and languages may call it
//!   (let steps 0)                          ; a local, whose type is its value's
//!   (while (ne n 1)
//!     (set n (if (eq (rem n 2) 0) (div n 2) (add (mul 3 n) 1)))
//!     (set steps (add steps 1)))
//!   steps)                                 ; the last value is the function's
//!
//! (func fail ((what ptr) (line i64 caller-line)) void noreturn
//!   (call puts what)
//!   (call exit 70))
//!
//! (func main entry () i64                  ; entry: where the program starts
//!   (call fail "no")                       ; `line` is filled in with this call's line
//!   0)
//! ```
//!
//! Types are `i8` to `i64`, `u8` to `u64`, `f32`, `f64`, `bool` and `ptr`
//! ([`Type`]). Structs and `(array TYPE COUNT)` live in memory, behind a
//! `ptr`.
//!
//! In code, a number, `true`, `false`, `null`, a string (the address of
//! its bytes, ending in NUL) or a local's name is a value, and a list is a
//! form:
//!
//! - statements: `(let NAME [TYPE] [VALUE])`, `(set NAME VALUE)`,
//!   `(store TYPE ADDRESS VALUE)`, `(while CONDITION BODY…)`, `(break)`,
//!   `(continue)`, `(return [VALUE])`;
//! - `(do ITEM…)`: a block with a scope of its own, whose last item is its
//!   value; `(if CONDITION THEN [ELSE])`, `(if TYPE CONDITION THEN ELSE)`;
//! - `(call FUNCTION VALUE…)`;
//! - operators: `add sub mul div rem and or xor shl shr` and comparisons
//!   `eq ne lt le gt ge` on two values of one type; `neg`, `not`; `&&` and
//!   `||` on `bool`s, which evaluate their right side only as needed;
//! - `(cast TYPE VALUE)`, and `(TYPE VALUE)`, which says what type a value
//!   has: `(u8 255)`;
//! - memory: `(load TYPE ADDRESS)`, `(stack TYPE)` (space on the stack),
//!   `(field ADDRESS STRUCT FIELD)`, `(index ADDRESS TYPE INDEX)`,
//!   `(offset ADDRESS BYTES)`, `(size TYPE)`, `(addr NAME)` (the address of
//!   a global or a function).
//!
//! A number takes its type from where it is used: in `(add x 1)`, `1` has
//! `x`'s type. Where nothing says, an integer is `i64` and a number with a
//! `.` or an exponent is `f64`. [`checked`] says what each form means.

pub mod check;
pub mod checked;
pub mod problem;
pub mod sexpr;
pub mod types;

pub use check::{Checked, MAX_CHECK_DEPTH, Options, Symbol, SymbolKind, Unit, check};
pub use problem::{Kind, Problem};
pub use sexpr::Sexpr;
pub use types::Type;

/// Read IR text and check it as one module named `name`, with each line
/// numbered as in `text`.
#[must_use]
pub fn check_text(text: &str, name: &str) -> Checked {
    let (items, mut problems) = sexpr::read(text, 0);
    let line_of = |at: usize| -> u64 {
        let before = text.get(..at).unwrap_or(text);
        1 + before.matches('\n').count() as u64
    };
    let mut checked = check(
        &[Unit {
            items: &items,
            builtin: false,
            exposes: None,
        }],
        &Options {
            name: name.to_owned(),
            line_of: &line_of,
        },
    );
    problems.append(&mut checked.problems);
    checked.problems = problems;
    checked
}
