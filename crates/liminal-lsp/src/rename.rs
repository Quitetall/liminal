//! Rename: a heading and the `#fragments` that name it, an id written as
//! `{#id}`, or a file through a link to it; and the links to files the
//! editor renames.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::str::FromStr;

use liminal_workspace::{
    AnchorKind, Edits, Encoding, Item, LinkKind, LinkSyntax, Reference, Target,
};
use lsp_server::ErrorCode;
use lsp_types::{
    DocumentChangeOperation, DocumentChanges, OneOf, OptionalVersionedTextDocumentIdentifier,
    RenameFile, ResourceOp, TextDocumentEdit, TextEdit, Uri, WorkspaceEdit,
};
use serde_json::{Value, json};

use crate::server::{Answer, Server, Spot, failure, to_json};

/// What a rename at a place renames.
#[derive(Debug, Clone)]
enum Renamable {
    /// Heading `0` of the file.
    Heading(usize),
    /// The id an author wrote.
    Anchor(String),
    /// The file a link points at.
    File(String),
}

/// What [`Server::renamable`] finds: what to rename, the bytes that spell
/// it, and those bytes.
type Found = (Renamable, Range<usize>, String);

const NOTHING: &str = "nothing to rename here: put the cursor on a heading, on an id written as \
                       {#id}, or on the path of a link to a file";

/// The path part of a destination as written: before its `?` or `#`.
fn path_part(text: &str, range: &Range<usize>) -> Option<Range<usize>> {
    let written = text.get(range.clone())?;
    let written_path = written.split(['?', '#']).next().unwrap_or_default();
    (!written_path.is_empty()).then(|| range.start..range.start + written_path.len())
}

