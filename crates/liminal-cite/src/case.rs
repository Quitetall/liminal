//! English titles in sentence case, as CSL keeps them and Pandoc gives
//! them from BibTeX, whose titles are mostly in title case.

use crate::tex::{Rich, Set};

/// `rich` in sentence case. A word, a run of letters and digits, whose
/// first letter is its only capital is lowercased (`Self-Driving` is
/// `self-driving`, `U.S.` is `u.s.`), unless it starts a sentence: the
/// first word, or one after `:`, `.`, `?` or `!` and white space, which is
/// capitalized; a `.` after one letter is an initial's (`U.S. Policy` is
/// `u.s. policy`). A word with another capital (`GPU`, `iPhone`), and a
/// letter braces keep or math or a URL holds, is left as it is.
pub(crate) fn sentence(rich: &mut Rich) {
    let mut start = true;
    // Whether the last mark since the last word ends a sentence, so that
    // white space after it starts one.
    let mut ended = false;
    // The length of the last word, in characters.
    let mut last = 0;
    let mut at = 0;
    while at < rich.len() {
        let c = rich[at].0;
        if !c.is_alphanumeric() {
            if c.is_whitespace() {
                start |= ended;
            } else if c == '.' {
                ended |= last > 1;
            } else if matches!(c, ':' | '?' | '!') {
                ended = true;
            } else if !matches!(c, '"' | ')' | ']' | '\u{2019}' | '\u{201d}') {
                ended = false;
            }
            at += 1;
            continue;
        }
        let end = at
            + rich[at..]
                .iter()
                .take_while(|(c, _)| c.is_alphanumeric())
                .count();
        recase(&mut rich[at..end], start);
        last = end - at;
        start = false;
        ended = false;
        at = end;
    }
}

/// The word `word` cased, at the start of a sentence if `start`.
fn recase(word: &mut [(char, Set)], start: bool) {
    let Some(&(c, set)) = word.first() else {
        return;
    };
    if set.kept || set.verbatim || !(c.is_uppercase() || c.is_lowercase()) {
        return;
    }
    let capitals = word[1..].iter().any(|(c, _)| c.is_uppercase());
    if capitals {
        return;
    }
    let changed = if start {
        single(c.to_uppercase())
    } else {
        single(c.to_lowercase())
    };
    if let Some(changed) = changed {
        word[0].0 = changed;
    }
}

/// The one character a case mapping gives, if it gives one.
fn single(mut mapped: impl Iterator<Item = char>) -> Option<char> {
    let c = mapped.next()?;
    mapped.next().is_none().then_some(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tex;

    fn cased(text: &str) -> String {
        let mut rich = tex::read(text);
        sentence(&mut rich);
        tex::markup(&rich)
    }

    #[test]
    fn words_with_one_capital_are_lowercased_but_at_a_sentence_start() {
        assert_eq!(
            cased(r"A {GPU} Study of {\TeX} Work: the \emph{Very} Best--and $X^2$ Tests"),
            "A GPU study of TeX work: The <i>very</i> best\u{2013}and $X^2$ tests"
        );
        assert_eq!(
            cased("Using GPU and iPhone in NASA's Work? Yes! A Study. Of {Things}"),
            "Using GPU and iPhone in NASA\u{2019}s work? Yes! A study. Of Things"
        );
        assert_eq!(cased("Proc. of Conf"), "Proc. Of conf");
        assert_eq!(cased("A & B < C"), "A & b < c");
        assert_eq!(cased("The 2nd Try. 3D Things"), "The 2nd try. 3D things");
        assert_eq!(
            cased("the Long-Term Input/Output of O'Brien's U.S. Word.Dotted Self-{GPU}-Based"),
            "The long-term input/output of o\u{2019}brien\u{2019}s u.s. word.dotted self-GPU-based"
        );
    }
}
