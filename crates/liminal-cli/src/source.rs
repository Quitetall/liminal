//! Reading a source file for `lim compile`, `lim convert` and `lim effects`.
//!
//! Every reader gets the same text: the file as UTF-8, with one leading byte
//! order mark (U+FEFF) removed. Positions, lowering and content hashes are
//! all computed on that text. A file that is not UTF-8 is refused with a
//! message that says where, or that it is UTF-16.

use anyhow::{Context, Result, bail};
use camino::Utf8Path;

/// The byte order mark, as UTF-8.
const BOM: &str = "\u{FEFF}";

/// The text of the file at `path`, without a leading byte order mark.
///
/// # Errors
///
/// Fails if the file cannot be read or is not UTF-8.
pub(crate) fn read(path: &Utf8Path) -> Result<String> {
    let bytes = std::fs::read(path).with_context(|| format!("read {path}"))?;
    decode(path, bytes)
}

/// `bytes` as UTF-8 text, without a leading byte order mark. `path` names
/// the file in errors.
pub(crate) fn decode(path: &Utf8Path, bytes: Vec<u8>) -> Result<String> {
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        bail!("{path} is UTF-16; lim reads UTF-8 only, re-encode it");
    }
    match String::from_utf8(bytes) {
        Ok(mut text) => {
            if text.starts_with(BOM) {
                text.drain(..BOM.len());
            }
            Ok(text)
        }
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
    fn one_leading_byte_order_mark_is_removed() {
        assert_eq!(decoded(b"\xef\xbb\xbf# a\n").unwrap(), "# a\n");
        assert_eq!(
            decoded(b"\xef\xbb\xbf\xef\xbb\xbfa").unwrap(),
            "\u{FEFF}a",
            "only one"
        );
        assert_eq!(
            decoded(b"a\xef\xbb\xbf").unwrap(),
            "a\u{FEFF}",
            "only leading"
        );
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
