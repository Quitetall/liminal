//! A read-only view of a [`DerivedGraph`]: the one interface renderers,
//! emitters and the workspace build use to read a graph.
//!
//! [`GraphView::new`] decodes every node's payload once, indexes the
//! `contains` tree (children in contains-index order, parents) and the other
//! relations in both directions, and checks that the `contains` relations
//! form no cycle and nest no deeper than [`MAX_DEPTH`]. Everything after that
//! is a lookup.

use std::collections::HashMap;

use liminal_graph::PayloadRef;
use liminal_hir::{HirItemKind, HirValue, reserved};
use liminal_id::{NodeId, RelationId};

use crate::{DerivedGraph, DerivedPayloadV1, ProvenanceSubject, SourceProvenance, kind_id};

/// The deepest `contains` nesting a view accepts. Renderers and emitters may
/// recurse along `contains`, and this bounds how far.
pub const MAX_DEPTH: usize = 768;

/// Why a graph cannot be viewed.
#[derive(Debug, thiserror::Error)]
pub enum ViewError {
    /// A node's payload is not a [`DerivedPayloadV1`].
    #[error("node {0} payload is not DerivedPayloadV1: {1}")]
    Payload(NodeId, String),
    /// A relation's payload does not say what kind of relation it is.
    #[error("relation {0} payload does not name its kind: {1}")]
    RelationPayload(RelationId, String),
    /// A `contains` relation's payload is not its index.
    #[error("relation {0} contains index is not a number")]
    ContainsIndex(RelationId),
    /// A relation points at a node the graph does not have.
    #[error("relation {0} has an endpoint that is not in the graph")]
    Dangling(RelationId),
    /// The `contains` relations form a cycle through this node.
    #[error("contains cycle at {0}")]
    Cycle(NodeId),
    /// The `contains` relations nest deeper than [`MAX_DEPTH`].
    #[error("graph nests deeper than {MAX_DEPTH}")]
    TooDeep,
}

/// What a view knows about one node, decoded from its payload.
struct NodeData {
    /// Index of the node's kind in [`GraphView::node_kinds`].
    kind: u32,
    /// The attributes, sorted by name. A slice, not a map: most nodes have
    /// none, and the rest one or two.
    attributes: Box<[(Box<str>, HirValue)]>,
    literal: Option<Box<str>>,
}

impl NodeData {
    fn attr(&self, name: &str) -> Option<&HirValue> {
        let attributes = &self.attributes;
        attributes
            .binary_search_by(|(have, _)| (**have).cmp(name))
            .ok()
            .map(|at| &attributes[at].1)
    }
}

/// A compressed list per node: the entries of node `i` are
/// `items[start[i]..start[i + 1]]`.
struct Lists<T> {
    start: Vec<u32>,
    items: Vec<T>,
}

impl<T: Copy + Default> Lists<T> {
    /// The lists of `count` nodes from `(node, item)` entries, each list in
    /// the order of its entries. `entries` is walked twice, to count and
    /// then to fill, so no list is allocated on its own.
    fn from_entries<I>(count: usize, entries: impl Fn() -> I) -> Self
    where
        I: Iterator<Item = (u32, T)>,
    {
        let mut start = vec![0_u32; count + 1];
        for (node, _) in entries() {
            start[node as usize + 1] += 1;
        }
        for node in 0..count {
            start[node + 1] += start[node];
        }
        let mut next = start[..count].to_vec();
        let mut items = vec![T::default(); start[count] as usize];
        for (node, item) in entries() {
            let at = &mut next[node as usize];
            items[*at as usize] = item;
            *at += 1;
        }
        Self { start, items }
    }

    /// Sort each list with `compare`, which is stable.
    fn sort_each_by(&mut self, mut compare: impl FnMut(&T, &T) -> std::cmp::Ordering) {
        for node in 0..self.start.len().saturating_sub(1) {
            let range = self.start[node] as usize..self.start[node + 1] as usize;
            self.items[range].sort_by(&mut compare);
        }
    }
}

impl<T> Lists<T> {
    fn of(&self, index: u32) -> &[T] {
        let index = index as usize;
        &self.items[self.start[index] as usize..self.start[index + 1] as usize]
    }
}

