//! The rules of chess, behind one small interface.
//!
//! This is the only file that names the rules engine (`cozy-chess`). The rest
//! of the dialect sees a [`Position`], asks it to play a move written in SAN,
//! and gets back the move in canonical SAN and UCI with the position after
//! it. A move is never guessed: it is played only when exactly one legal move
//! matches what was written.

use cozy_chess::{Board, Color, File, GameStatus, Move, Piece, Rank, Square};

/// A chess position with the side to move, castling rights, en passant
/// square and move counters.
#[derive(Debug, Clone)]
pub struct Position {
    board: Board,
    /// Chess960: castling is written in UCI as the king taking its rook.
    chess960: bool,
}

/// A move that was played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Played {
    /// The move in canonical SAN, with `+` or `#`.
    pub san: String,
    /// The move in UCI notation, such as `e2e4` or `e7e8q`.
    pub uci: String,
    /// The position after the move, as FEN.
    pub fen: String,
}

/// Why a move could not be played.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveError {
    /// The text is not a move in SAN.
    NotAMove,
    /// No legal move matches.
    Illegal,
    /// More than one legal move matches.
    Ambiguous,
}

impl MoveError {
    /// A short phrase for a diagnostic.
    #[must_use]
    pub fn describe(self) -> &'static str {
        match self {
            MoveError::NotAMove => "is not a move",
            MoveError::Illegal => "is not legal in this position",
            MoveError::Ambiguous => "matches more than one legal move",
        }
    }
}

enum San {
    Castle {
        short: bool,
    },
    Null,
    Normal {
        piece: Piece,
        from_file: Option<File>,
        from_rank: Option<Rank>,
        to: Square,
        promotion: Option<Piece>,
    },
}

fn piece_of(letter: u8) -> Option<Piece> {
    Some(match letter {
        b'P' => Piece::Pawn,
        b'N' => Piece::Knight,
        b'B' => Piece::Bishop,
        b'R' => Piece::Rook,
        b'Q' => Piece::Queen,
        b'K' => Piece::King,
        _ => return None,
    })
}

fn letter_of(piece: Piece) -> char {
    match piece {
        Piece::Pawn => 'P',
        Piece::Knight => 'N',
        Piece::Bishop => 'B',
        Piece::Rook => 'R',
        Piece::Queen => 'Q',
        Piece::King => 'K',
    }
}

fn file_of(letter: u8) -> Option<File> {
    File::try_index(usize::from(letter.checked_sub(b'a')?))
}

fn rank_of(digit: u8) -> Option<Rank> {
    Rank::try_index(usize::from(digit.checked_sub(b'1')?))
}

fn parse_san(text: &str) -> Option<San> {
    let text = text.trim_end_matches(['+', '#', '!', '?']);
    let text = text.strip_suffix("e.p.").unwrap_or(text);
    match text {
        "O-O" | "0-0" | "o-o" => return Some(San::Castle { short: true }),
        "O-O-O" | "0-0-0" | "o-o-o" => return Some(San::Castle { short: false }),
        "--" | "Z0" | "0000" | "@@@@" => return Some(San::Null),
        _ => {}
    }
    let mut bytes = text.as_bytes();
    let mut promotion = None;
    if let [rest @ .., b'=', letter] = bytes {
        promotion = Some(piece_of(letter.to_ascii_uppercase())?);
        bytes = rest;
    } else if let [rest @ .., digit, letter] = bytes
        && digit.is_ascii_digit()
        && matches!(letter, b'Q' | b'R' | b'B' | b'N')
    {
        promotion = piece_of(*letter);
        bytes = &bytes[..=rest.len()];
    }
    if matches!(promotion, Some(Piece::Pawn | Piece::King)) {
        return None;
    }
    let [rest @ .., file, rank] = bytes else {
        return None;
    };
    let to = Square::new(file_of(*file)?, rank_of(*rank)?);
    let mut rest = rest;
    if let [before @ .., b'x' | b':' | b'-'] = rest {
        rest = before;
    }
    let mut piece = Piece::Pawn;
    if let [letter, after @ ..] = rest
        && let Some(found) = piece_of(*letter)
    {
        piece = found;
        rest = after;
    }
    let mut from_file = None;
    if let [letter, after @ ..] = rest
        && let Some(found) = file_of(*letter)
    {
        from_file = Some(found);
        rest = after;
    }
    let mut from_rank = None;
    if let [digit, after @ ..] = rest
        && let Some(found) = rank_of(*digit)
    {
        from_rank = Some(found);
        rest = after;
    }
    rest.is_empty().then_some(San::Normal {
        piece,
        from_file,
        from_rank,
        to,
        promotion,
    })
}

