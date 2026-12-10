//! Writing a graph back out as source text in some dialect, and saying what
//! the text cannot carry.
//!
//! An [`Emitter`] writes a document node as text. It declares a
//! [`Coverage`]: the kinds and attributes its text carries. [`convert`]
//! runs the emitter and reports a [`Loss`] for every node, attribute or
//! relation of the document outside that coverage, together with any loss
//! the emitter reports itself.

use liminal_cir::view::NodeRef;
use liminal_hir::{HirValue, SourceRange, reserved};
use liminal_id::NodeId;

use crate::html::role;
use crate::schema::Role;
use crate::{Dialect, Registry};

/// One kind an emitter carries, with the attributes it carries.
#[derive(Debug, Clone, Copy)]
pub struct Covered {
    /// The kind.
    pub kind: &'static str,
    /// The attributes carried; `["*"]` means all of them.
    pub attributes: &'static [&'static str],
}

/// What an emitter's text carries.
#[derive(Debug, Clone, Copy)]
pub struct Coverage {
    /// The id of the dialect the emitter writes.
    pub dialect: &'static str,
    /// The kinds it carries.
    pub kinds: &'static [Covered],
}

impl Coverage {
    fn kind(&self, kind: &str) -> Option<&Covered> {
        self.kinds.iter().find(|covered| covered.kind == kind)
    }
}

/// What part of a node is lost.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum LossWhat {
    /// The whole node: its kind is not carried.
    Kind,
    /// One attribute.
    Attribute(String),
    /// One relation from the node, by kind.
    Relation(String),
    /// Something the emitter could not write, in its words.
    Note(String),
}

/// One thing the emitted text does not carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loss {
    /// The node.
    pub node: NodeId,
    /// The node's kind.
    pub kind: String,
    /// What of it is lost.
    pub what: LossWhat,
    /// Where the node came from in the source, if known.
    pub range: Option<SourceRange>,
}

impl Loss {
    fn of(node: NodeRef<'_>, what: LossWhat) -> Self {
        Self {
            node: node.id(),
            kind: node.kind().to_owned(),
            what,
            range: node.provenance().map(|provenance| provenance.range),
        }
    }
}

/// Writes documents as text in one dialect.
pub trait Emitter: Sync {
    /// What the emitter's text carries.
    fn coverage(&self) -> &'static Coverage;

    /// Write `document` to `out.text`. Must accept every graph: a node it
    /// cannot write is skipped or written as text, and reported with
    /// [`Emission::lose`] if [`coverage_loss`] would not report it already.
    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>);
}

/// Text being emitted for one document.
pub struct Emission<'a> {
    /// The text so far.
    pub text: String,
    losses: Vec<Loss>,
    registry: &'a Registry,
}

impl std::fmt::Debug for Emission<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Emission")
            .field("text", &self.text.len())
            .field("losses", &self.losses)
            .finish_non_exhaustive()
    }
}

impl<'a> Emission<'a> {
    /// An empty emission.
    #[must_use]
    pub fn new(registry: &'a Registry) -> Self {
        Self {
            text: String::new(),
            losses: Vec::new(),
            registry,
        }
    }

    /// Report that something of `node` could not be written.
    pub fn lose(&mut self, node: NodeRef<'_>, message: impl Into<String>) {
        self.losses
            .push(Loss::of(node, LossWhat::Note(message.into())));
    }

    /// The children of `node` that are content: not shared nodes, and not
    /// of a kind whose role is shared or derived.
    #[must_use]
    pub fn content_children<'v>(&self, node: NodeRef<'v>) -> Vec<NodeRef<'v>> {
        crate::html::content_children(self.registry, node)
    }

    /// If `host` holds a region written in another dialect: the name it is
    /// embedded under and the region's text.
    #[must_use]
    pub fn region_text<'v>(&self, host: NodeRef<'v>) -> Option<(&'v str, &'v str)> {
        let name = host.str_attr(reserved::EMBEDDED)?;
        Some((name, host.own_literal().unwrap_or("")))
    }

    /// The text and the losses the emitter reported.
    #[must_use]
    pub fn into_parts(self) -> (String, Vec<Loss>) {
        (self.text, self.losses)
    }
}

fn trivial(value: &HirValue) -> bool {
    match value {
        HirValue::Null | HirValue::Bool(false) => true,
        HirValue::String(text) => text.is_empty(),
        HirValue::List(items) => items.is_empty(),
        _ => false,
    }
}

fn derived_relation(registry: &Registry, name: &str) -> bool {
    registry
        .schemas()
        .iter()
        .any(|schema| schema.relation(name).is_some_and(|decl| decl.derived))
}

/// What `coverage` does not carry of `document`. Walks the document's
/// content without recursion. Shared nodes, nodes of shared or derived
/// kinds, the guest content under a host with `liminal.embedded` (the
/// host's own text carries it), `liminal.*` attributes and relations,
/// `contains` and derived relations are not counted. Reports kinds not
/// covered, attributes not covered (unless the value is `""`, `false`,
/// null or `[]`), and every other relation.
#[must_use]
pub fn coverage_loss(registry: &Registry, document: NodeRef<'_>, coverage: &Coverage) -> Vec<Loss> {
    let mut losses = Vec::new();
    let mut stack: Vec<NodeRef<'_>> = crate::html::content_children(registry, document);
    stack.reverse();
    while let Some(node) = stack.pop() {
        if node.is_shared() || role(registry, node) != Role::Content {
            continue;
        }
        match coverage.kind(node.kind()) {
            None => losses.push(Loss::of(node, LossWhat::Kind)),
            Some(covered) => {
                let all = covered.attributes.contains(&"*");
                for (name, value) in node.attributes() {
                    if reserved::is_reserved(name)
                        || all
                        || covered.attributes.contains(&name.as_str())
                        || trivial(value)
                    {
                        continue;
                    }
                    losses.push(Loss::of(node, LossWhat::Attribute(name.clone())));
                }
            }
        }
        for relation in node.outgoing() {
            let name = relation.kind();
            if reserved::is_reserved(name) || derived_relation(registry, name) {
                continue;
            }
            losses.push(Loss::of(node, LossWhat::Relation(name.to_owned())));
        }
        let mut children = crate::html::content_children(registry, node);
        if node.str_attr(reserved::EMBEDDED).is_some() {
            children.truncate(usize::from(node.own_literal().is_some()));
        }
        stack.extend(children.into_iter().rev());
    }
    losses
}

/// The dialect asked for has no emitter.
#[derive(Debug, thiserror::Error)]
#[error("{0} has no emitter")]
pub struct NoEmitter(pub &'static str);

/// Write `document` in the `target` dialect. Returns the text,
/// [`marked`](crate::marked) so that it reads back as written, and every
/// loss: [`coverage_loss`] and the emitter's own, without duplicates, sorted
/// by source position, node and what is lost.
pub fn convert(
    registry: &Registry,
    document: NodeRef<'_>,
    target: &dyn Dialect,
) -> Result<(String, Vec<Loss>), NoEmitter> {
    let emitter = target.emitter().ok_or(NoEmitter(target.id()))?;
    let mut losses = coverage_loss(registry, document, emitter.coverage());
    let mut emission = Emission::new(registry);
    emitter.emit(document, &mut emission);
    let (text, reported) = emission.into_parts();
    losses.extend(reported);
    losses.sort_by(|a, b| {
        (a.range.map(|r| r.start), a.node, &a.what).cmp(&(
            b.range.map(|r| r.start),
            b.node,
            &b.what,
        ))
    });
    losses.dedup();
    Ok((crate::marked(text), losses))
}
