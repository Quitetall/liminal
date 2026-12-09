//! Graphs of several documents: merging per-document graphs into one,
//! relations added across documents, and the debug JSON v2 that holds a
//! whole workspace.
//!
//! Each document of a workspace resolves on its own against one shared
//! [`WorkspaceBasis`]. A shared node (`liminal.shared`) gets the same id in
//! every document that reaches it, so [`merge`] makes it one node with a
//! `contains` parent in each of those documents.

use std::collections::{BTreeMap, BTreeSet};

use liminal_graph::{Node, NodeFlags, PayloadRef, Relation, RelationFlags, Target};
use liminal_hir::{HirItemKind, HirReference};
use liminal_id::{JurisdictionKey, NodeId, RelationId, RevisionId, SourceId};
use liminal_revision::{BasisComponent, WorkspaceBasis};
use liminal_source::SourceBasis;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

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
pub fn merge(basis: WorkspaceBasis, graphs: Vec<DerivedGraph>) -> MergedGraph {
    let mut nodes = BTreeMap::<NodeId, Node>::new();
    let mut relations = BTreeMap::<RelationId, Relation>::new();
    let mut provenance = BTreeMap::<ProvenanceSubject, SourceProvenance>::new();
    let mut conflicts = Vec::new();
    for graph in graphs {
        for node in graph.nodes {
            let subject = ProvenanceSubject::Node(node.id);
            if let Some(kept) = nodes.get(&node.id) {
                if kept.payload != node.payload {
                    let kept_source = provenance
                        .get(&subject)
                        .map_or_else(|| SourceId::from_uuid(Uuid::nil()), |p| p.source);
                    conflicts.push(MergeConflict::SharedPayloadDiffers {
                        node: node.id,
                        kept_source,
                    });
                }
                continue;
            }
            if let Some(origin) = graph.provenance.get(&subject) {
                provenance.insert(subject, origin.clone());
            }
            nodes.insert(node.id, node);
        }
        for relation in graph.relations {
            if relations.contains_key(&relation.id) {
                continue;
            }
            let subject = ProvenanceSubject::Relation(relation.id);
            if let Some(origin) = graph.provenance.get(&subject) {
                provenance.insert(subject, origin.clone());
            }
            relations.insert(relation.id, relation);
        }
    }
    MergedGraph {
        graph: DerivedGraph {
            basis,
            nodes: nodes.into_values().collect(),
            relations: relations.into_values().collect(),
            provenance,
        },
        conflicts,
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
    RelationId::from_uuid(Uuid::new_v5(&Uuid::NAMESPACE_URL, &bytes))
}

/// Add a relation of `kind` from `source` to `target`, keeping the
/// relations sorted by id. A relation that is already there is left as it
/// is. Its payload names its kind, as a relation construction between the
/// two node ids, so a [`crate::view::GraphView`] can read it.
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
    graph.relations.insert(
        at,
        Relation {
            id,
            source,
            target: Target::Node(target),
            kind: kind_id(kind),
            payload,
            revision: RevisionId(0),
            flags: RelationFlags::default(),
            requires: None,
        },
    );
    graph
        .provenance
        .insert(ProvenanceSubject::Relation(id), provenance);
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
            subject: *subject,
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
    validate_debug_graph_v2(value).map_err(|error| error.to_string())?;
    let mut canonical = value.clone();
    canonical.sources.sort_by(|a, b| a.holder.cmp(&b.holder));
    canonical.nodes.sort_by_key(|node| node.id);
    canonical.relations.sort_by_key(|relation| relation.id);
    canonical.provenance.sort_by_key(|entry| entry.subject);
    let mut bytes = serde_json::to_vec_pretty(&canonical).map_err(|error| error.to_string())?;
    bytes.push(b'\n');
    Ok(bytes)
}
