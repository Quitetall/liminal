//! Graphs of several documents: merging per-document graphs into one,
//! relations added across documents, and the debug JSON v2 that holds a
//! whole workspace.
//!
//! Each document of a workspace resolves on its own against one shared
//! [`WorkspaceBasis`]. A shared node (`liminal.shared`) gets the same id in
//! every document that reaches it, so [`merge`] makes it one node with a
//! `contains` parent in each of those documents.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use liminal_graph::{Node, NodeFlags, PayloadRef, Relation, RelationFlags, Target};
use liminal_hir::{HirItemKind, HirReference};
use liminal_id::{JurisdictionKey, NodeId, RelationId, RevisionId, SourceId};
use liminal_revision::{BasisComponent, WorkspaceBasis};
use liminal_source::SourceBasis;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::provenance::ProvenanceBuilder;
use crate::{
    DebugJsonError, DebugProvenanceV1, DerivedGraph, DerivedPayloadV1, ProvenanceSubject,
    SourceProvenance, kind_id,
};

/// The result of [`merge`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedGraph {
    /// The merged graph.
    pub graph: DerivedGraph,
    /// Nodes that two documents gave different payloads.
    pub conflicts: Vec<MergeConflict>,
}

/// A disagreement found while merging.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeConflict {
    /// Two documents made a node with this id with different payloads. The
    /// first document's payload was kept.
    SharedPayloadDiffers {
        /// The node.
        node: NodeId,
        /// The source whose payload was kept.
        kept_source: SourceId,
    },
}

/// Merge per-document graphs, given in sorted-path order, into one graph
/// at `basis`. Nodes are united by id: the first payload and provenance
/// win, and a later, different payload is reported as a conflict.
/// Relations are united by id. The result is sorted by id.
///
/// To merge graphs one at a time as they are made, without holding them
/// all at once, use a [`Merger`]; the result is the same.
pub fn merge(basis: WorkspaceBasis, graphs: Vec<DerivedGraph>) -> MergedGraph {
    let mut merger = Merger::default();
    for graph in graphs {
        merger.add(graph);
    }
    merger.finish(basis)
}

/// A [`merge`] made one graph at a time: [`Merger::add`] each graph in
/// sorted-path order, then [`Merger::finish`]. Each graph is folded in and
/// dropped as it is added, so only the merged graph is held.
///
/// Nodes, relations and provenance are kept in the order they were added,
/// with an index by id, and sorted once by [`Merger::finish`]: lists cost
/// less than maps built up one entry at a time.
#[derive(Debug, Default)]
pub struct Merger {
    nodes: Vec<Node>,
    /// Position in `nodes` of each node, and in `provenance` of its
    /// provenance, or `u32::MAX` if it has none.
    node_at: HashMap<NodeId, (u32, u32)>,
    relations: Vec<Relation>,
    relation_ids: HashSet<RelationId>,
    provenance: ProvenanceBuilder,
    conflicts: Vec<MergeConflict>,
}

/// `index` as a `u32`, or `u32::MAX` if it does not fit.
fn position(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}

impl Merger {
    /// Fold `graph` into the merge, after every graph added before it.
    pub fn add(&mut self, graph: DerivedGraph) {
        let DerivedGraph {
            nodes,
            relations,
            provenance,
            ..
        } = graph;
        self.nodes.reserve(nodes.len());
        self.relations.reserve(relations.len());
        for node in nodes {
            let subject = ProvenanceSubject::Node(node.id);
            if let Some(&(at, origin)) = self.node_at.get(&node.id) {
                if self.nodes[at as usize].payload != node.payload {
                    let kept_source = self
                        .provenance
                        .source_at(origin as usize)
                        .unwrap_or_else(|| SourceId::from_uuid(Uuid::nil()));
                    self.conflicts.push(MergeConflict::SharedPayloadDiffers {
                        node: node.id,
                        kept_source,
                    });
                }
                continue;
            }
            let origin = provenance.get(&subject).map_or(u32::MAX, |origin| {
                position(self.provenance.push(subject, origin))
            });
            self.node_at
                .insert(node.id, (position(self.nodes.len()), origin));
            self.nodes.push(node);
        }
        for relation in relations {
            if !self.relation_ids.insert(relation.id) {
                continue;
            }
            let subject = ProvenanceSubject::Relation(relation.id);
            if let Some(origin) = provenance.get(&subject) {
                self.provenance.push(subject, origin);
            }
            self.relations.push(relation);
        }
    }

