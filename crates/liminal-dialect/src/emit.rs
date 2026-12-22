//! Writing a graph back out as source text in some dialect, and saying what
//! the text cannot carry.
//!
//! An [`Emitter`] writes a document node as text. It declares a
//! [`Coverage`]: the kinds and attributes its text carries. [`convert`]
//! runs the emitter and reports a [`Loss`] for every node, attribute or
//! relation of the document outside that coverage, together with any loss
//! the emitter reports itself. [`convert_readable`] runs a dialect's
//! readable emitter instead, which also reports *changes*: text written to
//! read naturally, which reads back a little differently but loses nothing
//! a reader sees.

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
    /// The attributes carried. A name ending in `*` carries every
    /// attribute whose name starts with the rest (see
    /// [`crate::schema::name_matches`]); `["*"]` means all of them.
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

    /// Whether a document may be written a part at a time: emitting the
    /// parts [`crate::Parsed::parts`] makes, each with its top-level nodes
    /// whole, in order into one [`Emission`] writes what emitting the whole
    /// document does. So it is when nothing written for a top-level node
    /// depends on the ones beside it.
    fn by_parts(&self) -> bool {
        false
    }
}

/// Text being emitted for one document.
pub struct Emission<'a> {
    /// The text so far.
    pub text: String,
    losses: Vec<Loss>,
    changes: Vec<Loss>,
    registry: &'a Registry,
    /// The nodes written as the HTML they render to, and every node in
    /// them: see [`Emission::written_as_html`].
    rendered: std::collections::BTreeSet<NodeId>,
}

