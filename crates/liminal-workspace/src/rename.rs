//! Rename edits: a heading's text, an id an author wrote, or a file's
//! name, and every link that has to follow.

use std::collections::{BTreeMap, HashMap};
use std::fmt::{self, Write as _};
use std::ops::Range;
use std::sync::Arc;

use liminal_dialect::html::{encode_uri, page_path};

use crate::analysis::{AnalyzeOptions, AnchorKind, FileAnalysis, Link, LinkSyntax, analyze};
use crate::syntax::spells;
use crate::target::{Target, Via, path_end, percent_decode, relative_path, strip_line_suffix};
use crate::workspace::{Reference, Workspace};

/// Replace the bytes `range` of a file's text with `new_text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    /// The bytes replaced, in the file's text as the workspace holds it.
    pub range: Range<usize>,
    /// What replaces them.
    pub new_text: String,
}

/// Edits by file name. Each file's edits are sorted by range and do not
/// overlap; every range is in the file's text as the workspace holds it,
/// before any edit, under the file's name before any rename.
pub type Edits = BTreeMap<String, Vec<TextEdit>>;

/// What a rename changes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rename {
    /// The edits to make.
    pub edits: Edits,
    /// Links that point at what is renamed but could not be edited,
    /// because the bytes that spell their destination could not be found
    /// (see [`crate::Link::destination_range`]). They will point at the
    /// old name.
    pub skipped: Vec<Reference>,
}

/// Why a rename cannot be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenameError {
    /// No file of the workspace has this name.
    NoSuchFile(String),
    /// The file has no heading with this index.
    NoSuchHeading(usize),
    /// The file has no anchor with this id.
    NoSuchAnchor(String),
    /// The anchor's id is made from text, not written: a heading's slug
    /// (rename the heading instead) or a footnote's id.
    NotWritten(String),
    /// The heading has no text to replace.
    EmptyHeading,
    /// The new name cannot be written there, and why.
    Invalid(String),
    /// The new file name is taken by another file of the workspace.
    Taken(String),
}

impl fmt::Display for RenameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchFile(name) => write!(f, "no file is named {name}"),
            Self::NoSuchHeading(index) => write!(f, "there is no heading {index}"),
            Self::NoSuchAnchor(id) => write!(f, "nothing has the id #{id}"),
            Self::NotWritten(id) => write!(
                f,
                "#{id} is made from text, not written: rename the heading it comes from"
            ),
            Self::EmptyHeading => f.write_str("the heading has no text to rename"),
            Self::Invalid(why) => f.write_str(why),
            Self::Taken(name) => write!(f, "{name} is already a file of the workspace"),
        }
    }
}

impl std::error::Error for RenameError {}

/// Edits being gathered, by file.
#[derive(Default)]
struct Gathered {
    edits: BTreeMap<String, Vec<TextEdit>>,
    skipped: Vec<Reference>,
}

impl Gathered {
    fn edit(&mut self, file: &str, range: Range<usize>, new_text: String) {
        self.edits
            .entry(file.to_owned())
            .or_default()
            .push(TextEdit { range, new_text });
    }

    fn skip(&mut self, file: &str, link: usize, range: Range<usize>) {
        self.skipped.push(Reference {
            file: file.to_owned(),
            link,
            range,
        });
    }

    /// The edits sorted, each once, and none overlapping an earlier one.
    fn finish(self) -> Rename {
        let mut edits = Edits::new();
        for (file, mut list) in self.edits {
            list.sort_by(|a, b| {
                (a.range.start, a.range.end, &a.new_text).cmp(&(
                    b.range.start,
                    b.range.end,
                    &b.new_text,
                ))
            });
            let mut kept: Vec<TextEdit> = Vec::with_capacity(list.len());
            for edit in list {
                if kept.last().is_some_and(|last| {
                    last.range.end > edit.range.start
                        || (last.range == edit.range && !edit.range.is_empty())
                }) {
                    continue;
                }
                kept.push(edit);
            }
            kept.retain(|edit| !(edit.range.is_empty() && edit.new_text.is_empty()));
            if !kept.is_empty() {
                edits.insert(file, kept);
            }
        }
        let mut skipped = self.skipped;
        skipped.sort_by(|a, b| (&a.file, a.range.start).cmp(&(&b.file, b.range.start)));
        skipped.dedup();
        Rename { edits, skipped }
    }
}

/// The bytes of a link's source that spell its fragment, after the `#`.
fn fragment_range(text: &str, link: &Link) -> Option<Range<usize>> {
    let spelled = link.destination_range.clone()?;
    let fragment = link.fragment.as_deref()?;
    let at = text[spelled.clone()].find('#')?;
    let range = spelled.start + at + 1..spelled.end;
    spells(&text[range.clone()], fragment).then_some(range)
}