/// The name in the workspace of `written`, a path written in a link in
/// file `from`: relative to `from`'s directory, or with a leading `/` to
/// the root.
pub(crate) fn name_from_link(from: &str, written: &str) -> Option<String> {
    let written = written.trim().trim_start_matches('<').trim_end_matches('>');
    let decoded = liminal_workspace::percent_decode(written)?;
    let mut parts: Vec<&str> = Vec::new();
    let relative = if let Some(rest) = decoded.strip_prefix('/') {
        rest
    } else {
        parts.extend(from.split('/'));
        parts.pop();
        decoded.as_str()
    };
    for part in relative.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

impl Server {
    /// What can be renamed at `spot`.
    fn renamable(&self, spot: &Spot) -> Option<Found> {
        let folder = self.folder(spot.folder)?;
        let workspace = &folder.loaded.workspace;
        let file = workspace.file(&spot.name)?;
        let holds = |range: &Range<usize>| range.start <= spot.offset && spot.offset <= range.end;
        let spelled = |range: &Range<usize>| file.text.get(range.clone()).map(str::to_owned);
        for item in file.at(spot.offset) {
            match item {
                Item::Heading(index) => {
                    let heading = file.headings.get(index)?;
                    let written_id = file.anchors.iter().find(|anchor| {
                        anchor.heading == Some(index)
                            && anchor.kind == AnchorKind::Explicit
                            && anchor.id_range.as_ref().is_some_and(holds)
                    });
                    if let Some(anchor) = written_id {
                        let range = anchor.id_range.clone()?;
                        return Some((
                            Renamable::Anchor(anchor.id.clone()),
                            range.clone(),
                            spelled(&range)?,
                        ));
                    }
                    let range = heading.text_range.clone()?;
                    return Some((Renamable::Heading(index), range.clone(), spelled(&range)?));
                }
                Item::Anchor(index) => {
                    let anchor = file.anchors.get(index)?;
                    if let Some(range) = &anchor.id_range
                        && matches!(anchor.kind, AnchorKind::Explicit | AnchorKind::Html)
                    {
                        return Some((
                            Renamable::Anchor(anchor.id.clone()),
                            range.clone(),
                            spelled(range)?,
                        ));
                    }
                }
                Item::Link(index) => {
                    let link = file.links.get(index)?;
                    if link.kind != LinkKind::Local
                        || matches!(link.syntax, LinkSyntax::Reference { .. })
                    {
                        continue;
                    }
                    let Some(Target::File { name, .. }) = workspace.target(&spot.name, index)
                    else {
                        continue;
                    };
                    let range = path_part(&file.text, link.destination_range.as_ref()?)?;
                    if holds(&range) {
                        return Some((
                            Renamable::File(name.clone()),
                            range.clone(),
                            spelled(&range)?,
                        ));
                    }
                }
                Item::LinkDefinition(index) => {
                    let definition = file.definitions.get(index)?;
                    let range = path_part(&file.text, &definition.destination_range)?;
                    if !holds(&range) {
                        continue;
                    }
                    let used = file.links.iter().position(|link| {
                        matches!(link.syntax, LinkSyntax::Reference { definition: Some(d), .. } if d == index)
                    });
                    let target = match used {
                        Some(link) => workspace.target(&spot.name, link).cloned(),
                        None => Some(
                            workspace.resolve(&spot.name, &spelled(&definition.destination_range)?),
                        ),
                    };
                    if let Some(Target::File { name, .. }) = target {
                        return Some((Renamable::File(name), range.clone(), spelled(&range)?));
                    }
                }
                _ => {}
            }
        }
        None
    }

    pub(crate) fn prepare_rename(&self, params: &lsp_types::TextDocumentPositionParams) -> Answer {
        let Some(spot) = self.spot(&params.text_document.uri, params.position) else {
            return Ok(Value::Null);
        };
        let Some((what, range, placeholder)) = self.renamable(&spot) else {
            return Err(failure(ErrorCode::RequestFailed, NOTHING));
        };
        if matches!(what, Renamable::File(_)) && !self.caps.rename_files {
            return Err(failure(
                ErrorCode::RequestFailed,
                "this editor cannot rename files through a rename: rename the file itself, and \
                 its links follow",
            ));
        }
        Ok(json!({
            "range": self.range(spot.folder, &spot.name, &range),
            "placeholder": placeholder,
        }))
    }

    pub(crate) fn rename(&self, params: &lsp_types::RenameParams) -> Answer {
        let at = &params.text_document_position;
        let Some(spot) = self.spot(&at.text_document.uri, at.position) else {
            return Ok(Value::Null);
        };
        let Some((what, ..)) = self.renamable(&spot) else {
            return Err(failure(ErrorCode::RequestFailed, NOTHING));
        };
        let Some(folder) = self.folder(spot.folder) else {
            return Ok(Value::Null);
        };
        let workspace = &folder.loaded.workspace;
        let new_name = params.new_name.as_str();
        let mut moves = Vec::new();
        let renamed = match &what {
            Renamable::Heading(index) => workspace.rename_heading(&spot.name, *index, new_name),
            Renamable::Anchor(id) => {
                workspace.rename_anchor(&spot.name, id, new_name.trim_start_matches('#'))
            }
            Renamable::File(target) => {
                if !self.caps.rename_files {
                    return Err(failure(
                        ErrorCode::RequestFailed,
                        "this editor cannot rename files through a rename",
                    ));
                }
                let Some(to) = name_from_link(&spot.name, new_name) else {
                    return Err(failure(
                        ErrorCode::RequestFailed,
                        format!("{new_name} names no file under the workspace root"),
                    ));
                };
                moves.push((target.clone(), to.clone()));
                workspace.rename_file(target, &to)
            }
        };
        let renamed =
            renamed.map_err(|error| failure(ErrorCode::RequestFailed, error.to_string()))?;
        self.tell_skipped(spot.folder, &renamed.skipped);
        to_json(self.workspace_edit(&[(spot.folder, &renamed.edits)], &[(spot.folder, moves)]))
    }

    pub(crate) fn will_rename_files(&self, params: &lsp_types::RenameFilesParams) -> Answer {
        let mut by_folder: BTreeMap<usize, Vec<(String, String)>> = BTreeMap::new();
        for file in &params.files {
            let (Ok(old), Ok(new)) = (Uri::from_str(&file.old_uri), Uri::from_str(&file.new_uri))
            else {
                continue;
            };
            let (Some((folder, from)), Some((new_folder, to))) =
                (self.locate(&old), self.locate(&new))
            else {
                continue;
            };
            if folder != new_folder {
                continue;
            }
            let Some(workspace) = self.folder(folder).map(|folder| &folder.loaded.workspace) else {
                continue;
            };
            let moves = by_folder.entry(folder).or_default();
            if workspace.contains(&from) {
                moves.push((from, to));
            } else {
                // A directory: every file under it moves.
                for under in workspace.files_under(&from) {
                    let rest = &under[from.len()..];
                    moves.push((under.to_owned(), format!("{to}{rest}")));
                }
            }
        }
        let mut all_edits = Vec::new();
        for (index, moves) in &by_folder {
            let Some(folder) = self.folder(*index) else {
                continue;
            };
            let pairs: Vec<(&str, &str)> = moves
                .iter()
                .map(|(from, to)| (from.as_str(), to.as_str()))
                .collect();
            match folder.loaded.workspace.rename_files(&pairs) {
                Ok(renamed) => {
                    self.tell_skipped(*index, &renamed.skipped);
                    all_edits.push((*index, renamed.edits));
                }
                Err(error) => self.show(2, format!("Links not updated: {error}")),
            }
        }
        if all_edits.iter().all(|(_, edits)| edits.is_empty()) {
            return Ok(Value::Null);
        }
        let borrowed: Vec<(usize, &Edits)> = all_edits.iter().map(|(i, e)| (*i, e)).collect();
        to_json(self.workspace_edit(&borrowed, &[]))
    }

    /// Tells the user about links a rename could not update.
    fn tell_skipped(&self, folder: usize, skipped: &[Reference]) {
        if skipped.is_empty() {
            return;
        }
        let places: Vec<String> = skipped
            .iter()
            .take(5)
            .map(|reference| {
                let line = self.file(folder, &reference.file).map_or(0, |file| {
                    file.lines
                        .line_col(reference.range.start, Encoding::Utf32)
                        .line
                });
                format!("{}:{}", reference.file, line + 1)
            })
            .collect();
        let more = if skipped.len() > places.len() {
            format!(" and {} more", skipped.len() - places.len())
        } else {
            String::new()
        };
        self.show(
            2,
            format!(
                "{} link(s) could not be updated and still point at the old name: {}{more}",
                skipped.len(),
                places.join(", ")
            ),
        );
    }

    /// A workspace edit making `edits` in each folder, then moving the
    /// files `moves` (from, to) of each folder.
    pub(crate) fn workspace_edit(
        &self,
        edits: &[(usize, &Edits)],
        moves: &[(usize, Vec<(String, String)>)],
    ) -> WorkspaceEdit {
        let mut documents: Vec<(Uri, Option<i32>, Vec<TextEdit>)> = Vec::new();
        for (folder, edits) in edits {
            for (name, file_edits) in *edits {
                let Some(uri) = self.uri(*folder, name) else {
                    continue;
                };
                let version = self
                    .documents
                    .get(&(*folder, name.clone()))
                    .map(|document| document.version);
                let text_edits = file_edits
                    .iter()
                    .map(|edit| TextEdit {
                        range: self.range(*folder, name, &edit.range),
                        new_text: edit.new_text.clone(),
                    })
                    .collect();
                documents.push((uri, version, text_edits));
            }
        }
        if !self.caps.document_changes {
            #[allow(clippy::mutable_key_type)] // the protocol's map is by URI
            let changes: HashMap<Uri, Vec<TextEdit>> = documents
                .into_iter()
                .map(|(uri, _, edits)| (uri, edits))
                .collect();
            return WorkspaceEdit {
                changes: Some(changes),
                ..WorkspaceEdit::default()
            };
        }
        let text_edits: Vec<TextDocumentEdit> = documents
            .into_iter()
            .map(|(uri, version, edits)| TextDocumentEdit {
                text_document: OptionalVersionedTextDocumentIdentifier { uri, version },
                edits: edits.into_iter().map(OneOf::Left).collect(),
            })
            .collect();
        let renames: Vec<RenameFile> = moves
            .iter()
            .flat_map(|(folder, moves)| moves.iter().map(move |(from, to)| (*folder, from, to)))
            .filter_map(|(folder, from, to)| {
                Some(RenameFile {
                    old_uri: self.uri(folder, from)?,
                    new_uri: self.folder(folder)?.uri_of(to)?,
                    options: None,
                    annotation_id: None,
                })
            })
            .collect();
        let changes = if renames.is_empty() {
            DocumentChanges::Edits(text_edits)
        } else {
            DocumentChanges::Operations(
                text_edits
                    .into_iter()
                    .map(DocumentChangeOperation::Edit)
                    .chain(
                        renames
                            .into_iter()
                            .map(|rename| DocumentChangeOperation::Op(ResourceOp::Rename(rename))),
                    )
                    .collect(),
            )
        };
        WorkspaceEdit {
            document_changes: Some(changes),
            ..WorkspaceEdit::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_paths_name_files() {
        assert_eq!(
            name_from_link("notes/a.md", "b.md").as_deref(),
            Some("notes/b.md")
        );
        assert_eq!(
            name_from_link("notes/a.md", "../c%20d.md").as_deref(),
            Some("c d.md")
        );
        assert_eq!(
            name_from_link("notes/a.md", "/x/y.md").as_deref(),
            Some("x/y.md")
        );
        assert_eq!(name_from_link("a.md", "../out.md"), None);
        assert_eq!(
            name_from_link("a.md", "./sub/./b.md").as_deref(),
            Some("sub/b.md")
        );
    }

    #[test]
    fn path_parts() {
        assert_eq!(path_part("[a](b.md#x)", &(4..10)), Some(4..8));
        assert_eq!(path_part("[a](#x)", &(4..6)), None);
    }
}
