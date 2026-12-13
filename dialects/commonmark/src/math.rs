//! `gfmx@1` TeX math, `$…$` and `$$…$$`, read as pandoc 3.11 reads it
//! (commonmark-extensions 0.2.8, `tex_math_dollars`).
//!
//! Between the dollars, `\` escapes the next character, `{…}` groups
//! nest, and `%` starts a comment that runs to the end of the line. None
//! of the three ends the math: a `$` (or `$$`) inside a group, a comment
//! or after a `\` is TeX. A `}` with no group open ends the attempt.
//!
//! - **Inline**, `$…$`: the opener is not followed by whitespace. The
//!   first `$` outside groups and comments must close it: it may not
//!   follow whitespace or be followed by an ASCII digit, and the math may
//!   not be empty; otherwise the opener is text.
//! - **Display**, `$$…$$`: the first `$$` outside groups and comments
//!   closes it; a single `$` is TeX. It may be empty.
//!
//! A failed opener is a `$` of text, and the next character is tried
//! again. Reading from every `$` of a paragraph is linear in its length:
//! the scan from a position, outside groups and comments, always ends at
//! the same place, so each position remembers where its scan ended, for
//! groups and for each kind of math, and no scan walks past a position
//! another scan has walked.

/// Where a scan ended, as remembered: not yet known, nowhere (the text
/// ended first, or a `}` closed nothing), or an offset.
const UNKNOWN: u32 = u32::MAX;
const NOWHERE: u32 = u32::MAX - 1;

/// What a scan looks for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Goal {
    /// The `}` that closes a group whose inside starts here.
    Close,
    /// The first `$` outside groups and comments.
    Dollar,
    /// The first `$$` outside groups and comments.
    Dollars,
}

/// One math span found at a `$`: whether it is display math, the TeX's
/// range, and the offset after its closer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) display: bool,
    pub(crate) tex: std::ops::Range<usize>,
    pub(crate) end: usize,
}

/// Reads math in one inline text, remembering every scan.
pub(crate) struct MathScanner {
    /// For each goal, where the scan from each offset ended.
    ends: [Vec<u32>; 3],
    /// The offsets of the text's line feeds, for comments.
    line_feeds: Vec<u32>,
}

impl MathScanner {
    /// A scanner for `text`. A text too long to remember offsets of, 4 GiB
    /// or more, holds no math.
    pub(crate) fn new(text: &str) -> Self {
        let size = if u32::try_from(text.len()).is_ok_and(|n| n < NOWHERE) {
            text.len() + 1
        } else {
            0
        };
        let line_feeds = text
            .bytes()
            .enumerate()
            .filter(|&(_, b)| b == b'\n')
            .filter_map(|(at, _)| u32::try_from(at).ok())
            .collect();
        Self {
            ends: [
                vec![UNKNOWN; size],
                vec![UNKNOWN; size],
                vec![UNKNOWN; size],
            ],
            line_feeds,
        }
    }

    /// The math that starts at the `$` at `at`, if any.
    pub(crate) fn at(&mut self, text: &str, at: usize) -> Option<Found> {
        let bytes = text.as_bytes();
        debug_assert_eq!(bytes.get(at), Some(&b'$'));
        if self.ends[0].len() != bytes.len() + 1 {
            return None;
        }
        if bytes.get(at + 1) == Some(&b'$')
            && let Some(close) = self.scan(bytes, Goal::Dollars, at + 2)
        {
            return Some(Found {
                display: true,
                tex: at + 2..close,
                end: close + 2,
            });
        }
        let first = *bytes.get(at + 1)?;
        if matches!(first, b' ' | b'\t' | b'\n' | b'\r') {
            return None;
        }
        let close = self.scan(bytes, Goal::Dollar, at + 1)?;
        let empty = close == at + 1;
        let after_space = matches!(bytes[close - 1], b' ' | b'\t' | b'\n' | b'\r');
        let before_digit = bytes.get(close + 1).is_some_and(u8::is_ascii_digit);
        if empty || after_space || before_digit {
            return None;
        }
        Some(Found {
            display: false,
            tex: at + 1..close,
            end: close + 1,
        })
    }

    /// The offset after the line feed that ends the line holding `at`, or
    /// the text's end.
    fn line_end(&self, at: usize, len: usize) -> usize {
        let index = self.line_feeds.partition_point(|&k| (k as usize) < at);
        self.line_feeds.get(index).map_or(len, |&k| k as usize + 1)
    }

