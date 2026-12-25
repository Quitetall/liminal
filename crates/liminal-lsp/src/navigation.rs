//! Finding one's way: document and workspace symbols, definition,
//! references, hover, document links, folding and selection ranges, and
//! the commands.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::ops::Range;
use std::str::FromStr;

use liminal_workspace::{
    CodeKind, CodeSymbol, Encoding, FileAnalysis, Item, Query, Target, Work, Workspace,
};
use lsp_server::ErrorCode;
use lsp_types::{
    DocumentLink, DocumentSymbol, FoldingRange, Hover, HoverContents, Location, MarkupContent,
    MarkupKind, SelectionRange, SymbolInformation, SymbolKind, Uri,
};
use serde_json::{Value, json};

use crate::convert;
use crate::fuzzy;
use crate::server::{Answer, COMMANDS, Server, Spot, failure, to_json};

/// The most workspace symbols answered.
const MAX_SYMBOLS: usize = 256;

/// The byte range of each heading's section: from the heading to the next
/// heading of its level or above, or the end of the text.
pub(crate) fn sections(file: &FileAnalysis) -> Vec<Range<usize>> {
    let headings = &file.headings;
    headings
        .iter()
        .enumerate()
        .map(|(index, heading)| {
            let end = headings[index + 1..]
                .iter()
                .find(|next| next.level <= heading.level)
                .map_or(file.text.len(), |next| next.range.start);
            heading.range.start..end.max(heading.range.end)
        })
        .collect()
}

/// `range` without the whitespace at its end.
fn trimmed(text: &str, range: &Range<usize>) -> Range<usize> {
    let slice = text.get(range.clone()).unwrap_or_default();
    range.start..range.start + slice.trim_end().len()
}

/// A heading's name in an outline: never empty.
fn heading_name(text: &str) -> String {
    if text.trim().is_empty() {
        "(empty heading)".to_owned()
    } else {
        text.to_owned()
    }
}

/// The id a link's `#fragment` names in `file`: the fragment, or its
/// percent-decoding.
pub(crate) fn fragment_id(file: Option<&FileAnalysis>, fragment: &str) -> String {
    if file.is_some_and(|file| file.anchor(fragment).is_some()) {
        return fragment.to_owned();
    }
    liminal_workspace::percent_decode(fragment).unwrap_or_else(|| fragment.to_owned())
}

/// The file and id a link points at: `(file, None)` for a file, `(file,
/// Some(id))` for one of its anchors.
pub(crate) fn link_target(
    workspace: &Workspace,
    name: &str,
    link: usize,
) -> Option<(String, Option<String>)> {
    let file = workspace.file(name)?;
    let fragment = file.links.get(link)?.fragment.clone();
    match workspace.target(name, link)? {
        Target::File { name: target, .. } => {
            let id = fragment.map(|f| fragment_id(workspace.file(target), &f));
            Some((target.clone(), id.filter(|id| !id.is_empty())))
        }
        Target::SamePage => {
            let id = fragment_id(Some(file), fragment.as_deref()?);
            Some((name.to_owned(), Some(id)))
        }
        _ => None,
    }
}

impl Server {
    pub(crate) fn document_symbols(&self, params: lsp_types::DocumentSymbolParams) -> Answer {
        let uri = params.text_document.uri;
        let Some((folder, name)) = self.locate(&uri) else {
            return Ok(Value::Null);
        };
        let Some(file) = self.file(folder, &name) else {
            return Ok(Value::Null);
        };
        let encoding = self.caps.encoding;
        if self.caps.hierarchical_symbols {
            let mut symbols = outline(file, encoding);
            symbols.extend(code_outline(file, encoding));
            to_json(symbols)
        } else {
            let mut symbols = flat_outline(file, &uri, encoding);
            symbols.extend(code_items(file).map(|item| {
                symbol(
                    item.name.clone(),
                    code_kind(item.kind),
                    Location::new(
                        uri.clone(),
                        convert::range(&file.lines, &item.range, encoding),
                    ),
                    None,
                )
            }));
            to_json(symbols)
        }
    }

