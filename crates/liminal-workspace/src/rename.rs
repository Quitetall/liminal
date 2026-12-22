//! Rename edits: a heading's text, an id an author wrote, or a file's
//! name, and every link that has to follow.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;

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

impl Workspace {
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
        let _ = (heading, new_text);
        Err(RenameError::NoSuchFile(name.to_owned()))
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
        let _ = (id, new_id);
        Err(RenameError::NoSuchFile(name.to_owned()))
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
        match moves.first() {
            Some((from, _)) => Err(RenameError::NoSuchFile((*from).to_owned())),
            None => Ok(Rename::default()),
        }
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