    /// Where the scan for `goal` from `start` ends, outside groups and
    /// comments. Nested groups are scanned on a stack of frames, not by
    /// recursion, and every offset a frame walks remembers the frame's
    /// end.
    fn scan(&mut self, bytes: &[u8], goal: Goal, start: usize) -> Option<usize> {
        let len = bytes.len();
        // Each frame: its goal and where its walked offsets start in
        // `walked`.
        let mut frames: Vec<(Goal, usize)> = vec![(goal, 0)];
        let mut walked: Vec<u32> = Vec::new();
        let mut at = start;
        loop {
            let &(goal, _) = frames.last()?;
            let known = self.ends[goal as usize][at];
            let mut ended = if known == UNKNOWN {
                walked.push(u32::try_from(at).unwrap_or(NOWHERE));
                match bytes.get(at) {
                    None => Some(None),
                    Some(b'\\') => {
                        at = (at + 2).min(len);
                        None
                    }
                    Some(b'%') => {
                        at = self.line_end(at, len);
                        None
                    }
                    Some(b'{') => {
                        frames.push((Goal::Close, walked.len()));
                        at += 1;
                        None
                    }
                    Some(b'}') => Some((goal == Goal::Close).then_some(at)),
                    Some(b'$') if goal == Goal::Dollar => Some(Some(at)),
                    Some(b'$') if goal == Goal::Dollars && bytes.get(at + 1) == Some(&b'$') => {
                        Some(Some(at))
                    }
                    Some(_) => {
                        at += 1;
                        None
                    }
                }
            } else {
                Some((known != NOWHERE).then_some(known as usize))
            };
            // Finish frames: one that ended, and every frame around a group
            // that never closed.
            while let Some(end) = ended.take() {
                let (goal, from) = frames.pop()?;
                let remembered = end.map_or(NOWHERE, |e| u32::try_from(e).unwrap_or(NOWHERE));
                for offset in walked.drain(from..) {
                    self.ends[goal as usize][offset as usize] = remembered;
                }
                if frames.is_empty() {
                    return end;
                }
                match end {
                    Some(close) => at = close + 1,
                    None => ended = Some(None),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The math read at each `$` of `text` from the left, as the inline
    /// phase reads it: `(display, tex)` for each found.
    fn read(text: &str) -> Vec<(bool, &str)> {
        let mut scanner = MathScanner::new(text);
        let mut found = Vec::new();
        let mut at = 0;
        while let Some(k) = text[at..].find('$') {
            let dollar = at + k;
            match scanner.at(text, dollar) {
                Some(math) => {
                    found.push((math.display, &text[math.tex]));
                    at = math.end;
                }
                None => at = dollar + 1,
            }
        }
        found
    }

    #[test]
    fn math_reads_as_pandoc_reads_it() {
        assert_eq!(read("$x$ and $$y$$"), [(false, "x"), (true, "y")]);
        assert_eq!(read("$ x$ $x $ $x$1 $$"), []);
        assert_eq!(read("$$$$"), [(true, "")]);
        assert_eq!(read("$$a$"), [(false, "a")]);
        assert_eq!(read("$$$a$$$"), [(true, "$a")]);
        assert_eq!(read("$1$2$3$"), [(false, "3")]);
        assert_eq!(read("$1{$2$}3$"), [(false, "1{$2$}3")]);
        assert_eq!(read("$a%$ x\n+b$"), [(false, "a%$ x\n+b")]);
        assert_eq!(read("$a%$"), []);
        assert_eq!(read("$a\\%{b$c$}$"), [(false, "a\\%{b$c$}")]);
        assert_eq!(read("$}$ ${}$"), [(false, "{}")]);
        assert_eq!(read("$\\{$"), [(false, "\\{")]);
        assert_eq!(read("$a\\$"), []);
    }

    /// Text built to make each `$` scan the rest again: each scan stops
    /// where an earlier one walked.
    #[test]
    fn hostile_text_reads_in_linear_time() {
        for unit in ["$a{", "${%", "$", "$a%", "{$%", "$\\", "${", "$}", "$$a{"] {
            let text = format!("{}\n{}", unit.repeat(200_000), "x".repeat(200_000));
            assert!(read(&text).len() <= text.len());
        }
    }
}