/// A child or parent entry: the other node and the contains index.
#[derive(Clone, Copy, Default)]
struct Edge {
    node: u32,
    index: u32,
}

/// A read-only, indexed view of a derived graph.
pub struct GraphView<'g> {
    graph: &'g DerivedGraph,
    data: Vec<NodeData>,
    /// Node index by id, when the graph's nodes are not sorted by id; when
    /// they are, a node is found by binary search.
    index: Option<HashMap<NodeId, u32>>,
    /// The index of each node's entry in the graph's provenance, or
    /// [`NO_PROVENANCE`], found once rather than by a search for each.
    provenance: Vec<u32>,
    children: Lists<Edge>,
    parents: Lists<Edge>,
    out: Lists<u32>,
    incoming: Lists<u32>,
    /// Interned kind of each relation of the graph, by relation index.
    relation_kind: Vec<u32>,
    /// `(source, target)` node indices of each relation.
    relation_ends: Vec<(u32, u32)>,
    kind_names: Vec<String>,
    kind_codes: HashMap<String, u32>,
    /// The kind names of nodes, by [`NodeData::kind`].
    node_kinds: Vec<String>,
    documents: Vec<u32>,
}

impl std::fmt::Debug for GraphView<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GraphView")
            .field("nodes", &self.data.len())
            .field("relations", &self.relation_kind.len())
            .field("documents", &self.documents.len())
            .finish_non_exhaustive()
    }
}

/// What [`GraphView::provenance`] holds for a node with none.
const NO_PROVENANCE: u32 = u32::MAX;

/// Relations at or above this many have their ends found through a hash
/// index made for the purpose, not by a binary search for each end, which
/// misses the cache on a large graph.
const HASHED_ENDS: usize = 1024;

fn index_u32(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}

fn node_kind(kind: &HirItemKind) -> &str {
    match kind {
        HirItemKind::Literal { .. } => reserved::LITERAL,
        HirItemKind::NodeConstruction { name } => name,
        HirItemKind::OrderedBlock => "ordered-block",
        HirItemKind::Expression { .. } => "expression",
        HirItemKind::MacroInvocation { .. } => "macro-invocation",
        HirItemKind::RelationConstruction { .. } => "relation-construction",
        HirItemKind::AttributeAssignment { .. } => "attribute-assignment",
        HirItemKind::Reference { .. } => "reference",
    }
}

/// The index of the node `id` in `graph`: from `index` if there is one,
/// else by binary search, the nodes being sorted by id. Of nodes with one
/// id, the first.
fn locate(graph: &DerivedGraph, index: Option<&HashMap<NodeId, u32>>, id: NodeId) -> Option<u32> {
    if let Some(index) = index {
        return index.get(&id).copied();
    }
    let at = graph.nodes.partition_point(|node| node.id < id);
    (graph.nodes.get(at)?.id == id).then(|| index_u32(at))
}

/// Kind names, each held once, by code.
#[derive(Default)]
struct Interner {
    names: Vec<String>,
    codes: HashMap<String, u32>,
}

impl Interner {
    fn intern(&mut self, name: &str) -> u32 {
        if let Some(&code) = self.codes.get(name) {
            return code;
        }
        let code = index_u32(self.names.len());
        self.names.push(name.to_owned());
        self.codes.insert(name.to_owned(), code);
        code
    }
}

/// A node's payload, decoded.
fn decode_payload(id: NodeId, payload: &PayloadRef) -> Result<DerivedPayloadV1, ViewError> {
    let PayloadRef::Text(text) = payload else {
        return Err(ViewError::Payload(id, "payload is not text".to_owned()));
    };
    serde_json::from_str(text).map_err(|error| ViewError::Payload(id, error.to_string()))
}

/// What the view keeps of a node with the decoded `payload`.
fn node_data(payload: DerivedPayloadV1, kinds: &mut Interner) -> NodeData {
    let kind = kinds.intern(node_kind(&payload.kind));
    let literal = match payload.kind {
        HirItemKind::Literal { value } => Some(value.into_boxed_str()),
        _ => None,
    };
    NodeData {
        kind,
        attributes: payload
            .attributes
            .into_iter()
            .map(|(name, value)| (name.into_boxed_str(), value))
            .collect(),
        literal,
    }
}

