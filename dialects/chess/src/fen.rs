//! FEN and EPD: one position per line.
//!
//! A line is a FEN record (the four position fields, then the halfmove
//! clock and the fullmove number) or an EPD record (the four position
//! fields, then operations such as `bm e4;`). A line whose fifth field
//! starts with a letter, or that has only four fields, is EPD, but `Q 3`
//! after the position is a halfmove clock that is not a number. An EPD
//! record's `hmvc` and `fmvn` operations give its move counters.
//!
//! A record that is not well formed is reported by the field that is wrong
//! and kept as written, with `legal` false, so nothing about it is invented.

use std::ops::Range;

use liminal_dialect::{Code, Diagnostic};

use crate::rules::Position;
use crate::{Kind, Node, position_key};

/// The most diagnostics reported for one file; a note at the first one
/// past them says that more follow.
pub(crate) const MAX_DIAGNOSTICS: usize = 100;

/// The note that ends a capped list of diagnostics.
pub(crate) const MORE: &str = "more problems follow; they are not reported";

/// Diagnostics in source order, at most [`MAX_DIAGNOSTICS`] of them.
#[derive(Debug, Default)]
pub(crate) struct Capped {
    list: Vec<Diagnostic>,
    /// How many were pushed, kept or not.
    pushed: usize,
}

impl Capped {
    pub(crate) fn push(&mut self, range: Range<usize>, message: String) {
        if self.pushed < MAX_DIAGNOSTICS {
            self.list.push(Diagnostic::new(Code::Fen, range, message));
        } else if self.pushed == MAX_DIAGNOSTICS {
            self.list
                .push(Diagnostic::new(Code::MoreProblems, range, MORE));
        }
        self.pushed += 1;
    }

    /// How many were pushed, kept or not.
    pub(crate) fn pushed(&self) -> usize {
        self.pushed
    }

    /// The ones kept since the last call, leaving the count as it is: for
    /// a file read a piece at a time, whose cap is the whole file's.
    pub(crate) fn take(&mut self) -> Vec<Diagnostic> {
        std::mem::take(&mut self.list)
    }

    pub(crate) fn finish(self) -> Vec<Diagnostic> {
        self.list
    }
}

/// The highest halfmove clock the rules engine reads.
const MAX_HALFMOVE: u64 = 100;

/// A field of a line, with its byte offset in the source.
type Field<'a> = (usize, &'a str);

