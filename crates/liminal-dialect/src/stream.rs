//! Reading an input a piece at a time.
//!
//! A dialect whose documents are runs of top-level nodes that do not depend
//! on each other, such as chess games or FEN records, can read its input as
//! a [`Stream`] of [`Piece`]s instead of all at once (see
//! [`crate::Dialect::stream`]). A piece holds whole top-level nodes and is
//! parsed on its own; it is then lowered, resolved and written as one of
//! the parts [`crate::Parsed::parts`] makes would be. So the memory a long
//! input takes is bounded by its longest node, not by the input, which may
//! be longer than memory or come through a pipe.
//!
//! [`Input`] reads the bytes as they are needed, checks that they are
//! UTF-8 and counts lines, so that a piece can say where each of its bytes
//! is in the whole input.

use std::io::Read;

use crate::line_index::{Encoding, LineCol, LineCounter, LineIndex};

/// A place in an input: a line and a column, both from 1, as `lim` prints
/// them. Lines and columns are counted as a [`LineIndex`] counts them, the
/// column in characters. These are the lines and columns of diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    /// The line.
    pub line: u64,
    /// The column.
    pub column: u64,
}

impl Place {
    /// The first character of an input.
    pub const START: Self = Self { line: 1, column: 1 };

    /// The place a [`LineCounter`] has counted to.
    fn counted(counter: LineCounter) -> Self {
        let (line, column) = counter.line_col();
        Self {
            line: line + 1,
            column: column + 1,
        }
    }

    /// The place `to` is at, in a text whose `from` is at this place.
    fn moved(self, from: LineCol, to: LineCol) -> Self {
        if to.line == from.line {
            Self {
                line: self.line,
                column: self.column + (to.column - from.column) as u64,
            }
        } else {
            Self {
                line: self.line + (to.line - from.line) as u64,
                column: to.column as u64 + 1,
            }
        }
    }
}

/// A diagnostic at its place in the whole input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    /// Which kind of problem it is.
    pub code: crate::Code,
    /// Its byte range in the whole input.
    pub range: std::ops::Range<u64>,
    /// Where the problem starts.
    pub place: Place,
    /// Where it ends.
    pub end: Place,
    /// What is wrong, in one sentence.
    pub message: String,
}

/// Part of an input: whole top-level nodes, and the text between them.
pub struct Piece {
    /// The byte offset of `text` in the input.
    pub offset: u64,
    /// The piece's text. It may start with a few bytes that come before
    /// the piece's own text, which the parser looked back at; nothing in the
    /// piece starts in them.
    pub text: String,
    /// The text parsed: its ranges are offsets into `text`. Its own
    /// [`crate::Parsed::diagnostics`] are this piece's, before any cap; the
    /// ones to report are in `diagnostics`.
    pub parsed: Box<dyn crate::Parsed>,
    /// The diagnostics to report now, in the order a parse of the whole
    /// input reports them: this piece's, and ones held back from earlier
    /// pieces, as many as the dialect's cap on diagnostics lets through.
    pub diagnostics: Vec<Located>,
    /// How many problems were found in this piece, reported now, later or
    /// not at all because of the cap.
    pub found: usize,
    /// Where the piece's own text starts in `text`.
    start: usize,
    /// The place of `text[start]`.
    origin: Place,
}

impl std::fmt::Debug for Piece {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Piece")
            .field("offset", &self.offset)
            .field("text", &self.text.len())
            .field("diagnostics", &self.diagnostics)
            .field("found", &self.found)
            .field("start", &self.start)
            .field("origin", &self.origin)
            .finish_non_exhaustive()
    }
}

impl Piece {
    /// A piece of `text`, found at `offset` of the input, whose own text
    /// starts at `start`, at `origin`; with no diagnostics yet.
    #[must_use]
    pub fn new(
        offset: u64,
        text: String,
        start: usize,
        origin: Place,
        parsed: Box<dyn crate::Parsed>,
    ) -> Self {
        Self {
            offset,
            text,
            parsed,
            diagnostics: Vec::new(),
            found: 0,
            start,
            origin,
        }
    }