impl std::fmt::Debug for Emission<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Emission")
            .field("text", &self.text.len())
            .field("losses", &self.losses)
            .field("changes", &self.changes)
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
            changes: Vec::new(),
            registry,
            rendered: std::collections::BTreeSet::new(),
        }
    }

    /// Report that something of `node` could not be written.
    pub fn lose(&mut self, node: NodeRef<'_>, message: impl Into<String>) {
        self.losses
            .push(Loss::of(node, LossWhat::Note(message.into())));
    }

    /// Report that `node` was written to read naturally rather than to read
    /// back exactly: nothing a reader sees is lost, but the text does not
    /// read back as the same graph. Only a readable emitter (see
    /// [`crate::Dialect::readable_emitter`]) reports changes.
    pub fn change(&mut self, node: NodeRef<'_>, message: impl Into<String>) {
        self.changes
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

    /// The HTML `node` renders to, by the backends of the registered
    /// schemas, with link destinations as written. An emitter whose dialect
    /// has no syntax for a node can write this as raw HTML instead.
    #[must_use]
    pub fn render_html(&self, node: NodeRef<'_>) -> String {
        let mut page = crate::html::Page::new(self.registry, crate::html::Links::Verbatim);
        page.node(node);
        page.finish().html
    }

    /// Note that `node` was written as the HTML [`Self::render_html`]
    /// gives: the author's attributes (`id`, `class`, `attr.*`) of it and
    /// of every node in it are in that HTML, so [`Conversion::finish`]
    /// does not report them lost.
    pub fn written_as_html(&mut self, node: NodeRef<'_>) {
        let mut stack = vec![node];
        while let Some(node) = stack.pop() {
            self.rendered.insert(node.id());
            stack.extend(node.children());
        }
    }

    /// The text and the losses the emitter reported.
    #[must_use]
    pub fn into_parts(self) -> (String, Vec<Loss>) {
        (self.text, self.losses)
    }

    /// Take the changes the emitter reported so far.
    pub fn take_changes(&mut self) -> Vec<Loss> {
        std::mem::take(&mut self.changes)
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
                for (name, value) in node.attributes() {
                    if reserved::is_reserved(name)
                        || covered
                            .attributes
                            .iter()
                            .any(|pattern| crate::schema::name_matches(pattern, name))
                        || trivial(value)
                    {
                        continue;
                    }
                    losses.push(Loss::of(node, LossWhat::Attribute(name.to_owned())));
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

/// The dialect asked for has no readable emitter.
#[derive(Debug, thiserror::Error)]
#[error("{0} has no readable form")]
pub struct NoReadableForm(pub &'static str);

/// A document being written in a dialect, whole or a part at a time.
#[derive(Debug)]
pub struct Conversion<'a> {
    emitter: &'static dyn Emitter,
    emission: Emission<'a>,
    losses: Vec<Loss>,
}

impl std::fmt::Debug for dyn Emitter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Emitter")
            .field(&self.coverage().dialect)
            .finish()
    }
}

impl<'a> Conversion<'a> {
    /// Start writing a document in the `target` dialect.
    pub fn new(registry: &'a Registry, target: &dyn Dialect) -> Result<Self, NoEmitter> {
        Ok(Self {
            emitter: target.emitter().ok_or(NoEmitter(target.id()))?,
            emission: Emission::new(registry),
            losses: Vec::new(),
        })
    }

    /// Start writing a document in the `target` dialect with its readable
    /// emitter (see [`Dialect::readable_emitter`]). Take what it reports
    /// as changes with [`Conversion::take_changes`].
    pub fn readable(registry: &'a Registry, target: &dyn Dialect) -> Result<Self, NoReadableForm> {
        Ok(Self {
            emitter: target
                .readable_emitter()
                .ok_or(NoReadableForm(target.id()))?,
            emission: Emission::new(registry),
            losses: Vec::new(),
        })
    }

    /// Write `document`: all of it, or its next part if the emitter writes
    /// parts (see [`Emitter::by_parts`]).
    pub fn write(&mut self, document: NodeRef<'_>) {
        self.losses.extend(coverage_loss(
            self.emission.registry,
            document,
            self.emitter.coverage(),
        ));
        self.emitter.emit(document, &mut self.emission);
    }

    /// The changes reported so far, sorted and without duplicates as
    /// [`Conversion::finish`] sorts losses, taken so that the next call
    /// returns only later ones. Take them before [`Conversion::finish`],
    /// which does not return them.
    pub fn take_changes(&mut self) -> Vec<Loss> {
        let mut changes = self.emission.take_changes();
        order(&mut changes);
        changes
    }

    /// The text, [`marked`](crate::marked) so that it reads back as written,
    /// and every loss: [`coverage_loss`] and the emitter's own, without
    /// duplicates, sorted by source position, an outer node before the nodes
    /// in it, and then by what is lost. The order does not depend on node
    /// ids, which differ between a document written whole and in parts.
    #[must_use]
    pub fn finish(self) -> (String, Vec<Loss>) {
        let Self {
            mut emission,
            mut losses,
            ..
        } = self;
        let rendered = std::mem::take(&mut emission.rendered);
        let (text, reported) = emission.into_parts();
        losses.retain(|loss| {
            !(rendered.contains(&loss.node)
                && matches!(&loss.what, LossWhat::Attribute(name) if crate::author::is_author(name)))
        });
        losses.extend(reported);
        order(&mut losses);
        (crate::marked(text), losses)
    }

    /// The text written so far and the losses found so far, taken out, for
    /// writing a long document a part at a time without holding all of its
    /// text. The last character of the text stays unless `all` is set, so
    /// that an emitter that writes by parts still sees whether it has
    /// written anything, and what it wrote last. The text is not
    /// [`marked`](crate::marked): the caller marks the start of the whole
    /// text. The losses are ordered as [`Conversion::finish`] orders them;
    /// those of parts taken one after another follow each other in that
    /// order when each part has its own source ranges, after the ranges of
    /// the parts before it.
    pub fn take(&mut self, all: bool) -> (String, Vec<Loss>) {
        let text = &mut self.emission.text;
        let keep = if all {
            text.len()
        } else {
            text.char_indices().next_back().map_or(0, |(at, _)| at)
        };
        let rest = text.split_off(keep);
        let taken = std::mem::replace(text, rest);
        let mut losses = std::mem::take(&mut self.losses);
        losses.append(&mut self.emission.losses);
        order(&mut losses);
        (taken, losses)
    }
}

/// Losses without duplicates, sorted by source position, an outer node
/// before the nodes in it, and then by what is lost.
fn order(losses: &mut Vec<Loss>) {
    losses.sort_by(|a, b| {
        let place = |loss: &Loss| loss.range.map(|r| (r.start, std::cmp::Reverse(r.end)));
        (place(a), &a.kind, &a.what, a.node).cmp(&(place(b), &b.kind, &b.what, b.node))
    });
    losses.dedup();
}

/// Write `document` in the `target` dialect. Returns the text and every
/// loss, as [`Conversion::finish`] does.
pub fn convert(
    registry: &Registry,
    document: NodeRef<'_>,
    target: &dyn Dialect,
) -> Result<(String, Vec<Loss>), NoEmitter> {
    let mut conversion = Conversion::new(registry, target)?;
    conversion.write(document);
    Ok(conversion.finish())
}

/// Write `document` in the `target` dialect with its readable emitter.
/// Returns the text, every loss and every change, each sorted as
/// [`Conversion::finish`] sorts losses.
pub fn convert_readable(
    registry: &Registry,
    document: NodeRef<'_>,
    target: &dyn Dialect,
) -> Result<(String, Vec<Loss>, Vec<Loss>), NoReadableForm> {
    let mut conversion = Conversion::readable(registry, target)?;
    conversion.write(document);
    let changes = conversion.take_changes();
    let (text, losses) = conversion.finish();
    Ok((text, losses, changes))
}