    /// The merged graph at `basis`, and the conflicts found.
    #[must_use]
    pub fn finish(self, basis: WorkspaceBasis) -> MergedGraph {
        let Self {
            mut nodes,
            node_at,
            mut relations,
            relation_ids,
            provenance,
            conflicts,
        } = self;
        drop(node_at);
        drop(relation_ids);
        nodes.sort_unstable_by_key(|node| node.id);
        relations.sort_unstable_by_key(|relation| relation.id);
        nodes.shrink_to_fit();
        relations.shrink_to_fit();
        MergedGraph {
            graph: DerivedGraph {
                basis,
                nodes,
                relations,
                provenance: provenance.finish(),
            },
            conflicts,
        }
    }
}

/// The id of a relation added across documents: UUIDv5 over its kind and
/// its two endpoints, so the same link always gets the same id.
#[must_use]
pub fn workspace_relation_id(kind: &str, source: NodeId, target: NodeId) -> RelationId {
    let mut bytes = Vec::from(&b"liminal:ws-relation:v1\0"[..]);
    bytes.extend_from_slice(kind.as_bytes());
    bytes.push(0);
    bytes.extend_from_slice(source.as_uuid().as_bytes());
    bytes.extend_from_slice(target.as_uuid().as_bytes());
    RelationId::from_uuid(liminal_id::uuid_v5(&Uuid::NAMESPACE_URL, &bytes))
}

/// Add a relation of `kind` from `source` to `target`, keeping the
/// relations sorted by id. A relation that is already there is left as it
/// is. Its payload names its kind, as a relation construction between the
/// two node ids, so a [`crate::view::GraphView`] can read it.
///
/// Each call moves the relations after the new one; to add many, use
/// [`add_relations`]. [`relations_moved`] counts those moves.
pub fn add_relation(
    graph: &mut DerivedGraph,
    kind: &str,
    source: NodeId,
    target: NodeId,
    provenance: SourceProvenance,
) {
    let id = workspace_relation_id(kind, source, target);
    let Err(at) = graph
        .relations
        .binary_search_by_key(&id, |relation| relation.id)
    else {
        return;
    };
    MOVED.with(|moved| moved.set(moved.get() + (graph.relations.len() - at) as u64));
    graph
        .relations
        .insert(at, workspace_relation(kind, id, source, target));
    graph
        .provenance
        .insert(ProvenanceSubject::Relation(id), provenance);
}

thread_local! {
    static MOVED: Cell<u64> = const { Cell::new(0) };
}

/// How many relations [`add_relation`] has moved on this thread to make
/// room for the ones it added. Tests read it to check that adding many
/// relations does not cost a move of the rest for each one.
#[must_use]
pub fn relations_moved() -> u64 {
    MOVED.with(Cell::get)
}

/// As [`add_relation`] for each `(source, target, provenance)` in turn, in
/// one pass: the relations are sorted once, so adding n of them to m costs
/// O((n + m) log(n + m)) rather than O(n m). The result is the same.
pub fn add_relations(
    graph: &mut DerivedGraph,
    kind: &str,
    links: impl IntoIterator<Item = (NodeId, NodeId, SourceProvenance)>,
) {
    let before = graph.relations.len();
    let mut added = HashSet::new();
    let mut provenances = Vec::new();
    for (source, target, provenance) in links {
        let id = workspace_relation_id(kind, source, target);
        let there = graph.relations[..before]
            .binary_search_by_key(&id, |relation| relation.id)
            .is_ok();
        if there || !added.insert(id) {
            continue;
        }
        graph
            .relations
            .push(workspace_relation(kind, id, source, target));
        provenances.push((ProvenanceSubject::Relation(id), provenance));
    }
    if !provenances.is_empty() {
        graph.provenance.extend(provenances);
    }
    if graph.relations.len() > before {
        graph.relations.sort_unstable_by_key(|relation| relation.id);
    }
}

/// The relation [`add_relation`] adds.
fn workspace_relation(kind: &str, id: RelationId, source: NodeId, target: NodeId) -> Relation {
    let payload = DerivedPayloadV1 {
        schema_version: 1,
        kind: HirItemKind::RelationConstruction {
            source: HirReference::Unresolved(source.to_string()),
            kind: kind.to_owned(),
            target: HirReference::Unresolved(target.to_string()),
        },
        attributes: BTreeMap::new(),
    };
    let payload = serde_json::to_string(&payload).map_or(PayloadRef::None, PayloadRef::Text);
    Relation {
        id,
        source,
        target: Target::Node(target),
        kind: kind_id(kind),
        payload,
        revision: RevisionId(0),
        flags: RelationFlags::default(),
        requires: None,
    }
}

