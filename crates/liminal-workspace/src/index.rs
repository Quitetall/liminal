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
    /// [`crate::FileAnalysis::cites`], at its key.
    Cite(usize),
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
    pub fn new(mut items: Vec<(Range<usize>, Item)>) -> Self {
        items
            .sort_by(|(a, x), (b, y)| a.start.cmp(&b.start).then(b.end.cmp(&a.end)).then(x.cmp(y)));
        let mut entries: Vec<Entry> = Vec::with_capacity(items.len());
        let mut open: Vec<u32> = Vec::new();
        for (range, item) in items {
            while open.last().is_some_and(|&at| {
                entries[at as usize].range.end <= range.start
                    && entries[at as usize].range.start < range.start
            }) {
                open.pop();
            }
            let at = u32::try_from(entries.len()).unwrap_or(u32::MAX);
            entries.push(Entry {
                range,
                item,
                parent: open.last().copied(),
            });
            open.push(at);
        }
        Self { entries }
    }

    /// The items whose range holds `offset` (`start <= offset < end`),
    /// innermost first.
    #[must_use]
    pub fn at(&self, offset: usize) -> Vec<Item> {
        let mut found = Vec::new();
        let last = self
            .entries
            .partition_point(|entry| entry.range.start <= offset);
        let mut cursor = last.checked_sub(1);
        while let Some(at) = cursor {
            let entry = &self.entries[at];
            if entry.range.contains(&offset) {
                found.push(entry.item);
            }
            cursor = entry.parent.map(|parent| parent as usize);
        }
        found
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_innermost_item_comes_first() {
        let index = PositionIndex::new(vec![
            (10..20, Item::Link(1)),
            (0..30, Item::Heading(0)),
            (12..14, Item::FootnoteReference(0)),
            (22..25, Item::Link(2)),
            (40..50, Item::CodeBlock(0)),
        ]);
        assert_eq!(
            index.at(13),
            [Item::FootnoteReference(0), Item::Link(1), Item::Heading(0)]
        );
        assert_eq!(index.at(15), [Item::Link(1), Item::Heading(0)]);
        assert_eq!(index.at(21), [Item::Heading(0)]);
        assert_eq!(index.at(22), [Item::Link(2), Item::Heading(0)]);
        assert_eq!(index.at(30), []);
        assert_eq!(index.at(45), [Item::CodeBlock(0)]);
        assert_eq!(index.at(50), []);
        assert_eq!(index.len(), 5);
    }

    #[test]
    fn empty_ranges_hold_nothing() {
        let index = PositionIndex::new(vec![(5..5, Item::Link(0)), (0..10, Item::Heading(0))]);
        assert_eq!(index.at(5), [Item::Heading(0)]);
    }
}
