//! Rust in the polyglot program: it calls Tessel, and Plumb calls it.
//! `bridge.iface` describes what it defines, since Liminal does not read
//! Rust.

unsafe extern "C" {
    /// Written in Tessel, in `steps.tessel`.
    safe fn steps(n: i64) -> i64;
}

/// The number below `limit` whose path to 1 is longest; of two, the
/// smaller.
#[unsafe(no_mangle)]
pub extern "C" fn longest(limit: i64) -> i64 {
    (1..limit).max_by_key(|&n| (steps(n), -n)).unwrap_or(0)
}

/// `steps`, for Plumb, whose numbers are reals.
#[unsafe(no_mangle)]
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
pub extern "C" fn steps_real(x: f64) -> f64 {
    steps(x as i64) as f64
}
