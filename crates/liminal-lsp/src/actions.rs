//! Quick fixes: create a link's missing file, change a broken link to the
//! closest existing path or anchor, add a footnote's missing definition.

use std::ops::Range;

use liminal_workspace::{AnchorKind, FileAnalysis, Link, LinkKind, LinkSyntax, Target};
use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, CreateFile, CreateFileOptions, Diagnostic,
    DocumentChangeOperation, DocumentChanges, NumberOrString, OneOf,
    OptionalVersionedTextDocumentIdentifier, ResourceOp, TextDocumentEdit, TextEdit, Uri,
    WorkspaceEdit,
};
use serde_json::Value;

use crate::fuzzy;
use crate::server::{Answer, Server, to_json};
use crate::{convert, state};

/// How many replacements are offered for a broken link.
const SUGGESTIONS: usize = 3;

/// The bytes of a link's destination that spell its path, and those that
/// spell its fragment (after the `#`), as written.
fn destination_parts(text: &str, link: &Link) -> Option<(Range<usize>, Option<Range<usize>>)> {
    let range = link.destination_range.clone()?;
    let written = text.get(range.clone())?;
    let path_end = written.find(['?', '#']).unwrap_or(written.len());
    let fragment = written
        .find('#')
        .map(|hash| range.start + hash + 1..range.end);
    Some((range.start..range.start + path_end, fragment))
}

/// A title for a new page from the link to it: its text, or else its
/// file name in words.
fn title_for(text: &str, link: &Link, path: &str) -> String {
    let written = text.get(link.range.clone()).unwrap_or_default();
    if matches!(link.syntax, LinkSyntax::Inline)
        && let Some(rest) = written.strip_prefix('[')
        && let Some(end) = rest.find("](")
        && !rest[..end].trim().is_empty()
    {
        return rest[..end].trim().to_owned();
    }
    let stem = path.rsplit('/').next().unwrap_or(path);
    let stem = stem.rsplit_once('.').map_or(stem, |(stem, _)| stem);
    let words = stem.replace(['-', '_'], " ");
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Untitled".to_owned(),
    }
}

/// What a broken link's missing target is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Missing {
    /// A file that could be made: a clean name under the root.
    File(String),
    /// A destination whose path is no name at all, such as an escape that
    /// is not UTF-8: the workspace gives it as written, not as a name.
    Unreadable,
    /// Anything else, such as `/` with no index.
    Other,
}

/// What `link`, whose target is [`Target::Missing`] at `path`, misses.
fn missing(link: &Link, path: &str) -> Missing {
    let destination = &link.destination;
    let end = destination.find(['?', '#']).unwrap_or(destination.len());
    if liminal_workspace::percent_decode(&destination[..end]).is_none() {
        return Missing::Unreadable;
    }
    if state::is_clean_name(path) {
        Missing::File(path.to_owned())
    } else {
        Missing::Other
    }
}

/// The first text of a new page `path` titled `title`, by its extension.
fn new_page(path: &str, title: &str) -> Option<String> {
    let extension = path.rsplit_once('.')?.1.to_ascii_lowercase();
    match extension.as_str() {
        "md" | "markdown" => Some(format!("# {title}\n")),
        "org" => Some(format!("#+title: {title}\n")),
        _ => None,
    }
}

/// The ids of `file` a `#fragment` can name, other than footnotes'.
fn anchor_ids(file: &FileAnalysis) -> impl Iterator<Item = &str> {
    file.anchors
        .iter()
        .filter(|anchor| {
            !matches!(
                anchor.kind,
                AnchorKind::Footnote | AnchorKind::FootnoteReference
            )
        })
        .map(|anchor| anchor.id.as_str())
}

/// Footnote references written as `[^label]` on the lines `range` of
/// `file` touches that no definition answers, with their bytes: GFM reads
/// such a reference as text.
fn undefined_footnotes(file: &FileAnalysis, range: &Range<usize>) -> Vec<(String, Range<usize>)> {
    let text = &*file.text;
    let start = text[..range.start.min(text.len())]
        .rfind('\n')
        .map_or(0, |newline| newline + 1);
    let end = text[range.end.min(text.len())..]
        .find('\n')
        .map_or(text.len(), |newline| range.end + newline);
    let key = |label: &str| label.trim().to_lowercase();
    let mut found = Vec::new();
    let mut at = start;
    while let Some(open) = text[at..end].find("[^") {
        let open = at + open;
        let Some(close) = text[open + 2..end].find(']') else {
            break;
        };
        let close = open + 2 + close;
        at = close + 1;
        let label = &text[open + 2..close];
        if label.is_empty()
            || label.contains(['[', ' ', '\t'])
            || text[close + 1..].starts_with(':')
        {
            continue;
        }
        let in_code = file.code_blocks.iter().any(|block| block.contains(&open));
        let defined = file
            .footnotes
            .iter()
            .any(|footnote| key(&footnote.label) == key(label));
        let known = file
            .footnote_references
            .iter()
            .any(|reference| reference.range.contains(&open));
        if !in_code && !defined && !known {
            found.push((label.to_owned(), open..close + 1));
        }
    }
    found
}

