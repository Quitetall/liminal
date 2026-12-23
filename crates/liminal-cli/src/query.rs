//! `lim query`: find headings, tasks and nodes with classes or attributes
//! across a directory, and write them as a table, as JSON or as paths.

use std::collections::BTreeSet;
use std::io::{IsTerminal as _, Write as _};
use std::process::ExitCode;
use std::time::Instant;

use liminal_cli::BuildOptions;
use liminal_cli::report::{shown, slashed};
use liminal_dialect::line_index::{Encoding, LineIndex};
use liminal_dialect::{Code, Problem};
use liminal_workspace::{Match, Query, QueryError};
use serde_json::{Value, json};

use crate::print::{self, counted, note, say, seconds};

/// What `lim query` writes.
#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum QueryFormat {
    // Plain comments: clap would show doc comments as help.
    // A row for each element: where, kind, text, classes, attributes.
    Table,
    // A JSON array with an object for each element.
    Json,
    // The path of each file with an element, once.
    Paths,
}

/// The exit status for a query that does not parse.
const MALFORMED: u8 = 2;

/// The width of a table when the terminal's is not known.
const WIDTH: usize = 100;

/// Run `lim query TEXT` over the directory `options` describe, writing in
/// `format` (a table on a terminal, else paths).
pub(crate) fn query(
    text: &str,
    options: &BuildOptions,
    format: Option<QueryFormat>,
    started: Instant,
) -> ExitCode {
    let query = match Query::parse(text) {
        Ok(query) => query,
        Err(error) => {
            malformed(text, &error);
            return ExitCode::from(MALFORMED);
        }
    };
    let (loaded, drafts) = match liminal_cli::read_site(options) {
        Ok(read) => read,
        Err(error) => {
            print::error(&error);
            return ExitCode::from(1);
        }
    };
    options.config.problems.iter().for_each(print::problem);
    let workspace = &loaded.workspace;
    let found = query.run_where(workspace, |file| !drafts.contains(&file.name));
    let terminal = std::io::stdout().is_terminal();
    let format = format.unwrap_or(if terminal {
        QueryFormat::Table
    } else {
        QueryFormat::Paths
    });
    let root = &options.root;
    let path = |found: &Match<'_>| {
        slashed(liminal_cli::config::under(root, &found.file.name).as_str()).into_owned()
    };
    let written = print::result(|out| match format {
        QueryFormat::Paths => {
            let mut seen = BTreeSet::new();
            for found in &found {
                if seen.insert(found.file.name.as_str()) {
                    writeln!(out, "{}", shown(&path(found), false))?;
                }
            }
            Ok(())
        }
        QueryFormat::Json => {
            let items: Vec<Value> = found
                .iter()
                .map(|found| item_json(&path(found), found))
                .collect();
            serde_json::to_writer_pretty(&mut *out, &items)?;
            writeln!(out)
        }
        QueryFormat::Table => {
            let rows: Vec<[String; 5]> =
                found.iter().map(|found| row(&path(found), found)).collect();
            let width = if terminal { terminal_width() } else { None };
            let colour = print::stdout_colour();
            for line in table(&rows, width.unwrap_or(WIDTH), colour) {
                writeln!(out, "{line}")?;
            }
            Ok(())
        }
    });
    if written != ExitCode::SUCCESS {
        return written;
    }
    let files: BTreeSet<&str> = found.iter().map(|found| found.file.name.as_str()).collect();
    let elapsed = seconds(started.elapsed());
    if found.is_empty() {
        let read = workspace
            .files()
            .filter(|file| !drafts.contains(&file.name))
            .count();
        note(format_args!(
            "no matches in {}, in {elapsed}",
            counted(read, "file")
        ));
        ExitCode::from(1)
    } else {
        let matches = if found.len() == 1 {
            "1 match".to_owned()
        } else {
            format!("{} matches", found.len())
        };
        note(format_args!(
            "{matches} in {}, in {elapsed}",
            counted(files.len(), "file")
        ));
        ExitCode::SUCCESS
    }
}

