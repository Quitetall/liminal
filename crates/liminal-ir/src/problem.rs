//! Problems the reader and the checker find.
//!
//! Each problem has a key, such as `unknown-variable`, and the values its
//! message is made from, such as `name`. A language may say any message in
//! its own words: [`Problem::message_with`] fills a template such as
//! "`{name}` is not a variable here" from those values.

use std::ops::Range;

/// Which stage found a problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The text does not read as the IR: unbalanced lists, bad escapes,
    /// numbers that are not numbers.
    Syntax,
    /// The IR reads but does not check: unknown names, wrong types,
    /// calls with the wrong number of values.
    Check,
}

/// A problem, where it is, and what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Which stage found it.
    pub kind: Kind,
    /// Where it is: a byte range of the file the IR came from.
    pub span: Range<usize>,
    /// Which problem it is, such as `unknown-variable`.
    pub key: &'static str,
    /// The values its message is made from, such as `("name", "x")`.
    pub args: Vec<(&'static str, String)>,
    /// What it says, in the IR's own words.
    pub message: String,
    /// Whether it is in code a language brings with it (its runtime), not
    /// in the file being checked.
    pub builtin: bool,
}

impl Problem {
    /// A problem with no values.
    #[must_use]
    pub fn new(kind: Kind, span: Range<usize>, key: &'static str, message: String) -> Self {
        Self {
            kind,
            span,
            key,
            args: Vec::new(),
            message,
            builtin: false,
        }
    }

    /// The problem with a value its message may use.
    #[must_use]
    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.args.push((name, value.into()));
        self
    }

    /// The value named `name`, if the problem has one.
    #[must_use]
    pub fn arg(&self, name: &str) -> Option<&str> {
        self.args
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.as_str())
    }

    /// `template` with each `{name}` replaced by the value of that name.
    /// A name the problem has no value for is left as written.
    #[must_use]
    pub fn message_with(&self, template: &str) -> String {
        let mut out = String::with_capacity(template.len());
        let mut rest = template;
        while let Some(open) = rest.find('{') {
            out.push_str(&rest[..open]);
            let after = &rest[open + 1..];
            match after.find('}') {
                Some(close) if self.arg(&after[..close]).is_some() => {
                    out.push_str(self.arg(&after[..close]).unwrap_or_default());
                    rest = &after[close + 1..];
                }
                _ => {
                    out.push('{');
                    rest = after;
                }
            }
        }
        out.push_str(rest);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_take_the_values() {
        let problem = Problem::new(Kind::Check, 0..1, "arity", "x".to_owned())
            .with("name", "f")
            .with("expected", "1");
        assert_eq!(
            problem.message_with("`{name}` takes {expected} {nothing}{"),
            "`f` takes 1 {nothing}{"
        );
    }
}
