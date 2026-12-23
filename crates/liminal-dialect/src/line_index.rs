//! Lines and columns of byte offsets in a text, and back.
//!
//! A [`LineIndex`] is made once for a text and then answers both ways: the
//! line and column of a byte offset, and the byte offset of a line and
//! column. A column is counted in one of three [`Encoding`]s: bytes of
//! UTF-8, code units of UTF-16 (what the Language Server Protocol uses by
//! default) or characters (UTF-32, what `lim` prints).
//!
//! The rules, the same everywhere Liminal says where something is:
//!
//! - A line ends at `\n`, at `\r\n` or at a `\r` not followed by `\n`, as
//!   in CommonMark and the Language Server Protocol. The line ending is not
//!   part of the line's columns.
//! - A leading byte order mark (U+FEFF, see [`crate::text_start`]) is not
//!   a column: the first line starts after it.
//! - Lines and columns count from 0. [`LineCol::one_based`] gives the
//!   numbers `lim` prints, which count from 1.
//!
//! [`LineCounter`] counts by the same rules as text goes by, for an input
//! that is never whole in memory (see [`crate::stream`]).

/// How a column is counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Encoding {
    /// Bytes of UTF-8.
    Utf8,
    /// Code units of UTF-16: one for a character up to U+FFFF, two for one
    /// above it. The Language Server Protocol's default.
    Utf16,
    /// Characters (Unicode scalar values): the columns `lim` prints.
    Utf32,
}

impl Encoding {
    /// How many code units a character of `len` UTF-8 bytes takes.
    fn units(self, len: usize) -> usize {
        match self {
            Self::Utf8 => len,
            Self::Utf16 => {
                if len == 4 {
                    2
                } else {
                    1
                }
            }
            Self::Utf32 => 1,
        }
    }
}

/// A line and a column, both counted from 0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LineCol {
    /// The line, from 0.
    pub line: usize,
    /// The column, from 0, in the [`Encoding`] it was asked for in.
    pub column: usize,
}

impl LineCol {
    /// The line and column counted from 1, as `lim` prints them in
    /// `path:line:column`.
    #[must_use]
    pub fn one_based(self) -> (usize, usize) {
        (self.line + 1, self.column + 1)
    }
}

/// A character of more than one UTF-8 byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Wide {
    /// Its byte offset in the text.
    start: usize,
    /// Its UTF-8 length: 2, 3 or 4.
    len: u8,
}

impl Wide {
    fn end(self) -> usize {
        self.start + usize::from(self.len)
    }
}

/// The lines of one text, for turning byte offsets into lines and columns
/// and back. It holds the start and end of every line and the place of
/// every character of more than one byte, not the text itself, so it can
/// be kept beside the text.
///
/// Every lookup takes the time of a binary search, plus the number of
/// characters of more than one byte on the line before the place looked
/// up; on an ASCII line, none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineIndex {
    /// The byte offset where each line starts. There is always one line.
    starts: Vec<usize>,
    /// The byte offset where each line's text ends, before its line ending.
    ends: Vec<usize>,
    /// Every character of more than one byte, in order.
    wide: Vec<Wide>,
    /// Where the text starts: after a leading byte order mark, if there is
    /// one.
    first: usize,
    /// The length of the text in bytes.
    len: usize,
}

impl LineIndex {
    /// The lines of `text`, a whole text: a leading byte order mark is not
    /// a column.
    #[must_use]
    pub fn new(text: &str) -> Self {
        Self::from(text, crate::text_start(text))
    }

    /// The lines of `text` that is part of a longer text and not its start,
    /// such as a piece of a stream: a leading U+FEFF is a character like
    /// any other.
    #[must_use]
    pub fn of_part(text: &str) -> Self {
        Self::from(text, 0)
    }

    fn from(text: &str, first: usize) -> Self {
        let bytes = text.as_bytes();
        let mut starts = vec![first];
        let mut ends = Vec::new();
        let mut wide = Vec::new();
        let mut at = first;
        while at < bytes.len() {
            match bytes[at] {
                b'\n' => {
                    ends.push(at);
                    at += 1;
                    starts.push(at);
                }
                b'\r' => {
                    ends.push(at);
                    at += if bytes.get(at + 1) == Some(&b'\n') {
                        2
                    } else {
                        1
                    };
                    starts.push(at);
                }
                byte if byte < 0x80 => at += 1,
                byte => {
                    // The first byte of a character says its length.
                    let len: u8 = if byte >= 0xF0 {
                        4
                    } else if byte >= 0xE0 {
                        3
                    } else {
                        2
                    };
                    wide.push(Wide { start: at, len });
                    at += usize::from(len);
                }
            }
        }
        ends.push(bytes.len());
        Self {
            starts,
            ends,
            wide,
            first,
            len: bytes.len(),
        }
    }