/// Say why the query `text` does not parse: as a problem at `<query>`,
/// and for people, the query with the part that is wrong marked.
fn malformed(text: &str, error: &QueryError) {
    let lines = LineIndex::new(text);
    let range = error.at.start.min(text.len())..error.at.end.min(text.len());
    print::problem(
        &Problem::new(Code::MalformedQuery, error.message.clone())
            .in_file("<query>")
            .at(range.clone(), &lines)
            .with_help(error.hint.clone()),
    );
    if print::human() && !text.contains(['\n', '\r']) {
        let before = text[..range.start].chars().count();
        let under = text[range].chars().count().max(1);
        say(format_args!("  {}", shown(text, false)));
        say(format_args!(
            "  {}{}",
            " ".repeat(before),
            "^".repeat(under)
        ));
    }
}

/// One element as JSON: its file (`path`, as given), where it starts,
/// counted from 1, and its range, counted from 0, as problems give them;
/// and what it is.
fn item_json(path: &str, found: &Match<'_>) -> Value {
    let element = found.element;
    let lines = &found.file.lines;
    let at = |byte: usize| {
        let at = lines.line_col(byte, Encoding::Utf32);
        json!({ "byte": byte, "line": at.line, "column": at.column })
    };
    let (line, column) = lines
        .line_col(element.range.start, Encoding::Utf32)
        .one_based();
    let attributes: serde_json::Map<String, Value> = element
        .attributes
        .iter()
        .map(|(key, value)| (key.clone(), Value::String(value.clone())))
        .collect();
    json!({
        "file": path,
        "line": line,
        "column": column,
        "range": { "start": at(element.range.start), "end": at(element.range.end) },
        "kind": element.kind.name(),
        "id": element.id,
        "text": element.text,
        "classes": element.classes,
        "attributes": attributes,
    })
}

/// The cells of a table row for an element of the file `path`: where
/// (`path:line`), kind, text, classes and attributes, safe to write to a
/// terminal.
fn row(path: &str, found: &Match<'_>) -> [String; 5] {
    let element = found.element;
    let (line, _) = found
        .file
        .lines
        .line_col(element.range.start, Encoding::Utf32)
        .one_based();
    let classes: Vec<String> = element
        .classes
        .iter()
        .map(|class| format!(".{class}"))
        .collect();
    let attributes: Vec<String> = element
        .attributes
        .iter()
        .map(|(key, value)| {
            if value.contains(char::is_whitespace) || value.is_empty() {
                format!("{key}={value:?}")
            } else {
                format!("{key}={value}")
            }
        })
        .collect();
    [
        format!("{path}:{line}"),
        element.kind.name().to_owned(),
        element.text.clone(),
        classes.join(" "),
        attributes.join(" "),
    ]
    .map(|cell| shown(&cell, false).into_owned())
}

/// The headings of a table's columns.
const HEADINGS: [&str; 5] = ["WHERE", "KIND", "TEXT", "CLASSES", "ATTRIBUTES"];

/// The space between columns.
const GAP: &str = "  ";