    pub(crate) fn workspace_symbols(&self, params: &lsp_types::WorkspaceSymbolParams) -> Answer {
        let query = params.query.as_str();
        let mut found: Vec<(i64, SymbolInformation)> = Vec::new();
        for (index, folder) in self.folders.iter().enumerate() {
            let Some(folder) = folder else {
                continue;
            };
            for file in folder.loaded.workspace.files() {
                let Some(uri) = self.uri(index, &file.name) else {
                    continue;
                };
                let title = file.title.clone().unwrap_or_else(|| file.name.clone());
                let score = fuzzy::score(query, &title).max(fuzzy::score(query, &file.name));
                if let Some(score) = score {
                    found.push((
                        score,
                        symbol(
                            title,
                            SymbolKind::FILE,
                            Location::new(uri.clone(), convert::start()),
                            Some(file.name.clone()),
                        ),
                    ));
                }
                // What a file of code defines; an import is another's.
                for item in code_items(file).filter(|item| item.kind != CodeKind::Import) {
                    let Some(score) = fuzzy::score(query, &item.name) else {
                        continue;
                    };
                    let range = convert::range(&file.lines, &item.range, self.caps.encoding);
                    found.push((
                        score,
                        symbol(
                            item.name.clone(),
                            code_kind(item.kind),
                            Location::new(uri.clone(), range),
                            Some(file.name.clone()),
                        ),
                    ));
                }
                for heading in &file.headings {
                    let Some(score) = fuzzy::score(query, &heading.text) else {
                        continue;
                    };
                    let range = convert::range(&file.lines, &heading.range, self.caps.encoding);
                    found.push((
                        score,
                        symbol(
                            heading_name(&heading.text),
                            SymbolKind::STRING,
                            Location::new(uri.clone(), range),
                            Some(file.name.clone()),
                        ),
                    ));
                }
            }
        }
        found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        found.truncate(MAX_SYMBOLS);
        to_json(
            found
                .into_iter()
                .map(|(_, symbol)| symbol)
                .collect::<Vec<_>>(),
        )
    }

    pub(crate) fn definition(&self, params: &lsp_types::GotoDefinitionParams) -> Answer {
        let at = &params.text_document_position_params;
        let Some(spot) = self.spot(&at.text_document.uri, at.position) else {
            return Ok(Value::Null);
        };
        let Some(folder) = self.folder(spot.folder) else {
            return Ok(Value::Null);
        };
        let Some(found) = folder.loaded.workspace.definition(&spot.name, spot.offset) else {
            return Ok(Value::Null);
        };
        let location = self.location(spot.folder, &found.file, &found.range);
        to_json(location.into_iter().collect::<Vec<_>>())
    }

