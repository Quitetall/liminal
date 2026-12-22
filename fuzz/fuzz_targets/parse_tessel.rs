//! Tessel: any text parses and lowers to Human IR, whole and in parts; is
//! written back byte for byte (its nodes hold their source); and is written
//! the same from parts as whole.

#![no_main]

use libfuzzer_sys::fuzz_target;
use liminal_tessel::Tessel;

fuzz_target!(|data: &[u8]| {
    let text = liminal_fuzz::text(data);
    liminal_fuzz::parse_and_lower(&Tessel, &text);
    let size = [0, 1, 20, 300][data.len() % 4];
    if let Some((written, losses)) = liminal_fuzz::emit_in_parts(&Tessel, &Tessel, &text, size)
        && losses.is_empty()
    {
        // A leading byte order mark is not text, so it is not written.
        assert!(
            written == *text || text.strip_prefix('\u{feff}') == Some(&*written),
            "written back as {written:?}"
        );
    }
});
