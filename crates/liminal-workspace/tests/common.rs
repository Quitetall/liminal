//! What the tests share: the dialects `lim` reads with.

use liminal_dialect::Registry;

/// The registry `lim` builds sites with.
#[allow(unreachable_pub, dead_code)]
pub fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&liminal_commonmark::CommonMark);
    registry.register(&liminal_commonmark::Gfm);
    registry.register(&liminal_commonmark::Gfmx);
    registry.register(&liminal_chess::Pgn);
    registry.register(&liminal_chess::Fen);
    registry.register(&liminal_plaintext::Text);
    registry.register(&liminal_org::Org);
    registry.register(&liminal_data::Json);
    registry.register(&liminal_data::Csv);
    registry.register(&liminal_tessel::Tessel);
    registry.set_fallback(&liminal_plaintext::Text);
    registry
}