impl Server {
    pub(crate) fn code_actions(&self, params: &lsp_types::CodeActionParams) -> Answer {
        if let Some(only) = &params.context.only
            && !only
                .iter()
                .any(|kind| kind.as_str().starts_with("quickfix"))
        {
            return to_json(Vec::<CodeActionOrCommand>::new());
        }
        let uri = &params.text_document.uri;
        let Some((index, name)) = self.locate(uri) else {
            return Ok(Value::Null);
        };
        let Some(folder) = self.folder(index) else {
            return Ok(Value::Null);
        };
        let workspace = &folder.loaded.workspace;
        let Some(file) = workspace.file(&name) else {
            return Ok(Value::Null);
        };
        let encoding = self.caps.encoding;
        let range = convert::byte_range(&file.lines, params.range, encoding);
        let mut actions = Vec::new();
        for (link_index, link) in file.links.iter().enumerate() {
            if link.range.start > range.end || range.start > link.range.end {
                continue;
            }
            let related: Vec<Diagnostic> = params
                .context
                .diagnostics
                .iter()
                .filter(|diagnostic| {
                    let bytes = convert::byte_range(&file.lines, diagnostic.range, encoding);
                    bytes.start <= link.range.end && link.range.start <= bytes.end
                })
                .filter(|diagnostic| {
                    matches!(&diagnostic.code, Some(NumberOrString::String(code)) if code == "L0301" || code == "L0302")
                })
                .cloned()
                .collect();
            match workspace.target(&name, link_index) {
                Some(Target::Missing {
                    path,
                    directory: false,
                }) if link.kind == LinkKind::Local => {
                    self.missing_file_actions(
                        index,
                        &name,
                        file,
                        link,
                        path,
                        &related,
                        &mut actions,
                    );
                }
                Some(Target::File { name: target, .. }) => {
                    if let (Some(fragment), Some(target_file)) =
                        (&link.fragment, workspace.file(target))
                        && !target_file.has_fragment(fragment)
                    {
                        self.fragment_actions(
                            uri,
                            file,
                            link,
                            fragment,
                            target_file,
                            &related,
                            &mut actions,
                        );
                    }
                }
                Some(Target::SamePage) => {
                    if let Some(fragment) = &link.fragment
                        && !fragment.is_empty()
                        && !file.has_fragment(fragment)
                    {
                        self.fragment_actions(
                            uri,
                            file,
                            link,
                            fragment,
                            file,
                            &related,
                            &mut actions,
                        );
                    }
                }
                _ => {}
            }
        }
        if file.dialect.starts_with("gfm") {
            self.footnote_actions(uri, file, &range, &mut actions);
        }
        to_json(actions)
    }

