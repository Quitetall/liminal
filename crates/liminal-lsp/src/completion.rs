//! Completion of link paths, `#fragments` and footnote labels.

use liminal_workspace::{AnchorKind, Encoding, Target, Workspace};
use lsp_types::{CompletionItem, CompletionItemKind, CompletionList, CompletionTextEdit, TextEdit};
use serde_json::Value;

use crate::convert;
use crate::server::{Answer, Server, to_json};

/// What is being written where completion is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Context {
    /// A link's path, from byte `start` of the line.
    Path { start: usize },
    /// A link's `#fragment`, from byte `start` of the line, after the path
    /// `path` (empty for the same page).
    Anchor { path: String, start: usize },
    /// A footnote label after `[^`, from byte `start` of the line.
    Footnote { start: usize },
}

/// Whether `text` could be the start of a link destination as written so
/// far: no whitespace, and none of the characters that would end it.
fn destination_so_far(text: &str, ends: &[char]) -> bool {
    !text.chars().any(|c| c.is_whitespace() || ends.contains(&c))
}

/// Where a reference definition's destination starts on `line`: after
/// `[label]: `, indented at most three spaces.
fn definition_destination(line: &str) -> Option<usize> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 || !line[indent..].starts_with('[') || line[indent..].starts_with("[^") {
        return None;
    }
    let close = line[indent..].find("]:")? + indent;
    let label = &line[indent + 1..close];
    if label.trim().is_empty() || label.contains(['[', ']']) {
        return None;
    }
    let after = close + 2;
    let spaces = line[after..].len() - line[after..].trim_start_matches([' ', '\t']).len();
    (spaces > 0).then_some(after + spaces)
}

/// What is being written at the end of `before`, the line up to the
/// cursor.
fn context(before: &str) -> Option<Context> {
    if let Some(at) = before.rfind("[^") {
        let label = &before[at + 2..];
        if destination_so_far(label, &['[', ']']) {
            return Some(Context::Footnote { start: at + 2 });
        }
    }
    let mut starts: Vec<usize> = Vec::new();
    if let Some(at) = before.rfind("](") {
        let mut start = at + 2;
        if before[start..].starts_with('<') {
            start += 1;
        }
        if destination_so_far(&before[start..], &[')', '>', '(']) {
            starts.push(start);
        }
    }
    if let Some(start) = definition_destination(before)
        && start <= before.len()
    {
        let start = if before[start..].starts_with('<') {
            start + 1
        } else {
            start
        };
        if destination_so_far(&before[start..], &['>']) {
            starts.push(start);
        }
    }
    if let Some(at) = before.rfind('<')
        && destination_so_far(&before[at + 1..], &['>', '<'])
    {
        starts.push(at + 1);
    }
    if let Some(at) = before.rfind("[[") {
        let mut start = at + 2;
        if before[start..].starts_with("file:") {
            start += "file:".len();
        }
        if destination_so_far(&before[start..], &['[', ']']) {
            starts.push(start);
        }
    }
    let start = starts.into_iter().max()?;
    let written = &before[start..];
    Some(match written.find('#') {
        Some(hash) => Context::Anchor {
            path: written[..hash].to_owned(),
            start: start + hash + 1,
        },
        None => Context::Path { start },
    })
}

/// A completion item that replaces `range` with `insert`.
fn item(
    label: String,
    kind: CompletionItemKind,
    detail: Option<String>,
    insert: String,
    range: lsp_types::Range,
    sort: String,
) -> CompletionItem {
    CompletionItem {
        filter_text: Some(label.clone()),
        label,
        kind: Some(kind),
        detail,
        sort_text: Some(sort),
        text_edit: Some(CompletionTextEdit::Edit(TextEdit {
            range,
            new_text: insert,
        })),
        ..CompletionItem::default()
    }
}

/// Every page and asset, by the path a link in `from` writes to it: pages
/// first.
fn paths(workspace: &Workspace, from: &str, range: lsp_types::Range) -> Vec<CompletionItem> {
    workspace
        .path_completions(from)
        .into_iter()
        .map(|path| {
            let sort = format!("{}{}", u8::from(!path.page), path.path);
            let kind = if path.page {
                CompletionItemKind::FILE
            } else {
                CompletionItemKind::VALUE
            };
            let detail = path.title.clone().or_else(|| Some(path.name.clone()));
            item(path.path.clone(), kind, detail, path.path, range, sort)
        })
        .collect()
}

/// The ids of file `target` a `#fragment` can name, each with its
/// heading's text.
fn anchors(workspace: &Workspace, target: &str, range: lsp_types::Range) -> Vec<CompletionItem> {
    let file = workspace.file(target);
    workspace
        .anchors(target)
        .iter()
        .enumerate()
        .filter(|(_, anchor)| {
            !matches!(
                anchor.kind,
                AnchorKind::Footnote | AnchorKind::FootnoteReference
            )
        })
        .map(|(index, anchor)| {
            let detail = anchor
                .heading
                .and_then(|heading| file?.headings.get(heading))
                .map(|heading| heading.text.clone());
            item(
                anchor.id.clone(),
                CompletionItemKind::REFERENCE,
                detail,
                anchor.id.clone(),
                range,
                format!("{index:08}"),
            )
        })
        .collect()
}