/// Whether a spelling holds a percent escape.
fn has_escape(spelled: &str) -> bool {
    spelled
        .as_bytes()
        .windows(3)
        .any(|w| w[0] == b'%' && w[1].is_ascii_hexdigit() && w[2].is_ascii_hexdigit())
}

/// `id` as a fragment is written, percent-encoded like `like`, the
/// fragment it replaces: wholly if that had an escape, else only where a
/// Markdown destination needs it.
fn spell_fragment(id: &str, like: &str) -> String {
    if has_escape(like) {
        encode_uri(id)
    } else {
        raw_destination(id, false)
    }
}

/// `text` as a raw Markdown destination writes it: white space, controls,
/// `<`, `>` and `%` percent-encoded, and in a `path` also `?` and `#`,
/// which would start a query or a fragment; parentheses and backslashes
/// escaped.
fn raw_destination(text: &str, path: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '(' | ')' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_whitespace()
                || c.is_control()
                || matches!(c, '<' | '>' | '%')
                || path && matches!(c, '?' | '#') =>
            {
                let mut bytes = [0; 4];
                for byte in c.encode_utf8(&mut bytes).bytes() {
                    let _ = write!(out, "%{byte:02X}");
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// A path written in a destination spelled like `like`: percent-encoded
/// segment by segment if `like` has an escape, else as a raw destination,
/// or inside `<…>` with its brackets escaped when `pointy`.
fn spell_path(path: &str, like: &str, pointy: bool, org: bool) -> String {
    if org {
        let mut out = String::with_capacity(path.len());
        for c in path.chars() {
            if matches!(c, '[' | ']') {
                out.push('\\');
            }
            out.push(c);
        }
        return out;
    }
    if has_escape(like) {
        return liminal_dialect::html::encode_path(path);
    }
    if pointy {
        let mut out = String::with_capacity(path.len());
        for c in path.chars() {
            if matches!(c, '%' | '?' | '#') {
                let _ = write!(out, "%{:02X}", u32::from(c));
                continue;
            }
            if matches!(c, '<' | '>' | '\\') {
                out.push('\\');
            }
            out.push(c);
        }
        return out;
    }
    raw_destination(path, true)
}

/// Whether an id can be written as one: not empty, and no white space or
/// character that ends an attribute block or a tag.
fn valid_id(id: &str) -> Result<(), RenameError> {
    if id.is_empty() {
        return Err(RenameError::Invalid("an id cannot be empty".to_owned()));
    }
    if let Some(c) = id
        .chars()
        .find(|c| c.is_whitespace() || c.is_control() || "{}\"'<>#".contains(*c))
    {
        return Err(RenameError::Invalid(format!("an id cannot hold {c:?}")));
    }
    Ok(())
}

/// The directory of a file name, `""` at the root.
fn dir_of(name: &str) -> &str {
    name.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// The base name of a file.
fn base_of(name: &str) -> &str {
    name.rsplit_once('/').map_or(name, |(_, base)| base)
}

impl Workspace {
    /// Edit every `#fragment` that names id `old` of file `name` to name
    /// `new`, except those inside `keep` of `name`.
    fn retarget_fragments(
        &self,
        name: &str,
        old: &str,
        new: &str,
        keep: &Range<usize>,
        gathered: &mut Gathered,
    ) {
        for reference in self.references(name, Some(old)) {
            let Some(file) = self.file(&reference.file) else {
                continue;
            };
            let link = &file.links[reference.link];
            match fragment_range(&file.text, link) {
                Some(range) => {
                    if reference.file == name && range.start < keep.end && keep.start < range.end {
                        continue;
                    }
                    let spelled = fragment_spelling(&file.text, &range);
                    gathered.edit(&reference.file, range, spell_fragment(new, spelled));
                }
                None => gathered.skip(&reference.file, reference.link, reference.range),
            }
        }
    }

    /// Rename heading `heading` (an index into
    /// [`crate::FileAnalysis::headings`]) of file `name` to `new_text`: the
    /// edit to its text and, when its id is its slug, the edits to every
    /// `#fragment` in the workspace that names an id the rename changes.
    /// That can be more than the heading's own: renaming the first of two
    /// headings `A` (ids `a` and `a-1`) gives the second the id `a`.
    ///
    /// # Errors
    ///
    /// When there is no such file or heading, the heading has no text, or
    /// `new_text` would not stay one heading's text.
    pub fn rename_heading(
        &self,
        name: &str,
        heading: usize,
        new_text: &str,
    ) -> Result<Rename, RenameError> {
        let file = self
            .file(name)
            .ok_or_else(|| RenameError::NoSuchFile(name.to_owned()))?;
        let old = file
            .headings
            .get(heading)
            .ok_or(RenameError::NoSuchHeading(heading))?;
        let range = old.text_range.clone().ok_or(RenameError::EmptyHeading)?;
        if new_text.trim().is_empty() {
            return Err(RenameError::Invalid(
                "a heading's text cannot be empty".to_owned(),
            ));
        }
        if new_text.contains(['\n', '\r']) {
            return Err(RenameError::Invalid(
                "a heading's text is one line".to_owned(),
            ));
        }
        let mut gathered = Gathered::default();
        gathered.edit(name, range.clone(), new_text.to_owned());
        let renamed = self.reanalyze(file, &range, new_text);
        if renamed.headings.len() != file.headings.len() {
            return Err(RenameError::Invalid(format!(
                "{new_text:?} would not stay the text of one heading"
            )));
        }
        for (before, after) in file.headings.iter().zip(&renamed.headings) {
            if before.explicit_id || before.id == after.id {
                continue;
            }
            let Some(old_id) = &before.id else { continue };
            match &after.id {
                Some(new_id) => {
                    self.retarget_fragments(name, old_id, new_id, &range, &mut gathered);
                }
                None => {
                    for reference in self.references(name, Some(old_id)) {
                        gathered.skip(&reference.file, reference.link, reference.range);
                    }
                }
            }
        }
        Ok(gathered.finish())
    }

    /// `file` analysed again with `range` of its text replaced by `with`.
    fn reanalyze(&self, file: &FileAnalysis, range: &Range<usize>, with: &str) -> FileAnalysis {
        let mut text = String::with_capacity(file.text.len() + with.len());
        text.push_str(&file.text[..range.start]);
        text.push_str(with);
        text.push_str(&file.text[range.end..]);
        let dialect = self
            .registry()
            .by_id(file.dialect)
            .or_else(|| self.dialect_for(&file.name));
        match dialect {
            Some(dialect) => analyze(
                self.registry(),
                &file.name,
                Arc::from(text),
                dialect,
                &AnalyzeOptions::default(),
            ),
            None => file.clone(),
        }
    }

    /// Rename the id `id` an author wrote in file `name` (`{#id}`, or an
    /// `id` or `name` attribute of raw HTML) to `new_id`, and every
    /// `#fragment` in the workspace that names it.
    ///
    /// # Errors
    ///
    /// When there is no such file or anchor, the id was not written (a
    /// heading's slug or a footnote's id), or `new_id` cannot be an id.
    pub fn rename_anchor(&self, name: &str, id: &str, new_id: &str) -> Result<Rename, RenameError> {
        let file = self
            .file(name)
            .ok_or_else(|| RenameError::NoSuchFile(name.to_owned()))?;
        let anchor = file
            .anchor(id)
            .ok_or_else(|| RenameError::NoSuchAnchor(id.to_owned()))?;
        if !matches!(anchor.kind, AnchorKind::Explicit | AnchorKind::Html) {
            return Err(RenameError::NotWritten(id.to_owned()));
        }
        let Some(spelled) = anchor.id_range.clone() else {
            return Err(RenameError::Invalid(format!(
                "where #{id} is written in {name} could not be found"
            )));
        };
        valid_id(new_id)?;
        if new_id != id && file.anchor(new_id).is_some() {
            return Err(RenameError::Invalid(format!(
                "#{new_id} is already an id of {name}"
            )));
        }
        let mut gathered = Gathered::default();
        gathered.edit(name, spelled.clone(), new_id.to_owned());
        self.retarget_fragments(name, id, new_id, &spelled, &mut gathered);
        Ok(gathered.finish())
    }

    /// Move files, each from its old name to its new: the edits to every
    /// link that points at a moved file, keeping its style (relative or
    /// from the root, the source's name or the page's `.html`, a
    /// directory, a `:LINE` suffix, its query and fragment), and to the
    /// relative links of the moved files themselves. The edits are to
    /// make before the files are moved, under their old names. To move a
    /// directory, move every file under it (see
    /// [`Workspace::files_under`]).
    ///
    /// # Errors
    ///
    /// When an old name is no file of the workspace, or a new name is
    /// taken by a file that does not move.
    pub fn rename_files(&self, moves: &[(&str, &str)]) -> Result<Rename, RenameError> {
        let mut renames: HashMap<&str, &str> = HashMap::new();
        for &(from, to) in moves {
            if !self.contains(from) {
                return Err(RenameError::NoSuchFile(from.to_owned()));
            }
            let to = to.trim_start_matches('/');
            if to.is_empty()
                || to.ends_with('/')
                || to.split('/').any(|part| matches!(part, "" | "." | ".."))
            {
                return Err(RenameError::Invalid(format!("{to} is not a file name")));
            }
            renames.insert(from, to);
        }
        for (&from, &to) in &renames {
            if from != to && self.contains(to) && !renames.contains_key(to) {
                return Err(RenameError::Taken(to.to_owned()));
            }
        }
        let mut gathered = Gathered::default();
        for (name, entry) in &self.files {
            let file = &entry.analysis;
            let from_moved = renames.get(name.as_str()).copied();
            let new_from = from_moved.unwrap_or(name);
            for (at, (link, target)) in file.links.iter().zip(&entry.targets).enumerate() {
                let Target::File { name: target, via } = target else {
                    continue;
                };
                let target_moved = renames.get(target.as_str()).copied();
                if target_moved.is_none() && from_moved.is_none() {
                    continue;
                }
                let Some(spelled) = link.destination_range.clone() else {
                    gathered.skip(name, at, link.range.clone());
                    continue;
                };
                let text = &file.text[spelled.clone()];
                let path_len = path_end(text);
                let old_path = &text[..path_len];
                let rooted = old_path.starts_with('/');
                if from_moved.is_some() && target_moved.is_none() && rooted {
                    continue;
                }
                let new_target = target_moved.unwrap_or(target);
                let Some(new_path) =
                    self.moved_path(old_path, *via, target, new_target, new_from, rooted)
                else {
                    gathered.skip(name, at, link.range.clone());
                    continue;
                };
                let pointy = spelled.start > 0
                    && file.text.as_bytes()[spelled.start - 1] == b'<'
                    && !matches!(link.syntax, LinkSyntax::Org);
                let org = matches!(link.syntax, LinkSyntax::Org);
                let written = spell_path(&new_path, old_path, pointy, org);
                if written != old_path {
                    gathered.edit(name, spelled.start..spelled.start + path_len, written);
                }
            }
        }
        Ok(gathered.finish())
    }

    /// The new path, in the style of `old_path`, of a link from the file
    /// now at `new_from` to `target`, which `via` named and which is now
    /// `new_target`. `None` when the old path cannot be read.
    fn moved_path(
        &self,
        old_path: &str,
        via: Via,
        target: &str,
        new_target: &str,
        new_from: &str,
        rooted: bool,
    ) -> Option<String> {
        let decoded = percent_decode(old_path)?;
        let named = match via {
            Via::Source => new_target.to_owned(),
            Via::Page => {
                if self.renamed_pages().contains_key(target) {
                    format!("{new_target}.html")
                } else {
                    page_path(new_target)
                }
            }
            Via::LineSuffix => {
                let suffix = &decoded[strip_line_suffix(&decoded)?.len()..];
                format!("{new_target}{suffix}")
            }
            Via::Directory => {
                if base_of(target) == base_of(new_target) {
                    let dir = dir_of(new_target);
                    let slash = decoded.ends_with('/');
                    let path = if rooted {
                        format!("/{dir}")
                    } else {
                        let relative = relative_path(new_from, &format!("{dir}/x"));
                        let relative = relative.strip_suffix('x').unwrap_or(&relative);
                        let relative = relative.strip_suffix('/').unwrap_or(relative);
                        if relative.is_empty() {
                            ".".to_owned()
                        } else {
                            relative.to_owned()
                        }
                    };
                    let mut path = path;
                    if slash && !path.ends_with('/') {
                        path.push('/');
                    }
                    return Some(path);
                }
                new_target.to_owned()
            }
        };
        if rooted {
            return Some(format!("/{named}"));
        }
        let relative = relative_path(new_from, &named);
        Some(
            if decoded.starts_with("./") && !relative.starts_with("../") {
                format!("./{relative}")
            } else {
                relative
            },
        )
    }

    /// [`Workspace::rename_files`] for one file.
    ///
    /// # Errors
    ///
    /// As [`Workspace::rename_files`].
    pub fn rename_file(&self, from: &str, to: &str) -> Result<Rename, RenameError> {
        self.rename_files(&[(from, to)])
    }
}

/// The spelling of a fragment at `range`.
fn fragment_spelling<'t>(text: &'t str, range: &Range<usize>) -> &'t str {
    &text[range.clone()]
}