    pub(crate) fn references(&self, params: &lsp_types::ReferenceParams) -> Answer {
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
        let declare = params.context.include_declaration;
        if let Some(found) = workspace.code_references(&spot.name, spot.offset, declare) {
            let locations: Vec<Location> = found
                .iter()
                .filter_map(|l| self.location(spot.folder, &l.file, &l.range))
                .collect();
            return to_json(locations);
        }
        if let Some(locations) = self.work_references(&spot, declare) {
            return to_json(locations);
        }
        let mut locations: Vec<Location> = Vec::new();
        let mut target: Option<(String, Option<String>)> = None;
        for item in file.at(spot.offset) {
            let footnote = match item {
                Item::FootnoteReference(i) => Some(&file.footnote_references[i].label),
                Item::FootnoteDefinition(i) => Some(&file.footnotes[i].label),
                _ => None,
            };
            match item {
                Item::FootnoteReference(_) | Item::FootnoteDefinition(_) => {
                    let label = footnote.cloned().unwrap_or_default();
                    if declare {
                        for definition in file.footnotes.iter().filter(|d| d.label == label) {
                            locations.extend(self.location(
                                spot.folder,
                                &spot.name,
                                &definition.range,
                            ));
                        }
                    }
                    for reference in file.footnote_references.iter().filter(|r| r.label == label) {
                        locations.extend(self.location(spot.folder, &spot.name, &reference.range));
                    }
                    return to_json(locations);
                }
                Item::LinkDefinition(definition) => {
                    if declare {
                        locations.extend(self.location(
                            spot.folder,
                            &spot.name,
                            &file.definitions[definition].range,
                        ));
                    }
                    for link in &file.links {
                        if let liminal_workspace::LinkSyntax::Reference {
                            definition: Some(used),
                            ..
                        } = link.syntax
                            && used == definition
                        {
                            locations.extend(self.location(spot.folder, &spot.name, &link.range));
                        }
                    }
                    return to_json(locations);
                }
                Item::Link(link) => {
                    target = link_target(workspace, &spot.name, link);
                    if target.is_some() {
                        break;
                    }
                }
                Item::Heading(heading) => {
                    let heading = &file.headings[heading];
                    if declare {
                        locations.extend(self.location(spot.folder, &spot.name, &heading.range));
                    }
                    target = Some((spot.name.clone(), heading.id.clone()));
                    break;
                }
                Item::Anchor(anchor) => {
                    let anchor = &file.anchors[anchor];
                    if declare {
                        locations.extend(self.location(spot.folder, &spot.name, &anchor.range));
                    }
                    target = Some((spot.name.clone(), Some(anchor.id.clone())));
                    break;
                }
                Item::CodeBlock(_) | Item::Cite(_) => {}
            }
        }
        // Nowhere in particular: backlinks to the file.
        let (name, id) = target.unwrap_or_else(|| (spot.name.clone(), None));
        for reference in workspace.references(&name, id.as_deref()) {
            locations.extend(self.location(spot.folder, &reference.file, &reference.range));
        }
        to_json(locations)
    }

    /// Every cite of the work whose key, or whose record in a
    /// bibliography, is at `spot`, with the record if `declare`; `None`
    /// if no work is there.
    fn work_references(&self, spot: &Spot, declare: bool) -> Option<Vec<Location>> {
        let workspace = &self.folder(spot.folder)?.loaded.workspace;
        let file = workspace.file(&spot.name)?;
        let key = workspace
            .work_at(&spot.name, spot.offset)
            .map(str::to_owned)
            .or_else(|| {
                file.at(spot.offset)
                    .into_iter()
                    .find_map(|item| match item {
                        Item::Cite(at) => Some(file.cites[at].key.clone()),
                        _ => None,
                    })
            })?;
        let mut locations: Vec<Location> = Vec::new();
        if declare && let Some(work) = workspace.work(&key) {
            locations.extend(self.location(spot.folder, work.file, &work.record.range));
        }
        for cite in workspace.citations(&key) {
            locations.extend(self.location(spot.folder, &cite.file, &cite.range));
        }
        Some(locations)
    }