/// The index of each node's entry in the provenance of `graph`, or
/// [`NO_PROVENANCE`]: when the nodes are `sorted` by id, by one walk
/// alongside the entries, which are sorted the same way; else by a search
/// for each.
fn node_provenance(graph: &DerivedGraph, sorted: bool) -> Vec<u32> {
    if !sorted {
        return graph
            .nodes
            .iter()
            .map(|node| {
                graph
                    .provenance
                    .index_of(&ProvenanceSubject::Node(node.id))
                    .unwrap_or(NO_PROVENANCE)
            })
            .collect();
    }
    let mut entries = graph.provenance.node_entries().peekable();
    graph
        .nodes
        .iter()
        .map(|node| {
            while entries.next_if(|(id, _)| *id < node.id).is_some() {}
            match entries.peek() {
                Some(&(id, at)) if id == node.id => at,
                _ => NO_PROVENANCE,
            }
        })
        .collect()
}

impl<'g> GraphView<'g> {
    /// Index `graph`. Fails if a payload cannot be decoded, a relation
    /// dangles, or the `contains` relations form a cycle or nest deeper than
    /// [`MAX_DEPTH`]. The checks are iterative, so any graph can be checked.
    #[allow(clippy::too_many_lines)]
    pub fn new(graph: &'g DerivedGraph) -> Result<Self, ViewError> {
        let count = graph.nodes.len();
        let sorted = graph.nodes.is_sorted_by_key(|node| node.id);
        let mut index = (!sorted).then(|| HashMap::with_capacity(count));
        let mut node_kinds = Interner::default();
        let mut data = Vec::with_capacity(count);
        // Decoded apart, on several threads for a large graph; the first
        // that fails, in order, is the error.
        let decoded = crate::map_items(&graph.nodes, |node| decode_payload(node.id, &node.payload));
        for (position, (node, payload)) in graph.nodes.iter().zip(decoded).enumerate() {
            if let Some(index) = &mut index {
                index.entry(node.id).or_insert(index_u32(position));
            }
            data.push(node_data(payload?, &mut node_kinds));
        }
        // The ends of many relations are found through a hash index, made
        // here if the view keeps none.
        let ends = match &index {
            None if graph.relations.len() >= HASHED_ENDS => {
                let mut ends = HashMap::with_capacity(count);
                for (position, node) in graph.nodes.iter().enumerate() {
                    ends.entry(node.id).or_insert(index_u32(position));
                }
                Some(ends)
            }
            _ => None,
        };
        let find = |id: NodeId| locate(graph, ends.as_ref().or(index.as_ref()), id);

        let contains = kind_id(reserved::CONTAINS);
        let reference = kind_id("reference");
        let links_to = kind_id(reserved::LINKS_TO);
        let mut kinds = Interner::default();
        let contains_code = kinds.intern(reserved::CONTAINS);

        let mut relation_kind = Vec::with_capacity(graph.relations.len());
        let mut relation_ends = Vec::with_capacity(graph.relations.len());
        // The contains index of each `contains` relation, by relation index.
        let mut positions = Vec::with_capacity(graph.relations.len());
        let found = crate::map_items(&graph.relations, |relation| {
            (find(relation.source), find(relation.target.node()))
        });
        for (relation, found) in graph.relations.iter().zip(found) {
            let (Some(source), Some(target)) = found else {
                return Err(ViewError::Dangling(relation.id));
            };
            let mut position = 0;
            let code = if relation.kind == contains {
                position = match &relation.payload {
                    PayloadRef::Text(text) => text.parse::<u32>().ok(),
                    _ => None,
                }
                .ok_or(ViewError::ContainsIndex(relation.id))?;
                contains_code
            } else if relation.kind == reference {
                kinds.intern("reference")
            } else if relation.kind == links_to {
                kinds.intern(reserved::LINKS_TO)
            } else {
                let PayloadRef::Text(text) = &relation.payload else {
                    return Err(ViewError::RelationPayload(
                        relation.id,
                        "payload is not text".to_owned(),
                    ));
                };
                let payload: DerivedPayloadV1 = serde_json::from_str(text)
                    .map_err(|error| ViewError::RelationPayload(relation.id, error.to_string()))?;
                match &payload.kind {
                    HirItemKind::RelationConstruction { kind, .. } => kinds.intern(kind),
                    other => kinds.intern(node_kind(other)),
                }
            };
            relation_kind.push(code);
            relation_ends.push((source, target));
            positions.push(position);
        }
        drop(ends);
        let Interner {
            names: kind_names,
            codes: kind_codes,
        } = kinds;
        let contained = || {
            relation_ends
                .iter()
                .zip(&relation_kind)
                .zip(&positions)
                .filter(|&((_, &code), _)| code == contains_code)
                .map(|((&ends, _), &position)| (ends, position))
        };

        let mut children = Lists::from_entries(count, || {
            contained().map(|((source, target), position)| {
                (
                    source,
                    Edge {
                        node: target,
                        index: position,
                    },
                )
            })
        });
        children.sort_each_by(|a, b| {
            (a.index, graph.nodes[a.node as usize].id)
                .cmp(&(b.index, graph.nodes[b.node as usize].id))
        });
        let path_of = |node: u32| -> &str {
            match data[node as usize].attr(reserved::PATH) {
                Some(HirValue::String(path)) => path,
                _ => "",
            }
        };
        let mut parents = Lists::from_entries(count, || {
            contained().map(|((source, target), position)| {
                (
                    target,
                    Edge {
                        node: source,
                        index: position,
                    },
                )
            })
        });
        drop(positions);
        parents.sort_each_by(|a, b| {
            (path_of(a.node), graph.nodes[a.node as usize].id, a.index).cmp(&(
                path_of(b.node),
                graph.nodes[b.node as usize].id,
                b.index,
            ))
        });

        // Kahn's algorithm over `contains`: depth and cycles, without recursion.
        let mut waiting: Vec<u32> = (0..count)
            .map(|node| index_u32(parents.of(index_u32(node)).len()))
            .collect();
        let mut depth = vec![0_usize; count];
        let mut ready: Vec<u32> = (0..count)
            .filter(|&node| waiting[node] == 0)
            .map(index_u32)
            .collect();
        let mut done = 0_usize;
        while let Some(node) = ready.pop() {
            done += 1;
            let below = depth[node as usize] + 1;
            for edge in children.of(node) {
                let child = edge.node as usize;
                if below > MAX_DEPTH {
                    return Err(ViewError::TooDeep);
                }
                depth[child] = depth[child].max(below);
                waiting[child] -= 1;
                if waiting[child] == 0 {
                    ready.push(edge.node);
                }
            }
        }
        if done < count
            && let Some(node) = (0..count).find(|&node| waiting[node] > 0)
        {
            return Err(ViewError::Cycle(graph.nodes[node].id));
        }
        drop((waiting, depth, ready));

        // Order key of a relation's source: its index under its first parent.
        let first_index = |node: u32| parents.of(node).first().map_or(0, |edge| edge.index);
        let others = || {
            relation_ends
                .iter()
                .zip(&relation_kind)
                .enumerate()
                .filter(|&(_, (_, &code))| code != contains_code)
                .map(|(position, (&ends, _))| (ends, index_u32(position)))
        };
        let order = |a: &u32, b: &u32| {
            let key = |relation: u32| {
                let (source, _) = relation_ends[relation as usize];
                (first_index(source), graph.relations[relation as usize].id)
            };
            key(*a).cmp(&key(*b))
        };
        let mut out = Lists::from_entries(count, || {
            others().map(|((source, _), relation)| (source, relation))
        });
        out.sort_each_by(order);
        let mut incoming = Lists::from_entries(count, || {
            others().map(|((_, target), relation)| (target, relation))
        });
        incoming.sort_each_by(order);

        let Interner {
            names: node_kinds, ..
        } = node_kinds;
        let mut documents: Vec<u32> = (0..count)
            .filter(|&node| node_kinds[data[node].kind as usize] == reserved::DOCUMENT)
            .map(index_u32)
            .collect();
        documents.sort_by(|&a, &b| {
            (path_of(a), graph.nodes[a as usize].id).cmp(&(path_of(b), graph.nodes[b as usize].id))
        });

        let provenance = node_provenance(graph, sorted);

        Ok(Self {
            graph,
            data,
            index,
            provenance,
            children,
            parents,
            out,
            incoming,
            relation_kind,
            relation_ends,
            kind_names,
            kind_codes,
            node_kinds,
            documents,
        })
    }

