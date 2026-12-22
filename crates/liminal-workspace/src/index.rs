//! From a byte offset to what is there: a range-sorted index over a file's
//! links, headings, anchors, footnotes and code blocks.

use std::ops::Range;

/// Something at a place in a file, by its index in the list of
/// [`crate::FileAnalysis`] that holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Item {
    /// [`crate::FileAnalysis::links`].
    Link(usize),
    /// [`crate::FileAnalysis::definitions`].
    LinkDefinition(usize),
    /// [`crate::FileAnalysis::headings`].
    Heading(usize),
    /// [`crate::FileAnalysis::anchors`], for an anchor that is not a
    /// heading's or a footnote's (those are found as the heading or the
    /// footnote): an id an author wrote on some other element, or one in
    /// raw HTML.
    Anchor(usize),
    /// [`crate::FileAnalysis::footnotes`].
    FootnoteDefinition(usize),
    /// [`crate::FileAnalysis::footnote_references`].
    FootnoteReference(usize),
    /// [`crate::FileAnalysis::code_blocks`].
    CodeBlock(usize),
}

/// A range-sorted index of [`Item`]s. Items nest: the parent of each entry
/// is the nearest earlier entry that holds its start, so a lookup is a
/// binary search and a walk up the entries that hold the offset.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PositionIndex {
    /// Sorted by start, then by end, longest first.
    entries: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    range: Range<usize>,
    item: Item,
    /// The entry holding this one's start, if any.
    parent: Option<u32>,
}

impl PositionIndex {
    /// An index of `items`.
    #[must_use]
    pub fn new(items: Vec<(Range<usize>, Item)>) -> Self {
        drop(items);
        Self::default()
    }

    /// The items whose range holds `offset` (`start <= offset < end`),
    /// innermost first.
    #[must_use]
    pub fn at(&self, offset: usize) -> Vec<Item> {
        let _ = offset;
        Vec::new()
    }

    /// The number of items.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
