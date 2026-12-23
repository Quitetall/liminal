//! JSON and CSV: any text parses and lowers to Human IR, whole and in
//! parts.

#![no_main]

use libfuzzer_sys::fuzz_target;
use liminal_data::{Csv, Json};

fuzz_target!(|data: &[u8]| {
    let text = liminal_fuzz::text(data);
    liminal_fuzz::parse_and_lower(&Json, &text);
    liminal_fuzz::parse_and_lower(&Csv, &text);
});