    #[allow(clippy::too_many_arguments)]
    fn missing_file_actions(
        &self,
        index: usize,
        name: &str,
        file: &FileAnalysis,
        link: &Link,
        path: &str,
        related: &[Diagnostic],
        actions: &mut Vec<CodeActionOrCommand>,
    ) {
        let Some(folder) = self.folder(index) else {
            return;
        };
        let encoding = self.caps.encoding;
        // Only a clean name that stays under the root, and is not there
        // yet (outside the workspace, say in a skipped directory).
        let creatable = match missing(link, path) {
            Missing::File(path) => Some(path).filter(|path| {
                folder.inside(path) && std::fs::symlink_metadata(folder.path_of(path)).is_err()
            }),
            Missing::Unreadable | Missing::Other => None,
        };
        if self.caps.create_files
            && let Some(path) = creatable
            && let Some(new_uri) = folder.uri_of(&path)
        {
            let mut operations = vec![DocumentChangeOperation::Op(ResourceOp::Create(
                CreateFile {
                    uri: new_uri.clone(),
                    // Fails, edit and all, if the file appears meanwhile.
                    options: Some(CreateFileOptions {
                        overwrite: Some(false),
                        ignore_if_exists: Some(false),
                    }),
                    annotation_id: None,
                },
            ))];
            if let Some(text) = new_page(&path, &title_for(&file.text, link, &path)) {
                operations.push(DocumentChangeOperation::Edit(TextDocumentEdit {
                    text_document: OptionalVersionedTextDocumentIdentifier {
                        uri: new_uri,
                        version: None,
                    },
                    edits: vec![OneOf::Left(TextEdit {
                        range: convert::start(),
                        new_text: text,
                    })],
                }));
            }
            actions.push(action(
                format!("Create {path}"),
                related,
                false,
                WorkspaceEdit {
                    document_changes: Some(DocumentChanges::Operations(operations)),
                    ..WorkspaceEdit::default()
                },
            ));
        }
        let Some((path_range, _)) = destination_parts(&file.text, link) else {
            return;
        };
        let written = &file.text[path_range.clone()];
        let candidates = folder.loaded.workspace.path_completions(name);
        let closest = fuzzy::closest(
            written,
            candidates.iter().map(|c| c.path.as_str()),
            SUGGESTIONS,
        );
        for (rank, candidate) in closest.into_iter().enumerate() {
            let edit = TextEdit {
                range: convert::range(&file.lines, &path_range, encoding),
                new_text: candidate.to_owned(),
            };
            let Some(uri) = self.uri(index, name) else {
                return;
            };
            actions.push(action(
                format!("Change the link to {candidate}"),
                related,
                rank == 0,
                self.single_edit(uri, index, name, edit),
            ));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fragment_actions(
        &self,
        uri: &Uri,
        file: &FileAnalysis,
        link: &Link,
        fragment: &str,
        target: &FileAnalysis,
        related: &[Diagnostic],
        actions: &mut Vec<CodeActionOrCommand>,
    ) {
        let Some((_, Some(fragment_range))) = destination_parts(&file.text, link) else {
            return;
        };
        let Some((index, name)) = self.locate(uri) else {
            return;
        };
        let closest = fuzzy::closest(fragment, anchor_ids(target), SUGGESTIONS);
        for (rank, id) in closest.into_iter().enumerate() {
            let edit = TextEdit {
                range: convert::range(&file.lines, &fragment_range, self.caps.encoding),
                new_text: id.to_owned(),
            };
            actions.push(action(
                format!("Change #{fragment} to #{id}"),
                related,
                rank == 0,
                self.single_edit(uri.clone(), index, &name, edit),
            ));
        }
    }

    fn footnote_actions(
        &self,
        uri: &Uri,
        file: &FileAnalysis,
        range: &Range<usize>,
        actions: &mut Vec<CodeActionOrCommand>,
    ) {
        let Some((index, name)) = self.locate(uri) else {
            return;
        };
        let text = &*file.text;
        let separator = if text.is_empty() || text.ends_with("\n\n") {
            ""
        } else if text.ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        };
        let mut offered = std::collections::BTreeSet::new();
        for (label, _) in undefined_footnotes(file, range) {
            if !offered.insert(label.to_lowercase()) {
                continue;
            }
            let end = convert::range(&file.lines, &(text.len()..text.len()), self.caps.encoding);
            let edit = TextEdit {
                range: end,
                new_text: format!("{separator}[^{label}]: \n"),
            };
            actions.push(action(
                format!("Add a definition for [^{label}]"),
                &[],
                false,
                self.single_edit(uri.clone(), index, &name, edit),
            ));
        }
    }

    /// A workspace edit of one edit to file `name`.
    fn single_edit(&self, uri: Uri, index: usize, name: &str, edit: TextEdit) -> WorkspaceEdit {
        if self.caps.document_changes {
            let version = self
                .documents
                .get(&(index, name.to_owned()))
                .map(|document| document.version);
            WorkspaceEdit {
                document_changes: Some(DocumentChanges::Edits(vec![TextDocumentEdit {
                    text_document: OptionalVersionedTextDocumentIdentifier { uri, version },
                    edits: vec![OneOf::Left(edit)],
                }])),
                ..WorkspaceEdit::default()
            }
        } else {
            WorkspaceEdit {
                changes: Some([(uri, vec![edit])].into_iter().collect()),
                ..WorkspaceEdit::default()
            }
        }
    }
}

fn action(
    title: String,
    related: &[Diagnostic],
    preferred: bool,
    edit: WorkspaceEdit,
) -> CodeActionOrCommand {
    CodeActionOrCommand::CodeAction(CodeAction {
        title,
        kind: Some(CodeActionKind::QUICKFIX),
        diagnostics: (!related.is_empty()).then(|| related.to_vec()),
        edit: Some(edit),
        command: None,
        is_preferred: preferred.then_some(true),
        disabled: None,
        data: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(destination: &str) -> Link {
        Link {
            range: 0..1,
            destination: destination.to_owned(),
            destination_range: None,
            syntax: LinkSyntax::Inline,
            image: false,
            kind: LinkKind::Local,
            path: None,
            query: None,
            fragment: None,
        }
    }

    #[test]
    fn only_clean_names_can_be_made() {
        assert_eq!(
            missing(&link("new.md"), "new.md"),
            Missing::File("new.md".to_owned())
        );
        assert_eq!(
            missing(&link("../docs/n.md#x"), "notes/n.md"),
            Missing::File("notes/n.md".to_owned())
        );
        assert_eq!(missing(&link("%ff.md"), "%ff.md"), Missing::Unreadable);
        assert_eq!(missing(&link("/"), "/"), Missing::Other);
        assert_eq!(missing(&link("a"), "../a"), Missing::Other);
        assert_eq!(missing(&link("a"), "a/./b"), Missing::Other);
        assert_eq!(missing(&link("a"), "a\\b.md"), Missing::Other);
    }
}