    pub(crate) fn hover(&self, params: &lsp_types::HoverParams) -> Answer {
        let at = &params.text_document_position_params;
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
        let encoding = self.caps.encoding;
        let hover = |text: String, range: &Range<usize>| {
            to_json(Hover {
                contents: HoverContents::Markup(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value: text,
                }),
                range: Some(convert::range(&file.lines, range, encoding)),
            })
        };
        if let Some(code) = &file.code
            && let Some((symbol, range)) = code.symbol_at(spot.offset)
        {
            return hover(code_hover(&code.symbols[symbol]), &range);
        }
        for item in file.at(spot.offset) {
            match item {
                Item::FootnoteReference(index) => {
                    let reference = &file.footnote_references[index];
                    if let Some(definition) =
                        file.footnotes.iter().find(|d| d.label == reference.label)
                    {
                        return hover(
                            format!(
                                "\\[^{}\\]: {}",
                                escape(&definition.label),
                                escape(&definition.text)
                            ),
                            &reference.range,
                        );
                    }
                }
                Item::Link(index) => {
                    let link = &file.links[index];
                    if let Some(text) = link_hover(workspace, &spot.name, index) {
                        return hover(text, &link.range);
                    }
                }
                Item::Cite(index) => {
                    let cite = &file.cites[index];
                    if let Some(work) = workspace.work(&cite.key) {
                        return hover(work_hover(work), &cite.key_range);
                    }
                }
                _ => {}
            }
        }
        let block = file
            .run_blocks
            .iter()
            .find(|block| block.range.contains(&spot.offset));
        if let Some(block) = block
            && let Some(text) = crate::run::hover_text(block, &spot.name)
        {
            return hover(text, &block.range);
        }
        Ok(Value::Null)
    }

    pub(crate) fn document_links(&self, params: &lsp_types::DocumentLinkParams) -> Answer {
        let Some((index, name)) = self.locate(&params.text_document.uri) else {
            return Ok(Value::Null);
        };
        let Some(folder) = self.folder(index) else {
            return Ok(Value::Null);
        };
        let workspace = &folder.loaded.workspace;
        let Some(file) = workspace.file(&name) else {
            return Ok(Value::Null);
        };
        let mut seen = BTreeSet::new();
        let mut links = Vec::new();
        for (i, link) in file.links.iter().enumerate() {
            let (target, tooltip) = match workspace.target(&name, i) {
                Some(Target::File { name: target, .. }) => (
                    self.uri(index, target),
                    Some(
                        workspace
                            .summary(target)
                            .map_or_else(|| target.clone(), |summary| summary.title),
                    ),
                ),
                // Only http, https and mailto; the tooltip says exactly
                // where it goes.
                Some(Target::External) => (
                    convert::external_uri(&link.destination),
                    Some(link.destination.clone()),
                ),
                _ => (None, None),
            };
            let Some(target) = target else {
                continue;
            };
            // A reference link's destination is in its definition, shared
            // by every link that uses it: the link itself is the place.
            let range = match (&link.syntax, &link.destination_range) {
                (liminal_workspace::LinkSyntax::Reference { .. }, _) | (_, None) => {
                    link.range.clone()
                }
                (_, Some(range)) => range.clone(),
            };
            if !seen.insert((range.start, range.end)) {
                continue;
            }
            links.push(DocumentLink {
                range: convert::range(&file.lines, &range, self.caps.encoding),
                target: Some(target),
                tooltip,
                data: None,
            });
        }
        to_json(links)
    }

    pub(crate) fn folding_ranges(&self, params: &lsp_types::FoldingRangeParams) -> Answer {
        let Some((index, name)) = self.locate(&params.text_document.uri) else {
            return Ok(Value::Null);
        };
        let Some(file) = self.file(index, &name) else {
            return Ok(Value::Null);
        };
        let line = |offset: usize| file.lines.line_col(offset, Encoding::Utf8).line;
        let mut ranges = Vec::new();
        let mut fold = |range: &Range<usize>, text: Option<String>| {
            let range = trimmed(&file.text, range);
            if range.end <= range.start {
                return;
            }
            let (start, end) = (line(range.start), line(range.end - 1));
            if end > start {
                ranges.push(FoldingRange {
                    start_line: u32::try_from(start).unwrap_or(u32::MAX),
                    start_character: None,
                    end_line: u32::try_from(end).unwrap_or(u32::MAX),
                    end_character: None,
                    kind: None,
                    collapsed_text: text,
                });
            }
        };
        for (heading, section) in file.headings.iter().zip(sections(file)) {
            fold(&section, Some(heading_name(&heading.text)));
        }
        for block in &file.code_blocks {
            fold(block, None);
        }
        to_json(ranges)
    }

    pub(crate) fn selection_ranges(&self, params: &lsp_types::SelectionRangeParams) -> Answer {
        let Some((index, name)) = self.locate(&params.text_document.uri) else {
            return Ok(Value::Null);
        };
        let Some(file) = self.file(index, &name) else {
            return Ok(Value::Null);
        };
        let encoding = self.caps.encoding;
        let sections = sections(file);
        let mut answers = Vec::new();
        for position in &params.positions {
            let offset = convert::offset(&file.lines, *position, encoding);
            let mut ranges: Vec<Range<usize>> = file
                .at(offset)
                .into_iter()
                .filter_map(|item| item_range(file, item))
                .collect();
            let line = file.lines.line_col(offset, Encoding::Utf8).line;
            ranges.extend(file.lines.line(line));
            ranges.extend(
                sections
                    .iter()
                    .filter(|section| section.contains(&offset))
                    .map(|section| trimmed(&file.text, section)),
            );
            ranges.push(0..file.text.len());
            ranges.sort_by_key(|range| (range.len(), std::cmp::Reverse(range.start)));
            // Each range holds the one before it.
            let mut chain: Vec<Range<usize>> = Vec::new();
            for range in ranges {
                let holds = chain.last().is_none_or(|last| {
                    range.start <= last.start && last.end <= range.end && range != *last
                });
                if holds && (range.contains(&offset) || range.end == offset || range.is_empty()) {
                    chain.push(range);
                }
            }
            if chain.is_empty() {
                chain.push(offset..offset);
            }
            let mut selection: Option<SelectionRange> = None;
            for range in chain.iter().rev() {
                selection = Some(SelectionRange {
                    range: convert::range(&file.lines, range, encoding),
                    parent: selection.map(Box::new),
                });
            }
            answers.extend(selection);
        }
        to_json(answers)
    }

    pub(crate) fn execute_command(&mut self, params: &lsp_types::ExecuteCommandParams) -> Answer {
        match params.command.as_str() {
            "liminal.preview" => {
                let named = params
                    .arguments
                    .first()
                    .and_then(Value::as_str)
                    .and_then(|uri| Uri::from_str(uri).ok())
                    .and_then(|uri| self.locate(&uri))
                    .map(|(index, _)| index);
                let index = named.or_else(|| self.folders.iter().position(Option::is_some));
                let Some(root) = index
                    .and_then(|index| self.folder(index))
                    .map(|folder| folder.root.clone())
                else {
                    return Err(failure(
                        ErrorCode::RequestFailed,
                        "there is no workspace folder to preview",
                    ));
                };
                match self.previews.start(&self.config.lim, &root) {
                    Ok(url) => Ok(json!({ "url": url })),
                    Err(why) => Err(failure(ErrorCode::RequestFailed, why)),
                }
            }
            "liminal.query" => self.query(params.arguments.first()),
            // Answered when the run ends (see `Server::start_run`).
            "liminal.run" => Err(failure(
                ErrorCode::InternalError,
                "liminal.run is answered when its run ends",
            )),
            command => Err(failure(
                ErrorCode::InvalidParams,
                format!(
                    "lim lsp has no command {command}; it has {}",
                    COMMANDS.join(", ")
                ),
            )),
        }
    }
}

