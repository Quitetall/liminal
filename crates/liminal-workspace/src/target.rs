//! Where a link destination points: the rules of `lim build`, with the
//! false positives found on real directories fixed.

use std::path::Component;

use camino::Utf8Path;

/// Where a link points, among the files of a [`crate::Workspace`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Target {
    /// A file of the workspace, a page or an asset, by name.
    File {
        /// The file's name.
        name: String,
        /// How the destination named it.
        via: Via,
    },
    /// The index of the site, which `lim build` writes when no file is
    /// `index.html`'s source: `/`, `./` or `index.html` at the root.
    SiteIndex,
    /// No file of the workspace: `path` is the root-relative path looked
    /// for. A path with an escape that is not UTF-8 is given from the root
    /// with its escapes as written (`notes/%ff.md`).
    Missing {
        /// What was looked for.
        path: String,
        /// Whether it is a directory of the workspace that has no index
        /// or README page.
        directory: bool,
    },
    /// A file or directory left out of the workspace: hidden (a name
    /// starting with `.`) or excluded with [`crate::Workspace::exclude`].
    Excluded {
        /// The root-relative path.
        path: String,
    },
    /// A path a repository shows that is not a file of the workspace: a
    /// directory with no index or README page, a submodule or a path in
    /// one, a file a sparse checkout leaves out, or a symbolic link that
    /// leads to no file of the workspace. Only a workspace read by a
    /// repository's rules has them (see [`crate::Rules::Repository`]), and
    /// a link to one is good, as it is on GitHub.
    Tracked {
        /// The root-relative path.
        path: String,
    },
    /// A path that leaves the root and does not come back into it.
    Beyond,
    /// A URL with a scheme, or a `//host` URL.
    External,
    /// A fragment of the page the link is on.
    SamePage,
    /// An Org heading or search link, which the site does not resolve.
    OrgSearch,
    /// Nothing to follow: an empty destination or a query alone.
    Empty,
}

/// How a destination named the file it resolved to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Via {
    /// By its source name: `a.md`.
    Source,
    /// By the page it writes: `a.html` for `a.md`.
    Page,
    /// By its directory, whose index or README page it is: `docs/` for
    /// `docs/index.md` or `docs/README.md`.
    Directory,
    /// By its name with a `:LINE` or `:LINE:COLUMN` after it, as editors
    /// and compilers print places: `src/main.rs:42`.
    LineSuffix,
}

impl Target {
    /// The name of the file it points at, if it is one.
    #[must_use]
    pub fn file(&self) -> Option<&str> {
        match self {
            Self::File { name, .. } => Some(name),
            _ => None,
        }
    }
}

/// `%XX` escapes decoded. `None` if the result is not UTF-8. A `%` not
/// followed by two hexadecimal digits is kept as it is.
#[must_use]
pub fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = s.get(i + 1..i + 3)
            && hex.bytes().all(|b| b.is_ascii_hexdigit())
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

/// Whether a destination starts with a URI scheme, such as `https:`: a
/// letter, then letters, digits, `+`, `.` or `-`, then `:`.
pub(crate) fn has_scheme(destination: &str) -> bool {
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

/// What a link destination names, before the workspace's files are
/// looked at.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Local {
    /// Not a file: a URL with a scheme, a `//host` URL, or no path at all.
    Elsewhere,
    /// A root-relative path.
    File(String),
    /// The root itself.
    Root,
    /// A local path that cannot name a file: an escape that is not UTF-8.
    Unreadable,
    /// A path that leaves the root and does not come back into it.
    Beyond,
}

/// The end of a destination's path: its first `?` or `#`.
pub(crate) fn path_end(destination: &str) -> usize {
    destination.find(['?', '#']).unwrap_or(destination.len())
}

