//! Reading PGN a few games at a time, and FEN a few records at a time (see
//! [`liminal_dialect::stream`]), so that a database dump of any length is
//! read in memory bounded by its longest game or line.
//!
//! Each piece is read by the same code as a whole file, and gives the same
//! games or records, the same diagnostics and the same cap on them.

use std::io::Read;

use liminal_dialect::Diagnostic;
use liminal_dialect::stream::{Input, Located, Piece, Place, Stream, StreamError};

use crate::fen::{self, Capped, MAX_DIAGNOSTICS, MORE};
use crate::{Document, pgn};

/// The start of the character before `at`, or `at` at the start of `text`.
fn before(text: &str, at: usize) -> usize {
    text[..at].char_indices().next_back().map_or(at, |(i, _)| i)
}

/// `diagnostics`, at offsets into `piece`'s text, with their offsets in the
/// input and their places.
fn locate(piece: &Piece, diagnostics: Vec<Diagnostic>) -> Vec<(u64, Located)> {
    let places = piece.places();
    diagnostics
        .into_iter()
        .map(|diagnostic| {
            let range = diagnostic.range;
            let located = Located {
                code: diagnostic.code,
                range: piece.offset + range.start as u64..piece.offset + range.end as u64,
                place: places.of(range.start),
                end: places.of(range.end),
                message: diagnostic.message,
            };
            (piece.offset + range.start as u64, located)
        })
        .collect()
}

/// The next piece, without its document yet, and the document.
type Next = Option<(Piece, Document)>;

fn nothing() -> Document {
    Document {
        nodes: Vec::new(),
        diagnostics: Vec::new(),
    }
}

/// How far a stream has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Progress {
    /// No piece has been given.
    Start,
    /// A piece has been given, and more may come.
    Going,
    /// The last piece has been given.
    Done,
}

/// A PGN input, a piece of whole games at a time.
pub(crate) struct Games<R> {
    input: Input<R>,
    size: usize,
    /// Whether a variation nested too deep has been reported: only the
    /// first in a file is.
    nesting: bool,
    /// Diagnostics found and not given yet, with their offsets in the
    /// input. A whole file's are given in the order found unless there are
    /// more than [`MAX_DIAGNOSTICS`]; then the first of them in source
    /// order are given, so they are held until that is known.
    held: Vec<(u64, Located)>,
    /// Whether there were more than [`MAX_DIAGNOSTICS`], so the ones to
    /// give have been given and no more will be.
    capped: bool,
    progress: Progress,
}

impl<R: Read> Games<R> {
    /// Pieces of about `size` bytes, read at least `block` bytes at a time.
    pub(crate) fn new(reader: R, size: usize, block: Option<usize>) -> Self {
        Self {
            input: match block {
                Some(block) => Input::with_block(reader, block),
                None => Input::new(reader),
            },
            size,
            nesting: false,
            held: Vec::new(),
            capped: false,
            progress: Progress::Start,
        }
    }

    /// Hold `found`, the diagnostics of `piece`, and give the piece those
    /// whose order is now known, as `pgn::parse` caps a whole file's.
    fn give(&mut self, piece: &mut Piece, found: Vec<Diagnostic>, last: bool) {
        piece.found = found.len();
        if !self.capped {
            self.held.extend(locate(piece, found));
            if self.held.len() > MAX_DIAGNOSTICS {
                // A later piece's diagnostics all come after these.
                self.held.sort_by_key(|(at, _)| *at);
                self.held.truncate(MAX_DIAGNOSTICS + 1);
                if let Some((_, first_left_out)) = self.held.last_mut() {
                    first_left_out.code = liminal_dialect::Code::MoreProblems;
                    MORE.clone_into(&mut first_left_out.message);
                }
                self.capped = true;
            }
        }
        if last || self.capped {
            // In source order, as `pgn::parse` gives a whole file's.
            self.held.sort_by_key(|(at, _)| *at);
            piece
                .diagnostics
                .extend(self.held.drain(..).map(|(_, located)| located));
        }
    }

