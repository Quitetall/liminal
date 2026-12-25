//! What the tests share: the dialects `lim` reads with.

use liminal_dialect::Registry;

/// The registry `lim` builds sites with.
#[allow(unreachable_pub, dead_code)]
pub fn registry() -> Registry {
    liminal_workspace::dialects()
}
