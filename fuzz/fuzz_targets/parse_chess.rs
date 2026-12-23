//! PGN and FEN: any text parses and lowers to Human IR, whole and in
//! parts; is written in its own dialect the same from parts as whole; and
//! read a piece at a time, as `lim compile` reads a stream, gives the
//! diagnostics of the whole text at the same places.

#![no_main]

use libfuzzer_sys::fuzz_target;
use liminal_chess::{Fen, Pgn};
use liminal_dialect::Dialect;
use liminal_dialect::line_index::{Encoding, LineIndex};

/// Each diagnostic as (code, range, line, column, message), lines and
/// columns from 1, columns in characters.
type Seen = (String, std::ops::Range<u64>, u64, u64, String);

fn streamed(dialect: &'static dyn Dialect, text: &str, size: usize) -> Vec<Seen> {
    let input: Box<dyn std::io::Read> = Box::new(std::io::Cursor::new(text.as_bytes().to_vec()));
    let mut stream = dialect.stream(input, size).expect("chess streams");
    let mut seen = Vec::new();
    while let Some(piece) = stream.next_piece().expect("UTF-8 text streams") {
        for located in piece.diagnostics {
            seen.push((
                format!("{:?}", located.code),
                located.range,
                located.place.line,
                located.place.column,
                located.message,
            ));
        }
    }
    seen
}

fn whole(dialect: &'static dyn Dialect, text: &str) -> Vec<Seen> {
    let lines = LineIndex::new(text);
    dialect
        .parse(text)
        .diagnostics()
        .into_iter()
        .map(|diagnostic| {
            let (line, column) = lines
                .line_col(diagnostic.range.start, Encoding::Utf32)
                .one_based();
            (
                format!("{:?}", diagnostic.code),
                diagnostic.range.start as u64..diagnostic.range.end as u64,
                line as u64,
                column as u64,
                diagnostic.message,
            )
        })
        .collect()
}

fuzz_target!(|data: &[u8]| {
    let text = liminal_fuzz::text(data);
    let size = [1, 16, 256][data.len() % 3];
    for dialect in [&Pgn as &'static dyn Dialect, &Fen] {
        liminal_fuzz::parse_and_lower(dialect, &text);
        liminal_fuzz::emit_in_parts(dialect, dialect, &text, size);
        assert_eq!(
            streamed(dialect, &text, size),
            whole(dialect, &text),
            "{} read in pieces of {size}",
            dialect.id()
        );
    }
});
