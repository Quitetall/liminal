//! PGN import: tolerant parsing of games, with every move checked against
//! the rules.
//!
//! The grammar is the PGN standard's (tag pairs, movetext, comments, NAGs,
//! recursive variations, results, `%` escape lines) read leniently: move
//! numbers may be missing or glued to the move, castling may be written with
//! zeros, and annotation suffixes (`!`, `??`) become NAGs.

use std::ops::Range;

use liminal_dialect::limits::{MAX_NESTING, NESTING_MESSAGE};
use liminal_dialect::{Code, Diagnostic};

use crate::rules::Position;
use crate::{Kind, MoveData, Node};

/// The open line being read: the main line or a variation.
struct Frame {
    start: usize,
    items: Vec<Node>,
    /// Current position, or `None` once a move in this line failed.
    position: Option<Position>,
    number: u16,
    white: bool,
    ply: u32,
    /// The state before the last move, where a variation starts.
    before: Option<(Option<Position>, u16, bool, u32)>,
}

impl Frame {
    fn new(start: usize, position: Option<Position>, number: u16, white: bool, ply: u32) -> Self {
        Self {
            start,
            items: Vec::new(),
            position,
            number,
            white,
            ply,
            before: None,
        }
    }
}

struct Parser<'a> {
    source: &'a str,
    bytes: &'a [u8],
    at: usize,
    diagnostics: Vec<Diagnostic>,
    /// Whether a variation nested too deep has been reported.
    reported_nesting: bool,
}

/// Parse a PGN file into its games.
pub(crate) fn parse(source: &str) -> (Vec<Node>, Vec<Diagnostic>) {
    let mut parser = Parser {
        source,
        bytes: source.as_bytes(),
        at: if source.starts_with('\u{feff}') { 3 } else { 0 },
        diagnostics: Vec::new(),
        reported_nesting: false,
    };
    let mut games = Vec::new();
    loop {
        parser.skip_whitespace();
        if parser.at >= parser.bytes.len() {
            break;
        }
        games.push(parser.game());
    }
    (games, cap(parser.diagnostics))
}

/// The game that starts at `at` of `source`, its diagnostics, before any
/// cap, and the offset where reading it stopped, where the next game is
/// looked for: for reading a file a game at a time. `source` holds the
/// game and at least the character before it, if there is one; the game's
/// ranges are offsets into `source`. `reported_nesting` says whether a
/// variation nested too deep has been reported in the file yet, and is
/// updated.
///
/// The game is the one [`parse`] reads there unless reading it stopped at
/// the end of `source`: only then could more text after `source` change
/// it.
pub(crate) fn game_at(
    source: &str,
    at: usize,
    reported_nesting: &mut bool,
) -> (Node, Vec<Diagnostic>, usize) {
    let mut parser = Parser {
        source,
        bytes: source.as_bytes(),
        at,
        diagnostics: Vec::new(),
        reported_nesting: *reported_nesting,
    };
    let game = parser.game();
    *reported_nesting = parser.reported_nesting;
    (game, parser.diagnostics, parser.at)
}

/// The first [`fen::MAX_DIAGNOSTICS`](crate::fen::MAX_DIAGNOSTICS)
/// diagnostics in source order, then, if there were more, a note at the
/// first one left out. A variation left open is reported at its `(` when
/// the game ends, after the problems inside it, so the order found is not
/// always the source's.
fn cap(mut diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
    use crate::fen::{MAX_DIAGNOSTICS, MORE};
    diagnostics.sort_by_key(|d| d.range.start);
    if diagnostics.len() > MAX_DIAGNOSTICS {
        diagnostics.truncate(MAX_DIAGNOSTICS + 1);
        if let Some(first_left_out) = diagnostics.last_mut() {
            first_left_out.code = Code::MoreProblems;
            MORE.clone_into(&mut first_left_out.message);
        }
    }
    diagnostics
}

fn is_word_end(byte: u8) -> bool {
    byte.is_ascii_whitespace() || matches!(byte, b'{' | b'}' | b'(' | b')' | b';' | b'$' | b'[')
}