/// Rewrite a FEN castling field with rook files (`HAha`), as the engine
/// reads it. `K` and `Q` mean the outermost rook on that side of the king
/// (X-FEN), which is the a- or h-file rook in standard chess.
fn shredder_castling(placement: &str, castling: &str) -> Option<String> {
    if castling == "-" {
        return Some(castling.to_owned());
    }
    let back_rank = |white: bool| -> Option<Vec<char>> {
        let rank = placement.split('/').nth(if white { 7 } else { 0 })?;
        let mut squares = Vec::new();
        for c in rank.chars() {
            match c.to_digit(10) {
                Some(empty) => squares.extend(std::iter::repeat_n(' ', empty as usize)),
                None => squares.push(c),
            }
        }
        (squares.len() == 8).then_some(squares)
    };
    let mut out = String::new();
    for c in castling.chars() {
        let white = c.is_ascii_uppercase();
        let (king, rook) = if white { ('K', 'R') } else { ('k', 'r') };
        match c.to_ascii_uppercase() {
            side @ ('K' | 'Q') => {
                let rank = back_rank(white)?;
                let king_file = rank.iter().position(|&p| p == king)?;
                let file = if side == 'K' {
                    (king_file + 1..8).rev().find(|&f| rank[f] == rook)?
                } else {
                    (0..king_file).find(|&f| rank[f] == rook)?
                };
                let letter = char::from(b'a' + u8::try_from(file).ok()?);
                out.push(if white {
                    letter.to_ascii_uppercase()
                } else {
                    letter
                });
            }
            'A'..='H' => out.push(c),
            _ => return None,
        }
    }
    Some(out)
}

impl Position {
    /// The standard starting position.
    #[must_use]
    pub fn start() -> Self {
        Self {
            board: Board::default(),
            chess960: false,
        }
    }

    /// The same position in a Chess960 game, where UCI writes castling as
    /// the king taking its own rook.
    #[must_use]
    pub fn in_chess960(mut self) -> Self {
        self.chess960 = true;
        self
    }

    /// A position from FEN (standard, X-FEN or Shredder castling), or from
    /// the first four fields of one, as in EPD.
    #[must_use]
    pub fn from_fen(fen: &str) -> Option<Self> {
        let mut fields: Vec<&str> = fen.split_ascii_whitespace().collect();
        match fields.len() {
            4 => fields.extend(["0", "1"]),
            6 => {}
            _ => return None,
        }
        // The engine would add the digits up, but FEN has no such board.
        if crate::fen::has_adjacent_digits(fields[0]) {
            return None;
        }
        let castling = shredder_castling(fields[0], fields[2])?;
        fields[2] = &castling;
        Board::from_fen(&fields.join(" "), true)
            .ok()
            .map(|board| Self {
                board,
                chess960: false,
            })
    }

    /// Whether White is to move.
    #[must_use]
    pub fn white_to_move(&self) -> bool {
        self.board.side_to_move() == Color::White
    }

    /// The number of the move about to be played.
    #[must_use]
    pub fn move_number(&self) -> u16 {
        self.board.fullmove_number()
    }

    /// Every legal move, in UCI notation, in the rules engine's order.
    #[must_use]
    pub fn legal_uci(&self) -> Vec<String> {
        self.legal_moves()
            .into_iter()
            .map(|(piece, mv)| self.uci(piece, mv))
            .collect()
    }

    fn legal_moves(&self) -> Vec<(Piece, Move)> {
        let mut moves = Vec::new();
        self.board.generate_moves(|piece_moves| {
            let piece = piece_moves.piece;
            moves.extend(piece_moves.into_iter().map(|mv| (piece, mv)));
            false
        });
        moves
    }

