//! `gfmx@1` GitHub alerts: a block quote whose first line is `[!NOTE]`,
//! `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]` or `[!CAUTION]`, in any case,
//! and nothing else but spaces and tabs. The marker line is consumed; the
//! alert's blocks are the quote's blocks after it.

use crate::AlertKind;

/// The alert type that `rest`, a block quote's first line after its `>`
/// and the space after it, marks, if it is a marker line.
pub(crate) fn marker(rest: &str) -> Option<AlertKind> {
    let name = rest
        .trim_matches([' ', '\t'])
        .strip_prefix("[!")?
        .strip_suffix(']')?;
    AlertKind::ALL
        .into_iter()
        .find(|kind| kind.name().eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_are_alone_on_their_line_in_any_case() {
        assert_eq!(marker("[!NOTE]"), Some(AlertKind::Note));
        assert_eq!(marker("[!note]  "), Some(AlertKind::Note));
        assert_eq!(marker(" [!Warning]\t"), Some(AlertKind::Warning));
        assert_eq!(marker("[!CAUTION]"), Some(AlertKind::Caution));
        for rest in ["[!NOTE] Title", "[!NOTES]", "[NOTE]", "[! NOTE]", "", "[!]"] {
            assert_eq!(marker(rest), None, "{rest:?}");
        }
    }
}
