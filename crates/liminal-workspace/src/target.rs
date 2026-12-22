//! Where a link destination points: the rules of `lim build`, with the
//! false positives found on real directories fixed.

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
    /// for, or the destination as written when it names no path at all
    /// (`/` with no index, or an escape that is not UTF-8).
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
