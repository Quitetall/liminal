//! TeX in a BibTeX field, read into text: accents and special letters as
//! the characters they write, `\emph` and its kind as styles, braces as
//! case kept, math and URLs as written, and TeX's dashes, ties and quotes
//! as the characters they set.
//!
//! The reader keeps its own stack, so braces nested however deep cost no
//! recursion.

use std::ops::Range;

/// The styles a character is set in, as bits.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Style(u8);

impl Style {
    pub(crate) const ITALIC: Self = Self(1);
    pub(crate) const BOLD: Self = Self(2);
    pub(crate) const SMALL_CAPS: Self = Self(4);
    pub(crate) const SUPERSCRIPT: Self = Self(8);
    pub(crate) const SUBSCRIPT: Self = Self(16);

    /// Every style, in the order their tags open.
    const ALL: [(Self, &'static str, &'static str); 5] = [
        (Self::ITALIC, "<i>", "</i>"),
        (Self::BOLD, "<b>", "</b>"),
        (
            Self::SMALL_CAPS,
            "<span style=\"font-variant:small-caps;\">",
            "</span>",
        ),
        (Self::SUPERSCRIPT, "<sup>", "</sup>"),
        (Self::SUBSCRIPT, "<sub>", "</sub>"),
    ];

    fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    fn has(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

/// How a character is set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Set {
    /// Braces keep its case.
    pub(crate) kept: bool,
    /// Written as it is, never cased: math or a URL.
    pub(crate) verbatim: bool,
    /// Its styles.
    pub(crate) style: Style,
}

/// Text read from TeX: each character and how it is set.
pub(crate) type Rich = Vec<(char, Set)>;

/// No break space, what `~` ties with.
const TIE: char = '\u{a0}';

/// What a group on the reader's stack is.
#[derive(Clone, Copy)]
struct Frame {
    /// How its characters are set.
    set: Set,
}

/// `tex` read into text. White space, line breaks among it, is one space,
/// and none is at either end.
pub(crate) fn read(tex: &str) -> Rich {
    let chars: Vec<char> = tex.chars().collect();
    let mut out: Rich = Vec::with_capacity(chars.len());
    let mut stack = vec![Frame {
        set: Set::default(),
    }];
    // Each command's argument group pushes a frame and each plain brace
    // group one too, so `}` always pops the group it closes.
    let mut quotes = 0usize;
    let mut at = 0;
    while at < chars.len() {
        let set = stack.last().map_or_else(Set::default, |frame| frame.set);
        let c = chars[at];
        match c {
            '{' => {
                stack.push(Frame {
                    set: Set { kept: true, ..set },
                });
                at += 1;
            }
            '}' => {
                if stack.len() > 1 {
                    stack.pop();
                }
                at += 1;
            }
            '\\' => at = command(&chars, at, set, &mut stack, &mut out),
            '$' => at = math(&chars, at, set, &mut out),
            '~' => {
                out.push((TIE, set));
                at += 1;
            }
            '-' => {
                // TeX's ligatures, from the left: `---` an em dash, `--`
                // an en dash. The whole run at once, so a long one is read
                // once.
                let run = chars[at..].iter().take_while(|&&c| c == '-').count();
                out.extend(std::iter::repeat_n(('\u{2014}', set), run / 3));
                match run % 3 {
                    2 => out.push(('\u{2013}', set)),
                    1 => out.push(('-', set)),
                    _ => {}
                }
                at += run;
            }
            '`' => {
                if chars.get(at + 1) == Some(&'`') {
                    at += 2;
                } else {
                    quotes += 1;
                    at += 1;
                }
                out.push(('\u{201c}', set));
            }
            '\'' => {
                if chars.get(at + 1) == Some(&'\'') {
                    out.push(('\u{201d}', set));
                    at += 2;
                } else if quotes > 0 {
                    quotes -= 1;
                    out.push(('\u{201d}', set));
                    at += 1;
                } else {
                    out.push(('\u{2019}', set));
                    at += 1;
                }
            }
            c if c.is_whitespace() => {
                push_space(&mut out, set);
                at += 1;
            }
            c => {
                out.push((c, set));
                at += 1;
            }
        }
    }
    trim(&mut out);
    out
}

/// One space, unless one is already last or nothing is written yet.
fn push_space(out: &mut Rich, set: Set) {
    if out.last().is_some_and(|&(last, _)| last != ' ') {
        out.push((' ', set));
    }
}

fn trim(out: &mut Rich) {
    while out.last().is_some_and(|&(c, _)| c == ' ') {
        out.pop();
    }
}

/// Math from the `$` at `at`, written as it is with its `$`s. Gives where
/// reading goes on.
fn math(chars: &[char], at: usize, set: Set, out: &mut Rich) -> usize {
    let fence = if chars.get(at + 1) == Some(&'$') {
        2
    } else {
        1
    };
    let mut end = at + fence;
    while end < chars.len() {
        if chars[end] == '\\' {
            end += 2;
            continue;
        }
        if chars[end] == '$' {
            break;
        }
        end += 1;
    }
    let close = (end + fence).min(chars.len());
    let verbatim = Set {
        verbatim: true,
        ..set
    };
    out.extend(chars[at..close].iter().map(|&c| (c, verbatim)));
    close
}

/// The name of the command at `at` (after its `\`) and where it ends: a
/// run of letters, or one other character.
fn name(chars: &[char], at: usize) -> (String, usize) {
    let start = at + 1;
    let Some(&first) = chars.get(start) else {
        return (String::new(), start);
    };
    if !first.is_ascii_alphabetic() {
        return (first.to_string(), start + 1);
    }
    let end = start
        + chars[start..]
            .iter()
            .take_while(|c| c.is_ascii_alphabetic())
            .count();
    (chars[start..end].iter().collect(), end)
}

/// The command at `at`, read into `out` or onto `stack`. Gives where
/// reading goes on.
fn command(chars: &[char], at: usize, set: Set, stack: &mut Vec<Frame>, out: &mut Rich) -> usize {
    let (name, mut end) = name(chars, at);
    let letters = name.chars().all(|c| c.is_ascii_alphabetic()) && !name.is_empty();
    if letters {
        // TeX drops the white space after a control word.
        while chars.get(end).is_some_and(|c| c.is_whitespace()) {
            end += 1;
        }
    }
    if let Some(mark) = accent(&name) {
        return accented(chars, end, mark, set, out);
    }
    if let Some(text) = letter(&name) {
        out.extend(text.chars().map(|c| (c, set)));
        // `\ss{}`: the empty group ends the word, and writes nothing.
        if chars.get(end) == Some(&'{') && chars.get(end + 1) == Some(&'}') {
            end += 2;
        }
        return end;
    }
    match name.as_str() {
        "url" => verbatim_group(chars, end, set, out),
        "href" => {
            // The URL is left out; the text is read.
            let after_url = skip_group(chars, end);
            open_argument(chars, after_url, set, stack)
        }
        "-" | "/" | "" => end,
        " " | "\\" => {
            push_space(out, set);
            end
        }
        _ => {
            let style = match name.as_str() {
                "emph" | "textit" | "textsl" | "it" | "em" | "sl" => Some(Style::ITALIC),
                "textbf" | "bf" => Some(Style::BOLD),
                "textsc" | "sc" => Some(Style::SMALL_CAPS),
                "textsuperscript" => Some(Style::SUPERSCRIPT),
                "textsubscript" => Some(Style::SUBSCRIPT),
                _ => None,
            };
            let set = Set {
                style: style.map_or(set.style, |style| set.style.with(style)),
                ..set
            };
            if !letters {
                // `\&`, `\%`, `\{`: the character itself.
                out.extend(name.chars().map(|c| (c, set)));
                return end;
            }
            if chars.get(end) == Some(&'{') {
                return open_argument(chars, end, set, stack);
            }
            // A declaration such as `\it` sets the rest of its group.
            if let (Some(style), Some(frame)) = (style, stack.last_mut()) {
                frame.set.style = frame.set.style.with(style);
            }
            end
        }
    }
}

/// The argument group at `at`, if one is there, pushed as a frame set as
/// `set` (its braces keep no case). Gives where reading goes on.
fn open_argument(chars: &[char], at: usize, set: Set, stack: &mut Vec<Frame>) -> usize {
    if chars.get(at) == Some(&'{') {
        stack.push(Frame { set });
        at + 1
    } else {
        at
    }
}

/// The group at `at`: what its braces hold, and where it ends, after its
/// `}`, or at the end of the text if it never closes; `None` if no group
/// is there.
fn group(chars: &[char], at: usize) -> Option<(Range<usize>, usize)> {
    if chars.get(at) != Some(&'{') {
        return None;
    }
    let mut depth = 0usize;
    for (offset, &c) in chars[at..].iter().enumerate() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    let close = at + offset;
                    return Some((at + 1..close, close + 1));
                }
            }
            _ => {}
        }
    }
    Some((at + 1..chars.len(), chars.len()))
}

