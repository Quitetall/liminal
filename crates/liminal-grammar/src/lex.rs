//! Cutting a file into tokens, by a grammar's patterns and quoted words.

use regex_automata::{Anchored, Input};

use crate::compile::{Grammar, Kind, UNKNOWN};
use crate::syntax::{Class, Span};

/// A token of a file being read: its kind and where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Tok {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
}

/// The tokens of `source` from byte `at`, but those the rules never see
/// at all (`skip` tokens), and what is wrong with them.
pub(crate) fn lex(grammar: &Grammar, source: &str, at: usize) -> (Vec<Tok>, Vec<(Span, String)>) {
    let mut tokens = Vec::new();
    let mut problems = Vec::new();
    let mut i = at;
    while i < source.len() {
        let rest = &source[i..];
        // The longest match; a quoted word wins a tie with a pattern.
        let mut best: Option<(usize, Kind)> = None;
        for (n, lit) in grammar.literals.iter().enumerate() {
            if rest.starts_with(lit.text.as_str())
                && best.is_none_or(|(len, _)| lit.text.len() > len)
            {
                let kind = Kind::try_from(grammar.tokens.len() + n).unwrap_or(UNKNOWN);
                best = Some((lit.text.len(), kind));
            }
        }
        for (n, token) in grammar.tokens.iter().enumerate() {
            let input = Input::new(source).range(i..).anchored(Anchored::Yes);
            if let Some(m) = token.regex.search(&input) {
                let len = m.end() - i;
                if len > 0 && best.is_none_or(|(best_len, _)| len > best_len) {
                    best = Some((len, Kind::try_from(n).unwrap_or(UNKNOWN)));
                }
            }
        }
        let (len, kind) = best.unwrap_or_else(|| {
            let ch = rest.chars().next().unwrap_or('\u{FFFD}');
            problems.push((
                i..i + ch.len_utf8(),
                grammar.unknown.replace("{text}", &ch.to_string()),
            ));
            (ch.len_utf8(), UNKNOWN)
        });
        let end = i + len;
        let text = &source[i..end];
        let class = grammar.kind_class(kind);
        if kind != UNKNOWN {
            // A node holds NUL as U+FFFD, so the file would not be written
            // back as it is; nothing in a language means NUL.
            for (n, b) in text.bytes().enumerate() {
                if b == 0 {
                    problems.push((i + n..i + n + 1, "a NUL is read as U+FFFD".to_owned()));
                }
            }
        }
        if class == Some(Class::Error)
            && let Some(message) = &grammar.tokens[usize::from(kind)].message
        {
            problems.push((i..end, message.replace("{text}", text)));
        }
        if class != Some(Class::Skip) {
            tokens.push(Tok {
                kind,
                start: i,
                end,
            });
        }
        i = end;
    }
    (tokens, problems)
}