fn nag_of_suffix(suffix: &str) -> Option<u16> {
    Some(match suffix {
        "!" => 1,
        "?" => 2,
        "!!" => 3,
        "??" => 4,
        "!?" => 5,
        "?!" => 6,
        _ => return None,
    })
}

impl Parser<'_> {
    fn skip_whitespace(&mut self) {
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn at_line_start(&self) -> bool {
        self.at == 0 || matches!(self.bytes[self.at - 1], b'\n' | b'\r')
    }

    fn line_end(&self) -> usize {
        self.bytes[self.at..]
            .iter()
            .position(|&b| b == b'\n' || b == b'\r')
            .map_or(self.bytes.len(), |n| self.at + n)
    }

    fn report(&mut self, range: Range<usize>, message: String) {
        self.diagnostics
            .push(Diagnostic::new(Code::Pgn, range, message));
    }

    fn leaf(kind: Kind, span: Range<usize>) -> Node {
        Node {
            kind,
            span,
            children: Vec::new(),
        }
    }

    /// The rest of the line as one node, for `%` escapes and bad tags.
    fn rest_of_line(&mut self, kind: fn(String) -> Kind) -> Node {
        let start = self.at;
        self.at = self.line_end();
        Self::leaf(kind(self.source[start..self.at].to_owned()), start..self.at)
    }

    /// A tag pair at `[`. A malformed one becomes an unknown node.
    fn tag(&mut self) -> Node {
        let start = self.at;
        let line_end = self.line_end();
        let bytes = self.bytes;
        let skip_spaces = |mut i: usize| {
            while i < line_end && (bytes[i] == b' ' || bytes[i] == b'\t') {
                i += 1;
            }
            i
        };
        let name_start = skip_spaces(start + 1);
        let mut i = name_start;
        while i < line_end && !bytes[i].is_ascii_whitespace() && !matches!(bytes[i], b'"' | b']') {
            i += 1;
        }
        let name_end = i;
        i = skip_spaces(i);
        let mut value = String::new();
        let mut ok = name_end > name_start && bytes.get(i) == Some(&b'"');
        if ok {
            i += 1;
            let mut run = i;
            loop {
                match bytes.get(i).filter(|_| i < line_end) {
                    None => {
                        ok = false;
                        break;
                    }
                    Some(b'"') => {
                        value.push_str(&self.source[run..i]);
                        i += 1;
                        break;
                    }
                    Some(b'\\') if matches!(bytes.get(i + 1), Some(b'"' | b'\\')) => {
                        value.push_str(&self.source[run..i]);
                        run = i + 1;
                        i += 2;
                    }
                    Some(_) => i += 1,
                }
            }
        }
        if ok {
            i = skip_spaces(i);
            ok = bytes.get(i) == Some(&b']') && i < line_end;
        }
        if !ok {
            let node = self.rest_of_line(Kind::Unknown);
            self.report(node.span.clone(), "this tag is malformed".to_owned());
            return node;
        }
        self.at = i + 1;
        Self::leaf(
            Kind::Tag {
                name: self.source[name_start..name_end].to_owned(),
                value,
            },
            start..self.at,
        )
    }

    /// One game: its tags, then its movetext up to a result, the next game's
    /// first tag, or the end of the file.
    #[allow(clippy::too_many_lines, clippy::single_match_else)] // found by clippy 1.97; left as it is in this change
    fn game(&mut self) -> Node {
        let start = self.at;
        let mut children = Vec::new();
        loop {
            self.skip_whitespace();
            match self.bytes.get(self.at) {
                Some(b'[') => children.push(self.tag()),
                Some(b'%') if self.at_line_start() => {
                    children.push(self.rest_of_line(Kind::Escape));
                }
                _ => break,
            }
        }

        let tag = |name: &str| {
            children.iter().find_map(|node| match &node.kind {
                Kind::Tag { name: n, value } if n.eq_ignore_ascii_case(name) => {
                    Some((value.clone(), node.span.clone()))
                }
                _ => None,
            })
        };
        let mut position = Some(Position::start());
        let variant = tag("Variant").map(|(name, span)| (name.to_ascii_lowercase(), span));
        let chess960 = variant.as_ref().is_some_and(|(name, _)| {
            matches!(name.as_str(), "chess960" | "chess 960" | "fischerandom")
        });
        if let Some((variant, span)) = variant
            && !chess960
            && !matches!(variant.as_str(), "standard" | "chess" | "from position")
        {
            position = None;
            self.report(
                span,
                format!(
                    "the variant {variant:?} is not supported, so this game's moves are not checked"
                ),
            );
        }
        if let Some((fen, span)) = tag("FEN")
            && position.is_some()
        {
            position = Position::from_fen(&fen);
            if chess960 {
                position = position.map(Position::in_chess960);
            }
            if position.is_none() {
                self.report(
                    span,
                    format!(
                        "the FEN tag is not a legal position ({}), so this game's moves are \
                         not checked",
                        crate::fen::problem(&fen)
                    ),
                );
            }
        }
        let start_position = position.clone().unwrap_or_else(Position::start);
        let start_fen = position.as_ref().map(Position::fen);

        let mut stack = vec![Frame::new(
            self.at,
            position,
            start_position.move_number(),
            start_position.white_to_move(),
            0,
        )];
        let mut result = None;
        let mut end = self.at;
        loop {
            self.skip_whitespace();
            let Some(&byte) = self.bytes.get(self.at) else {
                break;
            };
            let token_start = self.at;
            let frame_index = stack.len() - 1;
            match byte {
                b'[' => break,
                b'{' => {
                    let close = self.bytes[self.at..].iter().position(|&b| b == b'}');
                    let text_end = close.map_or(self.bytes.len(), |n| self.at + n);
                    let text = self.source[self.at + 1..text_end].trim().to_owned();
                    self.at = (text_end + 1).min(self.bytes.len());
                    if close.is_none() {
                        self.report(
                            token_start..self.at,
                            "this comment is never closed".to_owned(),
                        );
                    }
                    stack[frame_index]
                        .items
                        .push(Self::leaf(Kind::Comment(text), token_start..self.at));
                }
                b';' => {
                    self.at = self.line_end();
                    let text = self.source[token_start + 1..self.at].trim().to_owned();
                    stack[frame_index]
                        .items
                        .push(Self::leaf(Kind::Comment(text), token_start..self.at));
                }
                b'%' if self.at_line_start() => {
                    let node = self.rest_of_line(Kind::Escape);
                    stack[frame_index].items.push(node);
                }
                b'(' if stack.len() > MAX_NESTING => {
                    let node = self.too_deep();
                    stack[frame_index].items.push(node);
                }
                b'(' => {
                    self.at += 1;
                    let frame = &stack[frame_index];
                    let (position, number, white, ply) = match &frame.before {
                        Some(before) => before.clone(),
                        None => {
                            let state =
                                (frame.position.clone(), frame.number, frame.white, frame.ply);
                            self.report(
                                token_start..self.at,
                                "this variation has no move before it".to_owned(),
                            );
                            state
                        }
                    };
                    stack.push(Frame::new(token_start, position, number, white, ply));
                }
                b')' => {
                    self.at += 1;
                    if stack.len() == 1 {
                        self.report(token_start..self.at, "this `)` closes nothing".to_owned());
                        stack[0].items.push(Self::leaf(
                            Kind::Unknown(")".to_owned()),
                            token_start..self.at,
                        ));
                    } else if let Some(frame) = stack.pop() {
                        let line = Node {
                            kind: Kind::Line { variation: true },
                            span: frame.start..self.at,
                            children: frame.items,
                        };
                        stack[frame_index - 1].items.push(line);
                    }
                }
                b'$' => {
                    self.at += 1;
                    while self.bytes.get(self.at).is_some_and(u8::is_ascii_digit) {
                        self.at += 1;
                    }
                    let kind = match self.source[token_start + 1..self.at].parse() {
                        Ok(code) => Kind::Nag(code),
                        Err(_) => Kind::Unknown(self.source[token_start..self.at].to_owned()),
                    };
                    stack[frame_index]
                        .items
                        .push(Self::leaf(kind, token_start..self.at));
                }
                b'}' => {
                    self.at += 1;
                    self.report(token_start..self.at, "this `}` closes nothing".to_owned());
                    stack[frame_index].items.push(Self::leaf(
                        Kind::Unknown("}".to_owned()),
                        token_start..self.at,
                    ));
                }
                _ => {
                    while self.at < self.bytes.len() && !is_word_end(self.bytes[self.at]) {
                        self.at += 1;
                    }
                    let word = &self.source[token_start..self.at];
                    if matches!(word, "1-0" | "0-1" | "1/2-1/2" | "*" | "½-½") {
                        let value = if word == "½-½" { "1/2-1/2" } else { word };
                        result = Some(Self::leaf(
                            Kind::Result(value.to_owned()),
                            token_start..self.at,
                        ));
                        end = self.at;
                        break;
                    }
                    self.word(&mut stack[frame_index], token_start);
                }
            }
            end = self.at;
        }

        // Close variations left open at the end of the game.
        while stack.len() > 1 {
            if let Some(frame) = stack.pop() {
                self.report(
                    frame.start..frame.start + 1,
                    "this variation is never closed".to_owned(),
                );
                let line = Node {
                    kind: Kind::Line { variation: true },
                    span: frame.start..end,
                    children: frame.items,
                };
                let parent = stack.len() - 1;
                stack[parent].items.push(line);
            }
        }
        if let Some(main) = stack.pop()
            && !main.items.is_empty()
        {
            let first = main.items.first().map_or(main.start, |n| n.span.start);
            let last = main.items.last().map_or(first, |n| n.span.end);
            children.push(Node {
                kind: Kind::Line { variation: false },
                span: first..last,
                children: main.items,
            });
        }
        children.extend(result);
        self.check_result(&children);
        let end = children.last().map_or(end, |n| n.span.end).max(start);
        Node {
            kind: Kind::Game { start: start_fen },
            span: start..end,
            children,
        }
    }

    /// Report a result that disagrees with the game: a `Result` tag that
    /// is not the result written after the moves, or either one that is
    /// not the result of a checkmate at the end of the main line.
    fn check_result(&mut self, children: &[Node]) {
        let normal = |value: &str| {
            if value == "\u{bd}-\u{bd}" {
                "1/2-1/2".to_owned()
            } else {
                value.to_owned()
            }
        };
        let tag = children.iter().find_map(|node| match &node.kind {
            Kind::Tag { name, value } if name == "Result" => {
                Some((normal(value), node.span.clone()))
            }
            _ => None,
        });
        let written = children.iter().find_map(|node| match &node.kind {
            Kind::Result(value) => Some((normal(value), node.span.clone())),
            _ => None,
        });
        let mut found = Vec::new();
        if let (Some((tag, _)), Some((value, span))) = (&tag, &written)
            && tag != value
        {
            found.push((
                span.clone(),
                format!("the game ends `{value}`, but its Result tag says `{tag}`"),
            ));
        }
        let last = children
            .iter()
            .filter(|node| matches!(node.kind, Kind::Line { variation: false }))
            .flat_map(|line| line.children.iter().rev())
            .find_map(|item| match &item.kind {
                Kind::Move(data) => Some(data),
                _ => None,
            });
        if let Some(winner) = last.and_then(|data| {
            let played = data.played.as_ref()?;
            played
                .san
                .ends_with('#')
                .then_some(if data.white { "1-0" } else { "0-1" })
        }) {
            for (claim, span) in [tag, written].into_iter().flatten() {
                if claim != "*" && claim != winner {
                    found.push((
                        span,
                        format!(
                            "the game ends in checkmate, so its result is `{winner}`, not \
                             `{claim}`"
                        ),
                    ));
                }
            }
        }
        found.sort_by_key(|(span, _)| span.start);
        for (span, message) in found {
            self.report(span, message);
        }
    }

    /// A variation at `(` that would nest deeper than [`MAX_NESTING`]: the
    /// text up to its matching `)` (or the next game's first tag, or the end
    /// of the file) is one unknown node. Parentheses inside comments are not
    /// counted. The first one in a file is reported.
    fn too_deep(&mut self) -> Node {
        let start = self.at;
        let mut depth = 0usize;
        while let Some(&byte) = self.bytes.get(self.at) {
            match byte {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        self.at += 1;
                        break;
                    }
                }
                b'{' => {
                    let close = self.bytes[self.at..].iter().position(|&b| b == b'}');
                    self.at = close.map_or(self.bytes.len(), |n| self.at + n);
                    continue;
                }
                b'[' if self.at_line_start() => break,
                _ => {}
            }
            self.at += 1;
        }
        if !self.reported_nesting {
            self.reported_nesting = true;
            self.diagnostics.push(Diagnostic::new(
                Code::TooDeep,
                start..start + 1,
                NESTING_MESSAGE,
            ));
        }
        Self::leaf(
            Kind::Unknown(self.source[start..self.at].to_owned()),
            start..self.at,
        )
    }

    /// A movetext word: a move number, a move, or both glued together.
    fn word(&mut self, frame: &mut Frame, start: usize) {
        let end = self.at;
        let word = &self.source[start..end];
        let san_end = start + word.trim_end_matches(['!', '?']).len();
        // Move numbers before the move, as in `12.`, `12...`, `1.2.` and a
        // bare `12`, and stray dots, as in `1 ... e5`.
        let mut move_start = start;
        while move_start < san_end {
            let rest = &self.source[move_start..san_end];
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            let dots = rest[digits..].bytes().take_while(|&b| b == b'.').count();
            if digits > 0 && (dots > 0 || digits == rest.len()) {
                move_start += digits + dots;
            } else if digits == 0 && dots > 0 && dots == rest.len() {
                move_start = san_end;
            } else {
                break;
            }
        }
        let written = &self.source[move_start..san_end];
        let suffix = &self.source[san_end..end];
        if written.is_empty() {
            // A suffix on its own, as in `Nc6 ?!`, annotates the move before.
            if !suffix.is_empty() {
                frame.items.push(Self::suffix(suffix, san_end..end));
            }
            return;
        }

        // `e.p.` written after an en passant capture, as in hand-typed and
        // older PGN, says only what the capture already is.
        if written == "e.p."
            && let Some(Node {
                kind:
                    Kind::Move(MoveData {
                        played: Some(last), ..
                    }),
                ..
            }) = frame.items.last()
            && let Some((Some(before), ..)) = &frame.before
            && before.is_en_passant(&last.uci)
        {
            if !suffix.is_empty() {
                frame.items.push(Self::suffix(suffix, san_end..end));
            }
            return;
        }

        let mut played = None;
        if let Some(position) = &mut frame.position {
            frame.before = Some((Some(position.clone()), frame.number, frame.white, frame.ply));
            match position.play_san(written) {
                Ok(done) => played = Some(done),
                Err(error) => {
                    frame.position = None;
                    self.report(
                        move_start..san_end,
                        format!(
                            "`{written}` {}; the moves after it in this line are not checked",
                            error.describe()
                        ),
                    );
                }
            }
        } else {
            frame.before = Some((None, frame.number, frame.white, frame.ply));
        }
        frame.ply += 1;
        frame.items.push(Self::leaf(
            Kind::Move(MoveData {
                written: written.to_owned(),
                number: frame.number,
                white: frame.white,
                ply: frame.ply,
                played,
            }),
            move_start..san_end,
        ));
        if !frame.white {
            frame.number = frame.number.saturating_add(1);
        }
        frame.white = !frame.white;
        if !suffix.is_empty() {
            frame.items.push(Self::suffix(suffix, san_end..end));
        }
    }

    /// An annotation suffix such as `!?`: a NAG, or unknown text when no
    /// NAG is written that way.
    fn suffix(suffix: &str, span: Range<usize>) -> Node {
        let kind = match nag_of_suffix(suffix) {
            Some(code) => Kind::Nag(code),
            None => Kind::Unknown(suffix.to_owned()),
        };
        Self::leaf(kind, span)
    }
}