impl Server {
    /// The answer to `liminal.query`: each element of every folder that
    /// the query in `argument` (`{"query": "..."}`, or the query alone)
    /// finds, with its file's URI and its range.
    fn query(&self, argument: Option<&Value>) -> Answer {
        let text = argument.and_then(|argument| match argument {
            Value::String(text) => Some(text.as_str()),
            Value::Object(fields) => fields.get("query").and_then(Value::as_str),
            _ => None,
        });
        let Some(text) = text else {
            return Err(failure(
                ErrorCode::InvalidParams,
                "liminal.query takes one argument, {\"query\": \"...\"}",
            ));
        };
        let query = Query::parse(text).map_err(|error| {
            failure(
                ErrorCode::InvalidParams,
                format!(
                    "the query does not parse at column {}: {}; {}",
                    error.column(text),
                    error.message,
                    error.hint
                ),
            )
        })?;
        let mut seen = BTreeSet::new();
        let mut found = Vec::new();
        // The deepest folder first, so a file of nested folders is given
        // once, as the folder it is located in would.
        let mut folders: Vec<(usize, &crate::state::Folder)> = self
            .folders
            .iter()
            .enumerate()
            .filter_map(|(index, folder)| Some((index, folder.as_ref()?)))
            .collect();
        folders.sort_by_key(|(_, folder)| std::cmp::Reverse(folder.root.components().count()));
        for (index, folder) in folders {
            for found_here in query.run(&folder.loaded.workspace) {
                let file = found_here.file;
                let element = found_here.element;
                let Some(uri) = self.uri(index, &file.name) else {
                    continue;
                };
                if !seen.insert((
                    uri.as_str().to_owned(),
                    element.range.start,
                    element.range.end,
                )) {
                    continue;
                }
                let attributes: serde_json::Map<String, Value> = element
                    .attributes
                    .iter()
                    .map(|(key, value)| (key.clone(), Value::String(value.clone())))
                    .collect();
                found.push(json!({
                    "uri": uri.as_str(),
                    "range": convert::range(&file.lines, &element.range, self.caps.encoding),
                    "kind": element.kind.name(),
                    "id": element.id,
                    "text": element.text,
                    "classes": element.classes,
                    "attributes": attributes,
                }));
            }
        }
        if let Some(limit) = query.limit() {
            found.truncate(limit);
        }
        Ok(Value::Array(found))
    }
}

