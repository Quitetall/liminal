//! The `lsp_session` target's input: a run of messages an editor sends the
//! language server, each a line that starts with `\x01`, with what follows
//! it, up to the next such line, as its text.
//!
//! ```text
//! \x01o a.md              open a.md with the text below
//! # A
//! [b](b.md#part)
//! \x01f a.md              change all of a.md to the text below
//! \x01c a.md 1 0 1 4      change line 1, columns 0 to 4 of a.md to the text below
//! \x01s a.md              save a.md
//! \x01x a.md              close a.md
//! \x01r d a.md 2 5        a request at line 2, column 5 of a.md (see below)
//! ```
//!
//! A request's kind is one letter: `d` definition, `h` hover, `c`
//! completion, `f` references, `n` rename (to the first line of the text),
//! `p` prepare rename, `s` document symbols, `a` code actions, `o` folding
//! ranges, `e` selection ranges, `l` document links, `w` workspace symbols
//! and `q` the `liminal.query` command (both with the first line of the
//! text as the query). No other command is sent: `liminal.preview` and
//! `liminal.run` start programs.
//!
//! Names are made root-relative and `/`-separated, as in [`crate::ops`].

/// One message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// `didOpen`, with the text.
    Open(String, String),
    /// `didChange` of the whole text.
    Replace(String, String),
    /// `didChange` of a range: start line and column, end line and column.
    Change(String, [u32; 4], String),
    /// `didSave`.
    Save(String),
    /// `didClose`.
    Close(String),
    /// A request: its kind, file, line, column and text.
    Request(char, String, u32, u32, String),
}

/// The most messages read from one input.
const MAX_MESSAGES: usize = 64;

/// The request kinds, as the letters of the module documentation.
pub const KINDS: &str = "dhcfnpsaoelwq";

/// A name as the server's files take it, or `None` if nothing is left.
fn name(raw: &str) -> Option<String> {
    let parts: Vec<&str> = raw
        .split(['/', '\\'])
        .filter(|part| !part.is_empty() && *part != "." && *part != "..")
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The messages of `text`.
pub fn parse(text: &str) -> Vec<Message> {
    let mut messages = Vec::new();
    for chunk in text.split('\x01').skip(1) {
        if messages.len() == MAX_MESSAGES {
            break;
        }
        let (head, body) = chunk.split_once('\n').unwrap_or((chunk, ""));
        let mut words = head.split(' ');
        let Some(what) = words.next() else { continue };
        let number = |word: Option<&str>| word.and_then(|w| w.parse::<u32>().ok()).unwrap_or(0);
        let message = match what {
            "o" => words
                .next()
                .and_then(name)
                .map(|n| Message::Open(n, body.to_owned())),
            "f" => words
                .next()
                .and_then(name)
                .map(|n| Message::Replace(n, body.to_owned())),
            "c" => words.next().and_then(name).map(|n| {
                let at = [
                    number(words.next()),
                    number(words.next()),
                    number(words.next()),
                    number(words.next()),
                ];
                Message::Change(n, at, body.to_owned())
            }),
            "s" => words.next().and_then(name).map(Message::Save),
            "x" => words.next().and_then(name).map(Message::Close),
            "r" => {
                let kind = words.next().and_then(|w| w.chars().next());
                let file = words.next().and_then(name);
                match (kind.filter(|k| KINDS.contains(*k)), file) {
                    (Some(kind), Some(file)) => {
                        let line = number(words.next());
                        let column = number(words.next());
                        Some(Message::Request(kind, file, line, column, body.to_owned()))
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        messages.extend(message);
    }
    messages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_read_from_their_lines() {
        let text =
            "\x01o ./a.md\n# A\n\x01c a.md 0 2 0 3\nB\x01r d a.md 0 1\n\x01r z a.md\n\x01x a.md";
        assert_eq!(
            parse(text),
            [
                Message::Open("a.md".into(), "# A\n".into()),
                Message::Change("a.md".into(), [0, 2, 0, 3], "B".into()),
                Message::Request('d', "a.md".into(), 0, 1, String::new()),
                Message::Close("a.md".into()),
            ]
        );
    }
}