    /// The next piece, with its document beside it.
    fn read(&mut self) -> Result<Next, StreamError> {
        if self.progress == Progress::Done {
            return Ok(None);
        }
        let keep = before(self.input.text(), self.input.at());
        self.input.ensure(keep, self.size.max(1))?;
        let mut games = Vec::new();
        let mut found = Vec::new();
        // Where the piece's text starts, where its first game starts and
        // where reading its last game stopped.
        let mut span: Option<(usize, usize, usize)> = None;
        let mut origin = Place::START;
        loop {
            let text = self.input.text();
            let from = span.map_or(self.input.at(), |(.., end)| end);
            let game = from
                + text[from..]
                    .bytes()
                    .take_while(u8::is_ascii_whitespace)
                    .count();
            let ended = self.input.ended();
            if game == text.len() && (span.is_some() || ended) {
                break;
            }
            if game < text.len() {
                // The character before the game is read too: whether the
                // game starts a line depends on it.
                let first = span.map_or_else(|| before(text, game), |(first, ..)| first);
                let mut nesting = self.nesting;
                let (node, diagnostics, end) =
                    pgn::game_at(&text[first..], game - first, &mut nesting);
                let end = first + end;
                // A game read to the end of the text so far may go on.
                if end < text.len() || ended {
                    self.nesting = nesting;
                    if span.is_none() {
                        self.input.advance(game);
                        origin = self.input.place();
                    }
                    games.push(node);
                    found.extend(diagnostics);
                    span = Some((first, span.map_or(game, |(_, start, _)| start), end));
                    if end - first >= self.size {
                        break;
                    }
                    continue;
                }
                if span.is_some() {
                    break;
                }
            }
            self.input.advance(game);
            let keep = before(self.input.text(), game);
            self.input.fill(keep)?;
        }
        let Some((first, start, end)) = span else {
            // Only whitespace was left.
            let given = self.progress == Progress::Going;
            self.progress = Progress::Done;
            if given && self.held.is_empty() {
                return Ok(None);
            }
            let offset = self.input.offset() + self.input.at() as u64;
            let place = self.input.place();
            let mut piece = Piece::new(offset, String::new(), 0, place, Box::new(nothing()));
            self.give(&mut piece, Vec::new(), true);
            return Ok(Some((piece, nothing())));
        };
        let text = self.input.text();
        let last = self.input.ended() && text[end..].bytes().all(|b| b.is_ascii_whitespace());
        let mut piece = Piece::new(
            self.input.offset() + first as u64,
            text[first..end].to_owned(),
            start - first,
            origin,
            Box::new(nothing()),
        );
        self.input.advance(end);
        found.sort_by_key(|d| d.range.start);
        let document = Document {
            nodes: games,
            diagnostics: found.clone(),
        };
        self.give(&mut piece, found, last);
        self.progress = if last {
            Progress::Done
        } else {
            Progress::Going
        };
        Ok(Some((piece, document)))
    }
}

impl<R: Read> Stream for Games<R> {
    fn next_piece(&mut self) -> Result<Option<Piece>, StreamError> {
        Ok(self.read()?.map(|(mut piece, document)| {
            piece.parsed = Box::new(document);
            piece
        }))
    }
}

/// A FEN or EPD input, a piece of whole lines at a time.
pub(crate) struct Records<R> {
    input: Input<R>,
    size: usize,
    /// The file's cap on diagnostics: the first [`MAX_DIAGNOSTICS`] in the
    /// order found, then a note.
    capped: Capped,
    progress: Progress,
}

impl<R: Read> Records<R> {
    /// Pieces of about `size` bytes, read at least `block` bytes at a time.
    pub(crate) fn new(reader: R, size: usize, block: Option<usize>) -> Self {
        Self {
            input: match block {
                Some(block) => Input::with_block(reader, block),
                None => Input::new(reader),
            },
            size,
            capped: Capped::default(),
            progress: Progress::Start,
        }
    }

