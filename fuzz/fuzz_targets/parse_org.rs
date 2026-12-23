//! Org: any text parses and lowers to Human IR, whole and in parts.

#![no_main]

use libfuzzer_sys::fuzz_target;
use liminal_org::Org;

fuzz_target!(|data: &[u8]| {
    let text = liminal_fuzz::text(data);
    liminal_fuzz::parse_and_lower(&Org, &text);
});
