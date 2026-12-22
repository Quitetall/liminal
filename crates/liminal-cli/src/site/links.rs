//! Link destinations as the site's frame writes them.

/// Whether a link destination starts with a URI scheme, such as `https:`.
pub(super) fn has_scheme(destination: &str) -> bool {
    let mut chars = destination.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    for c in chars {
        if c == ':' {
            return true;
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')) {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schemes_are_letters_then_a_colon() {
        assert!(has_scheme("https://example.com/a.md"));
        assert!(has_scheme("mailto:a@b"));
        assert!(!has_scheme("//example.com/a"));
        assert!(!has_scheme("#top"));
        assert!(!has_scheme("a/b:c"));
        assert!(!has_scheme("1http:x"));
    }
}