    /// Castling is a king move onto its own rook.
    fn is_castle(&self, piece: Piece, mv: Move) -> bool {
        piece == Piece::King && self.board.color_on(mv.to) == Some(self.board.side_to_move())
    }

    /// The position as FEN. Castling rights are written as X-FEN: `K` and
    /// `Q` for the outermost rook on that side of the king, the rook's file
    /// letter for any other rook, so a right for an inner rook is kept. The
    /// en passant square is given only when a capture there is legal, so
    /// equal positions have equal FEN.
    #[must_use]
    pub fn fen(&self) -> String {
        // The engine writes rook files (Shredder FEN) in the alternate form.
        let shredder = format!("{:#}", self.board);
        let mut fields: Vec<String> = shredder.split(' ').map(str::to_owned).collect();
        if fields.len() > 2 {
            fields[2] = self.xfen_castling(&fields[2]);
        }
        if self.board.en_passant().is_some()
            && !self.en_passant_capture_possible()
            && let Some(field) = fields.get_mut(3)
        {
            "-".clone_into(field);
        }
        fields.join(" ")
    }

    fn en_passant_capture_possible(&self) -> bool {
        self.legal_moves().iter().any(|&(piece, mv)| {
            piece == Piece::Pawn
                && mv.from.file() != mv.to.file()
                && self.board.piece_on(mv.to).is_none()
        })
    }

    /// A Shredder castling field (`HAha`, `Bg`) as X-FEN: a rook file that
    /// is the outermost rook on its side of the king becomes `K` or `Q`.
    fn xfen_castling(&self, shredder: &str) -> String {
        if shredder == "-" {
            return shredder.to_owned();
        }
        let mut out = String::new();
        for c in shredder.chars() {
            let color = if c.is_ascii_uppercase() {
                Color::White
            } else {
                Color::Black
            };
            let Some(file) = file_of(c.to_ascii_lowercase() as u8) else {
                out.push(c);
                continue;
            };
            let rank = Rank::First.relative_to(color);
            let king = self.board.king(color).file();
            let rook_on = |f: File| {
                let square = Square::new(f, rank);
                self.board.piece_on(square) == Some(Piece::Rook)
                    && self.board.color_on(square) == Some(color)
            };
            let outermost = if file > king {
                File::ALL
                    .iter()
                    .rev()
                    .copied()
                    .find(|&f| f > king && rook_on(f))
            } else {
                File::ALL.iter().copied().find(|&f| f < king && rook_on(f))
            };
            let letter = if outermost != Some(file) {
                c
            } else if file > king {
                'K'
            } else {
                'Q'
            };
            out.push(if color == Color::White {
                letter.to_ascii_uppercase()
            } else {
                letter.to_ascii_lowercase()
            });
        }
        out
    }

    /// Whether the side to move is checkmated.
    #[must_use]
    pub fn is_checkmate(&self) -> bool {
        self.board.status() == GameStatus::Won
    }

    /// Whether the move written in UCI is a legal en passant capture.
    #[must_use]
    pub fn is_en_passant(&self, uci: &str) -> bool {
        self.legal_moves().iter().any(|&(piece, mv)| {
            piece == Piece::Pawn
                && mv.from.file() != mv.to.file()
                && self.board.piece_on(mv.to).is_none()
                && self.uci(piece, mv) == uci
        })
    }

    fn uci(&self, piece: Piece, mv: Move) -> String {
        if !self.chess960 && self.is_castle(piece, mv) && mv.from.file() == File::E {
            let rook = mv.to.file();
            if rook == File::H || rook == File::A {
                let file = if rook == File::H { File::G } else { File::C };
                return format!("{}{}", mv.from, Square::new(file, mv.to.rank()));
            }
        }
        mv.to_string()
    }