/// Where the group at `at` ends (see [`group`]); `at` if none is there.
fn skip_group(chars: &[char], at: usize) -> usize {
    group(chars, at).map_or(at, |(_, end)| end)
}

/// The group at `at` written as it is: a URL. Gives where reading goes on.
fn verbatim_group(chars: &[char], at: usize, set: Set, out: &mut Rich) -> usize {
    let Some((inner, end)) = group(chars, at) else {
        return at;
    };
    let verbatim = Set {
        verbatim: true,
        ..set
    };
    out.extend(chars[inner].iter().map(|&c| (c, verbatim)));
    end
}

/// The combining mark an accent command writes.
fn accent(name: &str) -> Option<char> {
    Some(match name {
        "'" => '\u{301}',
        "`" => '\u{300}',
        "^" => '\u{302}',
        "\"" => '\u{308}',
        "~" => '\u{303}',
        "=" => '\u{304}',
        "." => '\u{307}',
        "u" => '\u{306}',
        "v" => '\u{30c}',
        "H" => '\u{30b}',
        "c" => '\u{327}',
        "k" => '\u{328}',
        "r" => '\u{30a}',
        "d" => '\u{323}',
        "b" => '\u{331}',
        _ => return None,
    })
}

/// The letter the accent `mark` is set on at `at`: `\'e`, `\'{e}`,
/// `\'{\i}`, read into `out`. Gives where reading goes on.
fn accented(chars: &[char], at: usize, mark: char, set: Set, out: &mut Rich) -> usize {
    // What a group holds after the letter accented is kept as written.
    let mut rest: &[char] = &[];
    let (base, end) = if let Some((inner, end)) = group(chars, at) {
        let inner = &chars[inner];
        let inner = &inner[inner.iter().take_while(|c| c.is_whitespace()).count()..];
        let base = match inner {
            ['\\', letter @ ('i' | 'j'), after @ ..]
                if !after.first().is_some_and(char::is_ascii_alphabetic) =>
            {
                // A control word swallows the white space after it.
                rest = &after[after.iter().take_while(|c| c.is_whitespace()).count()..];
                Some(*letter)
            }
            [first, after @ ..] => {
                rest = after;
                Some(*first)
            }
            [] => None,
        };
        (base, end)
    } else {
        match chars.get(at) {
            Some('\\') => {
                let (name, end) = name(chars, at);
                match name.as_str() {
                    "i" => (Some('i'), end),
                    "j" => (Some('j'), end),
                    _ => (None, at),
                }
            }
            Some(&c) => (Some(c), at + 1),
            None => (None, at),
        }
    };
    match base {
        Some(base) => {
            if let Some(composed) = compose(base, mark) {
                out.push((composed, set));
            } else {
                out.push((base, set));
                out.push((mark, set));
            }
        }
        None => out.push((mark, set)),
    }
    out.extend(rest.iter().map(|&c| (c, set)));
    end
}