    /// The graph this view reads.
    pub fn graph(&self) -> &'g DerivedGraph {
        self.graph
    }

    /// The node with this id.
    pub fn node(&self, id: NodeId) -> Option<NodeRef<'_>> {
        let index = locate(self.graph, self.index.as_ref(), id)?;
        Some(NodeRef { view: self, index })
    }

    /// Every node, in the graph's order (by id).
    pub fn nodes(&self) -> impl ExactSizeIterator<Item = NodeRef<'_>> {
        (0..self.data.len()).map(move |index| NodeRef {
            view: self,
            index: index_u32(index),
        })
    }

    /// Every relation, in the graph's order (by id).
    pub fn relations(&self) -> impl ExactSizeIterator<Item = RelationRef<'_>> {
        (0..self.relation_kind.len()).map(move |index| RelationRef {
            view: self,
            index: index_u32(index),
        })
    }

    /// The document nodes, sorted by their `liminal.path` and then by id.
    pub fn documents(&self) -> impl ExactSizeIterator<Item = NodeRef<'_>> {
        self.documents
            .iter()
            .map(move |&index| NodeRef { view: self, index })
    }

    /// The document whose `liminal.path` is `path`.
    pub fn document_at(&self, path: &str) -> Option<NodeRef<'_>> {
        self.documents()
            .find(|document| document.str_attr(reserved::PATH) == Some(path))
    }

    fn kind_code(&self, kind: &str) -> Option<u32> {
        self.kind_codes.get(kind).copied()
    }
}

