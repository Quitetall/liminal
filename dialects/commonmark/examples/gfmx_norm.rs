//! Print the normal form of Markdown texts, for
//! `tools/gfmx-reference.py`, which compares it with pandoc's.
//!
//! Reads a JSON array of strings on standard input and writes a JSON array
//! with the normal form of each, read as `gfmx@1`, or as `gfm@0.29` with
//! the argument `gfm`. A text the pipeline refuses gives
//! `["error", message]`. The normaliser is `tests/support/gfmx_norm.rs`,
//! the one `tests/gfmx_reference.rs` uses.

use std::io::{Read as _, Write as _};
use std::process::ExitCode;

#[path = "../tests/support/gfmx_norm.rs"]
mod gfmx_norm;

fn main() -> ExitCode {
    let dialect: &'static dyn liminal_dialect::Dialect = match std::env::args().nth(1).as_deref() {
        None | Some("gfmx") => &liminal_commonmark::Gfmx,
        Some("gfm") => &liminal_commonmark::Gfm,
        Some(other) => {
            eprintln!("usage: gfmx_norm [gfmx|gfm] < texts.json (not {other:?})");
            return ExitCode::from(2);
        }
    };
    let mut input = String::new();
    if let Err(error) = std::io::stdin().read_to_string(&mut input) {
        eprintln!("gfmx_norm: {error}");
        return ExitCode::FAILURE;
    }
    let texts: Vec<String> = match serde_json::from_str(&input) {
        Ok(texts) => texts,
        Err(error) => {
            eprintln!("gfmx_norm: standard input is not a JSON array of strings: {error}");
            return ExitCode::from(2);
        }
    };
    let forms: Vec<serde_json::Value> = texts
        .iter()
        .map(|text| {
            gfmx_norm::normal_form(dialect, text)
                .unwrap_or_else(|error| serde_json::json!(["error", error]))
        })
        .collect();
    let mut out = std::io::stdout().lock();
    let written = serde_json::to_writer(&mut out, &forms).map_err(std::io::Error::from);
    match written.and_then(|()| writeln!(out)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("gfmx_norm: {error}");
            ExitCode::FAILURE
        }
    }
}