    /// The next piece, with its document beside it.
    fn read(&mut self) -> Result<Next, StreamError> {
        if self.progress == Progress::Done {
            return Ok(None);
        }
        let at = self.input.at();
        self.input.ensure(at, self.size.max(1))?;
        let cut = loop {
            let (text, at) = (self.input.text().as_bytes(), self.input.at());
            let limit = (at + self.size).min(text.len());
            // After the last line that ends within `size` bytes, or else
            // after the first line.
            let cut = text[at..limit]
                .iter()
                .rposition(|&b| b == b'\n')
                .map(|i| at + i + 1)
                .or_else(|| {
                    let rest = text[limit..].iter().position(|&b| b == b'\n');
                    rest.map(|i| limit + i + 1)
                })
                .or_else(|| self.input.ended().then_some(text.len()));
            if let Some(cut) = cut {
                break cut;
            }
            self.input.fill(at)?;
        };
        let (text, at) = (self.input.text(), self.input.at());
        let given = self.progress != Progress::Start;
        self.progress = if cut == text.len() && self.input.ended() {
            Progress::Done
        } else {
            Progress::Going
        };
        if cut == at && given {
            return Ok(None);
        }
        let own = text[at..cut].to_owned();
        let pushed = self.capped.pushed();
        let records = fen::records(&own, 0, &mut self.capped);
        let found = self.capped.pushed() - pushed;
        let kept = self.capped.take();
        let offset = self.input.offset() + at as u64;
        let mut piece = Piece::new(offset, own, 0, self.input.place(), Box::new(nothing()));
        let located = locate(&piece, kept.clone());
        piece.diagnostics = located.into_iter().map(|(_, located)| located).collect();
        piece.found = found;
        self.input.advance(cut);
        let document = Document {
            nodes: records,
            diagnostics: kept,
        };
        Ok(Some((piece, document)))
    }
}

