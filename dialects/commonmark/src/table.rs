//! GFM tables: how cmark-gfm 0.29.0.gfm.14 (its `table` extension) reads
//! one line of a table.
//!
//! A row is split into cells at each `|` that no backslash precedes. A
//! leading and a trailing `|` are optional, and the spaces, tabs, vertical
//! tabs and form feeds after a `|` are skipped. A cell's text is the rest,
//! trimmed of whitespace. Before its inlines are read, the backslash of each
//! `\|` is removed, so `\|` is a pipe even inside a code span.
//!
//! `blocks.rs` decides where a table starts and ends. The GFM emitter also
//! uses [`split_row`] and [`unescape_pipes`], to check that the rows it
//! writes read back as the cells it meant.

use std::ops::Range;

use crate::Alignment;

/// The most cells a row may have: cmark-gfm counts them in a `u16`. A line
/// with more is not a row.
pub(crate) const MAX_COLUMNS: usize = 65_535;

/// A table stops taking rows once it has padded this many missing cells
/// with empty ones, as cmark-gfm stops, so that short rows under a wide
/// header cannot make the output much larger than the input.
pub(crate) const MAX_AUTOCOMPLETED_CELLS: usize = 0x8_0000;

/// A space character of cmark-gfm's table scanners: space, tab, vertical
/// tab or form feed.
fn is_spacechar(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | 0x0b | 0x0c)
}