/// One source of a workspace graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DebugSourceV2 {
    /// The Holder of the source, such as its path.
    pub holder: JurisdictionKey,
    /// The source's identity and content hash.
    pub source: SourceBasis,
}

/// Stable debug graph JSON v2: a graph over several sources.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DebugGraphV2 {
    /// Schema version; only `2` is accepted.
    pub schema_version: u32,
    /// Exact workspace basis.
    pub basis: WorkspaceBasis,
    /// Every source, sorted by Holder.
    pub sources: Vec<DebugSourceV2>,
    /// Nodes sorted by id.
    pub nodes: Vec<Node>,
    /// Relations sorted by id.
    pub relations: Vec<Relation>,
    /// Provenance sorted by subject.
    pub provenance: Vec<DebugProvenanceV1>,
}

/// Convert a workspace graph to debug JSON v2.
pub fn to_debug_v2(graph: &DerivedGraph, mut sources: Vec<DebugSourceV2>) -> DebugGraphV2 {
    sources.sort_by(|a, b| a.holder.cmp(&b.holder));
    let mut nodes = graph.nodes.clone();
    nodes.sort_by_key(|node| node.id);
    let mut relations = graph.relations.clone();
    relations.sort_by_key(|relation| relation.id);
    let provenance = graph
        .provenance
        .iter()
        .map(|(subject, value)| DebugProvenanceV1 {
            subject,
            source: value.source,
            content_hash: value.content_hash,
            range: value.range,
            identity_grade: value.identity_grade,
        })
        .collect();
    DebugGraphV2 {
        schema_version: 2,
        basis: graph.basis.clone(),
        sources,
        nodes,
        relations,
        provenance,
    }
}

fn invalid(message: impl Into<String>) -> DebugJsonError {
    DebugJsonError::Invalid(message.into())
}

/// Check a v2 graph: version 2; every source is in the basis with its
/// hash; nodes are derived and unique; relations are unique and do not
/// dangle; there is exactly one provenance record per subject, and each
/// names one of the sources with its hash.
pub fn validate_debug_graph_v2(value: &DebugGraphV2) -> Result<(), DebugJsonError> {
    if value.schema_version != 2 {
        return Err(DebugJsonError::Version(value.schema_version));
    }
    let mut sources = BTreeMap::new();
    for entry in &value.sources {
        let hash = match value.basis.components.get(&entry.holder) {
            Some(BasisComponent::FileContent { hash, .. }) => Some(*hash),
            Some(BasisComponent::BufferGeneration { content_hash, .. }) => *content_hash,
            _ => None,
        };
        if hash != Some(entry.source.content_hash) {
            return Err(invalid(format!(
                "source {} is not in the basis with its hash",
                entry.holder
            )));
        }
        if sources
            .insert(entry.source.source, entry.source.content_hash)
            .is_some()
        {
            return Err(invalid(format!("duplicate source {}", entry.source.source)));
        }
    }
    let mut node_ids = BTreeSet::new();
    for node in &value.nodes {
        if !node.flags.contains(NodeFlags::DERIVED) {
            return Err(invalid(format!("node {} is not derived", node.id)));
        }
        if !node_ids.insert(node.id) {
            return Err(invalid(format!("duplicate node {}", node.id)));
        }
    }
    let mut relation_ids = BTreeSet::new();
    for relation in &value.relations {
        if !relation_ids.insert(relation.id) {
            return Err(invalid(format!("duplicate relation {}", relation.id)));
        }
        if !node_ids.contains(&relation.source) || !node_ids.contains(&relation.target.node()) {
            return Err(invalid(format!(
                "relation {} has a dangling endpoint",
                relation.id
            )));
        }
    }
    let mut subjects = BTreeSet::new();
    for entry in &value.provenance {
        if !subjects.insert(entry.subject) {
            return Err(invalid("duplicate provenance subject"));
        }
        let known = match entry.subject {
            ProvenanceSubject::Node(id) => node_ids.contains(&id),
            ProvenanceSubject::Relation(id) => relation_ids.contains(&id),
        };
        if !known {
            return Err(invalid("provenance names an unknown subject"));
        }
        if sources.get(&entry.source) != Some(&entry.content_hash) {
            return Err(invalid(format!(
                "provenance source {} is not one of the sources",
                entry.source
            )));
        }
    }
    if subjects.len() != node_ids.len() + relation_ids.len() {
        return Err(invalid("a subject has no provenance"));
    }
    Ok(())
}