/// What a hover over link `link` of file `name` shows.
fn link_hover(workspace: &Workspace, name: &str, link: usize) -> Option<String> {
    let file = workspace.file(name)?;
    match workspace.target(name, link)? {
        Target::File { name: target, .. } => {
            let mut text = String::new();
            match workspace.summary(target) {
                Some(summary) => {
                    let _ = write!(text, "**{}**", escape(&summary.title));
                    let fragment = file.links[link].fragment.as_deref();
                    if let Some(heading) = anchor_heading(workspace, target, fragment) {
                        let _ = write!(text, " › {}", escape(&heading));
                    }
                    let _ = write!(text, "\n\n{}", code(target));
                    if let Some(paragraph) = summary.first_paragraph {
                        let _ = write!(text, "\n\n{}", escape(&paragraph));
                    }
                }
                None => text.push_str(&code(target)),
            }
            Some(text)
        }
        Target::SamePage => {
            let heading = anchor_heading(workspace, name, file.links[link].fragment.as_deref())?;
            Some(format!("§ {}", escape(&heading)))
        }
        Target::Missing { path, .. } => {
            Some(format!("{} is not a file of the workspace", code(path)))
        }
        _ => None,
    }
}

/// Who wrote `work` and when, as its record gives them: `Donald E.
/// Knuth, 1984`.
pub(crate) fn work_byline(work: Work<'_>) -> Option<String> {
    let record = work.record;
    let who = record
        .attribute("author")
        .or_else(|| record.attribute("editor"));
    let when = record
        .attribute("year")
        .or_else(|| record.attribute("date"));
    match (who, when) {
        (Some(who), Some(when)) => Some(format!("{who}, {when}")),
        (who, when) => who.or(when).map(str::to_owned),
    }
}

/// What a hover over a cite of `work` shows: its title, who wrote it and
/// when, and its entry in its bibliography.
fn work_hover(work: Work<'_>) -> String {
    let mut lines = Vec::new();
    if let Some(title) = work.record.attribute("title") {
        lines.push(format!("**{}**", escape(title)));
    }
    if let Some(byline) = work_byline(work) {
        lines.push(escape(&byline));
    }
    let entry = match work.record.classes.first() {
        Some(kind) => format!("@{kind}{{{}}}", work.key),
        None => work.key.to_owned(),
    };
    lines.push(format!("{} in {}", code(&entry), code(work.file)));
    lines.join("\n\n")
}

/// Whether `c` ends a line: a hover must not let document text start a
/// new Markdown block.
fn breaks_line(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{0b}' | '\u{0c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// `c` made safe to show on one line: a line break or tab is a space, any
/// other control character U+FFFD.
fn one_line(c: char) -> char {
    if breaks_line(c) || c == '\t' {
        ' '
    } else if c.is_control() {
        '\u{fffd}'
    } else {
        c
    }
}

/// `text`, from a document, on one line, with every character that
/// Markdown or HTML would read as markup escaped, so a hover shows it as
/// written. A run of line breaks is one space.
pub(crate) fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if breaks_line(c) {
            while chars.next_if(|&next| breaks_line(next)).is_some() {}
            escaped.push(' ');
            continue;
        }
        if matches!(
            c,
            '\\' | '`' | '*' | '_' | '[' | ']' | '(' | ')' | '<' | '>' | '!' | '#' | '&' | '|'
        ) {
            escaped.push('\\');
        }
        escaped.push(one_line(c));
    }
    escaped
}