/// Whitespace that a cell's text is trimmed of: cmark's, which leaves out
/// vertical tabs and form feeds.
fn is_trimmed(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

/// The end of a `|` at `at` and the space characters after it, or `at` if
/// there is no `|` there.
fn pipe_end(b: &[u8], at: usize) -> usize {
    if b.get(at) != Some(&b'|') {
        return at;
    }
    at + 1 + b[at + 1..].iter().take_while(|&&c| is_spacechar(c)).count()
}

/// The end of the text of a cell that starts at `at`: the first `|` that
/// no backslash precedes, or the end of the line. A `|` after a backslash
/// belongs to the cell, however many backslashes there are.
fn cell_end(b: &[u8], at: usize) -> usize {
    let mut end = at;
    while let Some(&c) = b.get(end) {
        if c == b'|' && (end == at || b[end - 1] != b'\\') {
            break;
        }
        end += 1;
    }
    end
}

/// Split one line of a table into its cells, as cmark-gfm's
/// `row_from_string` does. `line` holds no line ending and starts at its
/// first character that is not a space or a tab.
///
/// Returns the range of each cell's text in `line`, trimmed of whitespace
/// (an empty cell has an empty range). A line with no cell (empty, or `|`
/// and spaces) gives an empty list, which is not a row. `None` means the
/// line has more than [`MAX_COLUMNS`] cells, which is not a row either.
pub(crate) fn split_row(line: &str) -> Option<Vec<Range<usize>>> {
    let b = line.as_bytes();
    let mut cells = Vec::new();
    let mut at = pipe_end(b, 0);
    while at < b.len() {
        let end = cell_end(b, at);
        let next = pipe_end(b, end);
        if cells.len() == MAX_COLUMNS {
            return None;
        }
        let mut trimmed = end;
        while trimmed > at && is_trimmed(b[trimmed - 1]) {
            trimmed -= 1;
        }
        let mut start = at;
        while start < trimmed && is_trimmed(b[start]) {
            start += 1;
        }
        cells.push(start..trimmed);
        if next == end {
            // No `|` after the cell: the line has ended.
            break;
        }
        at = next;
    }
    Some(cells)
}

/// Whether `line` is the delimiter row of a table, as cmark-gfm's
/// `scan_table_start` decides: cells of an optional `:`, one or more `-`
/// and an optional `:`, between optional spaces, separated by `|`, with an
/// optional `|` at either end. `line` holds no line ending and starts at
/// its first character that is not a space or a tab.
pub(crate) fn is_delimiter_row(line: &str) -> bool {
    let b = line.as_bytes();
    let skip_spaces = |at: usize| at + b[at..].iter().take_while(|&&c| is_spacechar(c)).count();
    let mut at = usize::from(b.first() == Some(&b'|'));
    loop {
        at = skip_spaces(at);
        if b.get(at) == Some(&b':') {
            at += 1;
        }
        let dashes = b[at..].iter().take_while(|&&c| c == b'-').count();
        if dashes == 0 {
            return false;
        }
        at += dashes;
        if b.get(at) == Some(&b':') {
            at += 1;
        }
        at = skip_spaces(at);
        if b.get(at) != Some(&b'|') {
            return at == b.len();
        }
        at += 1;
        if skip_spaces(at) == b.len() {
            return true;
        }
    }
}

/// The alignment a delimiter row's cell gives its column: a `:` at its
/// start aligns left, at its end right, at both centre.
pub(crate) fn alignment(cell: &str) -> Alignment {
    match (cell.starts_with(':'), cell.ends_with(':')) {
        (true, true) => Alignment::Center,
        (true, false) => Alignment::Left,
        (false, true) => Alignment::Right,
        (false, false) => Alignment::None,
    }
}

/// The header row of a table: the last line of the paragraph `text` (each
/// line ending in `\n`), as cmark-gfm reads it from the whole paragraph.
/// Returns where that line starts in `text` and its cells, as ranges in
/// that line. `None` if the line has no cell, or if a line of the
/// paragraph has more than [`MAX_COLUMNS`] cells, which makes cmark-gfm
/// give up on the paragraph.
///
/// cmark-gfm keeps the whitespace before the text of a lazy continuation
/// line, which the paragraph's text here does not. Before a `|` that
/// whitespace is a cell of its own, so `lazy_space` (the last line was
/// such a line) adds an empty cell at the start when the line starts
/// with `|`. Only the last line's whitespace is known; on another line it
/// could only matter to a line of exactly [`MAX_COLUMNS`] cells.
pub(crate) fn header_row(text: &str, lazy_space: bool) -> Option<(usize, Vec<Range<usize>>)> {
    let body = text.strip_suffix('\n').unwrap_or(text);
    let last = body.rfind('\n').map_or(0, |newline| newline + 1);
    for line in body[..last].split_terminator('\n') {
        split_row(line)?;
    }
    let line = &body[last..];
    let mut cells = split_row(line)?;
    if lazy_space && line.starts_with('|') {
        if cells.len() == MAX_COLUMNS {
            return None;
        }
        cells.insert(0, 0..0);
    }
    (!cells.is_empty()).then_some((last, cells))
}

/// Remove the backslash of each `\|`, as cmark-gfm does to a cell's text,
/// and to the paragraph text before a table's header row.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "track `emit` uses it to check the rows it writes, and deletes this"
    )
)]
pub(crate) fn unescape_pipes(text: &str) -> String {
    text.replace("\\|", "|")
}

/// [`unescape_pipes`] of `content[range]`, with the map from the result
/// back to the source that the inline phase needs. `segs` holds
/// `(offset in content, offset in source)` at the start of each line of
/// `content`, in order. The result's map holds the same for the unescaped
/// text: one entry at its start, one at each line start, and one after
/// each removed backslash.
pub(crate) fn unescape_pipes_mapped(
    content: &str,
    range: Range<usize>,
    segs: &[(usize, usize)],
) -> (String, Vec<(usize, usize)>) {
    let b = content.as_bytes();
    let mut out = String::with_capacity(range.len());
    let mut map = vec![(0, source_at(segs, range.start))];
    let mut next_seg = segs.partition_point(|seg| seg.0 <= range.start);
    let mut copied = range.start;
    let mut at = range.start;
    while at < range.end {
        while let Some(&(seg_at, seg_source)) = segs.get(next_seg)
            && seg_at <= at
        {
            out.push_str(&content[copied..seg_at]);
            copied = seg_at;
            map.push((out.len(), seg_source));
            next_seg += 1;
        }
        if b[at] == b'\\' && at + 1 < range.end && b[at + 1] == b'|' {
            out.push_str(&content[copied..at]);
            copied = at + 1;
            map.push((out.len(), source_at(segs, at + 1)));
            at += 2;
        } else {
            at += 1;
        }
    }
    out.push_str(&content[copied..range.end]);
    (out, map)
}

