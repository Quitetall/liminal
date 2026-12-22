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
//!
//! Messages carry text from documents, such as link destinations, ids and
//! file names, so the human format shows each control character and
//! bidirectional override in them as an escape, such as `\u{1b}` (see
//! [`shown`]): what a document says cannot move the cursor, clear the
//! screen or reorder a line. JSON escapes them already.

use std::borrow::Cow;
use std::fmt;

use liminal_dialect::line_index::LineCol;
use liminal_dialect::{Problem, Severity};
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
    coloured(problem, false)
}

/// `problem` as [`human`] writes it, and with `colour` in the colours of
/// a terminal: the severity and code red for an error, yellow for a
/// warning and cyan for a note, and `help:` dim. The text is the same
/// either way, but for the escape codes.
#[must_use]
pub fn coloured(problem: &Problem, colour: bool) -> String {
    use std::fmt::Write as _;
    let paint = |style: &str, text: &str| {
        if colour {
            format!("\x1b[{style}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    };
    let mut out = String::new();
    if let Some(file) = &problem.file {
        let _ = write!(out, "{}", shown(&slashed(file.as_str()), false));
        if let Some(span) = &problem.span {
            let (line, column) = span.start.one_based();
            let _ = write!(out, ":{line}:{column}");
        }
        out.push_str(": ");
    }
    let style = match problem.severity {
        Severity::Error => "1;31",
        Severity::Warning => "1;33",
        Severity::Note => "1;36",
    };
    let label = format!("{}[{}]", problem.severity, problem.code);
    let _ = write!(
        out,
        "{}: {}",
        paint(style, &label),
        shown(&problem.message, false)
    );
    if let Some(help) = &problem.help {
        let _ = write!(out, "\n  {} {}", paint("2", "help:"), shown(help, false));
    }
    out
}

/// `path` as `lim` shows it: with `/` between its parts on every system,
/// so that a path reads the same in problems, JSON, query results and the
/// lines that say what was written. On Windows, where `\` only ever
/// separates parts, each `\` becomes `/` and a `\\?\` prefix is left out;
/// elsewhere `path` is shown as it is, since `\` can be part of a name.
#[must_use]
pub fn slashed(path: &str) -> Cow<'_, str> {
    if cfg!(windows) {
        windows_slashed(path)
    } else {
        Cow::Borrowed(path)
    }
}

/// [`slashed`] on Windows.
fn windows_slashed(path: &str) -> Cow<'_, str> {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        return Cow::Owned(format!("//{}", rest.replace('\\', "/")));
    }
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    if path.contains('\\') {
        Cow::Owned(path.replace('\\', "/"))
    } else {
        Cow::Borrowed(path)
    }
}

/// `text` safe to write to a terminal: each control character (but a
/// line feed, if `lines`) and each bidirectional embedding, override or
/// isolate (U+202A to U+202E, U+2066 to U+2069) shown as its escape, such
/// as `\u{1b}` for ESC.
#[must_use]
pub fn shown(text: &str, lines: bool) -> Cow<'_, str> {
    let unsafe_char = |c: char| {
        (c.is_control() && !(lines && c == '\n'))
            || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    if !text.contains(unsafe_char) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        if unsafe_char(c) {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    Cow::Owned(out)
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
        "file": problem.file.as_ref().map(|file| slashed(file.as_str())),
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
/// doing, in `format`. In the human format its line feeds are kept, and
/// any other control character is escaped (see [`shown`]).
#[must_use]
pub fn note(line: &str, format: MessageFormat) -> String {
    match format {
        MessageFormat::Human => shown(line, true).into_owned(),
        MessageFormat::Json => json!({"type": "note", "message": line}).to_string(),
    }
}

/// Why a command stopped, in `format`, escaped as [`note`] is.
#[must_use]
pub fn failure(line: &str, format: MessageFormat) -> String {
    match format {
        MessageFormat::Human => shown(line, true).into_owned(),
        MessageFormat::Json => json!({"type": "error", "message": line}).to_string(),
    }
}

pub use liminal_workspace::Problems;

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
    fn windows_paths_are_shown_with_slashes() {
        assert_eq!(windows_slashed(r"..\sub/plan.md"), "../sub/plan.md");
        assert_eq!(
            windows_slashed(r"my-notes\notes/first-note.md"),
            "my-notes/notes/first-note.md"
        );
        assert_eq!(windows_slashed(r"\\?\C:\Users\me\a.md"), "C:/Users/me/a.md");
        assert_eq!(
            windows_slashed(r"\\?\UNC\server\share\a.md"),
            "//server/share/a.md"
        );
        assert!(matches!(
            windows_slashed("docs/a.md"),
            Cow::Borrowed("docs/a.md")
        ));
        if !cfg!(windows) {
            assert_eq!(slashed(r"odd\name.md"), r"odd\name.md");
        }
    }

    #[test]
    fn what_a_terminal_acts_on_is_shown_escaped() {
        let lines = LineIndex::new("# A\n");
        let crafted = Problem::new(
            Code::BrokenLink,
            "broken local link to \x1b[2J\x07a\rb\u{202e}c",
        )
        .in_file("docs/\x1b]0;title\x07a.md")
        .at(0..1, &lines)
        .with_help("add \x1b[31mit\nor not");
        for colour in [false, true] {
            let shown = coloured(&crafted, colour);
            assert_eq!(
                shown.matches('\x1b').count(),
                if colour { 4 } else { 0 },
                "{shown:?}"
            );
            assert!(!shown.contains(['\x07', '\r', '\u{202e}']), "{shown:?}");
            assert_eq!(shown.lines().count(), 2, "{shown:?}");
        }
        assert_eq!(
            human(&crafted),
            "docs/\\u{1b}]0;title\\u{7}a.md:1:1: error[L0301]: broken local link to \
             \\u{1b}[2J\\u{7}a\\u{d}b\\u{202e}c\n  help: add \\u{1b}[31mit\\u{a}or not"
        );
        assert_eq!(
            note("a\x1b[2J\nb\u{2066}", MessageFormat::Human),
            "a\\u{1b}[2J\nb\\u{2066}"
        );
        assert_eq!(failure("\u{9b}", MessageFormat::Human), "\\u{9b}");
        assert_eq!(shown("plain, café → ok", false), "plain, café → ok");
        // JSON escapes them itself.
        assert!(json(&crafted).contains("\\u001b[2J"), "{}", json(&crafted));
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
        assert_eq!(human(&plain), plain.to_string());
    }

    #[test]
    fn colour_marks_the_severity_and_code_and_the_help() {
        assert_eq!(
            coloured(&broken(), true),
            "docs/a.md:3:1: \x1b[1;31merror[L0301]\x1b[0m: broken local link to gone.md\n  \
             \x1b[2mhelp:\x1b[0m add gone.md"
        );
        let mut warning = Problem::new(Code::ExcludeUnused, "x");
        warning.help = None;
        assert_eq!(
            coloured(&warning, true),
            "\x1b[1;33mwarning[L0404]\x1b[0m: x"
        );
        assert_eq!(coloured(&broken(), false), human(&broken()));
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
