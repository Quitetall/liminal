//! What a dialect puts in the graph: its kinds, their attributes, its
//! relations, and the HTML backend that renders them.
//!
//! A [`Schema`] is static data. Several dialects may share one: CommonMark,
//! plain text and Org all write the `prose@1` kinds. [`check`] compares a
//! graph against the schemas that should describe it, and
//! [`check_kind_ids`] makes sure no two kind names collide in the 31-bit
//! kind id space.

use std::collections::BTreeMap;

use liminal_cir::view::GraphView;
use liminal_hir::{HirValue, is_ident, reserved};

use crate::html::HtmlBackend;

/// The type of an attribute's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttrType {
    /// `true` or `false`.
    Bool,
    /// A signed integer.
    Integer,
    /// A string.
    String,
    /// A list of strings.
    StringList,
    /// Any value.
    Any,
}

/// One attribute a kind may carry. A name ending in `*` allows every
/// attribute name that starts with what comes before it, with the declared
/// type: `attr.*` allows `attr.status`, and `*` allows every name. See
/// [`name_matches`].
#[derive(Debug, Clone, Copy)]
pub struct AttrDecl {
    /// The attribute's name, or a pattern ending in `*`.
    pub name: &'static str,
    /// The type of its value.
    pub ty: AttrType,
    /// Whether every node of the kind must carry it.
    pub required: bool,
}

/// What part a kind plays in a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Written by the author; rendered and emitted.
    Content,
    /// Exists once however many nodes link to it, such as a chess position.
    /// Not rendered in place and not emitted.
    Shared,
    /// Recorded from outside the source, such as an effect's result. Not
    /// rendered in place and not emitted.
    Derived,
}

/// One kind of node.
#[derive(Debug, Clone, Copy)]
pub struct KindDecl {
    /// The kind's name, such as `heading` or `chess.move`.
    pub name: &'static str,
    /// The attributes it may carry.
    pub attributes: &'static [AttrDecl],
    /// Whether it carries its own text as its first child, a literal.
    pub literal: bool,
    /// The part it plays.
    pub role: Role,
    /// The attribute that holds a URI the node points at, if any.
    pub href: Option<&'static str>,
}

/// One kind of relation.
#[derive(Debug, Clone, Copy)]
pub struct RelationDecl {
    /// The relation's name, such as `chess.position-after`.
    pub name: &'static str,
    /// Whether it is derived from the content rather than written by the
    /// author; derived relations are not emitted.
    pub derived: bool,
}

/// Attributes a schema adds to a kind declared by another schema.
#[derive(Debug, Clone, Copy)]
pub struct ExtensionDecl {
    /// The extended kind.
    pub kind: &'static str,
    /// The added attributes.
    pub attributes: &'static [AttrDecl],
}

/// A dialect's schema.
pub struct Schema {
    /// Stable id with a version, such as `prose@1`.
    pub id: &'static str,
    /// The kinds it declares.
    pub kinds: &'static [KindDecl],
    /// The relations it declares.
    pub relations: &'static [RelationDecl],
    /// Attributes it adds to other schemas' kinds.
    pub extensions: &'static [ExtensionDecl],
    /// How its kinds render as HTML.
    pub html: &'static dyn HtmlBackend,
}

impl std::fmt::Debug for Schema {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Schema")
            .field("id", &self.id)
            .field("kinds", &self.kinds.len())
            .field("relations", &self.relations.len())
            .finish_non_exhaustive()
    }
}

impl Schema {
    /// The declaration of `kind`, if this schema has it.
    #[must_use]
    pub fn kind(&self, kind: &str) -> Option<&'static KindDecl> {
        self.kinds.iter().find(|decl| decl.name == kind)
    }

    /// The declaration of the relation `name`, if this schema has it.
    #[must_use]
    pub fn relation(&self, name: &str) -> Option<&'static RelationDecl> {
        self.relations.iter().find(|decl| decl.name == name)
    }
}

/// Kind names the pipeline itself uses.
const RESERVED_KINDS: &[&str] = &[reserved::DOCUMENT, reserved::LITERAL];

/// Relation names the pipeline itself uses.
const RESERVED_RELATIONS: &[&str] = &[reserved::CONTAINS, reserved::LINKS_TO, "reference"];

fn type_matches(ty: AttrType, value: &HirValue) -> bool {
    match ty {
        AttrType::Any => true,
        AttrType::Bool => matches!(value, HirValue::Bool(_)),
        AttrType::Integer => matches!(value, HirValue::Integer(_)),
        AttrType::String => matches!(value, HirValue::String(_)),
        AttrType::StringList => match value {
            HirValue::List(items) => items.iter().all(|item| matches!(item, HirValue::String(_))),
            _ => false,
        },
    }
}