/// The source offset of offset `at` of a block's content, through the
/// block's line segments.
pub(crate) fn source_at(segs: &[(usize, usize)], at: usize) -> usize {
    let after = segs.partition_point(|seg| seg.0 <= at);
    match after.checked_sub(1).and_then(|i| segs.get(i)) {
        Some(&(content_at, source_at)) => source_at + (at - content_at),
        None => at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(line: &str) -> Vec<&str> {
        split_row(line)
            .expect("a row")
            .into_iter()
            .map(|range| &line[range])
            .collect()
    }

    #[test]
    fn rows_split_at_unescaped_pipes() {
        assert_eq!(cells("| a | b |"), ["a", "b"]);
        assert_eq!(cells("a | b"), ["a", "b"]);
        assert_eq!(cells("a|b|"), ["a", "b"]);
        assert_eq!(cells("|a||b|"), ["a", "", "b"]);
        assert_eq!(cells("||"), [""]);
        assert_eq!(cells("a \\| b | c"), ["a \\| b", "c"]);
        assert_eq!(cells("a \\\\| b"), ["a \\\\| b"]);
        assert_eq!(cells("`\\|` | x"), ["`\\|`", "x"]);
        assert_eq!(cells("a\t|\x0bb\x0c|"), ["a", "b\x0c"]);
        assert_eq!(cells("\x0ba \t| b\x0b"), ["\x0ba", "b\x0b"]);
        assert!(cells("").is_empty());
        assert!(cells("|").is_empty());
        assert!(cells("|  \t").is_empty());
    }

    #[test]
    fn a_row_holds_at_most_65535_cells() {
        let full = "|".repeat(MAX_COLUMNS + 1);
        assert_eq!(split_row(&full).map(|c| c.len()), Some(MAX_COLUMNS));
        assert_eq!(split_row(&format!("{full}|")), None);
        assert_eq!(split_row(&format!("{full}a")), None);
    }

    #[test]
    fn delimiter_rows() {
        for yes in [
            "-",
            ":-",
            "-:",
            ":-:",
            "|-",
            "-|",
            "|-|",
            "--- | :---: | ---:",
            "| - | - |  ",
            "-|-|-",
            " -\t|\t- ",
        ] {
            assert!(is_delimiter_row(yes), "{yes:?}");
        }
        for no in [
            "", "|", "||", ":", "::", "|-||-|", "- -", "-:-", "-|a", "a", "--- x", "-\\|-",
        ] {
            assert!(!is_delimiter_row(no), "{no:?}");
        }
    }

    #[test]
    fn alignments() {
        assert_eq!(alignment("---"), Alignment::None);
        assert_eq!(alignment(":--"), Alignment::Left);
        assert_eq!(alignment("--:"), Alignment::Right);
        assert_eq!(alignment(":-:"), Alignment::Center);
    }

    #[test]
    fn the_header_is_the_last_line() {
        let (at, cells) = header_row("a\nb | c\n", false).unwrap();
        assert_eq!(at, 2);
        assert_eq!(cells, [0..1, 4..5]);
        let (at, cells) = header_row("| a |\n", true).unwrap();
        assert_eq!((at, cells), (0, vec![0..0, 2..3]));
        assert_eq!(header_row("", false), None);
        let wide = format!("{}\nx\n", "|".repeat(MAX_COLUMNS + 2));
        assert_eq!(header_row(&wide, false), None);
    }

    #[test]
    fn unescaping_keeps_the_source_map() {
        let content = "a\\|b\nc\\|\n";
        let segs = [(0, 10), (5, 20)];
        let (text, map) = unescape_pipes_mapped(content, 0..content.len(), &segs);
        assert_eq!(text, "a|b\nc|\n");
        assert_eq!(map, [(0, 10), (1, 12), (4, 20), (5, 22)]);
        assert_eq!(unescape_pipes("\\\\|\\|"), "\\||");
        let (text, map) = unescape_pipes_mapped(content, 5..9, &segs);
        assert_eq!(text, "c|\n");
        assert_eq!(map, [(0, 20), (1, 22)]);
    }
}