/// The text a command that takes no argument writes.
fn letter(name: &str) -> Option<&'static str> {
    Some(match name {
        "ss" => "ß",
        "o" => "ø",
        "O" => "Ø",
        "aa" => "å",
        "AA" => "Å",
        "ae" => "æ",
        "AE" => "Æ",
        "oe" => "œ",
        "OE" => "Œ",
        "l" => "ł",
        "L" => "Ł",
        "i" => "ı",
        "j" => "ȷ",
        "TeX" => "TeX",
        "LaTeX" => "LaTeX",
        "BibTeX" => "BibTeX",
        "ldots" | "dots" | "textellipsis" => "…",
        "textendash" => "\u{2013}",
        "textemdash" => "\u{2014}",
        "S" => "§",
        "P" => "¶",
        "copyright" | "textcopyright" => "©",
        "textregistered" => "®",
        "texttrademark" => "™",
        "dag" => "†",
        "ddag" => "‡",
        "pounds" | "textsterling" => "£",
        "euro" => "€",
        _ => return None,
    })
}

/// The letter `base` with the combining `mark` as one character, if
/// Unicode has one: the accented Latin letters BibTeX files write.
fn compose(base: char, mark: char) -> Option<char> {
    let pairs: &str = match mark {
        '\u{301}' => "aáeéiíoóuúyýAÁEÉIÍOÓUÚYÝcćCĆnńNŃsśSŚzźZŹlĺLĹrŕRŔgǵGǴ",
        '\u{300}' => "aàeèiìoòuùAÀEÈIÌOÒUÙnǹNǸ",
        '\u{302}' => "aâeêiîoôuûAÂEÊIÎOÔUÛcĉCĈgĝGĜhĥHĤjĵJĴsŝSŜwŵWŴyŷYŶ",
        '\u{308}' => "aäeëiïoöuüyÿAÄEËIÏOÖUÜYŸ",
        '\u{303}' => "aãnñoõAÃNÑOÕiĩIĨuũUŨ",
        '\u{304}' => "aāeēiīoōuūAĀEĒIĪOŌUŪ",
        '\u{307}' => "cċCĊeėEĖgġGĠzżZŻIİ",
        '\u{306}' => "aăAĂgğGĞuŭUŬeĕEĔiĭIĬoŏOŎ",
        '\u{30c}' => "cčCČsšSŠzžZŽrřRŘeěEĚnňNŇdďDĎtťTŤ",
        '\u{30b}' => "oőOŐuűUŰ",
        '\u{327}' => "cçCÇsşSŞtţTŢgģGĢkķKĶlļLĻnņNŅrŗRŖ",
        '\u{328}' => "aąAĄeęEĘiįIĮuųUŲ",
        '\u{30a}' => "aåAÅuůUŮ",
        _ => return None,
    };
    let mut chars = pairs.chars();
    while let (Some(plain), Some(composed)) = (chars.next(), chars.next()) {
        if plain == base {
            return Some(composed);
        }
    }
    None
}