fn bad_name(name: &str) -> bool {
    !is_ident(name) || name.contains('@')
}

/// Whether the attribute name `name` matches `pattern`: it is the same
/// name, or `pattern` ends in `*` and `name` starts with the rest of it.
/// So `*` matches every name and `attr.*` every name that starts with
/// `attr.`.
#[must_use]
pub fn name_matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => name.starts_with(prefix),
        None => pattern == name,
    }
}

/// Compare every node and relation of `view` against `schemas`. Reports,
/// one line each: undeclared kinds, attributes and relations; attributes of
/// the wrong type; missing required attributes; and kind, attribute or
/// relation names that are not identifiers or contain `@`. The reserved
/// `liminal.*` attributes and the pipeline's own kinds and relations are
/// not checked, nor is the `id` of a shared node.
#[must_use]
pub fn check(view: &GraphView<'_>, schemas: &[&Schema]) -> Vec<String> {
    let mut kinds: BTreeMap<&str, (&KindDecl, Vec<&AttrDecl>)> = BTreeMap::new();
    for schema in schemas {
        for decl in schema.kinds {
            kinds
                .entry(decl.name)
                .or_insert_with(|| (decl, decl.attributes.iter().collect()));
        }
    }
    for schema in schemas {
        for extension in schema.extensions {
            if let Some((_, attributes)) = kinds.get_mut(extension.kind) {
                attributes.extend(extension.attributes.iter());
            }
        }
    }
    let mut problems = Vec::new();
    for node in view.nodes() {
        let kind = node.kind();
        if RESERVED_KINDS.contains(&kind) {
            continue;
        }
        let id = node.id();
        if bad_name(kind) {
            problems.push(format!("{id}: kind {kind:?} is not a valid name"));
        }
        let Some((_, attributes)) = kinds.get(kind) else {
            problems.push(format!("{id}: kind {kind:?} is not declared"));
            continue;
        };
        for (name, value) in node.attributes() {
            if reserved::is_reserved(name) || (name == "id" && node.is_shared()) {
                continue;
            }
            if bad_name(name) {
                problems.push(format!("{id}: {kind}.{name} is not a valid name"));
            }
            let decl = attributes
                .iter()
                .find(|decl| decl.name == name)
                .or_else(|| attributes.iter().find(|decl| name_matches(decl.name, name)));
            match decl {
                None => problems.push(format!("{id}: {kind}.{name} is not declared")),
                Some(decl) if !type_matches(decl.ty, value) => {
                    problems.push(format!("{id}: {kind}.{name} is not a {:?}", decl.ty));
                }
                Some(_) => {}
            }
        }
        for decl in attributes.iter().filter(|decl| decl.required) {
            if node.attr(decl.name).is_none() {
                problems.push(format!("{id}: {kind}.{} is required", decl.name));
            }
        }
    }
    for relation in view.relations() {
        let name = relation.kind();
        if RESERVED_RELATIONS.contains(&name) || reserved::is_reserved(name) {
            continue;
        }
        if bad_name(name) {
            problems.push(format!(
                "{}: relation {name:?} is not a valid name",
                relation.id()
            ));
        }
        if !schemas.iter().any(|schema| schema.relation(name).is_some()) {
            problems.push(format!(
                "{}: relation {name:?} is not declared",
                relation.id()
            ));
        }
    }
    problems
}

/// Check that the kind and relation names of `schemas`, with the
/// pipeline's own names, map to distinct 31-bit kind ids. Returns the
/// colliding pairs.
pub fn check_kind_ids(schemas: &[&Schema]) -> Result<(), Vec<(String, String)>> {
    let mut names: Vec<&str> = RESERVED_KINDS
        .iter()
        .chain(RESERVED_RELATIONS)
        .copied()
        .collect();
    for schema in schemas {
        names.extend(schema.kinds.iter().map(|decl| decl.name));
        names.extend(schema.relations.iter().map(|decl| decl.name));
    }
    names.sort_unstable();
    names.dedup();
    let mut seen = BTreeMap::new();
    let mut collisions = Vec::new();
    for name in names {
        if let Some(first) = seen.insert(liminal_cir::kind_id(name), name) {
            collisions.push((first.to_owned(), name.to_owned()));
        }
    }
    if collisions.is_empty() {
        Ok(())
    } else {
        Err(collisions)
    }
}