    /// How many lines the text has: one more than it has line endings, so
    /// an empty text has one line, and a text that ends with a line ending
    /// has an empty last line.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    /// The byte range of the text of line `line`, without its line ending,
    /// or `None` past the last line.
    #[must_use]
    pub fn line(&self, line: usize) -> Option<std::ops::Range<usize>> {
        Some(*self.starts.get(line)?..self.ends[line])
    }

    /// The line and column of byte offset `offset`, the column counted in
    /// `encoding`.
    ///
    /// An offset is clamped to the text: one past the end is at the end,
    /// and one inside a leading byte order mark is at the start of the
    /// first line. An offset inside a character is taken as the start of
    /// that character, and one between the `\r` and the `\n` of a line
    /// ending as the end of the line.
    #[must_use]
    pub fn line_col(&self, offset: usize, encoding: Encoding) -> LineCol {
        let offset = offset.clamp(self.first, self.len);
        let line = self.starts.partition_point(|&start| start <= offset) - 1;
        let mut offset = offset.min(self.ends[line]);
        // The characters of the line before the offset, and one that holds
        // it.
        let from = self
            .wide
            .partition_point(|wide| wide.start < self.starts[line]);
        let to = self.wide.partition_point(|wide| wide.start < offset);
        let before = &self.wide[from..to];
        if let Some(last) = before.last()
            && last.end() > offset
        {
            offset = last.start;
        }
        let mut column = offset - self.starts[line];
        for wide in before.iter().filter(|wide| wide.start < offset) {
            column -= usize::from(wide.len) - encoding.units(usize::from(wide.len));
        }
        LineCol { line, column }
    }

    /// The byte offset of `at`, its column counted in `encoding`.
    ///
    /// A line past the last is the end of the text, and a column past the
    /// end of its line is the end of the line, before its line ending. A
    /// column inside a character (a byte of UTF-8 that does not start one,
    /// or the second code unit of a UTF-16 surrogate pair) is the start of
    /// that character.
    #[must_use]
    pub fn offset(&self, at: LineCol, encoding: Encoding) -> usize {
        let Some(line) = self.line(at.line) else {
            return self.len;
        };
        let from = self.wide.partition_point(|wide| wide.start < line.start);
        let mut offset = line.start;
        let mut units = 0;
        for wide in self.wide[from..]
            .iter()
            .take_while(|wide| wide.start < line.end)
        {
            // ASCII up to the character, one unit a byte.
            let gap = wide.start - offset;
            if at.column - units <= gap {
                return offset + (at.column - units);
            }
            units += gap;
            let width = encoding.units(usize::from(wide.len));
            if at.column - units < width {
                return wide.start;
            }
            units += width;
            offset = wide.end();
        }
        offset + (at.column - units).min(line.end - offset)
    }
}

/// Lines and columns counted as text goes by, by the rules of a
/// [`LineIndex`], with the column in characters: for an input read a part
/// at a time and never whole. Give it the text after any leading byte
/// order mark.
///
/// The parts may be cut anywhere between characters, even between the `\r`
/// and the `\n` of a line ending: a `\r` starts a new line at once, and a
/// `\n` right after it adds none. So the place between the two is the start
/// of the next line, where a [`LineIndex`] says the end of the line before.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LineCounter {
    line: u64,
    column: u64,
    /// Whether the last character counted was `\r`.
    after_cr: bool,
}

impl LineCounter {
    /// The start of a text.
    pub const START: Self = Self {
        line: 0,
        column: 0,
        after_cr: false,
    };

    /// Count `text`, which comes right after what was counted before.
    pub fn count(&mut self, text: &str) {
        for &byte in text.as_bytes() {
            match byte {
                b'\n' if self.after_cr => {}
                b'\n' | b'\r' => {
                    self.line += 1;
                    self.column = 0;
                }
                // Each byte that starts a character.
                byte if byte & 0xC0 != 0x80 => self.column += 1,
                _ => {}
            }
            self.after_cr = byte == b'\r';
        }
    }