    fn san(&self, piece: Piece, mv: Move, legal: &[(Piece, Move)]) -> String {
        let mut san = String::new();
        if self.is_castle(piece, mv) {
            san.push_str(if mv.to.file() > mv.from.file() {
                "O-O"
            } else {
                "O-O-O"
            });
        } else if piece == Piece::Pawn {
            if mv.from.file() != mv.to.file() {
                san.push_str(&mv.from.file().to_string());
                san.push('x');
            }
            san.push_str(&mv.to.to_string());
            if let Some(promotion) = mv.promotion {
                san.push('=');
                san.push(letter_of(promotion));
            }
        } else {
            san.push(letter_of(piece));
            let rivals: Vec<Move> = legal
                .iter()
                .filter(|&&(other_piece, other)| {
                    other_piece == piece
                        && other.to == mv.to
                        && other.from != mv.from
                        && !self.is_castle(other_piece, other)
                })
                .map(|&(_, other)| other)
                .collect();
            if !rivals.is_empty() {
                let shares_file = rivals.iter().any(|r| r.from.file() == mv.from.file());
                let shares_rank = rivals.iter().any(|r| r.from.rank() == mv.from.rank());
                if !shares_file {
                    san.push_str(&mv.from.file().to_string());
                } else if !shares_rank {
                    san.push_str(&mv.from.rank().to_string());
                } else {
                    san.push_str(&mv.from.to_string());
                }
            }
            if self.board.piece_on(mv.to).is_some() {
                san.push('x');
            }
            san.push_str(&mv.to.to_string());
        }
        san
    }

    /// Play a move written in SAN. Long algebraic moves such as `e2e4` and
    /// `Ng1-f3` are accepted too. On an error the position is unchanged.
    ///
    /// # Errors
    ///
    /// Fails when the text is not a move, or when no legal move or more than
    /// one legal move matches it.
    pub fn play_san(&mut self, text: &str) -> Result<Played, MoveError> {
        let wanted = parse_san(text).ok_or(MoveError::NotAMove)?;
        if matches!(wanted, San::Null) {
            self.board = self.board.null_move().ok_or(MoveError::Illegal)?;
            return Ok(Played {
                san: "--".to_owned(),
                uci: "0000".to_owned(),
                fen: self.fen(),
            });
        }
        let legal = self.legal_moves();
        let mut matches = legal.iter().copied().filter(|&(piece, mv)| match wanted {
            San::Castle { short } => {
                self.is_castle(piece, mv) && (mv.to.file() > mv.from.file()) == short
            }
            San::Normal {
                piece: wanted_piece,
                from_file,
                from_rank,
                to,
                promotion,
            } => {
                piece == wanted_piece
                    && mv.to == to
                    && mv.promotion == promotion
                    && from_file.is_none_or(|file| mv.from.file() == file)
                    && from_rank.is_none_or(|rank| mv.from.rank() == rank)
                    && !self.is_castle(piece, mv)
            }
            San::Null => false,
        });
        let (piece, mv) = matches.next().ok_or(MoveError::Illegal)?;
        if matches.next().is_some() {
            return Err(MoveError::Ambiguous);
        }
        Ok(self.play(piece, mv, &legal))
    }

    /// Play a move written in UCI notation, such as `e2e4` or `e7e8q`, as an
    /// engine writes it. On an error the position is unchanged.
    ///
    /// # Errors
    ///
    /// Fails when no legal move is written that way.
    pub fn play_uci(&mut self, text: &str) -> Result<Played, MoveError> {
        let legal = self.legal_moves();
        let (piece, mv) = legal
            .iter()
            .copied()
            .find(|&(piece, mv)| self.uci(piece, mv) == text)
            .ok_or(MoveError::Illegal)?;
        Ok(self.play(piece, mv, &legal))
    }

    /// Play a legal move and describe it.
    fn play(&mut self, piece: Piece, mv: Move, legal: &[(Piece, Move)]) -> Played {
        let mut san = self.san(piece, mv, legal);
        let uci = self.uci(piece, mv);
        self.board.play_unchecked(mv);
        if !self.board.checkers().is_empty() {
            san.push(if self.board.status() == GameStatus::Won {
                '#'
            } else {
                '+'
            });
        }
        Played {
            san,
            uci,
            fen: self.fen(),
        }
    }
}
