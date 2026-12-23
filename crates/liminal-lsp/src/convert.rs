//! Between the protocol's positions and URIs and the workspace's byte
//! offsets and file paths.

use std::fmt::Write as _;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use liminal_workspace::{Encoding, LineCol, LineIndex};
use lsp_types::{Position, PositionEncodingKind, Uri};

/// The protocol's name for `encoding`.
pub(crate) fn encoding_kind(encoding: Encoding) -> PositionEncodingKind {
    match encoding {
        Encoding::Utf8 => PositionEncodingKind::UTF8,
        Encoding::Utf16 => PositionEncodingKind::UTF16,
        Encoding::Utf32 => PositionEncodingKind::UTF32,
    }
}

fn saturate(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The position of byte `offset` of the text `lines` indexes.
pub(crate) fn position(lines: &LineIndex, offset: usize, encoding: Encoding) -> Position {
    let at = lines.line_col(offset, encoding);
    Position::new(saturate(at.line), saturate(at.column))
}

/// The range of bytes `range` of the text `lines` indexes.
pub(crate) fn range(
    lines: &LineIndex,
    range: &Range<usize>,
    encoding: Encoding,
) -> lsp_types::Range {
    lsp_types::Range::new(
        position(lines, range.start, encoding),
        position(lines, range.end.max(range.start), encoding),
    )
}

/// The byte offset of `position` in the text `lines` indexes: clamped to
/// the text, and to the start of a character.
pub(crate) fn offset(lines: &LineIndex, position: Position, encoding: Encoding) -> usize {
    lines.offset(
        LineCol {
            line: position.line as usize,
            column: position.character as usize,
        },
        encoding,
    )
}

/// The byte range of `range`, start before end.
pub(crate) fn byte_range(
    lines: &LineIndex,
    range: lsp_types::Range,
    encoding: Encoding,
) -> Range<usize> {
    let start = offset(lines, range.start, encoding);
    let end = offset(lines, range.end, encoding);
    start.min(end)..start.max(end)
}

/// The start of the document.
pub(crate) fn start() -> lsp_types::Range {
    lsp_types::Range::default()
}

/// The path of a `file:` URI, or `None` for another scheme or a URI that
/// does not decode to UTF-8.
pub(crate) fn uri_to_path(uri: &Uri) -> Option<PathBuf> {
    let text = uri.as_str();
    let (scheme, rest) = text.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("file") {
        return None;
    }
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let path = match rest.strip_prefix("//") {
        Some(after) => {
            let slash = after.find('/').unwrap_or(after.len());
            let host = &after[..slash];
            if !(host.is_empty() || host.eq_ignore_ascii_case("localhost")) {
                return None;
            }
            &after[slash..]
        }
        None => rest,
    };
    let decoded = liminal_workspace::percent_decode(path)?;
    if decoded.is_empty() {
        return None;
    }
    Some(PathBuf::from(native(&decoded)))
}

/// A `/`-separated path from a URI as this platform writes it.
#[cfg(windows)]
fn native(path: &str) -> String {
    // `/C:/notes` is `C:\notes`.
    let path = match path.as_bytes() {
        [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() => &path[1..],
        _ => path,
    };
    path.replace('/', "\\")
}

#[cfg(not(windows))]
fn native(path: &str) -> String {
    path.to_owned()
}

/// The `file:` URI of the absolute path `path`, percent-encoded as
/// RFC 3986 requires and no more. A backslash separates directories only
/// on Windows; elsewhere it is part of a name, `%5C`.
pub(crate) fn path_to_uri(path: &Path) -> Option<Uri> {
    let text = path.to_str()?;
    #[cfg(windows)]
    let text = text.replace('\\', "/");
    let mut uri = String::with_capacity(text.len() + 8);
    uri.push_str("file://");
    if !text.starts_with('/') {
        uri.push('/');
    }
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/!$&'()*+,;=:@".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    Uri::from_str(&uri).ok()
}

/// The schemes of links outside the workspace that get a document link.
/// Any other (`javascript:`, `data:`, `file:`, an editor's own) gets none:
/// a client would open it without asking.
const EXTERNAL_SCHEMES: [&str; 3] = ["http", "https", "mailto"];

/// The URI of `text`, a link's destination, if it is a URL with one of the
/// [`EXTERNAL_SCHEMES`], in any case.
pub(crate) fn external_uri(text: &str) -> Option<Uri> {
    let (scheme, _) = text.split_once(':')?;
    if !EXTERNAL_SCHEMES
        .iter()
        .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
    {
        return None;
    }
    Uri::from_str(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uris_round_trip() {
        #[cfg(not(windows))]
        let path = Path::new("/home/a b/notes/ü#1.md");
        #[cfg(windows)]
        let path = Path::new("C:\\a b\\notes\\ü#1.md");
        let uri = path_to_uri(path).unwrap();
        assert!(uri.as_str().starts_with("file:///"), "{}", uri.as_str());
        assert!(uri.as_str().contains("a%20b"), "{}", uri.as_str());
        assert!(uri.as_str().contains("%231.md"), "{}", uri.as_str());
        assert_eq!(uri_to_path(&uri).unwrap(), path);
    }

    #[cfg(not(windows))]
    #[test]
    fn a_backslash_is_part_of_a_name() {
        let uri = path_to_uri(Path::new("/notes/a\\b.md")).unwrap();
        assert_eq!(uri.as_str(), "file:///notes/a%5Cb.md");
        assert_eq!(uri_to_path(&uri).unwrap(), Path::new("/notes/a\\b.md"));
    }

    #[test]
    fn other_schemes_have_no_path() {
        let uri = Uri::from_str("untitled:Untitled-1").unwrap();
        assert_eq!(uri_to_path(&uri), None);
        let uri = Uri::from_str("file://server/share/a.md").unwrap();
        assert_eq!(uri_to_path(&uri), None);
    }

    #[test]
    fn only_web_and_mail_links_are_external() {
        for allowed in [
            "http://example.com/a",
            "https://example.com/a?b#c",
            "HTTPS://example.com",
            "mailto:someone@example.com",
            "MailTo:someone@example.com",
        ] {
            assert!(external_uri(allowed).is_some(), "{allowed}");
        }
        for refused in [
            "javascript:alert(1)",
            "JavaScript:alert(1)",
            "data:text/html,<b>x</b>",
            "file:///etc/passwd",
            "vscode://settings",
            "custom-app:open?x",
            "ftp://example.com",
            "no-scheme.md",
        ] {
            assert!(external_uri(refused).is_none(), "{refused}");
        }
    }

    #[test]
    fn positions_count_in_the_encoding() {
        let lines = LineIndex::new("é𝄞x\n");
        assert_eq!(position(&lines, 6, Encoding::Utf8), Position::new(0, 6));
        assert_eq!(position(&lines, 6, Encoding::Utf16), Position::new(0, 3));
        assert_eq!(offset(&lines, Position::new(0, 3), Encoding::Utf16), 6);
        assert_eq!(offset(&lines, Position::new(9, 0), Encoding::Utf16), 8);
    }
}