/// `text` as a Markdown code span on one line, its fence longer than any
/// run of backticks in it.
pub(crate) fn code(text: &str) -> String {
    let text: String = text.chars().map(one_line).collect();
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    // A space inside the fence, which a code span drops, keeps a backtick
    // at either end from joining it.
    let pad = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{text}{pad}{fence}")
}

/// The text of the heading the `#fragment` names in file `name`, if it
/// names one.
fn anchor_heading(workspace: &Workspace, name: &str, fragment: Option<&str>) -> Option<String> {
    let file = workspace.file(name)?;
    let id = fragment_id(Some(file), fragment?);
    let anchor = file.anchor(&id)?;
    Some(file.headings.get(anchor.heading?)?.text.clone())
}

/// The bytes item `item` of `file` covers.
fn item_range(file: &FileAnalysis, item: Item) -> Option<Range<usize>> {
    Some(match item {
        Item::Link(i) => file.links.get(i)?.range.clone(),
        Item::LinkDefinition(i) => file.definitions.get(i)?.range.clone(),
        Item::Heading(i) => file.headings.get(i)?.range.clone(),
        Item::Anchor(i) => file.anchors.get(i)?.range.clone(),
        Item::FootnoteDefinition(i) => file.footnotes.get(i)?.range.clone(),
        Item::FootnoteReference(i) => file.footnote_references.get(i)?.range.clone(),
        Item::CodeBlock(i) => file.code_blocks.get(i)?.clone(),
        Item::Cite(i) => file.cites.get(i)?.key_range.clone(),
    })
}

/// The items a file of code defines, for an outline: its functions,
/// imports, interface functions, data and structs.
fn code_items(file: &FileAnalysis) -> impl Iterator<Item = &CodeSymbol> {
    file.code
        .iter()
        .flat_map(|code| &code.symbols)
        .filter(|symbol| symbol.kind.is_item() && !symbol.name.is_empty())
}

/// The kind of symbol an editor shows for a name of code.
fn code_kind(kind: CodeKind) -> SymbolKind {
    match kind {
        CodeKind::Function
        | CodeKind::Exported
        | CodeKind::Entry
        | CodeKind::Import
        | CodeKind::Interface => SymbolKind::FUNCTION,
        CodeKind::Global => SymbolKind::CONSTANT,
        CodeKind::Struct => SymbolKind::STRUCT,
        CodeKind::Param | CodeKind::Local => SymbolKind::VARIABLE,
    }
}

/// What a hover says of a name of code: what it is, and how it is seen.
fn code_hover(symbol: &CodeSymbol) -> String {
    let seen = match symbol.kind {
        CodeKind::Exported => "exported: other parts of a program may call it",
        CodeKind::Entry => "where the program starts",
        CodeKind::Import => "defined in another part of the program",
        CodeKind::Interface => "defined in another language, as this interface says",
        CodeKind::Function => "this file's own",
        CodeKind::Global => "data",
        CodeKind::Struct => "a struct",
        CodeKind::Param => "a parameter",
        CodeKind::Local => "a local variable",
    };
    format!("{}\n\n{seen}", code(&symbol.detail))
}

/// The items of a file of code, for a nested outline.
#[allow(deprecated)] // `deprecated` is a field every symbol must have.
fn code_outline(file: &FileAnalysis, encoding: Encoding) -> Vec<DocumentSymbol> {
    code_items(file)
        .map(|item| {
            let range = convert::range(&file.lines, &item.range, encoding);
            DocumentSymbol {
                name: item.name.clone(),
                detail: Some(item.detail.clone()),
                kind: code_kind(item.kind),
                tags: None,
                deprecated: None,
                range,
                selection_range: range,
                children: None,
            }
        })
        .collect()
}

#[allow(deprecated)] // `deprecated` is a field every symbol must have.
fn symbol(
    name: String,
    kind: SymbolKind,
    location: Location,
    container: Option<String>,
) -> SymbolInformation {
    SymbolInformation {
        name,
        kind,
        tags: None,
        deprecated: None,
        location,
        container_name: container,
    }
}