    /// Places of offsets into the piece's text.
    #[must_use]
    pub fn places(&self) -> Places {
        let lines = LineIndex::of_part(&self.text);
        Places {
            start: self.start,
            from: lines.line_col(self.start, Encoding::Utf32),
            lines,
            origin: self.origin,
        }
    }
}

/// The places of offsets into a piece's text.
#[derive(Debug)]
pub struct Places {
    lines: LineIndex,
    /// Where the piece's own text starts, and its line and column in the
    /// piece's text.
    start: usize,
    from: LineCol,
    /// The place of `start` in the whole input.
    origin: Place,
}

impl Places {
    /// The place of byte offset `at` of the piece's text. An offset before
    /// the piece's own text is at its start; one past the end, at its end.
    #[must_use]
    pub fn of(&self, at: usize) -> Place {
        let to = self.lines.line_col(at.max(self.start), Encoding::Utf32);
        self.origin.moved(self.from, to)
    }
}

/// Why an input could not be read.
#[derive(Debug, thiserror::Error)]
pub enum StreamError {
    /// Reading failed.
    #[error(transparent)]
    Read(#[from] std::io::Error),
    /// The input starts with a UTF-16 byte order mark.
    #[error("the input is UTF-16")]
    Utf16,
    /// A byte that is not UTF-8, or a character cut off at the end.
    #[error("the input is not UTF-8 at {}:{} (byte 0x{byte:02X})", place.line, place.column)]
    NotUtf8 {
        /// Where.
        place: Place,
        /// The first byte that is not UTF-8.
        byte: u8,
    },
}

/// An input read a piece at a time.
pub trait Stream {
    /// The next piece, or `None` after the last. There is always at least
    /// one piece, so an empty input has one empty piece, as it has one
    /// empty part. Every diagnostic is given with the last piece at the
    /// latest.
    ///
    /// # Errors
    ///
    /// Fails if the input cannot be read or is not UTF-8. Nothing is read
    /// after that.
    fn next_piece(&mut self) -> Result<Option<Piece>, StreamError>;
}

/// How many bytes [`Input::fill`] reads at least, unless told otherwise:
/// as much as a pipe holds on Linux.
const BLOCK: usize = 64 << 10;

thread_local! {
    /// The most bytes an [`Input`] on this thread has held at once.
    static LARGEST: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The most bytes of text an [`Input`] on this thread has held at once,
/// since the last call. Tests read it to check that reading a long input
/// does not hold all of it.
#[must_use]
pub fn take_largest_input() -> usize {
    LARGEST.with(std::cell::Cell::take)
}

/// The bytes of an input, read as they are needed, as UTF-8 text. A reader
/// moves a cursor through the text ([`Input::advance`]); the text before
/// the cursor can be dropped when more is read ([`Input::fill`]), and
/// [`Input::place`] says where the cursor is in the whole input.
///
/// A leading byte order mark is kept in the text, and the cursor starts
/// after it.
pub struct Input<R> {
    reader: R,
    /// Bytes read that do not end a character yet.
    pending: Vec<u8>,
    /// The text read and not dropped.
    text: String,
    /// The byte offset of `text` in the input.
    offset: u64,
    /// The cursor.
    at: usize,
    /// The line and column of `text[at]`.
    counter: LineCounter,
    /// Whether the reader has nothing more.
    eof: bool,
    /// Whether nothing has been read yet.
    fresh: bool,
    /// How many bytes to read at least.
    block: usize,
}

impl<R> std::fmt::Debug for Input<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Input")
            .field("text", &self.text.len())
            .field("offset", &self.offset)
            .field("at", &self.at)
            .field("place", &Place::counted(self.counter))
            .field("eof", &self.eof)
            .finish_non_exhaustive()
    }
}

impl<R: Read> Input<R> {
    /// An input that reads from `reader`, a megabyte or more at a time.
    /// Nothing is read yet.
    pub fn new(reader: R) -> Self {
        Self::with_block(reader, BLOCK)
    }

