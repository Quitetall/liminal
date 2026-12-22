//! The two semantic primitives, Node and Relation, that every graph in
//! Liminal is made of.

pub mod kind;
mod node;
mod relation;

pub use liminal_id::KindId;
pub use node::{Node, NodeFlags, PayloadRef};
pub use relation::{AnchorRef, IdentityRequirement, Relation, RelationFlags, Target};
