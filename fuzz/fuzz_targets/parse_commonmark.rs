//! CommonMark, GFM and the Markdown superset: any text parses and lowers
//! to Human IR, whole and in parts.

#![no_main]

use libfuzzer_sys::fuzz_target;
use liminal_commonmark::{CommonMark, Gfm, Gfmx};

fuzz_target!(|data: &[u8]| {
    let text = liminal_fuzz::text(data);
    liminal_fuzz::parse_and_lower(&CommonMark, &text);
    liminal_fuzz::parse_and_lower(&Gfm, &text);
    liminal_fuzz::parse_and_lower(&Gfmx, &text);
});
