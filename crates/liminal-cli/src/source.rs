//! Reading a source file for `lim compile`, `lim convert` and `lim effects`.
//!
//! Every reader gets the same text: the whole file, as UTF-8. A leading byte
//! order mark (U+FEFF) is kept: the dialects skip it (see
//! [`liminal_dialect::text_start`]), so ranges, content hashes and source
//! bases are those of the file's own bytes. A file that is not UTF-8 is
//! refused with a message that says where, or that it is UTF-16.
//!
//! The path `-` is standard input, read to its end.

use std::io::Read as _;

use anyhow::{Context, Result, bail};
use camino::Utf8Path;
use liminal_dialect::pipeline;

/// The byte order mark, as UTF-8.
const BOM: &str = "\u{FEFF}";

/// The path that names standard input, and its name in messages and in
/// the graph.
pub(crate) const STDIN: &str = "-";

/// Whether `path` names standard input.
pub(crate) fn is_stdin(path: &Utf8Path) -> bool {
    path.as_str() == STDIN
}

/// The name of the source at `path` in the workspace rooted at `workspace`
/// (see [`pipeline::source_name`]); standard input's is `-`.
pub(crate) fn name(workspace: &Utf8Path, path: &Utf8Path) -> String {
    if is_stdin(path) {
        STDIN.to_owned()
    } else {
        pipeline::source_name(workspace, path)
    }
}

/// The text of the file at `path`, or of standard input.
///
/// # Errors
///
/// Fails if the file cannot be read, is a directory or is not UTF-8.
pub(crate) fn read(path: &Utf8Path) -> Result<String> {
    if is_stdin(path) {
        let mut bytes = Vec::new();
        std::io::stdin()
            .lock()
            .read_to_end(&mut bytes)
            .with_context(|| format!("read {path}"))?;
        return decode(path, bytes);
    }
    if path.is_dir() {
        bail!("{path} is a directory; give one file (only `lim build` reads a directory)");
    }
    let bytes = std::fs::read(path).with_context(|| format!("read {path}"))?;
    decode(path, bytes)
}

/// `bytes` as UTF-8 text. `path` names the file in errors, where a leading
/// byte order mark is not a column.
pub(crate) fn decode(path: &Utf8Path, bytes: Vec<u8>) -> Result<String> {
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        bail!("{path} is UTF-16; lim reads UTF-8 only, re-encode it");
    }
    match String::from_utf8(bytes) {
        Ok(text) => Ok(text),
        Err(error) => {
            let bytes = error.as_bytes();
            let at = error.utf8_error().valid_up_to();
            let valid = std::str::from_utf8(&bytes[..at]).unwrap_or_default();
            let valid = valid.strip_prefix(BOM).unwrap_or(valid);
            let line = valid.matches('\n').count() + 1;
            let column = valid
                .rsplit_once('\n')
                .map_or(valid, |(_, last)| last)
                .chars()
                .count()
                + 1;
            bail!(
                "{path}:{line}:{column}: not UTF-8 (byte 0x{:02X}); lim reads UTF-8 only",
                bytes[at]
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decoded(bytes: &[u8]) -> Result<String> {
        decode(Utf8Path::new("f.md"), bytes.to_vec())
    }

    #[test]
    fn the_text_is_every_byte_of_the_file() {
        assert_eq!(decoded(b"\xef\xbb\xbf# a\n").unwrap(), "\u{FEFF}# a\n");
        assert_eq!(decoded(b"a\xef\xbb\xbf").unwrap(), "a\u{FEFF}");
        assert_eq!(decoded(b"").unwrap(), "");
    }

    #[test]
    fn utf16_is_named() {
        for bytes in [&b"\xff\xfe[\x00"[..], b"\xfe\xff\x00["] {
            assert_eq!(
                decoded(bytes).unwrap_err().to_string(),
                "f.md is UTF-16; lim reads UTF-8 only, re-encode it"
            );
        }
    }

    #[test]
    fn a_bad_byte_is_reported_at_its_line_and_column() {
        assert_eq!(
            decoded(b"caf\xe9\n").unwrap_err().to_string(),
            "f.md:1:4: not UTF-8 (byte 0xE9); lim reads UTF-8 only"
        );
        let mut bytes = "# T\n\nline \u{e9} ".as_bytes().to_vec();
        bytes.push(0xFF);
        assert_eq!(
            decoded(&bytes).unwrap_err().to_string(),
            "f.md:3:8: not UTF-8 (byte 0xFF); lim reads UTF-8 only",
            "columns count characters"
        );
        assert_eq!(
            decoded(b"\xef\xbb\xbfab\x80").unwrap_err().to_string(),
            "f.md:1:3: not UTF-8 (byte 0x80); lim reads UTF-8 only",
            "the byte order mark is not a column"
        );
    }
}