/// Resolve `destination`, written in the file `from` (a root-relative
/// name), to a root-relative path, as `lim build` does: percent-decoded,
/// against `from`'s directory or, with a leading `/`, the root; the query
/// and fragment dropped.
///
/// `root` is the root as [`lexical`] gives it, so a path that climbs out
/// of it and back in through its own name, such as `../../docs/a.md` from
/// `notes/b.md` when the root is `…/docs`, names `a.md`, as on GitHub. A
/// path that stays outside is [`Local::Beyond`].
pub(crate) fn local_target(root: &[String], from: &str, destination: &str) -> Local {
    if has_scheme(destination) || destination.starts_with("//") {
        return Local::Elsewhere;
    }
    let path = &destination[..path_end(destination)];
    if path.is_empty() {
        return Local::Elsewhere;
    }
    let Some(path) = percent_decode(path) else {
        return Local::Unreadable;
    };
    resolve_path(root, from, &path)
}

/// The root-relative path `path`, decoded or not, names, written in the
/// file `from`: against `from`'s directory or, with a leading `/`, the
/// root (see [`local_target`]).
pub(crate) fn resolve_path(root: &[String], from: &str, path: &str) -> Local {
    let mut parts: Vec<&str> = root.iter().map(String::as_str).collect();
    let rest = if let Some(rest) = path.strip_prefix('/') {
        rest
    } else {
        if let Some((dir, _)) = from.rsplit_once('/') {
            parts.extend(dir.split('/'));
        }
        path
    };
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Local::Beyond;
                }
            }
            other => parts.push(other),
        }
    }
    if parts.len() < root.len() || parts[..root.len()] != *root {
        return Local::Beyond;
    }
    if parts.len() == root.len() {
        return Local::Root;
    }
    Local::File(parts[root.len()..].join("/"))
}

/// `destination` without a `:LINE` or `:LINE:COLUMN` after its path, if
/// it has one, as editors and compilers print a place in a file:
/// `src/main.rs:42`. The query and fragment are dropped.
pub(crate) fn strip_line_suffix(destination: &str) -> Option<&str> {
    let path = &destination[..path_end(destination)];
    let digits = |s: &str| !s.is_empty() && s.len() <= 9 && s.bytes().all(|b| b.is_ascii_digit());
    let (rest, last) = path.rsplit_once(':')?;
    if !digits(last) {
        return None;
    }
    let rest = match rest.rsplit_once(':') {
        Some((before, line)) if digits(line) => before,
        _ => rest,
    };
    (!rest.is_empty() && !rest.ends_with('/')).then_some(rest)
}

/// Whether `destination`, written in an Org file, is Org's search for a
/// heading or other text: `*Heading`, or `file:PATH::search`. It names no
/// file as it stands.
pub(crate) fn is_org_search(destination: &str) -> bool {
    destination.starts_with('*')
        || destination
            .strip_prefix("file:")
            .is_some_and(|path| path.contains("::"))
}

/// Whether a link's fragment needs no element to match: it is empty, or
/// `top`, which a browser takes as the top of the page.
pub(crate) fn needs_no_match(fragment: &str) -> bool {
    fragment.is_empty() || fragment.eq_ignore_ascii_case("top")
}

/// `path` made absolute against the current directory and folded
/// lexically: `.` dropped and `name/..` removed. Symbolic links are not
/// resolved. Empty if the current directory cannot be read.
pub(crate) fn lexical(path: &Utf8Path) -> Vec<String> {
    let Ok(absolute) = std::path::absolute(path) else {
        return Vec::new();
    };
    let mut parts: Vec<String> = Vec::new();
    for component in absolute.components() {
        match component {
            Component::Prefix(prefix) => {
                parts.push(prefix.as_os_str().to_string_lossy().into_owned());
            }
            Component::RootDir => parts.push("/".to_owned()),
            Component::CurDir => {}
            Component::ParentDir => {
                if parts
                    .last()
                    .is_some_and(|last| last != "/" && !last.ends_with(':'))
                {
                    parts.pop();
                }
            }
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
        }
    }
    parts
}