fn fields_of(line: &str, offset: usize) -> Vec<Field<'_>> {
    let mut fields = Vec::new();
    let mut start = None;
    for (i, b) in line.bytes().enumerate() {
        if b.is_ascii_whitespace() {
            if let Some(s) = start.take() {
                fields.push((offset + s, &line[s..i]));
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        fields.push((offset + s, &line[s..]));
    }
    fields
}

fn span(field: Field<'_>) -> Range<usize> {
    field.0..field.0 + field.1.len()
}

/// Whether a rank, or a whole board, has a digit next to another, as in
/// `3P11PP`. FEN counts a run of empty squares with one digit.
pub(crate) fn has_adjacent_digits(placement: &str) -> bool {
    placement
        .as_bytes()
        .windows(2)
        .any(|pair| pair.iter().all(u8::is_ascii_digit))
}

/// Opcodes the EPD standard names, beside `c0` to `c9` and `v0` to `v9`.
const OPCODES: [&str; 25] = [
    "acd",
    "acn",
    "acs",
    "am",
    "bm",
    "ce",
    "dm",
    "draw_accept",
    "draw_claim",
    "draw_offer",
    "draw_reject",
    "eco",
    "fmvn",
    "hmvc",
    "id",
    "nic",
    "noop",
    "pm",
    "pv",
    "rc",
    "resign",
    "sm",
    "tcgs",
    "tcri",
    "tcsi",
];

/// Whether the fields after the position are the two counters of a FEN
/// record with a halfmove clock that is not a number, as in `Q 3`, not an
/// EPD operation: there are two, the second is a number, no `;` ends an
/// operation and the first is no opcode the EPD standard names.
fn is_bad_clock(rest: &[Field<'_>]) -> bool {
    let [(_, clock), (_, number)] = rest else {
        return false;
    };
    let numbered = matches!(clock.as_bytes(), [b'c' | b'v', digit] if digit.is_ascii_digit());
    number.bytes().all(|b| b.is_ascii_digit())
        && !clock.contains(';')
        && !numbered
        && !OPCODES.contains(clock)
}

/// A problem with the four position fields, where it is and what it is.
fn check_position_fields(
    fields: &[Field<'_>],
    line: Range<usize>,
) -> Result<(), (Range<usize>, String)> {
    // A PGN `FEN` tag can be empty.
    let Some(&placement) = fields.first() else {
        return Err((line, "this is not a FEN record".to_owned()));
    };
    let is_board_char = |c: char| c == '/' || c.is_ascii_digit() || "pnbrqkPNBRQK".contains(c);
    if !placement.1.contains('/') || !placement.1.chars().all(is_board_char) {
        return Err((line, "this is not a FEN record".to_owned()));
    }
    let ranks: Vec<&str> = placement.1.split('/').collect();
    if ranks.len() != 8 {
        return Err((
            span(placement),
            format!("the board has {} ranks, not 8", ranks.len()),
        ));
    }
    for (index, rank) in ranks.iter().enumerate() {
        if has_adjacent_digits(rank) {
            return Err((
                span(placement),
                format!(
                    "rank {} has two digits in a row; empty squares next to each other are one digit",
                    8 - index
                ),
            ));
        }
        let squares: u32 = rank.chars().map(|c| c.to_digit(10).unwrap_or(1)).sum();
        if squares != 8 {
            return Err((
                span(placement),
                format!("rank {} has {squares} squares, not 8", 8 - index),
            ));
        }
    }
    let end = line.end..line.end;
    let Some(&side) = fields.get(1) else {
        return Err((end, "the side to move is missing".to_owned()));
    };
    if !matches!(side.1, "w" | "b") {
        return Err((
            span(side),
            format!("the side to move must be `w` or `b`, not `{}`", side.1),
        ));
    }
    let Some(&castling) = fields.get(2) else {
        return Err((end, "the castling field is missing".to_owned()));
    };
    let castling_ok = castling.1 == "-"
        || (castling.1.len() <= 4
            && castling
                .1
                .chars()
                .all(|c| matches!(c.to_ascii_uppercase(), 'K' | 'Q' | 'A'..='H')));
    if !castling_ok {
        return Err((
            span(castling),
            format!("the castling field `{}` is not valid", castling.1),
        ));
    }
    let Some(&passant) = fields.get(3) else {
        return Err((end, "the en passant field is missing".to_owned()));
    };
    let bytes = passant.1.as_bytes();
    let passant_ok = passant.1 == "-"
        || (bytes.len() == 2
            && (b'a'..=b'h').contains(&bytes[0])
            && matches!(bytes[1], b'3' | b'6'));
    if !passant_ok {
        return Err((
            span(passant),
            format!(
                "the en passant field must be `-` or a square on rank 3 or 6, not `{}`",
                passant.1
            ),
        ));
    }
    Ok(())
}

/// The halfmove clock written in `field`, or what is wrong with it.
fn halfmove(text: &str) -> Result<u8, String> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("the halfmove clock `{text}` is not a number"));
    }
    match text.parse::<u64>() {
        Ok(n) if n <= MAX_HALFMOVE => Ok(u8::try_from(n).unwrap_or(u8::MAX)),
        _ => Err(format!(
            "the halfmove clock {text} is out of range; it is at most {MAX_HALFMOVE}"
        )),
    }
}

/// The fullmove number written in `field`, or what is wrong with it.
fn fullmove(text: &str) -> Result<u16, String> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("the fullmove number `{text}` is not a number"));
    }
    match text.parse::<u16>() {
        Ok(0) => Err("the fullmove number must be at least 1".to_owned()),
        Ok(n) => Ok(n),
        Err(_) => Err(format!(
            "the fullmove number {text} is out of range; it is at most {}",
            u16::MAX
        )),
    }
}

