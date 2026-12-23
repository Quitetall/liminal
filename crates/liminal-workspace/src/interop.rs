//! The functions the parts of a program share, checked across languages
//! before anything is compiled. A part that imports a function another
//! part defines, or an interface file describes, must agree with it on the
//! values it takes and the value it gives; and no two parts may define one
//! function.
//!
//! `lim make` checks the parts it reads, one for each language; the
//! workspace checks the files of each of a project's `[programs]`, for
//! `lim check` and the editor.

use std::collections::BTreeMap;

use liminal_dialect::line_index::LineCol;
use liminal_dialect::problem::Span;
use liminal_dialect::{Code, Problem};
use liminal_ir::checked::Signature;

/// Where something in a part is: its file, its line and column from 1,
/// and its byte offset in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The file, as messages name it.
    pub file: String,
    /// The line, from 1.
    pub line: usize,
    /// The column, from 1, in characters.
    pub column: usize,
    /// The byte offset in the file.
    pub byte: usize,
}

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.file, self.line)
    }
}

/// A function a part shares: one it defines, describes or imports.
#[derive(Debug, Clone)]
pub struct Shared<'a> {
    /// Its symbol.
    pub name: &'a str,
    /// What it takes and gives.
    pub sig: &'a Signature,
    /// Where the part says so.
    pub place: Place,
}

/// What one part of a program shares with the others.
#[derive(Debug, Clone, Default)]
pub struct Part<'a> {
    /// The functions it defines for others to call.
    pub defines: Vec<Shared<'a>>,
    /// The functions an interface file says another language defines.
    pub describes: Vec<Shared<'a>>,
    /// The functions it calls that are defined elsewhere.
    pub imports: Vec<Shared<'a>>,
}

/// `sig` as an interface file writes it: `fn(i64, f64) -> i64`.
fn shown(sig: &Signature) -> String {
    let params: Vec<String> = sig.params.iter().map(ToString::to_string).collect();
    match &sig.ret {
        Some(ret) => format!("fn({}) -> {ret}", params.join(", ")),
        None => format!("fn({})", params.join(", ")),
    }
}

/// A problem at `place`.
fn problem(code: Code, place: &Place, message: String, help: &str) -> Problem {
    let at = LineCol {
        line: place.line.saturating_sub(1),
        column: place.column.saturating_sub(1),
    };
    Problem::new(code, message)
        .in_file(place.file.as_str())
        .placed(Span {
            range: place.byte..place.byte,
            start: at,
            end: at,
        })
        .with_help(help)
}

/// A problem if `used`, as `what` says a part uses it, is not `known`.
fn compare(used: &Shared<'_>, known: &Shared<'_>, what: &str, problems: &mut Vec<Problem>) {
    if used.sig == known.sig {
        return;
    }
    let name = used.name;
    let there = &known.place;
    let message = if used.sig.params.len() == known.sig.params.len() {
        (
            Code::CallTypes,
            format!(
                "`{name}` is {} at {there}, but {what} it as {}",
                shown(known.sig),
                shown(used.sig)
            ),
        )
    } else {
        let values = |n: usize| {
            if n == 1 {
                "1 value".to_owned()
            } else {
                format!("{n} values")
            }
        };
        (
            Code::CallArity,
            format!(
                "`{name}` takes {} at {there}, but {what} it as taking {}",
                values(known.sig.params.len()),
                values(used.sig.params.len())
            ),
        )
    };
    problems.push(problem(
        message.0,
        &used.place,
        message.1,
        "make the two agree: the part that defines a function and every part that uses it",
    ));
}

/// The problems of `parts`, the parts of one program, with the functions
/// they share.
#[must_use]
pub fn check(parts: &[Part<'_>]) -> Vec<Problem> {
    let mut problems = Vec::new();
    // Each function by the first part that defines it, and by the first
    // that describes it.
    let mut defined: BTreeMap<&str, (usize, &Shared<'_>)> = BTreeMap::new();
    let mut described: BTreeMap<&str, (usize, &Shared<'_>)> = BTreeMap::new();
    for (index, part) in parts.iter().enumerate() {
        for function in &part.defines {
            if let Some((_, first)) = defined.get(function.name) {
                problems.push(problem(
                    Code::DefinedTwice,
                    &function.place,
                    format!(
                        "`{}` is defined here and at {}: a program has one function of a name",
                        function.name, first.place
                    ),
                    "rename one of them, or make one of them not exported",
                ));
                continue;
            }
            defined.insert(function.name, (index, function));
        }
        for function in &part.describes {
            described.entry(function.name).or_insert((index, function));
        }
    }
    // An interface that describes a function a part defines must say what
    // it is.
    for (name, (_, description)) in &described {
        if let Some((_, definition)) = defined.get(name) {
            compare(
                description,
                definition,
                "this interface describes",
                &mut problems,
            );
        }
    }
    for (index, part) in parts.iter().enumerate() {
        for function in &part.describes {
            if let Some((first, description)) = described.get(function.name)
                && *first != index
                && !defined.contains_key(function.name)
            {
                compare(
                    function,
                    description,
                    "this interface describes",
                    &mut problems,
                );
            }
        }
        for function in &part.imports {
            if let Some((_, known)) = defined
                .get(function.name)
                .or_else(|| described.get(function.name))
            {
                compare(function, known, "this part imports", &mut problems);
            }
        }
    }
    problems
}