    /// An input that reads from `reader` at least `block` bytes at a time,
    /// or at least one: a small block tests what happens where reads end.
    pub fn with_block(reader: R, block: usize) -> Self {
        Self {
            reader,
            pending: Vec::new(),
            text: String::new(),
            offset: 0,
            at: 0,
            counter: LineCounter::START,
            eof: false,
            fresh: true,
            block: block.max(1),
        }
    }

    /// The text read and not dropped.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The byte offset of [`Input::text`] in the input.
    #[must_use]
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// The cursor, an offset into [`Input::text`].
    #[must_use]
    pub fn at(&self) -> usize {
        self.at
    }

    /// The place of the cursor in the input.
    #[must_use]
    pub fn place(&self) -> Place {
        Place::counted(self.counter)
    }

    /// Whether all of the input is in [`Input::text`].
    #[must_use]
    pub fn ended(&self) -> bool {
        self.eof && self.pending.is_empty() && !self.fresh
    }

    /// Move the cursor forward to `to`, a character boundary of the text.
    pub fn advance(&mut self, to: usize) {
        let to = to.clamp(self.at, self.text.len());
        self.counter.count(&self.text[self.at..to]);
        self.at = to;
    }

    /// Drop the text before `keep`, which may not be after the cursor, and
    /// read more: at least as much as is left, so that reading a long node
    /// again each time more is read takes time in proportion to its length.
    /// Nothing is read once the input has ended.
    ///
    /// # Errors
    ///
    /// Fails if the reader does, if the input starts with a UTF-16 byte
    /// order mark, or if it is not UTF-8.
    pub fn fill(&mut self, keep: usize) -> Result<(), StreamError> {
        let keep = keep.min(self.at);
        self.text.drain(..keep);
        self.at -= keep;
        self.offset += keep as u64;
        if self.eof {
            self.fresh = false;
            return Ok(());
        }
        // The first two bytes say whether the input is UTF-16.
        let want = self
            .block
            .max(self.text.len())
            .max(if self.fresh { 2 } else { 1 });
        let old = self.pending.len();
        self.pending.resize(old + want, 0);
        let mut got = old;
        while got < old + want {
            match self.reader.read(&mut self.pending[got..]) {
                Ok(0) => {
                    self.eof = true;
                    break;
                }
                Ok(read) => got += read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => {
                    self.pending.truncate(old);
                    return Err(error.into());
                }
            }
        }
        self.pending.truncate(got);
        if self.fresh {
            self.fresh = false;
            if self.pending.starts_with(&[0xFF, 0xFE]) || self.pending.starts_with(&[0xFE, 0xFF]) {
                return Err(StreamError::Utf16);
            }
        }
        let error = match std::str::from_utf8(&self.pending) {
            Ok(text) => {
                self.text.push_str(text);
                self.pending.clear();
                None
            }
            Err(error) => {
                let valid = error.valid_up_to();
                self.text
                    .push_str(std::str::from_utf8(&self.pending[..valid]).unwrap_or_default());
                let byte = self.pending[valid];
                self.pending.drain(..valid);
                (error.error_len().is_some() || self.eof).then_some(byte)
            }
        };
        if self.offset == 0 && self.at == 0 && self.text.starts_with('\u{feff}') {
            self.at = '\u{feff}'.len_utf8();
        }
        LARGEST.with(|largest| {
            largest.set(
                largest
                    .get()
                    .max(self.text.capacity() + self.pending.capacity()),
            );
        });
        match error {
            Some(byte) => Err(StreamError::NotUtf8 {
                place: {
                    let mut counter = self.counter;
                    counter.count(&self.text[self.at..]);
                    Place::counted(counter)
                },
                byte,
            }),
            None => Ok(()),
        }
    }

