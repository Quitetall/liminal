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
            // Characters nothing reads, one after another, are one token
            // and one problem.
            let run: usize = rest
                .char_indices()
                .take_while(|&(n, _)| n == 0 || !starts_token(grammar, source, i + n))
                .map(|(_, ch)| ch.len_utf8())
                .sum();
            (run.max(1), UNKNOWN)
        });
        if kind == UNKNOWN {
            let text = &source[i..i + len];
            let shown: String = if text.chars().count() > MAX_SHOWN {
                text.chars().take(MAX_SHOWN).chain(['…']).collect()
            } else {
                text.to_owned()
            };
            problems.push((i..i + len, grammar.unknown.replace("{text}", &shown)));
        }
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

/// The most characters of a run nothing reads that a problem shows.
const MAX_SHOWN: usize = 40;

/// Whether some token of `grammar` matches in `source` at `at`, as the
/// lexer matches them.
fn starts_token(grammar: &Grammar, source: &str, at: usize) -> bool {
    grammar
        .literals
        .iter()
        .any(|lit| source[at..].starts_with(lit.text.as_str()))
        || grammar.tokens.iter().any(|token| {
            let input = Input::new(source).range(at..).anchored(Anchored::Yes);
            token.regex.search(&input).is_some_and(|m| m.end() > at)
        })
}