/// `rows` as lines of a table at most `width` characters wide, under a
/// line of headings: each column as wide as its widest cell, but for the
/// text, which takes what is left, and long places, classes and
/// attributes, which are cut with `…`. A column empty in every row is left
/// out. With `colour`, the headings are bold and the places dim.
fn table(rows: &[[String; 5]], width: usize, colour: bool) -> Vec<String> {
    let chars = |text: &str| text.chars().count();
    let shown_columns: Vec<usize> = (0..5)
        .filter(|&column| column == 2 || rows.iter().any(|row| !row[column].is_empty()))
        .collect();
    let natural: Vec<usize> = shown_columns
        .iter()
        .map(|&column| {
            rows.iter()
                .map(|row| chars(&row[column]))
                .chain([chars(HEADINGS[column])])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let room = width.saturating_sub(GAP.len() * (shown_columns.len() - 1));
    let mut widths = natural.clone();
    if natural.iter().sum::<usize>() > room {
        // Cap the place, classes and attributes at a share of the room,
        // then give the text what is left; what the text does not need
        // goes back to the others, in order.
        let share = |column: usize| match column {
            0 => room * 35 / 100,
            3 => room * 15 / 100,
            4 => room * 25 / 100,
            _ => usize::MAX,
        };
        for (at, &column) in shown_columns.iter().enumerate() {
            if column != 2 {
                widths[at] = natural[at].min(share(column).max(chars(HEADINGS[column])));
            }
        }
        let text = shown_columns
            .iter()
            .position(|&column| column == 2)
            .unwrap_or(0);
        let others: usize = widths
            .iter()
            .enumerate()
            .filter(|(at, _)| *at != text)
            .map(|(_, width)| width)
            .sum();
        widths[text] = room.saturating_sub(others).max(chars(HEADINGS[2]));
        let mut left = room.saturating_sub(widths.iter().sum());
        for at in 0..widths.len() {
            let more = natural[at].saturating_sub(widths[at]).min(left);
            widths[at] += more;
            left -= more;
        }
    }
    let line = |cells: &[&str], header: bool| {
        let mut line = String::new();
        let last = shown_columns.len() - 1;
        for (at, &column) in shown_columns.iter().enumerate() {
            let cell = cut(cells[column], widths[at]);
            let padding = if at == last {
                0
            } else {
                widths[at].saturating_sub(chars(&cell))
            };
            let styled = match (colour, header, column) {
                (true, true, _) => format!("\x1b[1m{cell}\x1b[0m"),
                (true, false, 0) => format!("\x1b[2m{cell}\x1b[0m"),
                _ => cell,
            };
            line.push_str(&styled);
            if at != last {
                line.push_str(&" ".repeat(padding));
                line.push_str(GAP);
            }
        }
        line.trim_end().to_owned()
    };
    let mut lines = vec![line(&HEADINGS, true)];
    for row in rows {
        let cells: Vec<&str> = row.iter().map(String::as_str).collect();
        lines.push(line(&cells, false));
    }
    lines
}

/// `text` cut to at most `width` characters, the last a `…` if it was cut.
fn cut(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(width.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// How many columns the terminal has: `COLUMNS`, or else, on Unix, what
/// `/bin/stty size` says of the terminal (named in full, so no program on
/// the search path stands in for it).
fn terminal_width() -> Option<usize> {
    let given = std::env::var("COLUMNS")
        .ok()
        .and_then(|columns| columns.trim().parse::<usize>().ok())
        .filter(|&columns| columns >= 20);
    if given.is_some() {
        return given;
    }
    #[cfg(unix)]
    {
        let tty = std::fs::File::open("/dev/tty").ok()?;
        let output = std::process::Command::new("/bin/stty")
            .arg("size")
            .stdin(tty)
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        let text = String::from_utf8(output.stdout).ok()?;
        text.split_whitespace()
            .nth(1)?
            .parse::<usize>()
            .ok()
            .filter(|&columns| columns >= 20)
    }
    #[cfg(not(unix))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(cells: &[[&str; 5]]) -> Vec<[String; 5]> {
        cells.iter().map(|row| row.map(str::to_owned)).collect()
    }

    #[test]
    fn a_table_fits_its_width() {
        let rows = rows(&[
            [
                "notes/a.md:3",
                "heading",
                "Fix login",
                ".task",
                "status=open",
            ],
            [
                "b.md:10",
                "task",
                "Write the tests for everything that matters",
                "",
                "done=false",
            ],
        ]);
        assert_eq!(
            table(&rows, 100, false),
            [
                "WHERE         KIND     TEXT                                         CLASSES  ATTRIBUTES",
                "notes/a.md:3  heading  Fix login                                    .task    status=open",
                "b.md:10       task     Write the tests for everything that matters           done=false",
            ]
        );
        let narrow = table(&rows, 60, false);
        assert!(
            narrow.iter().all(|line| line.chars().count() <= 60),
            "{narrow:#?}"
        );
        assert_eq!(
            narrow[2],
            "b.md:10       task     Write the test…           done=false"
        );
        let bare = table(&rows[1..], 100, true);
        assert_eq!(
            bare[1],
            "\x1b[2mb.md:10\x1b[0m  task  Write the tests for everything that matters  done=false"
        );
    }
}
