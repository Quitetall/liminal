//! The patterns of `lim build --exclude`.
//!
//! A pattern without a `/` matches a file or directory name at any depth:
//! `*.json` or `drafts`. A pattern with a `/` matches the whole path from
//! the directory read: `docs/*/generated` or `**/generated/*.json`. In a
//! name, `*` matches any run of characters and `?` any one character, but
//! neither matches `/`; a whole segment `**` matches any number of
//! directories, none included. A leading `./` and a trailing `/` are
//! ignored.

/// One `--exclude` pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glob {
    /// The pattern as written, for messages.
    written: String,
    /// The pattern's segments.
    segments: Vec<String>,
    /// Whether it matches a name at any depth: it has no `/`.
    anywhere: bool,
}

impl Glob {
    /// The pattern `written`.
    #[must_use]
    pub fn new(written: &str) -> Self {
        let trimmed = written.strip_prefix("./").unwrap_or(written);
        let trimmed = trimmed.trim_end_matches('/');
        let segments: Vec<String> = trimmed
            .split('/')
            .filter(|segment| !segment.is_empty())
            .map(str::to_owned)
            .collect();
        Self {
            written: written.to_owned(),
            anywhere: segments.len() <= 1,
            segments,
        }
    }

    /// The pattern as written.
    #[must_use]
    pub fn written(&self) -> &str {
        &self.written
    }

    /// Whether the file or directory at `path`, relative to the directory
    /// read and `/`-separated, is excluded.
    #[must_use]
    pub fn matches(&self, path: &str) -> bool {
        if self.segments.is_empty() {
            return false;
        }
        let parts: Vec<&str> = path.split('/').collect();
        if self.anywhere {
            return parts
                .last()
                .is_some_and(|name| name_matches(&self.segments[0], name));
        }
        let pattern: Vec<&str> = self.segments.iter().map(String::as_str).collect();
        path_matches(&pattern, &parts)
    }
}

/// Whether the segments `pattern` match the path segments `parts`, with a
/// `**` segment matching any number of them. Each pair of positions is
/// decided once.
fn path_matches(pattern: &[&str], parts: &[&str]) -> bool {
    // done[i][j]: pattern[i..] matches parts[j..].
    let mut done = vec![vec![false; parts.len() + 1]; pattern.len() + 1];
    done[pattern.len()][parts.len()] = true;
    for i in (0..pattern.len()).rev() {
        for j in (0..=parts.len()).rev() {
            done[i][j] = if pattern[i] == "**" {
                done[i + 1][j] || (j < parts.len() && done[i][j + 1])
            } else {
                j < parts.len() && name_matches(pattern[i], parts[j]) && done[i + 1][j + 1]
            };
        }
    }
    done[0][0]
}

/// Whether one name matches one pattern segment, with `*` and `?`. A `?`
/// matches one character.
fn name_matches(pattern: &str, name: &str) -> bool {
    let name: Vec<char> = name.chars().collect();
    let pattern: Vec<char> = pattern.chars().collect();
    // The usual two-pointer match, backtracking only to the last `*`.
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == name[n]) {
            p += 1;
            n += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, n));
            p += 1;
        } else if let Some((at, from)) = star {
            p = at + 1;
            n = from + 1;
            star = Some((at, from + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::Glob;

    fn matches(pattern: &str, path: &str) -> bool {
        Glob::new(pattern).matches(path)
    }

    #[test]
    fn a_name_matches_at_any_depth() {
        assert!(matches("*.json", "a.json"));
        assert!(matches("*.json", "x/y/a.json"));
        assert!(!matches("*.json", "a.json.md"));
        assert!(matches("drafts", "notes/drafts"));
        assert!(!matches("drafts", "notes/drafts2"));
        assert!(matches("a?c", "x/abc"));
        assert!(!matches("a?c", "x/ac"));
        assert!(matches("é?", "éé"));
    }

    #[test]
    fn a_path_matches_from_the_root() {
        assert!(matches("x/*.json", "x/a.json"));
        assert!(!matches("x/*.json", "y/x/a.json"));
        assert!(!matches("x/*.json", "x/y/a.json"));
        assert!(matches("./x/a.json", "x/a.json"));
        assert!(matches("x/drafts/", "x/drafts"));
    }

    #[test]
    fn two_stars_match_any_directories() {
        assert!(matches("**/generated/*.json", "generated/a.json"));
        assert!(matches("**/generated/*.json", "a/b/generated/c.json"));
        assert!(!matches("**/generated/*.json", "a/generated/b/c.json"));
        assert!(matches("docs/**", "docs/a/b.md"));
        assert!(matches("a/**/b", "a/b"));
        assert!(matches("a/**/b", "a/x/y/b"));
    }

    #[test]
    fn a_star_does_not_cross_a_slash() {
        assert!(!matches("a/*", "a/b/c"));
        assert!(matches("a/*/c", "a/b/c"));
    }

    #[test]
    fn an_empty_pattern_matches_nothing() {
        assert!(!matches("", "a"));
        assert!(!matches("/", "a"));
        assert!(!matches("./", "a"));
    }

    #[test]
    fn long_stars_are_not_slow() {
        let name = "a".repeat(5000);
        let pattern = format!("{}b", "*a".repeat(200));
        assert!(!matches(&pattern, &name));
    }
}
