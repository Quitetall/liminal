//! Names the pipeline reserves.
//!
//! Attributes that start with `liminal.` are written only by lowering in
//! `liminal-dialect` and by its pipeline, never by a dialect's own schema.
//! The kind names here are the ones the resolver and the graph use for
//! themselves.

/// Attribute set to `true` on a node that exists once however many nodes
/// link to it, such as a chess position.
pub const SHARED: &str = "liminal.shared";

/// Attribute naming the dialect a node's embedded region was lowered by.
pub const EMBEDDED: &str = "liminal.embedded";

/// Document attribute: the id of the dialect that read the document.
pub const DIALECT: &str = "liminal.dialect";

/// Document attribute: the document's root-relative path.
pub const PATH: &str = "liminal.path";

/// Kind of the node that stands for a whole document.
pub const DOCUMENT: &str = "document";

/// Kind of a plain text node.
pub const LITERAL: &str = "literal";

/// Kind of the relation from a parent to each of its children.
pub const CONTAINS: &str = "contains";

/// Kind of the relation from a link to the document it points at.
pub const LINKS_TO: &str = "liminal.links-to";

/// Whether an attribute or relation name is reserved for the pipeline.
#[must_use]
pub fn is_reserved(name: &str) -> bool {
    name.starts_with("liminal.")
}
