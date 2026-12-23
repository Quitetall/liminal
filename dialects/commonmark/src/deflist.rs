//! `gfmx@1` definition lists, as pandoc 3.11 reads them (section 3.2 of
//! `docs/design/superset-plan.md`).
//!
//! A line that starts, after at most three columns of indent, with `:` or
//! `~` and then a space, a tab or the line's end is a definition when a
//! term is there to take it: the paragraph it continues (a tight item),
//! the paragraph before it with only blank lines between (a loose item),
//! or the item whose definition it follows. The term is that whole
//! paragraph. A definition's content is offset as a list item's is. A
//! paragraph that becomes a term right after a definition list joins
//! that list.

/// Whether `rest`, a line from its first character other than a space or
/// a tab, starts with a definition marker.
pub(crate) fn is_marker(rest: &[u8]) -> bool {
    matches!(rest.first(), Some(b':' | b'~')) && matches!(rest.get(1), None | Some(b' ' | b'\t'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers() {
        for yes in [": a", "~ a", ":", "~", ":\ta", ":   a"] {
            assert!(is_marker(yes.as_bytes()), "{yes:?}");
        }
        for no in [":a", "~a", "::: a", "~~~", "- a", ""] {
            assert!(!is_marker(no.as_bytes()), "{no:?}");
        }
    }
}
