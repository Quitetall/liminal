//! Tessel: any text parses and lowers to Human IR, whole and in parts; is
//! written the same from parts as whole; and, unless `lim convert` would
//! refuse it (a loss, or a diagnostic saying it was not read as written),
//! is written back byte for byte, its nodes holding their source.

#![no_main]

use libfuzzer_sys::fuzz_target;
use liminal_dialect::Dialect;
use liminal_tessel::Tessel;

fuzz_target!(|data: &[u8]| {
    let text = liminal_fuzz::text(data);
    liminal_fuzz::parse_and_lower(&Tessel, &text);
    let size = [0, 1, 20, 300][data.len() % 4];
    if let Some((written, losses)) = liminal_fuzz::emit_in_parts(&Tessel, &Tessel, &text, size)
        && losses.is_empty()
        && Tessel.parse(&text).diagnostics().is_empty()
    {
        // A leading byte order mark is not text, so it is not written.
        assert!(
            written == *text || text.strip_prefix('\u{feff}') == Some(&*written),
            "written back as {written:?}"
        );
    }
});
