//! The functions the parts of a program share, checked across languages
//! before anything is compiled. A part that imports a function another
//! part defines, or an interface file describes, must agree with it on the
//! values it takes and the value it gives; and no two parts may define one
//! function.

use std::collections::BTreeMap;
use std::ops::Range;

use liminal_dialect::line_index::LineCol;
use liminal_dialect::problem::Span;
use liminal_dialect::{Code, Problem};
use liminal_ir::Checked;
use liminal_ir::checked::{Linkage, Signature};

/// Where a byte offset of a part is: its file, and its line and column,
/// from 1.
pub(crate) struct Place {
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) column: usize,
    /// Its byte offset in the file.
    pub(crate) byte: usize,
}

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.file, self.line)
    }
}

/// A part of a program read into checked IR, and where its places are.
pub(crate) struct Unit<'a> {
    pub(crate) checked: &'a Checked,
    pub(crate) place: &'a dyn Fn(usize) -> Place,
}

/// A function a part defines (`Export`) or describes (`provide`).
struct Known<'a> {
    unit: usize,
    sig: &'a Signature,
    span: Range<usize>,
}

/// `sig` as a reader would write it: `(i64, f64) -> i64`.
fn shown(sig: &Signature) -> String {
    let params: Vec<String> = sig.params.iter().map(ToString::to_string).collect();
    match &sig.ret {
        Some(ret) => format!("({}) -> {ret}", params.join(", ")),
        None => format!("({}) and gives nothing", params.join(", ")),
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

/// The functions `units` define, and those they describe, each by its
/// first part; a second definition is a problem.
type Gathered<'a> = (BTreeMap<&'a str, Known<'a>>, BTreeMap<&'a str, Known<'a>>);

fn gather<'a>(units: &[Unit<'a>], problems: &mut Vec<Problem>) -> Gathered<'a> {
    let mut defined: BTreeMap<&str, Known<'_>> = BTreeMap::new();
    let mut described: BTreeMap<&str, Known<'_>> = BTreeMap::new();
    for (index, unit) in units.iter().enumerate() {
        for function in &unit.checked.module.functions {
            if function.linkage != Linkage::Export {
                continue;
            }
            if let Some(first) = defined.get(function.name.as_str()) {
                let here = (unit.place)(function.span.start);
                let there = (units[first.unit].place)(first.span.start);
                problems.push(problem(
                    Code::DefinedTwice,
                    &here,
                    format!(
                        "`{}` is defined here and at {there}: a program has one function of a name",
                        function.name
                    ),
                    "rename one of them, or make one of them not exported",
                ));
                continue;
            }
            defined.insert(
                &function.name,
                Known {
                    unit: index,
                    sig: &function.sig,
                    span: function.span.clone(),
                },
            );
        }
        for provided in &unit.checked.provides {
            described.entry(&provided.name).or_insert(Known {
                unit: index,
                sig: &provided.sig,
                span: provided.span.clone(),
            });
        }
    }
    (defined, described)
}

/// A problem if `sig`, which part `unit` gives `name` at `span`, is not
/// `with`'s: `what` says what the part does with it.
fn compare(
    units: &[Unit<'_>],
    (name, unit, sig, span): (&str, usize, &Signature, &Range<usize>),
    with: &Known<'_>,
    what: &str,
    problems: &mut Vec<Problem>,
) {
    if sig == with.sig {
        return;
    }
    let here = (units[unit].place)(span.start);
    let there = (units[with.unit].place)(with.span.start);
    let (code, message) = if sig.params.len() == with.sig.params.len() {
        (
            Code::CallTypes,
            format!(
                "`{name}` takes {} at {there}, but {what} it as taking {}",
                shown(with.sig),
                shown(sig)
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
                values(with.sig.params.len()),
                values(sig.params.len())
            ),
        )
    };
    problems.push(problem(
        code,
        &here,
        message,
        "make the two agree: the part that defines a function and every part that uses it",
    ));
}

/// The problems of `units`, the parts of one program, with the functions
/// they share.
pub(crate) fn check(units: &[Unit<'_>]) -> Vec<Problem> {
    let mut problems = Vec::new();
    let (defined, described) = gather(units, &mut problems);
    // An interface that describes a function a part defines must say what
    // it is.
    for (name, description) in &described {
        if let Some(definition) = defined.get(name) {
            compare(
                units,
                (name, description.unit, description.sig, &description.span),
                definition,
                "this interface describes",
                &mut problems,
            );
        }
    }
    for (index, unit) in units.iter().enumerate() {
        for provided in &unit.checked.provides {
            let name = provided.name.as_str();
            if let Some(first) = described.get(name)
                && first.unit != index
                && !defined.contains_key(name)
            {
                compare(
                    units,
                    (name, index, &provided.sig, &provided.span),
                    first,
                    "this interface describes",
                    &mut problems,
                );
            }
        }
        for function in &unit.checked.module.functions {
            if function.linkage != Linkage::Import {
                continue;
            }
            let name = function.name.as_str();
            if let Some(known) = defined.get(name).or_else(|| described.get(name)) {
                compare(
                    units,
                    (name, index, &function.sig, &function.span),
                    known,
                    "this part imports",
                    &mut problems,
                );
            }
        }
    }
    problems
}
