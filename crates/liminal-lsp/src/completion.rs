//! Completion of link paths, `#fragments` and footnote labels, and in
//! gfmx of citation keys and, in an attribute block (`{.class
//! key=value}`), of classes, attribute names and their values.

use liminal_workspace::config::{AttributeType, Config};
use liminal_workspace::{AnchorKind, Encoding, Target, Workspace};
use lsp_types::{
    CompletionItem, CompletionItemKind, CompletionList, CompletionTextEdit, Documentation, TextEdit,
};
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
    /// A citation key after `@`, from byte `start` of the line: the `{`
    /// of a key written in braces (`braced`) and all.
    Cite { start: usize, braced: bool },
    /// A class after `.` in an attribute block, from byte `start` of the
    /// line.
    Class { start: usize },
    /// An attribute's name in an attribute block, from byte `start` of the
    /// line, with the classes `classes` written before it in the block.
    Key { start: usize, classes: Vec<String> },
    /// The value of attribute `key`, from byte `start` of the line, with
    /// the classes `classes` written before it in the block.
    Value {
        key: String,
        start: usize,
        classes: Vec<String>,
    },
}

/// What is being written at the end of `before`, the line up to the
/// cursor, if it is inside an attribute block: `{` with no `}` after it.
fn attribute_context(before: &str) -> Option<Context> {
    let open = before.rfind('{')?;
    let block = &before[open + 1..];
    if block.contains(['}', '"', '\'']) {
        return None;
    }
    let token_start = block.rfind(char::is_whitespace).map_or(0, |at| {
        at + block[at..].chars().next().map_or(1, char::len_utf8)
    });
    let token = &block[token_start..];
    let at = open + 1 + token_start;
    let classes: Vec<String> = block[..token_start]
        .split_whitespace()
        .filter_map(|word| word.strip_prefix('.'))
        .filter(|class| !class.is_empty())
        .map(str::to_owned)
        .collect();
    if let Some(class) = token.strip_prefix('.') {
        return (!class.contains(['.', '#', '='])).then_some(Context::Class { start: at + 1 });
    }
    if let Some((key, _)) = token.split_once('=') {
        return Some(Context::Value {
            key: key.to_owned(),
            start: at + key.len() + 1,
            classes,
        });
    }
    (!token.starts_with('#')).then_some(Context::Key { start: at, classes })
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
/// A citation key being written at the end of `before`, the line up to
/// the cursor: after an `@` that starts a key, as the superset reads one,
/// in a bracket not yet closed (`[see @kn`, `[@a; -@{Kn`).
fn cite_context(before: &str) -> Option<Context> {
    let at = before.rfind('@')?;
    let open = before[..at].rfind('[')?;
    if before[open..].contains(']') {
        return None;
    }
    let part = before[open..at]
        .rfind(';')
        .map_or(open + 1, |semi| open + semi + 1);
    // As the reader has it: the `@` starts the part, ignoring white space,
    // or follows white space; or a `-` that does.
    let starts = |end: usize| {
        before.as_bytes()[part..end]
            .iter()
            .all(u8::is_ascii_whitespace)
            || before.as_bytes()[end - 1].is_ascii_whitespace()
    };
    let starts = starts(at) || (at > part && before.as_bytes()[at - 1] == b'-' && starts(at - 1));
    let written = &before[at + 1..];
    let braced = written.starts_with('{');
    let so_far = if braced {
        !written[1..].contains(|c: char| c == '}' || c.is_whitespace())
    } else {
        written.chars().all(liminal_prose::cite::in_key)
    };
    (starts && so_far).then_some(Context::Cite {
        start: at + 1,
        braced,
    })
}

fn context(before: &str, gfmx: bool) -> Option<Context> {
    if gfmx && let Some(context) = cite_context(before) {
        return Some(context);
    }
    if gfmx && let Some(context) = attribute_context(before) {
        return Some(context);
    }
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
    // A definition nothing refers to yet is completed too: completing
    // `[^` is how it gets its first reference.
    let labels: Vec<(String, Option<String>)> = file
        .footnotes
        .iter()
        .chain(&file.unused_footnotes)
        .map(|footnote| {
            let text = Some(footnote.text.clone()).filter(|text| !text.is_empty());
            (footnote.label.clone(), text)
        })
        .collect();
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

/// Every work the bibliographies give, by key, written in braces if
/// `braced` or if it must be.
fn works(workspace: &Workspace, range: lsp_types::Range, braced: bool) -> Vec<CompletionItem> {
    workspace
        .works()
        .enumerate()
        .map(|(index, work)| {
            let insert = if braced {
                format!("{{{}}}", work.key)
            } else {
                liminal_prose::cite::named(work.key)
            };
            let mut item = item(
                work.key.to_owned(),
                CompletionItemKind::REFERENCE,
                crate::navigation::work_byline(work),
                insert.clone(),
                range,
                format!("{index:08}"),
            );
            // What is filtered is what the edit replaces: the brace too.
            item.filter_text = Some(insert);
            item.documentation = work
                .record
                .attribute("title")
                .map(|title| Documentation::String(title.to_owned()));
            item
        })
        .collect()
}

/// The attributes `[classes]` in `Liminal.toml` declares for `class`
/// (`[classes.task] attributes = { due = "date" }`), by name.
fn declared<'c>(config: &'c Config, class: &str) -> Vec<(&'c str, &'c AttributeType)> {
    config.classes.get(class).map_or_else(Vec::new, |declared| {
        declared
            .attributes
            .iter()
            .map(|(name, kind)| (name.as_str(), kind))
            .collect()
    })
}

/// The classes known: those `[classes]` declares, and those the pages use.
fn classes(workspace: &Workspace, config: &Config, range: lsp_types::Range) -> Vec<CompletionItem> {
    let used = workspace.classes();
    let mut names: Vec<&str> = config.classes.keys().map(String::as_str).collect();
    names.extend(
        used.keys()
            .copied()
            .filter(|class| !config.classes.contains_key(*class)),
    );
    names.sort_unstable();
    names
        .into_iter()
        .map(|class| {
            let pages = used.get(class).copied().unwrap_or(0);
            let detail = match (config.classes.contains_key(class), pages) {
                (true, 0) => "declared in Liminal.toml".to_owned(),
                (true, _) => format!("declared in Liminal.toml, used in {pages} pages"),
                (false, _) => format!("used in {pages} pages"),
            };
            item(
                class.to_owned(),
                CompletionItemKind::CLASS,
                Some(detail),
                class.to_owned(),
                range,
                class.to_owned(),
            )
        })
        .collect()
}

/// The attributes the classes `written` declare, as `name=`.
fn keys(config: &Config, written: &[String], range: lsp_types::Range) -> Vec<CompletionItem> {
    let mut items: Vec<CompletionItem> = Vec::new();
    for class in written {
        for (name, kind) in declared(config, class) {
            if items.iter().any(|item| item.label == name) {
                continue;
            }
            let required = config
                .classes
                .get(class)
                .is_some_and(|declared| declared.required.iter().any(|key| key == name));
            let what = match kind {
                AttributeType::String => "text",
                AttributeType::Date => "a date, YYYY-MM-DD",
                AttributeType::Number => "a number",
                AttributeType::Bool => "true or false",
                AttributeType::OneOf(_) => "one of its values",
            };
            let detail = if required {
                format!("{what}, required by .{class}")
            } else {
                format!("{what}, of .{class}")
            };
            items.push(item(
                name.to_owned(),
                CompletionItemKind::PROPERTY,
                Some(detail),
                format!("{name}="),
                range,
                name.to_owned(),
            ));
        }
    }
    items
}

/// The values the classes `written` allow for the attribute `key`: those
/// of a list of values, or `true` and `false`.
fn values(
    config: &Config,
    written: &[String],
    key: &str,
    range: lsp_types::Range,
) -> Vec<CompletionItem> {
    let mut items: Vec<CompletionItem> = Vec::new();
    for class in written {
        for (name, kind) in declared(config, class) {
            let allowed: Vec<&str> = match kind {
                AttributeType::OneOf(allowed) => allowed.iter().map(String::as_str).collect(),
                AttributeType::Bool => vec!["true", "false"],
                _ => continue,
            };
            if name != key {
                continue;
            }
            for (index, value) in allowed.into_iter().enumerate() {
                if !items.iter().any(|item| item.label == value) {
                    items.push(item(
                        value.to_owned(),
                        CompletionItemKind::ENUM_MEMBER,
                        Some(format!("{key} of .{class}")),
                        value.to_owned(),
                        range,
                        format!("{index:08}"),
                    ));
                }
            }
        }
    }
    items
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
        let gfmx = file.dialect.starts_with("gfmx");
        let Some(context) = context(before, gfmx) else {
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
            Context::Cite { start, braced } => works(workspace, edit_range(start), braced),
            Context::Class { start } => {
                classes(workspace, folder.loaded.config(), edit_range(start))
            }
            Context::Key { start, classes } => {
                keys(folder.loaded.config(), &classes, edit_range(start))
            }
            Context::Value {
                key,
                start,
                classes,
            } => values(folder.loaded.config(), &classes, &key, edit_range(start)),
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

    fn context_md(before: &str) -> Option<Context> {
        context(before, false)
    }

    #[test]
    fn cite_contexts() {
        let cite = |start, braced| Some(Context::Cite { start, braced });
        assert_eq!(cite_context("[@"), cite(2, false));
        assert_eq!(cite_context("as [see @kn"), cite(9, false));
        assert_eq!(cite_context("[see @a.b"), cite(6, false));
        assert_eq!(cite_context("[@a; -@{Kn"), cite(7, true));
        assert_eq!(cite_context("[@a;@b"), cite(5, false));
        assert_eq!(cite_context("[ \t@b"), cite(4, false));
        for before in [
            "@kn", "[me@kn", "[x-@kn", "[@a] @b", "[@{a b", "[@{a}", "[@a, p", "[x]{k=@a",
        ] {
            assert_eq!(cite_context(before), None, "{before:?}");
        }
        // Only the superset reads citations, and before an attribute block.
        assert_eq!(context("[@kn", false), None);
        assert_eq!(context("[@{kn", true), cite(2, true));
    }

    #[test]
    fn attribute_contexts() {
        let at = |before: &str| context(before, true);
        assert_eq!(at("# A {."), Some(Context::Class { start: 6 }));
        assert_eq!(at("# A {#id .no"), Some(Context::Class { start: 10 }));
        assert_eq!(
            at("# A {.task st"),
            Some(Context::Key {
                start: 11,
                classes: vec!["task".to_owned()]
            })
        );
        assert_eq!(
            at("[x]{.task .b status=op"),
            Some(Context::Value {
                key: "status".to_owned(),
                start: 20,
                classes: vec!["task".to_owned(), "b".to_owned()]
            })
        );
        assert_eq!(at("# A {.a} [b](c"), Some(Context::Path { start: 13 }));
        assert_eq!(at("# A {k=\"v w"), None);
        assert_eq!(at("# A {#i"), None);
        // Not gfmx: no attribute blocks.
        assert_eq!(context("# A {.", false), None);
    }

    #[test]
    fn contexts() {
        assert_eq!(context_md("See [a](no"), Some(Context::Path { start: 8 }));
        assert_eq!(context_md("See [a](<my no"), None);
        assert_eq!(context_md("See [a](<my"), Some(Context::Path { start: 9 }));
        assert_eq!(
            context_md("See [a](b.md#re"),
            Some(Context::Anchor {
                path: "b.md".to_owned(),
                start: 13
            })
        );
        assert_eq!(
            context_md("See [a](#re"),
            Some(Context::Anchor {
                path: String::new(),
                start: 9
            })
        );
        assert_eq!(
            context_md("[label]: ../a"),
            Some(Context::Path { start: 9 })
        );
        assert_eq!(context_md("Text[^no"), Some(Context::Footnote { start: 6 }));
        assert_eq!(
            context_md("[[file:notes/a"),
            Some(Context::Path { start: 7 })
        );
        assert_eq!(context_md("<https://a"), Some(Context::Path { start: 1 }));
        assert_eq!(context_md("See [a](b.md) and more"), None);
        assert_eq!(context_md("Plain words"), None);
    }
}