/// One node of a [`GraphView`].
#[derive(Clone, Copy)]
pub struct NodeRef<'v> {
    view: &'v GraphView<'v>,
    index: u32,
}

impl std::fmt::Debug for NodeRef<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeRef")
            .field("id", &self.id())
            .field("kind", &self.kind())
            .finish()
    }
}

impl PartialEq for NodeRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.view, other.view) && self.index == other.index
    }
}

impl Eq for NodeRef<'_> {}

impl<'v> NodeRef<'v> {
    fn data(self) -> &'v NodeData {
        &self.view.data[self.index as usize]
    }

    fn at(self, index: u32) -> Self {
        Self {
            view: self.view,
            index,
        }
    }

    /// The node's id.
    pub fn id(self) -> NodeId {
        self.view.graph.nodes[self.index as usize].id
    }

    /// The node's kind name, such as `paragraph` or `literal`.
    pub fn kind(self) -> &'v str {
        &self.view.node_kinds[self.data().kind as usize]
    }

    /// The index of the node's kind among the kinds of the view's nodes:
    /// nodes of one kind have the same index, and the indices count up
    /// from 0. A caller that works out something about each kind can keep
    /// it by this index rather than look the kind's name up again.
    pub fn kind_index(self) -> usize {
        self.data().kind as usize
    }

    /// Whether the node is of kind `kind`.
    pub fn is(self, kind: &str) -> bool {
        self.kind() == kind
    }

    /// The node's attributes, sorted by name.
    pub fn attributes(
        self,
    ) -> impl DoubleEndedIterator<Item = (&'v str, &'v HirValue)> + ExactSizeIterator + 'v {
        self.data()
            .attributes
            .iter()
            .map(|(name, value)| (&**name, value))
    }

    /// One attribute.
    pub fn attr(self, name: &str) -> Option<&'v HirValue> {
        self.data().attr(name)
    }

    /// A string attribute.
    pub fn str_attr(self, name: &str) -> Option<&'v str> {
        match self.attr(name)? {
            HirValue::String(value) => Some(value),
            _ => None,
        }
    }

    /// An integer attribute.
    pub fn int_attr(self, name: &str) -> Option<i64> {
        match self.attr(name)? {
            HirValue::Integer(value) => Some(*value),
            _ => None,
        }
    }

    /// A boolean attribute.
    pub fn bool_attr(self, name: &str) -> Option<bool> {
        match self.attr(name)? {
            HirValue::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// The text of a `literal` node.
    pub fn literal(self) -> Option<&'v str> {
        self.data().literal.as_deref()
    }

    /// The text a node carries itself, such as a code block's code: its
    /// first child, if that is a literal.
    pub fn own_literal(self) -> Option<&'v str> {
        self.children().next().and_then(NodeRef::literal)
    }

    /// The node's children, in contains-index order.
    pub fn children(self) -> impl DoubleEndedIterator<Item = NodeRef<'v>> + ExactSizeIterator + 'v {
        let view = self.view;
        view.children
            .of(self.index)
            .iter()
            .map(move |edge| NodeRef {
                view,
                index: edge.node,
            })
    }

    /// The node's contains index under `parent`, if `parent` contains it.
    pub fn contains_index(self, parent: NodeRef<'v>) -> Option<u32> {
        self.view
            .parents
            .of(self.index)
            .iter()
            .find(|edge| edge.node == parent.index)
            .map(|edge| edge.index)
    }

    /// The node's first parent. Only a shared node has more than one.
    pub fn parent(self) -> Option<NodeRef<'v>> {
        self.view
            .parents
            .of(self.index)
            .first()
            .map(|edge| self.at(edge.node))
    }

    /// Every parent, sorted by the parent's `liminal.path` and then by id.
    pub fn parents(self) -> impl Iterator<Item = NodeRef<'v>> + 'v {
        let view = self.view;
        view.parents.of(self.index).iter().map(move |edge| NodeRef {
            view,
            index: edge.node,
        })
    }

    /// The document the node is in, following first parents.
    pub fn document(self) -> Option<NodeRef<'v>> {
        let mut cursor = self;
        loop {
            if cursor.is(reserved::DOCUMENT) {
                return Some(cursor);
            }
            cursor = cursor.parent()?;
        }
    }

    /// The node's outgoing relations of `kind` (never `contains`).
    pub fn out(self, kind: &str) -> impl Iterator<Item = RelationRef<'v>> + use<'v> {
        let view = self.view;
        let code = view.kind_code(kind);
        view.out
            .of(self.index)
            .iter()
            .filter(move |&&relation| Some(view.relation_kind[relation as usize]) == code)
            .map(move |&index| RelationRef { view, index })
    }

    /// Every outgoing relation of the node other than `contains`, in the
    /// same order as [`NodeRef::out`].
    pub fn outgoing(self) -> impl Iterator<Item = RelationRef<'v>> + 'v {
        let view = self.view;
        view.out
            .of(self.index)
            .iter()
            .map(move |&index| RelationRef { view, index })
    }

    /// The node's incoming relations of `kind` (never `contains`), ordered by
    /// the source's contains index under its first parent and then by
    /// relation id.
    pub fn incoming(self, kind: &str) -> impl Iterator<Item = RelationRef<'v>> + use<'v> {
        let view = self.view;
        let code = view.kind_code(kind);
        view.incoming
            .of(self.index)
            .iter()
            .filter(move |&&relation| Some(view.relation_kind[relation as usize]) == code)
            .map(move |&index| RelationRef { view, index })
    }

    /// Whether the node is shared: `liminal.shared` is `true`.
    pub fn is_shared(self) -> bool {
        self.bool_attr(reserved::SHARED) == Some(true)
    }

    /// Where the node came from.
    pub fn provenance(self) -> Option<SourceProvenance> {
        match self.view.provenance[self.index as usize] {
            NO_PROVENANCE => None,
            at => self.view.graph.provenance.at(at),
        }
    }

    /// The text of every literal below the node, in order.
    pub fn text(self) -> String {
        let mut out = String::new();
        let mut stack = vec![self];
        while let Some(node) = stack.pop() {
            if let Some(text) = node.literal() {
                out.push_str(text);
            }
            stack.extend(node.children().rev());
        }
        out
    }
}