/// `rich` as plain text.
pub(crate) fn plain(rich: &[(char, Set)]) -> String {
    rich.iter().map(|&(c, _)| c).collect()
}

/// `rich` as a CSL-JSON string: its styles as the HTML-like tags CSL-JSON
/// takes.
pub(crate) fn markup(rich: &[(char, Set)]) -> String {
    let mut out = String::with_capacity(rich.len());
    let mut open: Vec<Style> = Vec::new();
    for &(c, set) in rich {
        // Close from the outermost style this character is not set in,
        // innermost first; what is still set opens again below.
        if let Some(from) = open.iter().position(|&style| !set.style.has(style)) {
            while open.len() > from {
                if let Some(last) = open.pop()
                    && let Some((_, _, close)) =
                        Style::ALL.iter().find(|(style, ..)| *style == last)
                {
                    out.push_str(close);
                }
            }
        }
        for (style, start, _) in Style::ALL {
            if set.style.has(style) && !open.contains(&style) {
                open.push(style);
                out.push_str(start);
            }
        }
        out.push(c);
    }
    while let Some(last) = open.pop() {
        if let Some((_, _, close)) = Style::ALL.iter().find(|(style, ..)| *style == last) {
            out.push_str(close);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(tex: &str) -> String {
        markup(&read(tex))
    }

    #[test]
    fn accents_and_letters_are_the_characters_they_write() {
        assert_eq!(
            text(r#"Ren{\'e} Erd\H{o}s {\c{C}}elik M{\"u}ller \'{\i} \ss{} \o \AA{}x"#),
            "René Erdős Çelik Müller í ß øÅx"
        );
        assert_eq!(text(r"\v{z}\k{a}\={o}\u{g}\.{z}\r{u}"), "žąōğżů");
        // A letter Unicode has no one character for keeps its mark.
        assert_eq!(text(r"\'{x}"), "x\u{301}");
        // What follows the letter in its group is kept, and a group that
        // never closes holds the rest.
        assert_eq!(text(r"\'{ab} {\'{\i }x} \'{e"), "áb íx é");
    }

    #[test]
    fn styles_braces_math_and_urls() {
        assert_eq!(
            text(r"\emph{Very} \textbf{Bold} {\it rest} \textsc{Sc}"),
            "<i>Very</i> <b>Bold</b> <i>rest</i> <span style=\"font-variant:small-caps;\">Sc</span>"
        );
        assert_eq!(
            text(r"$x^2$~tests \url{https://u.org/a_b%20}"),
            "$x^2$\u{a0}tests https://u.org/a_b%20"
        );
        assert_eq!(text(r"\href{https://h.org}{Here} \& 5\%"), "Here & 5%");
        let read = read("{Kept} \\emph{Not}");
        assert!(read[..4].iter().all(|(_, set)| set.kept));
        assert!(read[5..].iter().all(|(_, set)| !set.kept));
    }

    #[test]
    fn dashes_quotes_and_white_space() {
        assert_eq!(
            text("a--b---c ``q'' `s' it's\n  \t end  "),
            "a\u{2013}b\u{2014}c \u{201c}q\u{201d} \u{201c}s\u{201d} it\u{2019}s end"
        );
        assert_eq!(text("a----b-----c"), "a\u{2014}-b\u{2014}\u{2013}c");
    }

    #[test]
    fn deep_braces_cost_no_recursion() {
        let deep = format!("{}x{}", "{".repeat(100_000), "}".repeat(100_000));
        assert_eq!(text(&deep), "x");
        let open = "\\emph{".repeat(100_000);
        assert_eq!(text(&open), "");
    }
}