impl<R: Read> Stream for Records<R> {
    fn next_piece(&mut self) -> Result<Option<Piece>, StreamError> {
        Ok(self.read()?.map(|(mut piece, document)| {
            piece.parsed = Box::new(document);
            piece
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use liminal_dialect::line_index::{Encoding, LineIndex};

    use super::*;
    use crate::{Node, parse_fen, parse_pgn};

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

    fn shifted(mut node: Node, by: usize) -> Node {
        node.span = node.span.start + by..node.span.end + by;
        node.children = node
            .children
            .into_iter()
            .map(|child| shifted(child, by))
            .collect();
        node
    }

    /// `line:column: message` for each diagnostic of a whole file, placed
    /// as `lim` places them: a byte order mark is not a column.
    fn placed(source: &str, diagnostics: &[Diagnostic]) -> Vec<String> {
        let lines = LineIndex::new(source);
        diagnostics
            .iter()
            .map(|diagnostic| {
                let (line, column) = lines
                    .line_col(diagnostic.range.start, Encoding::Utf32)
                    .one_based();
                format!("{line}:{column}: {}", diagnostic.message)
            })
            .collect()
    }

    /// What reading `source` a piece at a time gives: the nodes, at offsets
    /// into `source`, the diagnostics as [`placed`] writes them, and the
    /// number of pieces.
    fn streamed(
        read: &mut dyn FnMut() -> Result<Next, StreamError>,
        source: &str,
    ) -> (Vec<Node>, Vec<String>, usize) {
        let mut nodes = Vec::new();
        let mut diagnostics = Vec::new();
        let mut pieces = 0;
        while let Some((piece, document)) = read().expect("reads") {
            pieces += 1;
            let offset = usize::try_from(piece.offset).unwrap();
            assert_eq!(
                &source[offset..offset + piece.text.len()],
                piece.text,
                "a piece is the input's text"
            );
            for located in &piece.diagnostics {
                diagnostics.push(format!(
                    "{}:{}: {}",
                    located.place.line, located.place.column, located.message
                ));
            }
            nodes.extend(document.nodes.into_iter().map(|node| shifted(node, offset)));
        }
        (nodes, diagnostics, pieces)
    }

    const SIZES: [usize; 4] = [0, 1, 60, 100_000];
    const BLOCKS: [usize; 4] = [1, 2, 7, 1 << 20];

    fn same_as_whole_pgn(source: &str) {
        let whole = parse_pgn(source);
        let expected = placed(source, &whole.diagnostics);
        for size in SIZES {
            for block in BLOCKS {
                let reader = Trickle {
                    bytes: source.as_bytes(),
                    step: block,
                };
                let mut games = Games::new(reader, size, Some(block));
                let (nodes, diagnostics, pieces) = streamed(&mut || games.read(), source);
                assert!(pieces >= 1, "at least one piece");
                assert_eq!(nodes, whole.nodes, "size {size}, block {block}: {source:?}");
                assert_eq!(
                    diagnostics, expected,
                    "size {size}, block {block}: {source:?}"
                );
            }
        }
    }

    fn same_as_whole_fen(source: &str) {
        let whole = parse_fen(source);
        let expected = placed(source, &whole.diagnostics);
        for size in SIZES {
            for block in BLOCKS {
                let reader = Trickle {
                    bytes: source.as_bytes(),
                    step: block,
                };
                let mut records = Records::new(reader, size, Some(block));
                let (nodes, diagnostics, pieces) = streamed(&mut || records.read(), source);
                assert!(pieces >= 1, "at least one piece");
                assert_eq!(nodes, whole.nodes, "size {size}, block {block}: {source:?}");
                assert_eq!(
                    diagnostics, expected,
                    "size {size}, block {block}: {source:?}"
                );
            }
        }
    }

    #[test]
    fn games_read_a_piece_at_a_time_are_the_whole_files() {
        let opera = include_str!("../../../examples/chess/opera.pgn");
        for source in [
            "",
            "  \n\t ",
            "\u{feff}",
            "\u{feff}[Event \"a\"]\n\n1. e4 e5 *\n",
            "\u{feff}%escape\n1. e4 *",
            "\u{feff}\n%escape\n1. e4 *",
            "1. e4 e5 1-0 %x\n[Event \"b\"] 1. d4 *",
            "1. e4 *[Event \"glued\"] 1. d4 *",
            "1. e4 \u{bd}-\u{bd}[Event \"half\"]\n1. c4 \u{bd}-\u{bd}",
            "1. e4 e5 2. Ke3 *\n\n[Event \"x\"]\n1. d4 {unclosed",
            "1. e4 { a ( comment [ with ] brackets } e5 ; rest [ of line\n2. Nf3 *",
            "[Bad tag\n1. e4 *\n[Event \"x\" ]\n1. e4 ) } $ $12 e5!? 2. Nf3?? *",
            "1. e4 (1. d4 (1. c4) 1... d5 2. Nf3 e5",
            "[Variant \"Atomic\"]\n1. e4 *\n[FEN \"bad\"]\n1. e4 *",
            "[Result \"1-0\"]\n1. f3 e5 2. g4 Qh4# 1-0\n",
            "1.e4 e5 2.Bc4 Nc6 3.Qh5 Nf6 4.Qxf7# 0-1 e.p. 1. e4",
            "no games here, only words",
            "\u{e9}\u{1F600} words \u{e9}[Event \"after a wide character\"]\n1. e4 *",
            opera,
        ] {
            same_as_whole_pgn(source);
            same_as_whole_pgn(&format!("{source}\n\n{source}"));
        }
    }

    #[test]
    fn a_variation_nested_too_deep_is_reported_once_per_file() {
        let deep = format!(
            "1. e4 {}e5{} *\n\n",
            "(1... d5 ".repeat(140),
            ")".repeat(140)
        );
        same_as_whole_pgn(&deep.repeat(3));
    }

    #[test]
    fn the_cap_on_diagnostics_is_the_files() {
        // Two problems a game, found in the opposite order to where they
        // are: the result tag is checked after the moves.
        let game = "[Result \"0-1\"]\n1. f3 e5 2. g4 Qh4# 2-0 0-1\n\n";
        let mut source = String::new();
        for n in 0..70 {
            let _ = write!(source, "[Event \"{n}\"]\n{game}");
            if n % 7 == 0 {
                source.push_str("1. e4 Ke7 2. Ke3 Ke3 *\n");
            }
        }
        same_as_whole_pgn(&source);
        same_as_whole_pgn(&source[..source.len() / 2]);
        let few = "[Result \"0-1\"]\n1. f3 e5 2. g4 Qh4# 1-0\n\n".repeat(40);
        same_as_whole_pgn(&few);
    }

    #[test]
    fn records_read_a_piece_at_a_time_are_the_whole_files() {
        let positions = include_str!("../../../examples/chess/positions.fen");
        let mut bad = String::new();
        for n in 0..130 {
            let _ = writeln!(bad, "8/8/8/8/8/8/8/{n} w - - 0 1");
        }
        for source in [
            "",
            "\n\n",
            "\u{feff}",
            "\u{feff}rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "\u{feff}\u{feff}not a record\r\n  \n8/8/8/8/8/8/8/K6k w - - 0 1 extra\n",
            "4k3/8/8/8/8/8/8/4K3 w - - bm Ke2; id \"x\";\n\n\n4k3/8/8/8/8/8/8/4K3 b",
            "\u{e9}\n\u{1F600} \u{e9}\n",
            positions,
            &bad,
        ] {
            same_as_whole_fen(source);
            same_as_whole_fen(&format!("{source}\n{source}"));
        }
    }

    #[test]
    fn what_is_not_utf8_stops_the_stream_where_it_is() {
        let mut source = b"[Event \"a\"]\n1. e4 *\n\n[Event \"b\"]\n1. d4 xyz".to_vec();
        source.extend_from_slice(b"\xe9 *\n");
        for block in BLOCKS {
            let reader = Trickle {
                bytes: &source,
                step: block,
            };
            let mut games = Games::new(reader, 0, Some(block));
            let error = loop {
                match games.next_piece() {
                    Ok(Some(_)) => {}
                    Ok(None) => panic!("read to the end"),
                    Err(error) => break error,
                }
            };
            match error {
                StreamError::NotUtf8 { place, byte } => {
                    assert_eq!((place.line, place.column, byte), (5, 10, 0xE9));
                }
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn a_long_stream_is_held_a_piece_at_a_time() {
        let game = "[Event \"x\"]\n\n1. e4 {[%clk 0:01:00]} e5 2. Nf3 Nc6 3. Bb5 a6 *\n\n";
        let largest = |games: usize| {
            let source = game.repeat(games);
            let _ = liminal_dialect::stream::take_largest_input();
            let mut stream = Games::new(source.as_bytes(), 2000, Some(4096));
            let mut pieces = 0;
            let mut longest = 0;
            while let Some(piece) = stream.next_piece().unwrap() {
                pieces += 1;
                longest = longest.max(piece.text.len());
            }
            (
                liminal_dialect::stream::take_largest_input(),
                longest,
                pieces,
            )
        };
        let (few, few_piece, few_pieces) = largest(200);
        let (many, many_piece, many_pieces) = largest(1600);
        assert!(many_pieces > 4 * few_pieces, "{few_pieces} {many_pieces}");
        assert!(
            many <= few + few / 10,
            "the input held does not grow with the stream: {few} to {many}"
        );
        assert!(many_piece <= few_piece, "{few_piece} {many_piece}");
        assert!(many < 64 << 10, "{many}");
    }
}