/// The operations of an EPD record, split at `;` outside quoted strings,
/// each as its opcode and its operands.
fn epd_operations(text: &str) -> Vec<(&str, &str)> {
    let mut pieces = Vec::new();
    let mut quoted = false;
    let mut start = 0;
    for (i, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => {
                pieces.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    pieces.push(&text[start..]);
    pieces
        .into_iter()
        .map(str::trim)
        .filter(|op| !op.is_empty())
        .map(|op| {
            let (opcode, operands) = op
                .split_once(|c: char| c.is_ascii_whitespace())
                .unwrap_or((op, ""));
            (opcode, operands.trim())
        })
        .collect()
}

/// The record a line holds, and its problems.
fn record(line: &str, offset: usize, diagnostics: &mut Capped) -> Kind {
    let fields = fields_of(line, offset);
    let line_span = offset..offset + line.len();
    let join = |fields: &[Field<'_>]| {
        fields
            .iter()
            .map(|field| field.1)
            .collect::<Vec<_>>()
            .join(" ")
    };
    // Kept as written, with `legal` false.
    let as_written = |taken: usize| Kind::Position {
        fen: join(&fields[..taken.min(fields.len())]),
        legal: false,
        operations: join(&fields[taken.min(fields.len())..]),
    };
    if let Err((range, message)) = check_position_fields(&fields, line_span.clone()) {
        diagnostics.push(range, message);
        return as_written(fields.len());
    }
    let key = join(&fields[..4]);
    let epd = fields.len() == 4
        || (fields[4].1.starts_with(|c: char| c.is_ascii_alphabetic())
            && !is_bad_clock(&fields[4..]));
    let (counters, operations) = if epd {
        let operations = join(&fields[4..]);
        let operations_span = fields
            .get(4)
            .map_or(line_span.end..line_span.end, |f| f.0..line_span.end);
        let mut clock = None;
        let mut number = None;
        let mut bad = false;
        for (opcode, operand) in epd_operations(&operations) {
            let read = match opcode {
                "hmvc" => halfmove(operand).map(|n| clock = Some(n)),
                "fmvn" => fullmove(operand).map(|n| number = Some(n)),
                _ => Ok(()),
            };
            if let Err(message) = read {
                diagnostics.push(operations_span.clone(), format!("in `{opcode}`: {message}"));
                bad = true;
            }
        }
        if bad {
            return as_written(4);
        }
        let counters = (clock.is_some() || number.is_some())
            .then(|| (clock.unwrap_or(0), number.unwrap_or(1)));
        (counters, operations)
    } else {
        let checked = match fields.len() {
            5 => Err((
                line_span.end..line_span.end,
                "the fullmove number is missing".to_owned(),
            )),
            _ => halfmove(fields[4].1)
                .map_err(|message| (span(fields[4]), message))
                .and_then(|clock| {
                    fullmove(fields[5].1)
                        .map(|number| (clock, number))
                        .map_err(|message| (span(fields[5]), message))
                }),
        };
        let checked = checked.and_then(|counters| match fields.get(6) {
            Some(&extra) => Err((
                extra.0..line_span.end,
                format!(
                    "unexpected text after the fullmove number: `{}`",
                    &line[extra.0 - offset..]
                ),
            )),
            None => Ok(counters),
        });
        match checked {
            Ok(counters) => (Some(counters), String::new()),
            Err((range, message)) => {
                diagnostics.push(range, message);
                return as_written(fields.len());
            }
        }
    };
    let full = match counters {
        Some((clock, number)) => format!("{key} {clock} {number}"),
        None => key.clone(),
    };
    let Some(position) = Position::from_fen(&full) else {
        diagnostics.push(line_span, "this is not a legal position".to_owned());
        return as_written(if epd { 4 } else { 6 });
    };
    // EPD without counters: the four position fields only, so the record
    // claims no counters its source did not give.
    let fen = if counters.is_some() {
        position.fen()
    } else {
        position_key(&position.fen())
    };
    Kind::Position {
        fen,
        legal: true,
        operations,
    }
}

/// Parse each non-blank line as a FEN record (six fields) or an EPD record
/// (four fields, then operations).
pub(crate) fn parse(source: &str) -> (Vec<Node>, Vec<Diagnostic>) {
    let mut diagnostics = Capped::default();
    let nodes = records(
        source,
        liminal_dialect::text_start(source),
        &mut diagnostics,
    );
    (nodes, diagnostics.finish())
}

/// The records of the lines of `source` from `from`, which starts a line,
/// with their problems pushed to `diagnostics`.
pub(crate) fn records(source: &str, from: usize, diagnostics: &mut Capped) -> Vec<Node> {
    let mut nodes = Vec::new();
    let mut line_start = from;
    for line in source[line_start..].split_inclusive('\n') {
        let text = line.trim();
        let start = line_start + (line.len() - line.trim_start().len());
        line_start += line.len();
        if text.is_empty() {
            continue;
        }
        let span = start..start + text.len();
        nodes.push(Node {
            kind: record(text, start, diagnostics),
            span,
            children: Vec::new(),
        });
    }
    nodes
}

/// What is wrong with the FEN of a PGN `FEN` tag, when it is not a legal
/// position.
pub(crate) fn problem(fen: &str) -> String {
    let mut diagnostics = Capped::default();
    let _ = record(fen.trim(), 0, &mut diagnostics);
    diagnostics
        .finish()
        .into_iter()
        .next()
        .map_or_else(|| "this is not a legal position".to_owned(), |d| d.message)
}