    /// The line and column, from 0, after what has been counted.
    #[must_use]
    pub fn line_col(self) -> (u64, u64) {
        (self.line, self.column)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const ALL: [Encoding; 3] = [Encoding::Utf8, Encoding::Utf16, Encoding::Utf32];

    fn lc(line: usize, column: usize) -> LineCol {
        LineCol { line, column }
    }

    #[test]
    fn lines_end_at_lf_crlf_and_a_lone_cr() {
        let index = LineIndex::new("a\nb\r\nc\rd");
        assert_eq!(index.line_count(), 4);
        assert_eq!(index.line(0), Some(0..1));
        assert_eq!(index.line(1), Some(2..3));
        assert_eq!(index.line(2), Some(5..6));
        assert_eq!(index.line(3), Some(7..8));
        assert_eq!(index.line(4), None);
        for (offset, place) in [(0, lc(0, 0)), (2, lc(1, 0)), (5, lc(2, 0)), (7, lc(3, 0))] {
            assert_eq!(index.line_col(offset, Encoding::Utf32), place, "{offset}");
        }
        assert_eq!(
            index.line_col(4, Encoding::Utf32),
            lc(1, 1),
            "between \\r and \\n is the end of the line"
        );
        assert_eq!(LineIndex::new("").line_count(), 1);
        assert_eq!(LineIndex::new("a\n").line_count(), 2, "an empty last line");
        assert_eq!(LineIndex::new("\r\r\n\n").line_count(), 4);
    }

    #[test]
    fn columns_count_in_each_encoding() {
        // é is 2 bytes, 中 3 and 😀 4 (two UTF-16 units).
        let text = "xé中😀y";
        let index = LineIndex::new(text);
        let y = text.find('y').unwrap();
        assert_eq!(index.line_col(y, Encoding::Utf8), lc(0, 10));
        assert_eq!(index.line_col(y, Encoding::Utf16), lc(0, 5));
        assert_eq!(index.line_col(y, Encoding::Utf32), lc(0, 4));
        for encoding in ALL {
            let place = index.line_col(y, encoding);
            assert_eq!(index.offset(place, encoding), y, "{encoding:?}");
        }
    }

    #[test]
    fn offsets_are_clamped() {
        let text = "ab\n\u{e9}x";
        let index = LineIndex::new(text);
        assert_eq!(
            index.line_col(99, Encoding::Utf32),
            lc(1, 2),
            "past the end"
        );
        assert_eq!(
            index.line_col(4, Encoding::Utf32),
            lc(1, 0),
            "inside a character"
        );
        assert_eq!(index.line_col(4, Encoding::Utf8), lc(1, 0));
        assert_eq!(index.offset(lc(0, 99), Encoding::Utf32), 2, "past the line");
        assert_eq!(
            index.offset(lc(9, 0), Encoding::Utf32),
            text.len(),
            "past the text"
        );
        assert_eq!(
            index.offset(lc(1, 1), Encoding::Utf8),
            3,
            "inside a character"
        );
        let index = LineIndex::new("😀a");
        assert_eq!(
            index.offset(lc(0, 1), Encoding::Utf16),
            0,
            "a surrogate pair"
        );
        assert_eq!(index.offset(lc(0, 2), Encoding::Utf16), 4);
    }

    #[test]
    fn a_byte_order_mark_is_not_a_column() {
        let index = LineIndex::new("\u{feff}ab\nc");
        assert_eq!(index.line_col(3, Encoding::Utf32), lc(0, 0));
        assert_eq!(index.line_col(4, Encoding::Utf32), lc(0, 1));
        assert_eq!(
            index.line_col(0, Encoding::Utf32),
            lc(0, 0),
            "inside the mark"
        );
        assert_eq!(index.line_col(6, Encoding::Utf32), lc(1, 0));
        assert_eq!(index.offset(lc(0, 0), Encoding::Utf16), 3);
        assert_eq!(index.line(0), Some(3..5));
        let part = LineIndex::of_part("\u{feff}ab");
        assert_eq!(
            part.line_col(3, Encoding::Utf32),
            lc(0, 1),
            "a part keeps it"
        );
        assert_eq!(part.line_col(3, Encoding::Utf8), lc(0, 3));
    }

    #[test]
    fn one_based_is_what_lim_prints() {
        assert_eq!(lc(0, 0).one_based(), (1, 1));
        assert_eq!(lc(2, 7).one_based(), (3, 8));
    }

    #[test]
    fn the_counter_counts_as_the_index_does() {
        let mut counter = LineCounter::START;
        counter.count("a\u{e9}b\n\u{1F600}x\r");
        assert_eq!(counter.line_col(), (2, 0), "a \\r ends a line at once");
        counter.count("\ny");
        assert_eq!(counter.line_col(), (2, 1), "and a \\n after it adds none");
        counter.count("\r\rz");
        assert_eq!(counter.line_col(), (4, 1));
    }

    /// The line and column of every character boundary of `text` by a
    /// count of the characters before it, with the column in `encoding`.
    fn by_counting(text: &str, encoding: Encoding) -> Vec<(usize, LineCol)> {
        let first = crate::text_start(text);
        let mut places = Vec::new();
        let (mut line, mut column) = (0, 0);
        let mut chars = text[first..].char_indices().peekable();
        while let Some((at, c)) = chars.next() {
            places.push((first + at, lc(line, column)));
            match c {
                '\n' => (line, column) = (line + 1, 0),
                '\r' => {
                    if let Some((at, _)) = chars.next_if(|&(_, c)| c == '\n') {
                        // Between the two: the end of the line.
                        places.push((first + at, lc(line, column)));
                    }
                    (line, column) = (line + 1, 0);
                }
                c => column += encoding.units(c.len_utf8()),
            }
        }
        places.push((text.len(), lc(line, column)));
        places
    }

    fn texts() -> impl Strategy<Value = String> {
        let pieces = prop_oneof![
            Just("a"),
            Just(" "),
            Just("\u{e9}"),
            Just("\u{4e2d}"),
            Just("\u{1F600}"),
            Just("\n"),
            Just("\r"),
            Just("\r\n"),
            Just("\u{feff}"),
        ];
        prop_oneof![
            prop::collection::vec(pieces, 0..40).prop_map(|pieces| pieces.concat()),
            any::<String>(),
        ]
    }

    proptest! {
        #[test]
        fn lookups_agree_with_counting(text in texts()) {
            let index = LineIndex::new(&text);
            for encoding in ALL {
                for (offset, place) in by_counting(&text, encoding) {
                    prop_assert_eq!(index.line_col(offset, encoding), place, "{:?} {}", encoding, offset);
                }
            }
        }

        #[test]
        fn offsets_round_trip(text in texts()) {
            let index = LineIndex::new(&text);
            let crlf = |at: usize| at > 0 && text.as_bytes()[at - 1] == b'\r' && text.as_bytes().get(at) == Some(&b'\n');
            for encoding in ALL {
                for offset in (crate::text_start(&text)..=text.len()).filter(|&at| text.is_char_boundary(at) && !crlf(at)) {
                    let place = index.line_col(offset, encoding);
                    prop_assert_eq!(index.offset(place, encoding), offset, "{:?} {:?}", encoding, place);
                }
            }
        }

        #[test]
        fn places_round_trip(text in texts(), line in 0usize..50, column in 0usize..50) {
            let index = LineIndex::new(&text);
            for encoding in ALL {
                let offset = index.offset(LineCol { line, column }, encoding);
                prop_assert!(text.is_char_boundary(offset));
                let place = index.line_col(offset, encoding);
                prop_assert_eq!(index.offset(place, encoding), offset);
                if line < index.line_count() {
                    prop_assert_eq!(place.line, line);
                    prop_assert!(place.column <= column);
                }
            }
        }

        #[test]
        fn the_counter_agrees_however_the_text_is_cut(text in texts(), cuts in prop::collection::vec(any::<prop::sample::Index>(), 0..6)) {
            let start = crate::text_start(&text);
            let index = LineIndex::new(&text);
            let mut cuts: Vec<usize> = cuts
                .iter()
                .map(|cut| start + cut.index(text.len() - start + 1))
                .filter(|&at| text.is_char_boundary(at))
                .collect();
            cuts.sort_unstable();
            cuts.push(text.len());
            let mut counter = LineCounter::START;
            let mut at = start;
            for cut in cuts {
                counter.count(&text[at..cut]);
                at = cut;
                let bytes = text.as_bytes();
                let between = cut > 0 && bytes[cut - 1] == b'\r' && bytes.get(cut) == Some(&b'\n');
                if !between {
                    let place = index.line_col(cut, Encoding::Utf32);
                    prop_assert_eq!(counter.line_col(), (place.line as u64, place.column as u64));
                }
            }
        }
    }
}
