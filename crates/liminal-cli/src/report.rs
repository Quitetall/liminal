//! How `lim` writes problems, and its other lines for standard error, in
//! the format `--message-format` names.
//!
//! Standard output carries a command's own output (HTML, converted text, a
//! graph), so everything else goes to standard error: problems, counts,
//! what the command is doing, and why it stopped.
//!
//! - **Human** (the default): a problem is its first line,
//!   `path:line:column: error[L0301]: message`, then `  help: …` on a line
//!   of its own when there is help. Other lines are written as they are.
//! - **JSON**: every line is one JSON object. A problem is
//!   `{"type":"problem", …}` with its file, place, severity, code, message
//!   and help (see [`json()`]); any other line is `{"type":"note",
//!   "message":…}`, or `{"type":"error","message":…}` when it says why a
//!   command stopped.

use std::fmt;

use liminal_dialect::Problem;
use liminal_dialect::line_index::LineCol;
use serde_json::json;

/// How `lim` writes problems and the other lines of standard error.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MessageFormat {
    /// Text for people.
    #[default]
    Human,
    /// One JSON object a line, for editors and CI.
    Json,
}

/// A line for standard error: a problem, or a line of text such as a
/// count of what was lost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// A problem.
    Problem(Problem),
    /// Any other line.
    Note(String),
}

impl Message {
    /// The message in `format`, without a final newline.
    #[must_use]
    pub fn render(&self, format: MessageFormat) -> String {
        match self {
            Self::Problem(problem) => render(problem, format),
            Self::Note(line) => note(line, format),
        }
    }
}

/// As the human format writes it.
impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.render(MessageFormat::Human))
    }
}

/// `problem` in `format`, without a final newline.
#[must_use]
pub fn render(problem: &Problem, format: MessageFormat) -> String {
    match format {
        MessageFormat::Human => human(problem),
        MessageFormat::Json => json(problem),
    }
}

/// `problem` as people read it: its first line (see [`Problem`]'s
/// `Display`), then, if it has help, `  help: …` on the next line.
#[must_use]
pub fn human(problem: &Problem) -> String {
    match &problem.help {
        Some(help) => format!("{problem}\n  help: {help}"),
        None => problem.to_string(),
    }
}

/// `problem` as one line of JSON:
///
/// ```json
/// {"type":"problem","file":"docs/a.md","line":3,"column":16,
///  "range":{"start":{"byte":24,"line":2,"column":15},
///           "end":{"byte":38,"line":2,"column":29}},
///  "severity":"error","code":"L0301",
///  "message":"broken local link to gone.md","help":"fix the path, …"}
/// ```
///
/// `line` and `column` are where it starts, counted from 1, as the human
/// format prints them. `range` counts from 0: each end's byte offset in the
/// file, and its line and column. Columns count characters. `file`,
/// `line`, `column`, `range` and `help` are `null` when the problem has
/// none.
#[must_use]
pub fn json(problem: &Problem) -> String {
    let end =
        |byte: usize, at: LineCol| json!({"byte": byte, "line": at.line, "column": at.column});
    let span = problem.span.as_ref();
    let start = span.map(|span| span.start.one_based());
    json!({
        "type": "problem",
        "file": problem.file.as_ref().map(|file| file.as_str()),
        "line": start.map(|(line, _)| line),
        "column": start.map(|(_, column)| column),
        "range": span.map(|span| json!({
            "start": end(span.range.start, span.start),
            "end": end(span.range.end, span.end),
        })),
        "severity": problem.severity.as_str(),
        "code": problem.code.as_str(),
        "message": problem.message,
        "help": problem.help,
    })
    .to_string()
}

/// A line that is not a problem, such as a count or what a command is
/// doing, in `format`.
#[must_use]
pub fn note(line: &str, format: MessageFormat) -> String {
    match format {
        MessageFormat::Human => line.to_owned(),
        MessageFormat::Json => json!({"type": "note", "message": line}).to_string(),
    }
}

/// Why a command stopped, in `format`.
#[must_use]
pub fn failure(line: &str, format: MessageFormat) -> String {
    match format {
        MessageFormat::Human => line.to_owned(),
        MessageFormat::Json => json!({"type": "error", "message": line}).to_string(),
    }
}

/// Problems that stopped a command, such as two sources that would write
/// the same file of a site. `lim` prints each and exits 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problems(pub Vec<Problem>);

impl From<Problem> for Problems {
    fn from(problem: Problem) -> Self {
        Self(vec![problem])
    }
}

/// Each problem as the human format writes it, one after another.
impl fmt::Display for Problems {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let lines: Vec<String> = self.0.iter().map(human).collect();
        f.write_str(&lines.join("\n"))
    }
}

impl std::error::Error for Problems {}

#[cfg(test)]
mod tests {
    use liminal_dialect::Code;
    use liminal_dialect::line_index::LineIndex;

    use super::*;

    fn broken() -> Problem {
        let lines = LineIndex::new("# A\n\n[x](gone.md)\n");
        Problem::new(Code::BrokenLink, "broken local link to gone.md")
            .in_file("docs/a.md")
            .at(5..17, &lines)
            .with_help("add gone.md")
    }

    #[test]
    fn the_human_format_puts_help_on_its_own_line() {
        assert_eq!(
            human(&broken()),
            "docs/a.md:3:1: error[L0301]: broken local link to gone.md\n  help: add gone.md"
        );
        let mut plain = broken();
        plain.help = None;
        assert_eq!(
            human(&plain),
            "docs/a.md:3:1: error[L0301]: broken local link to gone.md"
        );
    }

    #[test]
    fn the_json_format_is_one_object_a_line() {
        let line = json(&broken());
        assert!(!line.contains('\n'));
        let value: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(
            value,
            json!({
                "type": "problem",
                "file": "docs/a.md",
                "line": 3,
                "column": 1,
                "range": {
                    "start": {"byte": 5, "line": 2, "column": 0},
                    "end": {"byte": 17, "line": 2, "column": 12},
                },
                "severity": "error",
                "code": "L0301",
                "message": "broken local link to gone.md",
                "help": "add gone.md",
            })
        );
        let value: serde_json::Value =
            serde_json::from_str(&json(&Problem::new(Code::ExcludeUnused, "x"))).unwrap();
        assert_eq!(value["file"], serde_json::Value::Null);
        assert_eq!(value["range"], serde_json::Value::Null);
        assert_eq!(value["severity"], "warning");
        assert_eq!(
            note("3 problems", MessageFormat::Json),
            r#"{"message":"3 problems","type":"note"}"#
        );
        assert_eq!(
            failure("cannot read x", MessageFormat::Json),
            r#"{"message":"cannot read x","type":"error"}"#
        );
    }
}