    /// Read until at least `bytes` bytes of text follow the cursor, or the
    /// input has ended, dropping the text before `keep` (see
    /// [`Input::fill`]).
    ///
    /// # Errors
    ///
    /// As [`Input::fill`].
    pub fn ensure(&mut self, keep: usize, bytes: usize) -> Result<(), StreamError> {
        let mut keep = keep;
        while self.text.len() - self.at < bytes && !self.ended() {
            self.fill(keep)?;
            keep = 0;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reader that gives at most `step` bytes at a time.
    struct Trickle<'a> {
        bytes: &'a [u8],
        step: usize,
    }

    impl Read for Trickle<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.step.min(buf.len()).min(self.bytes.len());
            buf[..n].copy_from_slice(&self.bytes[..n]);
            self.bytes = &self.bytes[n..];
            Ok(n)
        }
    }

    fn read_all(bytes: &[u8], step: usize) -> Result<(String, Place), StreamError> {
        let mut input = Input::with_block(Trickle { bytes, step }, step);
        let mut text = String::new();
        loop {
            input.ensure(input.at(), 1)?;
            if input.ended() && input.at() == input.text().len() {
                break;
            }
            let end = input.text().len();
            text.push_str(&input.text()[input.at()..end]);
            input.advance(end);
        }
        Ok((text, input.place()))
    }

    #[test]
    fn text_comes_whole_however_it_is_read() {
        let source = "a\u{e9}b\n\u{1F600}x\r\ny";
        for step in [1, 2, 3, 7, 1000] {
            let (text, place) = read_all(source.as_bytes(), step).unwrap();
            assert_eq!(text, source, "{step}");
            assert_eq!(place, Place { line: 3, column: 2 }, "{step}");
        }
        let (text, place) = read_all(b"\xef\xbb\xbfab\nc", 1).unwrap();
        assert_eq!(text, "ab\nc", "the cursor starts after a byte order mark");
        assert_eq!(place, Place { line: 2, column: 2 });
        assert_eq!(read_all(b"", 1).unwrap(), (String::new(), Place::START));
    }

    #[test]
    fn bytes_that_are_not_utf8_are_placed() {
        let place = |bytes: &[u8], step| match read_all(bytes, step) {
            Err(StreamError::NotUtf8 { place, byte }) => (place.line, place.column, byte),
            other => panic!("{other:?}"),
        };
        for step in [1, 2, 5, 1000] {
            assert_eq!(place(b"caf\xe9\n", step), (1, 4, 0xE9), "{step}");
            assert_eq!(place(b"# T\n\nline \xc3\xa9 \xff", step), (3, 8, 0xFF));
            assert_eq!(place(b"\xef\xbb\xbfab\x80", step), (1, 3, 0x80));
            assert_eq!(place(b"ab\xc3", step), (1, 3, 0xC3), "cut off at the end");
        }
        for bytes in [&b"\xff\xfe[\x00"[..], b"\xfe\xff\x00["] {
            assert!(matches!(read_all(bytes, 1), Err(StreamError::Utf16)));
        }
    }

    struct Nothing;

    impl crate::SyntaxNode for Nothing {
        fn span(&self) -> std::ops::Range<usize> {
            0..0
        }
        fn children(&self) -> &[Self] {
            &[]
        }
        fn form(&self) -> crate::Form<'_> {
            crate::Form::Literal("")
        }
    }

    impl crate::Parsed for Nothing {
        fn outline(&self) -> String {
            String::new()
        }
        fn diagnostics(&self) -> Vec<crate::Diagnostic> {
            Vec::new()
        }
        fn lower(
            &self,
            basis: crate::SourceBasis,
            source_len: u64,
            embed: &crate::EmbedLower<'_>,
        ) -> Result<crate::HirDocument, crate::HirError> {
            crate::lower_tree::<Nothing>(&[], basis, source_len, embed)
        }
    }

    #[test]
    fn places_count_from_the_piece_origin() {
        let origin = Place { line: 7, column: 3 };
        let piece = Piece::new(100, "x[a\n\u{e9}b".to_owned(), 1, origin, Box::new(Nothing));
        let places = piece.places();
        assert_eq!(places.of(1), origin);
        assert_eq!(places.of(0), origin, "before the piece's own text");
        assert_eq!(places.of(3), Place { line: 7, column: 5 });
        assert_eq!(places.of(4), Place { line: 8, column: 1 });
        assert_eq!(places.of(6), Place { line: 8, column: 2 });
        assert_eq!(places.of(2), Place { line: 7, column: 4 }, "backwards");
        assert_eq!(places.of(99), Place { line: 8, column: 3 }, "past the end");
    }
}