/// The path from the file `from` to the file or directory `target`, both
/// root-relative names: `../b/c.md` from `a/x.md` to `b/c.md`.
pub(crate) fn relative_path(from: &str, target: &str) -> String {
    let from_dirs: Vec<&str> = from.split('/').collect();
    let from_dirs = &from_dirs[..from_dirs.len().saturating_sub(1)];
    let target_parts: Vec<&str> = target.split('/').collect();
    let (target_dirs, file) = target_parts.split_at(target_parts.len().saturating_sub(1));
    let common = from_dirs
        .iter()
        .zip(target_dirs)
        .take_while(|(a, b)| a == b)
        .count();
    let mut url = String::new();
    for _ in common..from_dirs.len() {
        url.push_str("../");
    }
    for dir in &target_dirs[common..] {
        url.push_str(dir);
        url.push('/');
    }
    url.push_str(file.first().copied().unwrap_or(""));
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schemes_and_network_paths_are_not_local() {
        for destination in [
            "https://example.com/a.md",
            "mailto:a@b",
            "//example.com/a",
            "#top",
            "?q=1",
        ] {
            assert_eq!(
                local_target(&[], "a.md", destination),
                Local::Elsewhere,
                "{destination}"
            );
        }
    }

    #[test]
    fn local_paths_resolve_against_the_page_directory() {
        let root = ["/", "repo", "docs"].map(str::to_owned);
        let at = |from: &str, destination: &str| local_target(&root, from, destination);
        let file = |s: &str| Local::File(s.to_owned());
        assert_eq!(at("notes/a.md", "b.md"), file("notes/b.md"));
        assert_eq!(at("notes/a.md", "../index.md#x"), file("index.md"));
        assert_eq!(at("notes/a.md", "/games/g.pgn?x"), file("games/g.pgn"));
        assert_eq!(at("notes/a.md", "./c%20d.md"), file("notes/c d.md"));
        assert_eq!(at("a.md", "x/../y.md"), file("y.md"));
        assert_eq!(at("a.md", "/"), Local::Root);
        assert_eq!(at("a.md", "%ff.md"), Local::Unreadable);
    }

    #[test]
    fn local_paths_may_climb_out_of_the_root_and_back() {
        let root = ["/", "repo", "docs"].map(str::to_owned);
        let at = |from: &str, destination: &str| local_target(&root, from, destination);
        let file = |s: &str| Local::File(s.to_owned());
        assert_eq!(at("notes/a.md", "../../docs/b.md"), file("b.md"));
        assert_eq!(at("a.md", "../docs/notes/c.md#x"), file("notes/c.md"));
        assert_eq!(at("a.md", "../docs"), Local::Root);
        assert_eq!(at("notes/a.md", "../../up.md"), Local::Beyond);
        assert_eq!(at("a.md", "../other/docs/b.md"), Local::Beyond);
        assert_eq!(at("a.md", "../../../../../b.md"), Local::Beyond);
        assert_eq!(local_target(&[], "a.md", "../b.md"), Local::Beyond);
    }

    #[test]
    fn percent_decoding_leaves_stray_percents() {
        assert_eq!(percent_decode("a%2Fb").as_deref(), Some("a/b"));
        assert_eq!(percent_decode("100%").as_deref(), Some("100%"));
        assert_eq!(percent_decode("%zz%4").as_deref(), Some("%zz%4"));
        assert_eq!(percent_decode("%+1").as_deref(), Some("%+1"));
        assert_eq!(percent_decode("%C3%A9").as_deref(), Some("\u{e9}"));
        assert_eq!(percent_decode("%ff"), None);
    }

    #[test]
    fn line_suffixes_are_stripped() {
        assert_eq!(strip_line_suffix("src/main.rs:42"), Some("src/main.rs"));
        assert_eq!(strip_line_suffix("a.md:3:7#x"), Some("a.md"));
        assert_eq!(strip_line_suffix("a.md"), None);
        assert_eq!(strip_line_suffix("a.md:x"), None);
        assert_eq!(strip_line_suffix(":12"), None);
        assert_eq!(strip_line_suffix("https://h:8080"), Some("https://h"));
    }

    #[test]
    fn relative_paths_climb_and_descend() {
        assert_eq!(relative_path("index.md", "notes/a.md"), "notes/a.md");
        assert_eq!(relative_path("notes/a.md", "index.md"), "../index.md");
        assert_eq!(relative_path("a/b/c.md", "a/d/e.md"), "../d/e.md");
        assert_eq!(relative_path("a/b.md", "a/c.md"), "c.md");
    }
}