/// The heading outline, nested.
#[allow(deprecated)] // `deprecated` is a field every symbol must have.
fn outline(file: &FileAnalysis, encoding: Encoding) -> Vec<DocumentSymbol> {
    fn close(stack: &mut Vec<(u8, DocumentSymbol)>, roots: &mut Vec<DocumentSymbol>) {
        if let Some((_, done)) = stack.pop() {
            match stack.last_mut() {
                Some((_, parent)) => parent.children.get_or_insert_with(Vec::new).push(done),
                None => roots.push(done),
            }
        }
    }
    let sections = sections(file);
    let mut roots: Vec<DocumentSymbol> = Vec::new();
    let mut stack: Vec<(u8, DocumentSymbol)> = Vec::new();
    for (heading, section) in file.headings.iter().zip(&sections) {
        while stack
            .last()
            .is_some_and(|(level, _)| *level >= heading.level)
        {
            close(&mut stack, &mut roots);
        }
        let selection = heading.text_range.as_ref().unwrap_or(&heading.range);
        stack.push((
            heading.level,
            DocumentSymbol {
                name: heading_name(&heading.text),
                detail: heading.id.as_ref().map(|id| format!("#{id}")),
                kind: SymbolKind::STRING,
                tags: None,
                deprecated: None,
                range: convert::range(&file.lines, section, encoding),
                selection_range: convert::range(&file.lines, selection, encoding),
                children: None,
            },
        ));
    }
    while !stack.is_empty() {
        close(&mut stack, &mut roots);
    }
    roots
}

/// The heading outline, flat, each heading in the one above it.
fn flat_outline(file: &FileAnalysis, uri: &Uri, encoding: Encoding) -> Vec<SymbolInformation> {
    let mut parents: Vec<(u8, String)> = Vec::new();
    let mut symbols = Vec::new();
    for heading in &file.headings {
        while parents
            .last()
            .is_some_and(|(level, _)| *level >= heading.level)
        {
            parents.pop();
        }
        let name = heading_name(&heading.text);
        symbols.push(symbol(
            name.clone(),
            SymbolKind::STRING,
            Location::new(
                uri.clone(),
                convert::range(&file.lines, &heading.range, encoding),
            ),
            parents.last().map(|(_, parent)| parent.clone()),
        ));
        parents.push((heading.level, name));
    }
    symbols
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_from_documents_is_escaped() {
        assert_eq!(
            escape("<img src=x onerror=alert(1)> **b** [l](u) #h & |t| !`c`_\\"),
            "\\<img src=x onerror=alert\\(1\\)\\> \\*\\*b\\*\\* \\[l\\]\\(u\\) \\#h \\& \\|t\\| \\!\\`c\\`\\_\\\\"
        );
        assert_eq!(escape("plain words"), "plain words");
    }

    #[test]
    fn document_text_stays_on_one_line() {
        let heading = escape("Title\n# injected");
        assert_eq!(heading, "Title \\# injected");
        assert!(
            !escape("a\r\n\r\n[x](y)\u{2028}b\u{2029}c\u{85}d")
                .contains(['\n', '\r', '\u{2028}', '\u{2029}', '\u{85}'])
        );
        assert_eq!(escape("a\n\n\nb\tc\u{7}"), "a b c\u{fffd}");
    }

    #[test]
    fn names_are_code_spans() {
        assert_eq!(code("a.md"), "`a.md`");
        assert_eq!(code("a`b.md"), "``a`b.md``");
        assert_eq!(code("a``b"), "```a``b```");
        assert_eq!(code("`a"), "`` `a ``");
    }

    #[test]
    fn code_spans_stay_on_one_line() {
        assert!(!code("a\n\n[x](y)").contains('\n'));
        assert_eq!(code("a\n\n[x](y)"), "`a  [x](y)`");
        assert_eq!(code("a\u{2028}b\u{2029}c\u{0}d\re"), "`a b c\u{fffd}d e`");
        // The fence is found on the cleaned text.
        assert_eq!(code("`\n`"), "`` ` ` ``");
    }
}