/// Serialize debug JSON v2 with fixed pretty-printing and one trailing LF,
/// after checking it with [`validate_debug_graph_v2`].
pub fn serialize_debug_v2(value: &DebugGraphV2) -> Result<Vec<u8>, String> {
    serialize_v2_with(value, serde_json::to_vec_pretty::<DebugGraphV2>)
}

/// Serialize debug JSON v2 as [`serialize_debug_v2`] does, in the same
/// order, but compactly: no whitespace between tokens, so the whole graph is
/// one line, then one trailing LF.
pub fn serialize_debug_v2_compact(value: &DebugGraphV2) -> Result<Vec<u8>, String> {
    serialize_v2_with(value, serde_json::to_vec::<DebugGraphV2>)
}

/// Check `value`, put it in canonical order and write it with `write`.
fn serialize_v2_with(
    value: &DebugGraphV2,
    write: fn(&DebugGraphV2) -> serde_json::Result<Vec<u8>>,
) -> Result<Vec<u8>, String> {
    validate_debug_graph_v2(value).map_err(|error| error.to_string())?;
    let sorted = value.sources.is_sorted_by(|a, b| a.holder <= b.holder)
        && value.nodes.is_sorted_by_key(|node| node.id)
        && value.relations.is_sorted_by_key(|relation| relation.id)
        && value.provenance.is_sorted_by_key(|entry| entry.subject);
    let mut bytes = if sorted {
        write(value)
    } else {
        let mut canonical = value.clone();
        canonical.sources.sort_by(|a, b| a.holder.cmp(&b.holder));
        canonical.nodes.sort_by_key(|node| node.id);
        canonical.relations.sort_by_key(|relation| relation.id);
        canonical.provenance.sort_by_key(|entry| entry.subject);
        write(&canonical)
    }
    .map_err(|error| error.to_string())?;
    bytes.push(b'\n');
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use liminal_hir::reserved;
    use liminal_id::{ContentHash, IdentityGrade, PathId};
    use liminal_source::SourceRange;

    use super::*;
    use crate::view::GraphView;
    use crate::view::tests::sample;

    fn basis(paths: &[&str]) -> WorkspaceBasis {
        WorkspaceBasis {
            transaction: liminal_id::TransactionId::from_uuid(Uuid::nil()),
            perspective: liminal_revision::BasisPerspective::DurableOnly,
            components: paths
                .iter()
                .map(|path| {
                    let holder = PathId((*path).into());
                    (
                        JurisdictionKey::Path(holder.clone()),
                        BasisComponent::FileContent {
                            path: holder,
                            hash: ContentHash::of(path.as_bytes()),
                        },
                    )
                })
                .collect(),
        }
    }

    fn sources(paths: &[&str]) -> Vec<DebugSourceV2> {
        paths
            .iter()
            .map(|path| DebugSourceV2 {
                holder: JurisdictionKey::Path(PathId((*path).into())),
                source: SourceBasis {
                    source: SourceId::from_name(path),
                    content_hash: ContentHash::of(path.as_bytes()),
                },
            })
            .collect()
    }

    #[test]
    fn a_shared_node_has_a_parent_in_each_document() {
        let merged = merge(
            basis(&["a.md", "b.md"]),
            vec![sample("a.md"), sample("b.md")],
        );
        assert_eq!(merged.conflicts, []);
        let view = GraphView::new(&merged.graph).unwrap();
        assert_eq!(view.documents().len(), 2);
        let position = view.node(crate::shared_node_id("pos:k")).unwrap();
        let parents: Vec<&str> = position
            .parents()
            .map(|parent| parent.str_attr(reserved::PATH).unwrap())
            .collect();
        assert_eq!(parents, ["a.md", "b.md"]);
        assert_eq!(position.incoming("evaluates").count(), 4);
    }

    #[test]
    fn a_differing_payload_is_a_conflict_and_the_first_wins() {
        let a = sample("a.md");
        let mut b = sample("b.md");
        let id = crate::shared_node_id("pos:k");
        let node = b.nodes.iter_mut().find(|n| n.id == id).unwrap();
        node.payload = PayloadRef::Text(
            r#"{"schema_version":1,"kind":{"node-construction":{"name":"pos"}},"attributes":{}}"#
                .to_owned(),
        );
        let kept = a.nodes.iter().find(|n| n.id == id).unwrap().payload.clone();
        let merged = merge(basis(&["a.md", "b.md"]), vec![a, b]);
        assert_eq!(
            merged.conflicts,
            [MergeConflict::SharedPayloadDiffers {
                node: id,
                kept_source: SourceId::from_name("a.md"),
            }]
        );
        let node = merged.graph.nodes.iter().find(|n| n.id == id).unwrap();
        assert_eq!(node.payload, kept);
    }

    #[test]
    fn added_links_are_read_by_the_view_and_written_in_v2() {
        let paths = ["a.md", "b.md"];
        let mut graph = merge(basis(&paths), vec![sample("a.md"), sample("b.md")]).graph;
        let from = crate::document_node_id(SourceId::from_name("a.md"));
        let to = crate::document_node_id(SourceId::from_name("b.md"));
        let provenance = SourceProvenance {
            source: SourceId::from_name("a.md"),
            content_hash: ContentHash::of(b"a.md"),
            range: SourceRange { start: 0, end: 1 },
            identity_grade: IdentityGrade::Anchored,
        };
        add_relation(&mut graph, reserved::LINKS_TO, from, to, provenance);
        add_relation(&mut graph, "custom", from, to, provenance);
        add_relation(&mut graph, reserved::LINKS_TO, from, to, provenance);
        assert!(graph.relations.windows(2).all(|w| w[0].id < w[1].id));
        let view = GraphView::new(&graph).unwrap();
        let a = view.node(from).unwrap();
        assert_eq!(a.out(reserved::LINKS_TO).count(), 1);
        assert_eq!(a.out("custom").next().unwrap().target().id(), to);

        let debug = to_debug_v2(&graph, sources(&paths));
        assert_eq!(validate_debug_graph_v2(&debug), Ok(()));
        let bytes = serialize_debug_v2(&debug).unwrap();
        assert_eq!(bytes, serialize_debug_v2(&debug).unwrap());
        let back: DebugGraphV2 = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(back, debug);

        let mut missing = debug.clone();
        missing.sources.pop();
        assert!(validate_debug_graph_v2(&missing).is_err());
        let mut dangling = debug;
        dangling.nodes.pop();
        assert!(validate_debug_graph_v2(&dangling).is_err());
    }

    /// The compact form holds what the pretty form holds, on one line, in
    /// the same canonical order however the graph was ordered.
    #[test]
    fn the_compact_form_is_the_pretty_form_on_one_line() {
        let paths = ["a.md", "b.md"];
        let graph = merge(basis(&paths), vec![sample("a.md"), sample("b.md")]).graph;
        let debug = to_debug_v2(&graph, sources(&paths));
        let compact = serialize_debug_v2_compact(&debug).unwrap();
        let pretty = serialize_debug_v2(&debug).unwrap();
        let (last, line) = compact.split_last().unwrap();
        assert_eq!(*last, b'\n');
        assert!(!line.contains(&b'\n'));
        assert!(compact.len() < pretty.len());
        let back: DebugGraphV2 = serde_json::from_slice(&compact).unwrap();
        assert_eq!(back, debug);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&compact).unwrap(),
            serde_json::from_slice::<serde_json::Value>(&pretty).unwrap()
        );

        let mut reordered = debug.clone();
        reordered.nodes.reverse();
        reordered.sources.reverse();
        assert_eq!(serialize_debug_v2_compact(&reordered).unwrap(), compact);

        let mut missing = debug;
        missing.sources.pop();
        assert!(serialize_debug_v2_compact(&missing).is_err());
    }

    #[test]
    fn adding_relations_at_once_is_adding_them_one_by_one() {
        let paths = ["a.md", "b.md"];
        let graph = merge(basis(&paths), vec![sample("a.md"), sample("b.md")]).graph;
        let a = crate::document_node_id(SourceId::from_name("a.md"));
        let b = crate::document_node_id(SourceId::from_name("b.md"));
        let at = |start: u64| SourceProvenance {
            source: SourceId::from_name("a.md"),
            content_hash: ContentHash::of(b"a.md"),
            range: SourceRange {
                start,
                end: start + 1,
            },
            identity_grade: IdentityGrade::Anchored,
        };
        let links = [(a, b, at(0)), (b, a, at(1)), (a, b, at(2)), (a, a, at(3))];
        let mut one_by_one = graph.clone();
        for (from, to, provenance) in links {
            add_relation(&mut one_by_one, reserved::LINKS_TO, from, to, provenance);
        }
        add_relation(&mut one_by_one, reserved::LINKS_TO, b, b, at(4));
        assert!(relations_moved() > 0);
        let moved = relations_moved();
        let mut at_once = graph;
        add_relations(&mut at_once, reserved::LINKS_TO, links);
        add_relations(
            &mut at_once,
            reserved::LINKS_TO,
            [(b, b, at(4)), (a, b, at(5))],
        );
        assert_eq!(at_once, one_by_one);
        assert_eq!(relations_moved(), moved);
    }
}