/// The footnote definitions written in `text` (`[^label]: text` at the
/// start of a line, indented at most three spaces), as label and text.
/// GFM drops a definition nothing refers to, so the workspace does not know
/// it; completing `[^` is how it gets its first reference.
fn written_footnotes(text: &str) -> Vec<(&str, &str)> {
    text.lines()
        .filter_map(|line| {
            let trimmed = line.trim_start_matches(' ');
            if line.len() - trimmed.len() > 3 {
                return None;
            }
            let rest = trimmed.strip_prefix("[^")?;
            let (label, after) = rest.split_once("]:")?;
            let ok = !label.is_empty()
                && !label.contains(['[', ']'])
                && !label.contains(char::is_whitespace);
            ok.then(|| (label, after.trim()))
        })
        .collect()
}

/// The footnote labels of file `name`, each with its text; `closed` when a
/// `]` follows already.
fn footnotes(
    workspace: &Workspace,
    name: &str,
    range: lsp_types::Range,
    closed: bool,
) -> Vec<CompletionItem> {
    let Some(file) = workspace.file(name) else {
        return Vec::new();
    };
    let mut labels: Vec<(String, Option<String>)> = file
        .footnotes
        .iter()
        .map(|footnote| (footnote.label.clone(), Some(footnote.text.clone())))
        .collect();
    if file.dialect.starts_with("gfm") {
        for (label, text) in written_footnotes(&file.text) {
            if !labels.iter().any(|(known, _)| known == label) {
                labels.push((
                    label.to_owned(),
                    Some(text.to_owned()).filter(|t| !t.is_empty()),
                ));
            }
        }
    }
    labels
        .into_iter()
        .enumerate()
        .map(|(index, (label, detail))| {
            let insert = if closed {
                label.clone()
            } else {
                format!("{label}]")
            };
            item(
                label,
                CompletionItemKind::TEXT,
                detail,
                insert,
                range,
                format!("{index:08}"),
            )
        })
        .collect()
}

impl Server {
    pub(crate) fn completion(&self, params: &lsp_types::CompletionParams) -> Answer {
        let at = &params.text_document_position;
        let Some(spot) = self.spot(&at.text_document.uri, at.position) else {
            return Ok(Value::Null);
        };
        let Some(folder) = self.folder(spot.folder) else {
            return Ok(Value::Null);
        };
        let workspace = &folder.loaded.workspace;
        let Some(file) = workspace.file(&spot.name) else {
            return Ok(Value::Null);
        };
        let line = file.lines.line_col(spot.offset, Encoding::Utf8).line;
        let Some(line_range) = file.lines.line(line) else {
            return Ok(Value::Null);
        };
        let Some(before) = file.text.get(line_range.start..spot.offset) else {
            return Ok(Value::Null);
        };
        let Some(context) = context(before) else {
            return Ok(Value::Null);
        };
        let edit_range = |start: usize| {
            convert::range(
                &file.lines,
                &(line_range.start + start..spot.offset),
                self.caps.encoding,
            )
        };
        let items = match context {
            Context::Path { start } => paths(workspace, &spot.name, edit_range(start)),
            Context::Anchor { path, start } => {
                let target = if path.is_empty() {
                    Some(spot.name.clone())
                } else {
                    match workspace.resolve(&spot.name, &path) {
                        Target::File { name, .. } => Some(name),
                        Target::SamePage => Some(spot.name.clone()),
                        _ => None,
                    }
                };
                let Some(target) = target else {
                    return Ok(Value::Null);
                };
                anchors(workspace, &target, edit_range(start))
            }
            Context::Footnote { start } => {
                let closed = file.text[spot.offset..].starts_with(']');
                footnotes(workspace, &spot.name, edit_range(start), closed)
            }
        };
        to_json(CompletionList {
            is_incomplete: false,
            items,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footnote_definitions_are_found_in_the_text() {
        let text = "Text[^a].\n\n[^a]: Used.\n   [^b]: Not yet used.\n    [^c]: Code.\n[^d e]: No.\n[^]: No.";
        assert_eq!(
            written_footnotes(text),
            [("a", "Used."), ("b", "Not yet used.")]
        );
    }

    #[test]
    fn contexts() {
        assert_eq!(context("See [a](no"), Some(Context::Path { start: 8 }));
        assert_eq!(context("See [a](<my no"), None);
        assert_eq!(context("See [a](<my"), Some(Context::Path { start: 9 }));
        assert_eq!(
            context("See [a](b.md#re"),
            Some(Context::Anchor {
                path: "b.md".to_owned(),
                start: 13
            })
        );
        assert_eq!(
            context("See [a](#re"),
            Some(Context::Anchor {
                path: String::new(),
                start: 9
            })
        );
        assert_eq!(context("[label]: ../a"), Some(Context::Path { start: 9 }));
        assert_eq!(context("Text[^no"), Some(Context::Footnote { start: 6 }));
        assert_eq!(context("[[file:notes/a"), Some(Context::Path { start: 7 }));
        assert_eq!(context("<https://a"), Some(Context::Path { start: 1 }));
        assert_eq!(context("See [a](b.md) and more"), None);
        assert_eq!(context("Plain words"), None);
    }
}