/// One relation of a [`GraphView`] other than `contains`.
#[derive(Clone, Copy)]
pub struct RelationRef<'v> {
    view: &'v GraphView<'v>,
    index: u32,
}

impl std::fmt::Debug for RelationRef<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelationRef")
            .field("id", &self.id())
            .field("kind", &self.kind())
            .finish()
    }
}

impl<'v> RelationRef<'v> {
    /// The relation's id.
    pub fn id(self) -> RelationId {
        self.view.graph.relations[self.index as usize].id
    }

    /// The relation's kind name.
    pub fn kind(self) -> &'v str {
        &self.view.kind_names[self.view.relation_kind[self.index as usize] as usize]
    }

    /// The node the relation is from.
    pub fn source(self) -> NodeRef<'v> {
        NodeRef {
            view: self.view,
            index: self.view.relation_ends[self.index as usize].0,
        }
    }

    /// The node the relation points at.
    pub fn target(self) -> NodeRef<'v> {
        NodeRef {
            view: self.view,
            index: self.view.relation_ends[self.index as usize].1,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeMap;

    use liminal_graph::{NodeFlags, PayloadRef, Relation, RelationFlags, Target};
    use liminal_hir::{
        HirDocument, HirId, HirItem, HirItemKind, HirReference, HirValue, SourceBasis, SourceRange,
        reserved,
    };
    use liminal_id::{ContentHash, JurisdictionKey, PathId, RevisionId, SourceId, TransactionId};
    use liminal_revision::{BasisComponent, BasisPerspective, WorkspaceBasis};

    use super::{GraphView, ViewError};
    use crate::{DerivedGraph, ResolveOptions, kind_id, resolve_with};

    fn item(
        id: u32,
        kind: HirItemKind,
        attributes: &[(&str, HirValue)],
        children: &[u32],
    ) -> HirItem {
        HirItem {
            id: HirId(id),
            range: SourceRange {
                start: u64::from(id),
                end: u64::from(id) + 1,
            },
            kind,
            attributes: attributes
                .iter()
                .map(|(name, value)| ((*name).to_owned(), value.clone()))
                .collect(),
            children: children.iter().copied().map(HirId).collect(),
        }
    }

    fn node(name: &str) -> HirItemKind {
        HirItemKind::NodeConstruction {
            name: name.to_owned(),
        }
    }

    fn literal(value: &str) -> HirItemKind {
        HirItemKind::Literal {
            value: value.to_owned(),
        }
    }

    /// A small document: a paragraph with text and emphasis, a code block
    /// with its own text, two evaluations of one shared position, and a
    /// relation from the code block to the position.
    pub(crate) fn sample(path: &str) -> DerivedGraph {
        let shared = [
            ("id", HirValue::String("pos:k".into())),
            (reserved::SHARED, HirValue::Bool(true)),
        ];
        let relation = |source: u32, kind: &str, target: u32| HirItemKind::RelationConstruction {
            source: HirReference::Resolved(HirId(source)),
            kind: kind.to_owned(),
            target: HirReference::Resolved(HirId(target)),
        };
        let items = vec![
            item(0, node("paragraph"), &[], &[1, 2]),
            item(1, literal("a "), &[], &[]),
            item(2, node("emph"), &[], &[3]),
            item(3, literal("b"), &[], &[]),
            item(
                4,
                node("code-block"),
                &[("info", HirValue::String("x".into()))],
                &[5, 6],
            ),
            item(5, literal("code"), &[], &[]),
            item(6, relation(4, "starts-from", 7), &[], &[]),
            item(7, node("pos"), &shared, &[]),
            item(8, node("eval"), &[("n", HirValue::Integer(1))], &[9]),
            item(9, relation(8, "evaluates", 7), &[], &[]),
            item(10, node("eval"), &[("n", HirValue::Integer(2))], &[11]),
            item(11, relation(10, "evaluates", 7), &[], &[]),
        ];
        let source = SourceId::from_name(path);
        let hash = ContentHash::of(path.as_bytes());
        let basis = SourceBasis {
            source,
            content_hash: hash,
        };
        let hir = HirDocument {
            basis: basis.clone(),
            roots: [0, 4, 7, 8, 10].into_iter().map(HirId).collect(),
            items,
            source_map: liminal_hir::SourceMap {
                basis,
                annotations: Vec::new(),
            },
        };
        let holder = PathId(path.into());
        let workspace = WorkspaceBasis {
            transaction: TransactionId::from_uuid(uuid::Uuid::nil()),
            perspective: BasisPerspective::DurableOnly,
            components: BTreeMap::from([(
                JurisdictionKey::Path(holder.clone()),
                BasisComponent::FileContent { path: holder, hash },
            )]),
        };
        let options = ResolveOptions {
            document_attributes: BTreeMap::from([(
                reserved::PATH.to_owned(),
                HirValue::String(path.to_owned()),
            )]),
        };
        resolve_with(&hir, &workspace, &options).unwrap().graph
    }

    #[test]
    fn a_view_reads_kinds_children_and_text() {
        let graph = sample("a.md");
        let view = GraphView::new(&graph).unwrap();
        let document = view.document_at("a.md").unwrap();
        let kinds: Vec<&str> = document.children().map(super::NodeRef::kind).collect();
        assert_eq!(kinds, ["paragraph", "code-block", "pos", "eval", "eval"]);
        let paragraph = document.children().next().unwrap();
        assert_eq!(paragraph.text(), "a b");
        assert_eq!(paragraph.own_literal(), Some("a "));
        let emph = paragraph.children().nth(1).unwrap();
        assert_eq!(emph.parent(), Some(paragraph));
        assert_eq!(emph.document(), Some(document));
        assert_eq!(emph.contains_index(paragraph), Some(1));
        let code = document.children().nth(1).unwrap();
        assert_eq!(code.own_literal(), Some("code"));
        assert_eq!(code.str_attr("info"), Some("x"));
        assert_eq!(code.children().rev().count(), 1);
    }

    #[test]
    fn relations_are_found_both_ways_in_attach_order() {
        let graph = sample("a.md");
        let view = GraphView::new(&graph).unwrap();
        let document = view.documents().next().unwrap();
        let code = document.children().nth(1).unwrap();
        let position = code.out("starts-from").next().unwrap().target();
        assert!(position.is_shared());
        assert_eq!(position.kind(), "pos");
        let evaluations: Vec<i64> = position
            .incoming("evaluates")
            .map(|relation| relation.source().int_attr("n").unwrap())
            .collect();
        assert_eq!(evaluations, [1, 2]);
        assert_eq!(position.incoming("nothing").count(), 0);
        assert_eq!(code.outgoing().count(), 1);
        assert!(position.provenance().is_some());
    }

    #[test]
    fn documents_are_sorted_by_path() {
        let mut graph = sample("b.md");
        let other = sample("a.md");
        graph.nodes.extend(other.nodes);
        graph.relations.extend(other.relations);
        graph.provenance.extend(other.provenance);
        graph.nodes.sort_by_key(|n| n.id);
        graph.relations.sort_by_key(|r| r.id);
        let view = GraphView::new(&graph).unwrap();
        let paths: Vec<&str> = view
            .documents()
            .map(|d| d.str_attr(reserved::PATH).unwrap())
            .collect();
        assert_eq!(paths, ["a.md", "b.md"]);
    }

    fn contains(graph: &DerivedGraph, from: usize, to: usize, index: &str, id: u8) -> Relation {
        Relation {
            id: liminal_id::RelationId::from_uuid(uuid::Uuid::from_bytes([id; 16])),
            source: graph.nodes[from].id,
            target: Target::Node(graph.nodes[to].id),
            kind: kind_id(reserved::CONTAINS),
            payload: PayloadRef::Text(index.to_owned()),
            revision: RevisionId(0),
            flags: RelationFlags::default(),
            requires: None,
        }
    }

    #[test]
    fn bad_graphs_are_refused() {
        let base = sample("a.md");
        let mut cyclic = base.clone();
        let relation = contains(&cyclic, 1, 0, "0", 1);
        let second = contains(&cyclic, 0, 1, "0", 2);
        cyclic.relations = vec![relation, second];
        assert!(matches!(GraphView::new(&cyclic), Err(ViewError::Cycle(_))));

        let mut bad_index = base.clone();
        let relation = contains(&bad_index, 0, 1, "first", 3);
        bad_index.relations = vec![relation];
        assert!(matches!(
            GraphView::new(&bad_index),
            Err(ViewError::ContainsIndex(_))
        ));

        let mut dangling = base.clone();
        let mut relation = contains(&dangling, 0, 1, "0", 4);
        relation.target = Target::Node(liminal_id::NodeId::from_uuid(uuid::Uuid::nil()));
        dangling.relations = vec![relation];
        assert!(matches!(
            GraphView::new(&dangling),
            Err(ViewError::Dangling(_))
        ));

        let mut payload = base;
        payload.nodes[0].payload = PayloadRef::None;
        assert!(payload.nodes[0].flags.contains(NodeFlags::DERIVED));
        assert!(matches!(
            GraphView::new(&payload),
            Err(ViewError::Payload(..))
        ));
    }
}
