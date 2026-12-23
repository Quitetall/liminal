//! `gfmx@1` fenced divs, as pandoc 3.11 reads them (section 3.2 of
//! `docs/design/superset-plan.md`).
//!
//! An opener is at least three colons, then one attribute run or one bare
//! word, then nothing but spaces and tabs: `::: {#id .class}` or
//! `::: warning`. A bare word is a run of characters other than spaces and
//! tabs and becomes the div's one class; `::: {.a` is the class `{.a`. A
//! run that reads must end the line: `::: {.a}x` opens nothing. The
//! opener is one line (deviation 3).
//!
//! A closer is a line of at least as many colons as its div's opener and
//! nothing else but spaces and tabs. The block phase gives it to the
//! deepest open div it can close.

use crate::attrs::{Attributes, Scanner};

/// A fenced div's opening line.
#[derive(Debug)]
pub(crate) struct Opener {
    /// How many colons open it.
    pub(crate) colons: usize,
    /// Its attributes, with their spec ranges in the source.
    pub(crate) attrs: Attributes,
}

/// Whether `b` is a space or a tab.
fn is_blank(b: u8) -> bool {
    matches!(b, b' ' | b'\t')
}

/// The run of colons at the start of `rest`, if there are at least three.
fn colons(rest: &str) -> Option<usize> {
    let count = rest.bytes().take_while(|&b| b == b':').count();
    (count >= 3).then_some(count)
}

/// Read `rest`, a line from its first character other than a space or a
/// tab, as a div opener. `source` is the source offset of `rest`.
pub(crate) fn opener(rest: &str, source: usize) -> Option<Opener> {
    let colons = colons(rest)?;
    let bytes = rest.as_bytes();
    let mut at = colons;
    while at < bytes.len() && is_blank(bytes[at]) {
        at += 1;
    }
    if at == bytes.len() {
        return None;
    }
    let ends_line = |from: usize| bytes[from..].iter().all(|&b| is_blank(b));
    if bytes[at] == b'{'
        && let Some((mut attrs, end)) = Scanner::new(rest).run(at)
    {
        if !ends_line(end) {
            return None;
        }
        for spec in &mut attrs.specs {
            *spec = spec.start + source..spec.end + source;
        }
        return Some(Opener { colons, attrs });
    }
    let end = at + bytes[at..].iter().take_while(|&&b| !is_blank(b)).count();
    if !ends_line(end) {
        return None;
    }
    Some(Opener {
        colons,
        attrs: Attributes {
            classes: vec![rest[at..end].to_owned()],
            ..Attributes::default()
        },
    })
}

/// Read `rest`, a line from its first character other than a space or a
/// tab, as a closer: how many colons it has.
pub(crate) fn closer(rest: &str) -> Option<usize> {
    let colons = colons(rest)?;
    rest.as_bytes()[colons..]
        .iter()
        .all(|&b| is_blank(b))
        .then_some(colons)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classes(rest: &str) -> Option<(usize, Vec<String>)> {
        opener(rest, 0).map(|opener| (opener.colons, opener.attrs.classes))
    }

    #[test]
    fn openers_read_as_pandoc_reads_them() {
        let read = [
            ("::: {.a}", 3, vec!["a"]),
            (":::: {#b .a}  ", 4, vec!["a"]),
            (":::a", 3, vec!["a"]),
            ("::: c_d", 3, vec!["c_d"]),
            ("::: .a", 3, vec![".a"]),
            ("::: :a", 3, vec![":a"]),
            ("::: {.a", 3, vec!["{.a"]),
            ("::: a{b\t", 3, vec!["a{b"]),
            ("::: {.a}{.b}", 3, vec!["a", "b"]),
        ];
        for (rest, count, expected) in read {
            let expected: Vec<String> = expected.into_iter().map(str::to_owned).collect();
            assert_eq!(classes(rest), Some((count, expected)), "{rest:?}");
        }
        for rest in [
            ":::",
            "::::  ",
            ":: a",
            "::: a b",
            "::: a :::",
            "::: {.a} {.b}",
            "::: {.a}x",
            "::: {.a} :::",
        ] {
            assert!(opener(rest, 0).is_none(), "{rest:?}");
        }
    }

    #[test]
    fn spec_ranges_are_source_offsets() {
        let opener = opener("::: {#a}", 10).unwrap();
        assert_eq!(opener.attrs.specs, vec![14..18]);
        assert_eq!(opener.attrs.id.as_deref(), Some("a"));
    }

    #[test]
    fn closers_are_colons_alone() {
        assert_eq!(closer(":::"), Some(3));
        assert_eq!(closer("::::: \t"), Some(5));
        for rest in ["::", "::: a", ":::x", ""] {
            assert_eq!(closer(rest), None, "{rest:?}");
        }
    }
}
