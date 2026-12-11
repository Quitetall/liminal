//! GFM footnotes: the definitions the block phase finds, and the pass that
//! numbers references and collects the definitions at the end of the
//! document, as cmark-gfm's `process_footnotes` does.
//!
//! Track `blocks` of `docs/build/gfm-plan.md` fills [`FootnoteMap`] as
//! definitions are finalized and writes [`collect`]; track `inlines` looks
//! references up in the map. Until then the map stays empty and `collect`
//! changes nothing.

use std::collections::HashMap;

use crate::Node;

/// GFM footnote definitions: the label normalized as link labels are
/// (case-folded, whitespace collapsed) → the label as the first definition
/// with that key writes it.
pub(crate) type FootnoteMap = HashMap<String, String>;

/// Number the footnote references of a GFM document in document order,
/// and move the definitions they reference, in number order, into one
/// [`crate::Kind::Footnotes`] node appended as the document's last child.
/// Unreferenced and duplicate definitions are dropped. References inside
/// definitions count where they stand, before the definitions move.
///
/// Placeholder until track `blocks` lands: no definitions or references
/// are read yet, so there is nothing to number or move.
pub(crate) fn collect(root: &mut Node) {
    let _ = root;
}
