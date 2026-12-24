//! L2 derived graph and strict debug interchange (M19.3–M19.4).
//!
//! This crate contains no store or I/O.  Resolution is a pure function of an
//! L1 document and one caller-supplied [`WorkspaceBasis`]; the resulting graph
//! is explicitly marked [`NodeFlags::DERIVED`] and retains source provenance.

mod provenance;
pub mod view;
pub mod workspace;

use provenance::ProvenanceBuilder;
pub use provenance::ProvenanceMap;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use liminal_graph::{Node, NodeFlags, PayloadRef, Relation, RelationFlags, Target};
use liminal_hir::{HirDocument, HirId, HirItem, HirItemKind, HirReference, HirValue, reserved};
use liminal_id::{
    ContentHash, IdentityGrade, JurisdictionKey, KindId, NodeId, RelationId, RevisionId, SourceId,
};
use liminal_revision::{BasisComponent, WorkspaceBasis};
use liminal_source::{SourceBasis, SourceRange};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Source location and identity of a derived graph subject (v4 §§10–11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceProvenance {
    /// Durable source identity.
    pub source: SourceId,
    /// Exact source content hash.
    pub content_hash: ContentHash,
    /// Authorial byte range.
    pub range: SourceRange,
    /// Continuity grade assigned by the derived-ID recipe.
    pub identity_grade: IdentityGrade,
}

/// Subject addressed by a provenance record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProvenanceSubject {
    /// Node subject.
    Node(NodeId),
    /// Relation subject.
    Relation(RelationId),
}

/// Basis-bound graph materialized from HIR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedGraph {
    /// Workspace basis used to derive graph.
    pub basis: WorkspaceBasis,
    /// Derived nodes sorted by ID.
    pub nodes: Vec<Node>,
    /// Derived relations sorted by ID.
    pub relations: Vec<Relation>,
    /// Provenance for every graph subject.
    pub provenance: ProvenanceMap,
}

/// Non-fatal resolution diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResolveDiagnosticCode {
    /// A symbolic reference had no matching explicit ID.
    UnresolvedReference,
    /// More than one item claimed one explicit ID.
    DuplicateExplicitId,
}

/// One non-fatal resolution diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolveDiagnostic {
    /// Diagnostic class.
    pub code: ResolveDiagnosticCode,
    /// HIR item responsible, when known.
    pub subject: Option<HirId>,
    /// The source range of that item, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<SourceRange>,
    /// Human-readable detail.
    pub message: String,
}

/// Result of resolving HIR at one basis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedGraph {
    /// Materialized derived graph.
    pub graph: DerivedGraph,
    /// Non-fatal diagnostics.
    pub diagnostics: Vec<ResolveDiagnostic>,
}

/// Canonical payload envelope used by debug graph and derived nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DerivedPayloadV1 {
    /// Payload schema version.
    pub schema_version: u32,
    /// Source HIR kind.
    pub kind: HirItemKind,
    /// Effective attributes.
    pub attributes: BTreeMap<String, HirValue>,
}

/// JSON provenance record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DebugProvenanceV1 {
    /// Graph subject.
    pub subject: ProvenanceSubject,
    /// Source identity.
    pub source: SourceId,
    /// Source content hash.
    pub content_hash: ContentHash,
    /// Source byte range.
    pub range: SourceRange,
    /// Identity continuity grade.
    pub identity_grade: IdentityGrade,
}

/// Stable debug graph JSON v1 object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DebugGraphV1 {
    /// Schema version; only `1` is accepted.
    pub schema_version: u32,
    /// Exact workspace basis.
    pub basis: WorkspaceBasis,
    /// Selected Holder key.
    pub holder: JurisdictionKey,
    /// Exact source basis.
    pub source: SourceBasis,
    /// Derived nodes sorted by ID.
    pub nodes: Vec<Node>,
    /// Derived relations sorted by ID.
    pub relations: Vec<Relation>,
    /// Provenance sorted by subject ID.
    pub provenance: Vec<DebugProvenanceV1>,
}

/// Fatal graph-resolution failure.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ResolveError {
    /// A relation endpoint is not present in derived nodes.
    #[error("dangling relation endpoint")]
    DanglingRelation,
    /// Basis does not select compatible Holder component.
    #[error("Basis does not select compatible file/buffer Holder {0}")]
    BasisMismatch(JurisdictionKey),
    /// Distinct declared kinds collided in deterministic KindId space.
    #[error("phase-1 kind collision at {id:?}: {first} vs {second}")]
    KindCollision {
        /// Colliding derived kind ID.
        id: KindId,
        /// First declared name.
        first: String,
        /// Second declared name.
        second: String,
    },
    /// Payload JSON could not be encoded.
    #[error("canonical payload serialization failed: {0}")]
    Payload(String),
    /// An item is its own ancestor.
    #[error("HIR item {0:?} contains itself")]
    Cycle(HirId),
    /// Walking the items from the roots reached too many of them: the HIR
    /// shares items so much that it would blow up.
    #[error("HIR walk exceeded its budget after {visits} visits")]
    TooLarge {
        /// Items visited when the walk stopped.
        visits: usize,
    },
}

/// Fatal debug JSON error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DebugJsonError {
    /// Input was not valid JSON.
    #[error("malformed JSON: {0}")]
    Syntax(String),
    /// JSON shape differs from canonical shape.
    #[error("JSON shape mismatch at {path}")]
    Shape {
        /// JSON path where structure diverged.
        path: String,
    },
    /// JSON is semantically valid but not canonical v1 encoding.
    #[error("non-canonical debug JSON")]
    NonCanonical,
    /// Unsupported schema version.
    #[error("unsupported schema version {0}")]
    Version(u32),
    /// Semantic graph invariant failed.
    #[error("invalid debug graph: {0}")]
    Invalid(String),
}

/// Derive basis for exact source bytes held by one external-file Holder.
pub fn basis_for_source(
    base: &WorkspaceBasis,
    holder: &JurisdictionKey,
    hash: ContentHash,
) -> Result<WorkspaceBasis, ResolveError> {
    let Some(component) = base.components.get(holder) else {
        return Err(ResolveError::BasisMismatch(holder.clone()));
    };
    let mut next = base.clone();
    let replacement = match component {
        BasisComponent::FileContent { path, .. } => BasisComponent::FileContent {
            path: path.clone(),
            hash,
        },
        BasisComponent::BufferGeneration {
            client,
            buffer,
            epoch,
            generation,
            base_file_hash,
            ..
        } => BasisComponent::BufferGeneration {
            client: *client,
            buffer: *buffer,
            epoch: *epoch,
            generation: *generation,
            content_hash: Some(hash),
            base_file_hash: *base_file_hash,
        },
        _ => return Err(ResolveError::BasisMismatch(holder.clone())),
    };
    next.components.insert(holder.clone(), replacement);
    Ok(next)
}

/// Convert a resolved graph to stable debug JSON v1.
pub fn to_debug_v1(
    graph: &DerivedGraph,
    holder: JurisdictionKey,
    source: SourceBasis,
) -> DebugGraphV1 {
    let mut debug = into_debug_v1(
        DerivedGraph {
            basis: graph.basis.clone(),
            nodes: graph.nodes.clone(),
            relations: graph.relations.clone(),
            provenance: ProvenanceMap::new(),
        },
        holder,
        source,
    );
    // In subject order, as the map holds them.
    debug.provenance = graph
        .provenance
        .iter()
        .map(|(subject, value)| debug_provenance(subject, &value))
        .collect();
    debug
}

/// As [`to_debug_v1`], taking the graph: nothing is copied, and the
/// graph's provenance is freed as it is converted.
#[must_use]
pub fn into_debug_v1(
    graph: DerivedGraph,
    holder: JurisdictionKey,
    source: SourceBasis,
) -> DebugGraphV1 {
    let DerivedGraph {
        basis,
        mut nodes,
        mut relations,
        provenance,
    } = graph;
    nodes.sort_by_key(|node| node.id);
    relations.sort_by_key(|relation| relation.id);
    // In subject order, as the map holds them.
    let provenance = provenance
        .iter()
        .map(|(subject, value)| debug_provenance(subject, &value))
        .collect();
    DebugGraphV1 {
        schema_version: 1,
        basis,
        holder,
        source,
        nodes,
        relations,
        provenance,
    }
}

fn debug_provenance(subject: ProvenanceSubject, value: &SourceProvenance) -> DebugProvenanceV1 {
    DebugProvenanceV1 {
        subject,
        source: value.source,
        content_hash: value.content_hash,
        range: value.range,
        identity_grade: value.identity_grade,
    }
}

/// Serialize debug JSON with fixed pretty-printing and one trailing LF.
pub fn serialize_debug_v1(value: &DebugGraphV1) -> Result<Vec<u8>, DebugJsonError> {
    check_debug_v1(value)?;
    let mut bytes = Vec::new();
    write_debug_v1(value, &mut bytes).map_err(|err| DebugJsonError::Syntax(err.to_string()))?;
    Ok(bytes)
}

/// Check that `value` is a debug graph [`serialize_debug_v1`] writes: the
/// checks it makes before writing.
pub fn check_debug_v1(value: &DebugGraphV1) -> Result<(), DebugJsonError> {
    validate_debug_graph(value)?;
    if value.schema_version != 1 {
        return Err(DebugJsonError::Version(value.schema_version));
    }
    Ok(())
}

/// Write the bytes [`serialize_debug_v1`] returns to `out` as they are
/// made, without holding them. `value` is not checked; see
/// [`check_debug_v1`].
///
/// # Errors
///
/// Fails if `out` does.
pub fn write_debug_v1(value: &DebugGraphV1, mut out: impl std::io::Write) -> std::io::Result<()> {
    let sorted = value.nodes.is_sorted_by_key(|node| node.id)
        && value.relations.is_sorted_by_key(|relation| relation.id)
        && value.provenance.is_sorted_by_key(|entry| entry.subject);
    if sorted {
        serde_json::to_writer_pretty(&mut out, value)?;
    } else {
        let mut canonical = value.clone();
        canonical.nodes.sort_by_key(|node| node.id);
        canonical.relations.sort_by_key(|relation| relation.id);
        canonical.provenance.sort_by_key(|entry| entry.subject);
        serde_json::to_writer_pretty(&mut out, &canonical)?;
    }
    out.write_all(b"\n")
}

/// Deserialize strict debug JSON v1, rejecting unknown/missing fields and shape drift.
pub fn deserialize_debug_v1(bytes: &[u8]) -> Result<DebugGraphV1, DebugJsonError> {
    if std::str::from_utf8(bytes).is_err() {
        return Err(DebugJsonError::Syntax("input is not UTF-8".to_owned()));
    }
    if !bytes.ends_with(b"\n") || bytes[..bytes.len().saturating_sub(1)].ends_with(b"\n") {
        return Err(DebugJsonError::Syntax(
            "debug JSON must have one trailing LF".to_owned(),
        ));
    }
    let value: DebugGraphV1 =
        serde_json::from_slice(bytes).map_err(|err| DebugJsonError::Syntax(err.to_string()))?;
    if value.schema_version != 1 {
        return Err(DebugJsonError::Version(value.schema_version));
    }
    validate_debug_graph(&value)?;
    let canonical = serialize_debug_v1(&value)?;
    let input: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|err| DebugJsonError::Syntax(err.to_string()))?;
    let expected: serde_json::Value = serde_json::from_slice(&canonical)
        .map_err(|err| DebugJsonError::Syntax(err.to_string()))?;
    compare_shape(&input, &expected, "$")?;
    if canonical != bytes {
        return Err(DebugJsonError::NonCanonical);
    }
    Ok(value)
}

/// `nodes` sorted by id, copied only if they are not.
fn sorted_nodes(nodes: &[Node]) -> std::borrow::Cow<'_, [Node]> {
    if nodes.is_sorted_by_key(|node| node.id) {
        return std::borrow::Cow::Borrowed(nodes);
    }
    let mut out = nodes.to_vec();
    out.sort_by_key(|node| node.id);
    std::borrow::Cow::Owned(out)
}

/// `relations` sorted by id, copied only if they are not.
fn sorted_relations(relations: &[Relation]) -> std::borrow::Cow<'_, [Relation]> {
    if relations.is_sorted_by_key(|relation| relation.id) {
        return std::borrow::Cow::Borrowed(relations);
    }
    let mut out = relations.to_vec();
    out.sort_by_key(|relation| relation.id);
    std::borrow::Cow::Owned(out)
}

fn validate_debug_graph(value: &DebugGraphV1) -> Result<(), DebugJsonError> {
    // In id order, so the first problem found is the same however the
    // lists are ordered; sorted lists are not copied.
    let nodes = sorted_nodes(&value.nodes);
    let mut node_ids = BTreeSet::new();
    for node in nodes.iter() {
        if !node.flags.contains(NodeFlags::DERIVED) {
            return Err(DebugJsonError::Invalid(format!(
                "node {} is not derived",
                node.id
            )));
        }
        if !node_ids.insert(node.id) {
            return Err(DebugJsonError::Invalid(format!(
                "duplicate node {}",
                node.id
            )));
        }
    }
    let relations = sorted_relations(&value.relations);
    let mut relation_ids = BTreeSet::new();
    for relation in relations.iter() {
        if !relation_ids.insert(relation.id) {
            return Err(DebugJsonError::Invalid(format!(
                "duplicate relation {}",
                relation.id
            )));
        }
        if !node_ids.contains(&relation.source) || !node_ids.contains(&relation.target.node()) {
            return Err(DebugJsonError::Invalid(
                "dangling relation endpoint".to_owned(),
            ));
        }
    }
    let provenance_subjects: BTreeSet<_> =
        value.provenance.iter().map(|item| item.subject).collect();
    if provenance_subjects.len() != value.provenance.len() {
        return Err(DebugJsonError::Invalid(
            "duplicate provenance subject".to_owned(),
        ));
    }
    if provenance_subjects.len() != nodes.len() + relations.len() {
        return Err(DebugJsonError::Invalid(
            "provenance contains unknown subject".to_owned(),
        ));
    }
    for node in nodes.iter() {
        if !provenance_subjects.contains(&ProvenanceSubject::Node(node.id)) {
            return Err(DebugJsonError::Invalid(format!(
                "missing provenance for {}",
                node.id
            )));
        }
    }
    for relation in relations.iter() {
        if !provenance_subjects.contains(&ProvenanceSubject::Relation(relation.id)) {
            return Err(DebugJsonError::Invalid(format!(
                "missing provenance for {}",
                relation.id
            )));
        }
    }
    let Some(component) = value.basis.components.get(&value.holder) else {
        return Err(DebugJsonError::Invalid(
            "holder absent from basis".to_owned(),
        ));
    };
    let basis_hash = match component {
        BasisComponent::FileContent { hash, .. } => Some(*hash),
        BasisComponent::BufferGeneration { content_hash, .. } => *content_hash,
        _ => None,
    };
    if basis_hash != Some(value.source.content_hash) {
        return Err(DebugJsonError::Invalid(
            "basis/source hash mismatch".to_owned(),
        ));
    }
    if value.provenance.iter().any(|entry| {
        entry.source != value.source.source || entry.content_hash != value.source.content_hash
    }) {
        return Err(DebugJsonError::Invalid(
            "provenance/source mismatch".to_owned(),
        ));
    }
    Ok(())
}

fn compare_shape(
    input: &serde_json::Value,
    canonical: &serde_json::Value,
    path: &str,
) -> Result<(), DebugJsonError> {
    match (input, canonical) {
        (serde_json::Value::Object(a), serde_json::Value::Object(b)) => {
            if a.len() != b.len() || a.keys().any(|key| !b.contains_key(key)) {
                return Err(DebugJsonError::Shape {
                    path: path.to_owned(),
                });
            }
            for (key, value) in b {
                compare_shape(
                    a.get(key).expect("key checked"),
                    value,
                    &format!("{path}.{key}"),
                )?;
            }
        }
        (serde_json::Value::Array(a), serde_json::Value::Array(b)) => {
            if a.len() != b.len() {
                return Err(DebugJsonError::Shape {
                    path: path.to_owned(),
                });
            }
            for (index, (left, right)) in a.iter().zip(b).enumerate() {
                compare_shape(left, right, &format!("{path}[{index}]"))?;
            }
        }
        (a, b) if std::mem::discriminant(a) != std::mem::discriminant(b) => {
            return Err(DebugJsonError::Shape {
                path: path.to_owned(),
            });
        }
        _ => {}
    }
    Ok(())
}

/// Deterministic UUIDv5 identifier for one derived Node.
#[must_use]
pub fn derived_node_id(source: SourceId, form: &str, path: &[u32]) -> NodeId {
    NodeId::from_uuid(derived_uuid(b"node", source, form, path))
}

/// Deterministic UUIDv5 identifier for one derived Relation.
#[must_use]
pub fn derived_relation_id(source: SourceId, tag: &str, form: &str, path: &[u32]) -> RelationId {
    RelationId::from_uuid(derived_uuid(tag.as_bytes(), source, form, path))
}

/// The id of a shared node (`liminal.shared`) whose `id` is `spelling`.
/// It does not depend on the source, so every document that reaches the
/// node gives it the same id.
#[must_use]
pub fn shared_node_id(spelling: &str) -> NodeId {
    let mut bytes = Vec::from(&b"liminal:shared:v1\0"[..]);
    bytes.extend_from_slice(spelling.as_bytes());
    NodeId::from_uuid(liminal_id::uuid_v5(&Uuid::NAMESPACE_URL, &bytes))
}

/// The id of the document node of a source.
#[must_use]
pub fn document_node_id(source: SourceId) -> NodeId {
    derived_node_id(source, "node-construction", &[])
}

fn explicit_node_id(source: SourceId, spelling: &str) -> NodeId {
    let mut bytes = Vec::from(&b"liminal:phase1:explicit:v1\0"[..]);
    bytes.extend_from_slice(source.as_uuid().as_bytes());
    bytes.push(0);
    bytes.extend_from_slice(spelling.as_bytes());
    NodeId::from_uuid(liminal_id::uuid_v5(&Uuid::NAMESPACE_URL, &bytes))
}

fn derived_uuid(tag: &[u8], source: SourceId, form: &str, path: &[u32]) -> Uuid {
    let mut bytes = derived_prefix(tag, source, form, path.len());
    for child in path {
        bytes.extend_from_slice(&child.to_be_bytes());
    }
    liminal_id::uuid_v5(&Uuid::NAMESPACE_URL, &bytes)
}

fn derived_prefix(tag: &[u8], source: SourceId, form: &str, length: usize) -> Vec<u8> {
    const PREFIX: &[u8] = b"liminal:phase1:derived:v1\0";
    // Room for the path too, so that the bytes are not moved as they grow.
    let mut bytes =
        Vec::with_capacity(PREFIX.len() + tag.len() + form.len() + 4 * length.min(FULL_PATH) + 64);
    bytes.extend_from_slice(PREFIX);
    bytes.extend_from_slice(tag);
    bytes.push(0);
    bytes.extend_from_slice(source.as_uuid().as_bytes());
    bytes.push(0);
    bytes.extend_from_slice(form.as_bytes());
    bytes.push(0);
    bytes.extend_from_slice(&u32::try_from(length).unwrap_or(u32::MAX).to_be_bytes());
    bytes
}

/// Paths up to this long are hashed in full into derived ids, as they
/// always were. A longer path is hashed as a digest chained from its
/// ancestors, so ids cost the same at any depth. Such a graph nests deeper
/// than [`view::MAX_DEPTH`], which a view refuses anyway.
///
/// Deviation from the build plan (§1.4, "Ids must stay byte-identical"):
/// node and relation ids for items whose path is longer than `FULL_PATH`
/// differ from those of the resolver at 6641d1f2, which hashed the full
/// path at every depth. Hashing the full path costs O(depth) per id and
/// O(depth²) for a chain, which the 1,000,000-item chain test cannot
/// afford. Ids for paths up to `FULL_PATH` long are unchanged, and the
/// goldens cover only those. Only `--to graph` output can show the
/// changed ids: HTML, convert and build go through a view, which refuses
/// such a graph with `TooDeep`.
const FULL_PATH: usize = view::MAX_DEPTH;

/// Sort `items` by `key` stably, as `sort_by_key` would, but by sorting
/// each key with its place and then moving each item once: a sort moves
/// large items many times, and graph nodes and relations are large.
pub(crate) fn sort_moving_once<T, K: Ord + Copy>(items: &mut Vec<T>, key: impl Fn(&T) -> K) {
    if items.is_sorted_by_key(&key) {
        return;
    }
    let mut order: Vec<(K, usize)> = items
        .iter()
        .enumerate()
        .map(|(at, item)| (key(item), at))
        .collect();
    // Equal keys keep their order: the places break the ties.
    order.sort_unstable();
    let mut slots: Vec<Option<T>> = std::mem::take(items).into_iter().map(Some).collect();
    items.reserve_exact(slots.len());
    items.extend(order.into_iter().filter_map(|(_, at)| slots[at].take()));
}

/// Items at or above this many have their ids and payloads worked out on
/// several threads: each item's are its own, and hashing and encoding them
/// is most of the time a large document takes to resolve.
const PARALLEL_ITEMS: usize = 32_768;

/// `f` of each of `items`, in order: on several threads when there are at
/// least [`PARALLEL_ITEMS`], each taking a run of items.
pub(crate) fn map_items<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .min(8)
        .min(items.len() / (PARALLEL_ITEMS / 4));
    if items.len() < PARALLEL_ITEMS || threads < 2 {
        return items.iter().map(f).collect();
    }
    let f = &f;
    std::thread::scope(|scope| {
        let running: Vec<_> = items
            .chunks(items.len().div_ceil(threads))
            .map(|part| scope.spawn(move || part.iter().map(f).collect::<Vec<R>>()))
            .collect();
        let mut all = Vec::with_capacity(items.len());
        for thread in running {
            match thread.join() {
                Ok(part) => all.extend(part),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        all
    })
}

/// What an item's node and relation are made of, worked out for every
/// item before the graph is put together.
#[derive(Debug, Default)]
struct Made {
    /// The node's id, for an item that makes a node, unless its path is
    /// too deep for its digest to be known yet.
    node: Option<NodeId>,
    /// Whether the node has an id its author gave it.
    explicit: bool,
    /// The node's payload.
    payload: Option<Result<String, ResolveError>>,
    /// The id of the relation the item makes: `contains` for a node, or
    /// its own for a relation or a reference; `None` as for `node`.
    relation: Option<RelationId>,
}

/// A map keyed by item id, with the methods of a `HashMap` it uses: a slot
/// for each id below the number of items, which is every id of a lowered
/// document (each item's id is its index), and a hash map for any other.
/// It answers as a `HashMap` would, at the cost of indexing.
#[derive(Debug, Clone)]
struct IdMap<T> {
    dense: Vec<Option<T>>,
    rest: HashMap<HirId, T>,
}

impl<T> IdMap<T> {
    /// An empty map with a slot for each id below `slots`.
    fn new(slots: usize) -> Self {
        let mut dense = Vec::new();
        dense.resize_with(slots, || None);
        Self {
            dense,
            rest: HashMap::new(),
        }
    }

    fn slot(&self, id: HirId) -> Option<usize> {
        usize::try_from(id.0)
            .ok()
            .filter(|&slot| slot < self.dense.len())
    }

    fn get(&self, id: HirId) -> Option<&T> {
        match self.slot(id) {
            Some(slot) => self.dense[slot].as_ref(),
            None => self.rest.get(&id),
        }
    }

    fn contains_key(&self, id: HirId) -> bool {
        self.get(id).is_some()
    }

    fn insert(&mut self, id: HirId, value: T) -> Option<T> {
        match self.slot(id) {
            Some(slot) => self.dense[slot].replace(value),
            None => self.rest.insert(id, value),
        }
    }

    fn remove(&mut self, id: HirId) -> Option<T> {
        match self.slot(id) {
            Some(slot) => self.dense[slot].take(),
            None => self.rest.remove(&id),
        }
    }
}

/// Where each item was reached in the walk from the roots: its path from a
/// root, stored as `(parent slot, index under the parent, path length)`.
struct Paths {
    slots: Vec<(u32, u32, u32)>,
    at: IdMap<u32>,
    /// The digest of each slot's path, once worked out. Empty until a path
    /// longer than `FULL_PATH` asks for one.
    digests: Vec<Option<[u8; 32]>>,
}

/// An item's path, in the form its id is derived from.
enum PathKey {
    Full(Vec<u32>),
    Deep { length: usize, digest: [u8; 32] },
}

const NO_SLOT: u32 = u32::MAX;

impl Paths {
    fn full(&self, mut slot: u32) -> Vec<u32> {
        let mut path = Vec::with_capacity(self.slots[slot as usize].2 as usize);
        while slot != NO_SLOT {
            let (parent, index, _) = self.slots[slot as usize];
            path.push(index);
            slot = parent;
        }
        path.reverse();
        path
    }

    fn digest(&mut self, slot: u32) -> [u8; 32] {
        if self.digests.is_empty() {
            self.digests = vec![None; self.slots.len()];
        }
        let mut chain = Vec::new();
        let mut cursor = slot;
        let mut base = loop {
            if let Some(digest) = self.digests[cursor as usize] {
                break digest;
            }
            let (parent, _, length) = self.slots[cursor as usize];
            if length as usize == FULL_PATH + 1 {
                let mut hasher = blake3::Hasher::new();
                hasher.update(b"liminal:path:v1\0");
                for index in self.full(cursor) {
                    hasher.update(&index.to_be_bytes());
                }
                let digest = *hasher.finalize().as_bytes();
                self.digests[cursor as usize] = Some(digest);
                break digest;
            }
            chain.push(cursor);
            cursor = parent;
        };
        while let Some(next) = chain.pop() {
            let mut hasher = blake3::Hasher::new();
            hasher.update(&base);
            hasher.update(&self.slots[next as usize].1.to_be_bytes());
            base = *hasher.finalize().as_bytes();
            self.digests[next as usize] = Some(base);
        }
        base
    }

    /// The key of `item`, if it is known without working out a digest:
    /// every path up to `FULL_PATH` long, and a longer one whose digest
    /// [`Paths::key`] has worked out.
    fn known_key(&self, item: HirId) -> Option<PathKey> {
        let Some(&slot) = self.at.get(item) else {
            return Some(PathKey::Full(Vec::new()));
        };
        let length = self.slots[slot as usize].2 as usize;
        if length <= FULL_PATH {
            return Some(PathKey::Full(self.full(slot)));
        }
        let digest = (*self.digests.get(slot as usize)?)?;
        Some(PathKey::Deep { length, digest })
    }

    fn key(&mut self, item: HirId) -> PathKey {
        let Some(&slot) = self.at.get(item) else {
            return PathKey::Full(Vec::new());
        };
        let length = self.slots[slot as usize].2 as usize;
        if length <= FULL_PATH {
            PathKey::Full(self.full(slot))
        } else {
            PathKey::Deep {
                length,
                digest: self.digest(slot),
            }
        }
    }
}

fn key_uuid(tag: &[u8], source: SourceId, form: &str, key: &PathKey) -> Uuid {
    match key {
        PathKey::Full(path) => derived_uuid(tag, source, form, path),
        PathKey::Deep { length, digest } => {
            let mut bytes = derived_prefix(tag, source, form, *length);
            bytes.extend_from_slice(digest);
            liminal_id::uuid_v5(&Uuid::NAMESPACE_URL, &bytes)
        }
    }
}

/// One item being walked: its children and the next one to visit.
struct Frame<'h> {
    id: HirId,
    slot: u32,
    children: &'h [HirId],
    next: usize,
}

/// The state of [`walk`].
struct Walk<'h> {
    hir: &'h HirDocument,
    paths: Paths,
    on_path: IdMap<()>,
    visits: usize,
    budget: usize,
}

impl<'h> Walk<'h> {
    /// Reach `id` at `slot`: record its path and put it on the current path.
    fn enter(&mut self, id: HirId, slot: (u32, u32, u32)) -> Result<Frame<'h>, ResolveError> {
        self.visits += 1;
        if self.visits > self.budget {
            return Err(ResolveError::TooLarge {
                visits: self.visits,
            });
        }
        let index = u32::try_from(self.paths.slots.len()).unwrap_or(NO_SLOT - 1);
        self.paths.slots.push(slot);
        self.paths.at.insert(id, index);
        self.on_path.insert(id, ());
        let hir = self.hir;
        Ok(Frame {
            id,
            slot: index,
            children: item_by_id(hir, id).map_or(&[][..], |item| item.children.as_slice()),
            next: 0,
        })
    }
}

/// Walk the items from the roots in preorder without recursion, as the
/// recursive walk did: an item reached again takes its latest path and
/// parent. An item that is its own ancestor is an error, and so is a walk
/// longer than `16 * items + 16` visits.
fn walk(hir: &HirDocument) -> Result<(Paths, IdMap<HirId>), ResolveError> {
    let items = hir.items.len();
    let mut state = Walk {
        hir,
        paths: Paths {
            slots: Vec::with_capacity(items),
            at: IdMap::new(items),
            digests: Vec::new(),
        },
        on_path: IdMap::new(items),
        visits: 0,
        budget: items.saturating_mul(16).saturating_add(16),
    };
    let mut parents = IdMap::<HirId>::new(items);
    let mut stack: Vec<Frame<'_>> = Vec::new();
    for (index, root) in hir.roots.iter().copied().enumerate() {
        let index = u32::try_from(index).unwrap_or(u32::MAX);
        stack.push(state.enter(root, (NO_SLOT, index, 1))?);
        while let Some(frame) = stack.last_mut() {
            if let Some(&child) = frame.children.get(frame.next) {
                let position = u32::try_from(frame.next).unwrap_or(u32::MAX);
                frame.next += 1;
                let (parent, slot) = (frame.id, frame.slot);
                parents.insert(child, parent);
                if state.on_path.contains_key(child) {
                    return Err(ResolveError::Cycle(child));
                }
                let length = state.paths.slots[slot as usize].2.saturating_add(1);
                let next = state.enter(child, (slot, position, length))?;
                stack.push(next);
            } else {
                state.on_path.remove(frame.id);
                stack.pop();
            }
        }
    }
    Ok((state.paths, parents))
}

/// The item with this id. Items are dense and sorted by id, so the id is
/// its index; a document that breaks that is still searched in full.
fn item_by_id(hir: &HirDocument, id: HirId) -> Option<&HirItem> {
    usize::try_from(id.0)
        .ok()
        .and_then(|index| hir.items.get(index))
        .filter(|item| item.id == id)
        .or_else(|| hir.items.iter().find(|item| item.id == id))
}

/// Return source identity from one HIR document.
#[must_use]
pub fn source_basis(document: &HirDocument) -> SourceBasis {
    document.source_map.basis.clone()
}

/// Options for [`resolve_with`].
#[derive(Debug, Clone, Default)]
pub struct ResolveOptions {
    /// Attributes of the document node, such as `liminal.dialect` and
    /// `liminal.path`. Empty by default.
    pub document_attributes: BTreeMap<String, HirValue>,
}

/// Resolve one HIR document into a deterministic, Basis-bound derived graph.
pub fn resolve(hir: &HirDocument, basis: &WorkspaceBasis) -> Result<ResolvedGraph, ResolveError> {
    resolve_with(hir, basis, &ResolveOptions::default())
}

thread_local! {
    /// The nodes of the largest graph resolved on this thread.
    static LARGEST: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many nodes the largest graph resolved on this thread has, since the
/// last call. Tests read it to check that a long document is rendered from
/// the graphs of its parts and not from one graph of all of it.
#[must_use]
pub fn take_largest_graph() -> usize {
    LARGEST.with(std::cell::Cell::take)
}

/// As [`resolve`], with options. An item whose effective attributes have
/// `liminal.shared` set to `true` and a unique string `id` gets
/// [`shared_node_id`], the same in every document.
#[allow(clippy::too_many_lines)]
pub fn resolve_with(
    hir: &HirDocument,
    basis: &WorkspaceBasis,
    options: &ResolveOptions,
) -> Result<ResolvedGraph, ResolveError> {
    let source = hir.source_map.basis.clone();
    let source_selected = basis.components.values().any(|component| match component {
        BasisComponent::FileContent { hash, .. }
        | BasisComponent::BufferGeneration {
            content_hash: Some(hash),
            ..
        } => *hash == source.content_hash,
        _ => false,
    });
    if !source_selected {
        return Err(ResolveError::BasisMismatch(JurisdictionKey::Source(
            source.source,
        )));
    }
    let document_id = document_node_id(source.source);
    let (mut paths, parents) = walk(hir)?;

    // The index of each child under each parent, and of each root: first
    // occurrence, as `position()` gave.
    let mut child_position = HashMap::<(HirId, HirId), usize>::new();
    for item in &hir.items {
        if item_by_id(hir, item.id).is_some_and(|found| std::ptr::eq(found, item)) {
            for (index, child) in item.children.iter().enumerate() {
                child_position.entry((item.id, *child)).or_insert(index);
            }
        }
    }
    let mut root_position = HashMap::<HirId, usize>::new();
    for (index, root) in hir.roots.iter().enumerate() {
        root_position.entry(*root).or_insert(index);
    }
    let mut symbols = BTreeMap::<String, HirId>::new();
    let mut duplicates = BTreeSet::new();
    for item in &hir.items {
        if let Some(HirValue::String(id)) = item.attributes.get("id")
            && symbols.insert(id.clone(), item.id).is_some()
        {
            duplicates.insert(id.clone());
        }
    }
    for duplicate in &duplicates {
        symbols.remove(duplicate);
    }
    let effective_attributes = EffectiveAttributes::new(hir);

    // Shared nodes and the rest claim ids separately, so an id an author
    // writes, such as Markdown's `{#chess.position:k}`, cannot cost a
    // shared node its id. A name that both claim resolves to the shared
    // node: `false` sorts first, so the shared claim is inserted last.
    symbols.clear();
    let mut claims = BTreeMap::<(bool, String), HirId>::new();
    let mut duplicates = BTreeSet::<(bool, String)>::new();
    for (item_id, attributes) in effective_attributes.iter() {
        if let Some(HirValue::String(id)) = attributes.get("id") {
            let claim = (is_shared(attributes), id.clone());
            if claims.insert(claim.clone(), item_id).is_some() {
                duplicates.insert(claim);
            }
        }
    }
    for duplicate in &duplicates {
        claims.remove(duplicate);
    }
    for ((_, id), item_id) in claims {
        symbols.insert(id, item_id);
    }
    let mut diagnostics = hir
        .items
        .iter()
        .filter_map(|item| {
            let attributes = effective_attributes.get(item.id)?;
            match attributes.get("id") {
                Some(HirValue::String(id))
                    if duplicates.contains(&(is_shared(attributes), id.clone())) =>
                {
                    Some(ResolveDiagnostic {
                        code: ResolveDiagnosticCode::DuplicateExplicitId,
                        subject: Some(item.id),
                        range: Some(item.range),
                        message: format!("the id {id:?} is given to more than one node"),
                    })
                }
                _ => None,
            }
        })
        .collect::<Vec<_>>();
    let mut kind_names = BTreeMap::<KindId, String>::new();
    // Each name's id, once checked: a kind id is a hash of its name.
    let mut kinds_by_name = HashMap::<String, KindId>::new();
    let mut ensure_kind = |name: &str| -> Result<KindId, ResolveError> {
        if let Some(&id) = kinds_by_name.get(name) {
            return Ok(id);
        }
        let id = kind_id(name);
        match kind_names.get(&id) {
            Some(existing) if existing != name => {
                return Err(ResolveError::KindCollision {
                    id,
                    first: existing.clone(),
                    second: name.to_owned(),
                });
            }
            Some(_) => {}
            None => {
                kind_names.insert(id, name.to_owned());
            }
        }
        kinds_by_name.insert(name.to_owned(), id);
        Ok(id)
    };
    let document_kind = HirItemKind::NodeConstruction {
        name: "document".to_owned(),
    };
    let document_payload = payload_for(&document_kind, &options.document_attributes)?;
    // Sized up front: a graph is held whole, so the slack of growing
    // vectors would be held with it.
    let node_items = hir
        .items
        .iter()
        .filter(|item| node_kind_name(&item.kind).is_some())
        .count();
    let other_relations = hir
        .items
        .iter()
        .filter(|item| {
            matches!(
                item.kind,
                HirItemKind::RelationConstruction { .. } | HirItemKind::Reference { .. }
            )
        })
        .count();
    let mut nodes = Vec::with_capacity(node_items + 1);
    nodes.push(Node {
        id: document_id,
        kind: ensure_kind("document")?,
        payload: PayloadRef::Text(document_payload),
        revision: RevisionId(0),
        flags: NodeFlags::DERIVED,
    });
    let mut node_for = IdMap::<NodeId>::new(hir.items.len());
    // Collected and sorted once: the map is then built in one pass, with
    // full nodes, rather than by a search and a split for each entry.
    let mut provenance = ProvenanceBuilder::with_capacity(2 * node_items + other_relations + 1);
    provenance.push(
        ProvenanceSubject::Node(document_id),
        SourceProvenance {
            source: source.source,
            content_hash: source.content_hash,
            range: SourceRange {
                start: 0,
                end: hir
                    .items
                    .iter()
                    .map(|item| item.range.end)
                    .chain(hir.source_map.annotations.iter().map(|item| item.range.end))
                    .max()
                    .unwrap_or(0),
            },
            identity_grade: IdentityGrade::Anchored,
        },
    );
    // Each item's ids and payload, worked out apart from the rest.
    let mut made = map_items(&hir.items, |item| {
        let mut made = Made::default();
        let key = paths.known_key(item.id);
        let relation = |tag: &[u8], form: &str| {
            key.as_ref()
                .map(|key| RelationId::from_uuid(key_uuid(tag, source.source, form, key)))
        };
        match &item.kind {
            HirItemKind::RelationConstruction { .. } => {
                made.relation = relation(b"relation:explicit", form_name(&item.kind));
            }
            HirItemKind::Reference { .. } => {
                made.relation = relation(b"relation:reference", "reference");
            }
            kind if node_kind_name(kind).is_some() => {
                let attributes = effective_attributes.get(item.id).unwrap_or(&NO_ATTRIBUTES);
                let shared = is_shared(attributes);
                let explicit = match attributes.get("id") {
                    Some(HirValue::String(id)) if !duplicates.contains(&(shared, id.clone())) => {
                        Some(id.as_str())
                    }
                    _ => None,
                };
                made.node = match explicit {
                    Some(name) if shared => Some(shared_node_id(name)),
                    Some(name) => Some(explicit_node_id(source.source, name)),
                    None => key.as_ref().map(|key| {
                        NodeId::from_uuid(key_uuid(b"node", source.source, form_name(kind), key))
                    }),
                };
                made.explicit = explicit.is_some();
                made.payload = Some(payload_for(kind, attributes));
                made.relation = relation(b"relation:contains", "contains");
            }
            _ => {}
        }
        made
    });
    // A path too deep for its digest to be known has it worked out here,
    // in order, as the digests of deeper paths are chained from it.
    for (item, made) in hir.items.iter().zip(&mut made) {
        let is_node = node_kind_name(&item.kind).is_some();
        if is_node && made.node.is_none() {
            made.node = Some(NodeId::from_uuid(key_uuid(
                b"node",
                source.source,
                form_name(&item.kind),
                &paths.key(item.id),
            )));
        }
        if made.relation.is_none() {
            let (tag, form) = match &item.kind {
                HirItemKind::RelationConstruction { .. } => {
                    (&b"relation:explicit"[..], form_name(&item.kind))
                }
                HirItemKind::Reference { .. } => (&b"relation:reference"[..], "reference"),
                _ if is_node => (&b"relation:contains"[..], "contains"),
                _ => continue,
            };
            made.relation = Some(RelationId::from_uuid(key_uuid(
                tag,
                source.source,
                form,
                &paths.key(item.id),
            )));
        }
    }
    for (item, made) in hir.items.iter().zip(&mut made) {
        let Some(name) = node_kind_name(&item.kind) else {
            continue;
        };
        let (Some(id), Some(payload)) = (made.node, made.payload.take()) else {
            continue;
        };
        let (flags, grade) = if made.explicit {
            (
                NodeFlags::DERIVED.union(NodeFlags::HAS_DURABLE_ID),
                IdentityGrade::Explicit,
            )
        } else {
            (NodeFlags::DERIVED, IdentityGrade::Anchored)
        };
        nodes.push(Node {
            id,
            kind: ensure_kind(name)?,
            payload: PayloadRef::Text(payload?),
            revision: RevisionId(0),
            flags,
        });
        node_for.insert(item.id, id);
        provenance.push(
            ProvenanceSubject::Node(id),
            SourceProvenance {
                source: source.source,
                content_hash: source.content_hash,
                range: item.range,
                identity_grade: grade,
            },
        );
    }
    let mut relations = Vec::with_capacity(node_items + other_relations);
    for (item, made) in hir.items.iter().zip(&made) {
        // Every item that makes a node or a relation has its id.
        let Some(relation_id) = made.relation else {
            continue;
        };
        if let Some(&child) = node_for.get(item.id) {
            let parent = parents
                .get(item.id)
                .and_then(|&parent| node_for.get(parent).copied())
                .unwrap_or(document_id);
            let parent_item = parents.get(item.id).and_then(|id| item_by_id(hir, *id));
            let should_contain = parent_item.is_none_or(|candidate| {
                matches!(
                    candidate.kind,
                    HirItemKind::NodeConstruction { .. } | HirItemKind::OrderedBlock
                )
            });
            if should_contain {
                let index = parent_item
                    .and_then(|candidate| child_position.get(&(candidate.id, item.id)).copied())
                    .or_else(|| root_position.get(&item.id).copied())
                    .unwrap_or(0);
                let relation = Relation {
                    id: relation_id,
                    source: parent,
                    target: Target::Node(child),
                    kind: ensure_kind("contains")?,
                    payload: PayloadRef::Text(index.to_string()),
                    revision: RevisionId(0),
                    flags: RelationFlags::default(),
                    requires: None,
                };
                add_provenance(
                    &mut provenance,
                    relation.id,
                    item.range,
                    source.source,
                    source.content_hash,
                );
                relations.push(relation);
            }
        }
        if let HirItemKind::RelationConstruction {
            source: from,
            kind,
            target,
        } = &item.kind
        {
            let Some(from) = resolve_reference(from, &node_for, &symbols) else {
                diagnostics.push(unresolved(item, from));
                continue;
            };
            let Some(target) = resolve_reference(target, &node_for, &symbols) else {
                diagnostics.push(unresolved(item, target));
                continue;
            };
            let relation = Relation {
                id: relation_id,
                source: from,
                target: Target::Node(target),
                kind: ensure_kind(kind)?,
                payload: PayloadRef::Text(payload_for(
                    &item.kind,
                    effective_attributes.get(item.id).unwrap_or(&NO_ATTRIBUTES),
                )?),
                revision: RevisionId(0),
                flags: RelationFlags::default(),
                requires: None,
            };
            add_provenance(
                &mut provenance,
                relation.id,
                item.range,
                source.source,
                source.content_hash,
            );
            relations.push(relation);
        }
        if let HirItemKind::Reference { target } = &item.kind {
            let Some(target) = resolve_reference(target, &node_for, &symbols) else {
                diagnostics.push(unresolved(item, target));
                continue;
            };
            let owner = nearest_owner(item.id, &parents, &node_for).unwrap_or(document_id);
            let relation = Relation {
                id: relation_id,
                source: owner,
                target: Target::Node(target),
                kind: ensure_kind("reference")?,
                payload: PayloadRef::Text(payload_for(&item.kind, &BTreeMap::new())?),
                revision: RevisionId(0),
                flags: RelationFlags::default(),
                requires: None,
            };
            add_provenance(
                &mut provenance,
                relation.id,
                item.range,
                source.source,
                source.content_hash,
            );
            relations.push(relation);
        }
    }
    // The indexes are freed before the sorts take their buffers.
    drop((
        paths,
        parents,
        child_position,
        root_position,
        node_for,
        made,
    ));
    drop((effective_attributes, symbols, duplicates));
    sort_moving_once(&mut nodes, |node| node.id);
    sort_moving_once(&mut relations, |relation| relation.id);
    nodes.shrink_to_fit();
    relations.shrink_to_fit();

    LARGEST.with(|largest| largest.set(largest.get().max(nodes.len())));
    Ok(ResolvedGraph {
        graph: DerivedGraph {
            basis: basis.clone(),
            nodes,
            relations,
            // Of two entries for one subject, the later stays.
            provenance: provenance.finish(),
        },
        diagnostics,
    })
}

fn add_provenance(
    provenance: &mut ProvenanceBuilder,
    id: RelationId,
    range: SourceRange,
    source: SourceId,
    content_hash: ContentHash,
) {
    provenance.push(
        ProvenanceSubject::Relation(id),
        SourceProvenance {
            source,
            content_hash,
            range,
            identity_grade: IdentityGrade::Anchored,
        },
    );
}

fn unresolved(item: &HirItem, reference: &HirReference) -> ResolveDiagnostic {
    let message = match reference {
        HirReference::Unresolved(name) => format!("nothing has the id {name:?} this refers to"),
        HirReference::Resolved(id) => {
            format!("the item this refers to (#{}) is not in the document", id.0)
        }
    };
    ResolveDiagnostic {
        code: ResolveDiagnosticCode::UnresolvedReference,
        subject: Some(item.id),
        range: Some(item.range),
        message,
    }
}

fn resolve_reference(
    reference: &HirReference,
    node_for: &IdMap<NodeId>,
    symbols: &BTreeMap<String, HirId>,
) -> Option<NodeId> {
    match reference {
        HirReference::Resolved(id) => node_for.get(*id).copied(),
        HirReference::Unresolved(name) => {
            symbols.get(name).and_then(|&id| node_for.get(id).copied())
        }
    }
}

fn nearest_owner(item: HirId, parents: &IdMap<HirId>, node_for: &IdMap<NodeId>) -> Option<NodeId> {
    let mut cursor = item;
    while let Some(parent) = parents.get(cursor).copied() {
        if let Some(node) = node_for.get(parent).copied() {
            return Some(node);
        }
        cursor = parent;
    }
    None
}

fn node_kind_name(kind: &HirItemKind) -> Option<&str> {
    match kind {
        HirItemKind::Literal { .. } => Some("literal"),
        HirItemKind::NodeConstruction { name } => Some(name),
        HirItemKind::OrderedBlock => Some("ordered-block"),
        HirItemKind::Expression { .. } => Some("expression"),
        HirItemKind::MacroInvocation { .. } => Some("macro-invocation"),
        _ => None,
    }
}

fn form_name(kind: &HirItemKind) -> &'static str {
    match kind {
        HirItemKind::Literal { .. } => "literal",
        HirItemKind::NodeConstruction { .. } => "node-construction",
        HirItemKind::RelationConstruction { .. } => "relation-construction",
        HirItemKind::AttributeAssignment { .. } => "attribute-assignment",
        HirItemKind::OrderedBlock => "ordered-block",
        HirItemKind::Reference { .. } => "reference",
        HirItemKind::Expression { .. } => "expression",
        HirItemKind::MacroInvocation { .. } => "macro-invocation",
    }
}

/// [`DerivedPayloadV1`], borrowed: it serializes to the same JSON.
#[derive(Serialize)]
struct PayloadOf<'a> {
    schema_version: u32,
    kind: &'a HirItemKind,
    attributes: &'a BTreeMap<String, HirValue>,
}

fn payload_for(
    kind: &HirItemKind,
    attributes: &BTreeMap<String, HirValue>,
) -> Result<String, ResolveError> {
    serde_json::to_string(&PayloadOf {
        schema_version: 1,
        kind,
        attributes,
    })
    .map_err(|error| ResolveError::Payload(error.to_string()))
}

/// No attributes.
static NO_ATTRIBUTES: BTreeMap<String, HirValue> = BTreeMap::new();

/// Whether `attributes` mark their node shared (`liminal.shared: true`).
fn is_shared(attributes: &BTreeMap<String, HirValue>) -> bool {
    matches!(attributes.get(reserved::SHARED), Some(HirValue::Bool(true)))
}

/// The effective attributes of each item: its own, and for a name it does
/// not have, the value the first `AttributeAssignment` to it gives. An id
/// several items share has those of the last of them. Only items that are
/// assigned to get a copy of their attributes; the rest are borrowed.
struct EffectiveAttributes<'h> {
    /// The index of the last item with each id, unless each item's id is
    /// its index, as lowering makes them.
    last: Option<HashMap<HirId, usize>>,
    assigned: HashMap<HirId, BTreeMap<String, HirValue>>,
    items: &'h [HirItem],
}

impl<'h> EffectiveAttributes<'h> {
    fn new(hir: &'h HirDocument) -> Self {
        let dense = hir
            .items
            .iter()
            .enumerate()
            .all(|(index, item)| usize::try_from(item.id.0).is_ok_and(|id| id == index));
        let last = (!dense).then(|| {
            let mut last = HashMap::with_capacity(hir.items.len());
            for (index, item) in hir.items.iter().enumerate() {
                last.insert(item.id, index);
            }
            last
        });
        let mut effective = Self {
            last,
            assigned: HashMap::new(),
            items: &hir.items,
        };
        let mut assigned = HashMap::<HirId, BTreeMap<String, HirValue>>::new();
        for item in &hir.items {
            if let HirItemKind::AttributeAssignment {
                owner: Some(owner),
                name,
                value,
            } = &item.kind
                && let Some(index) = effective.index(*owner)
            {
                assigned
                    .entry(*owner)
                    .or_insert_with(|| hir.items[index].attributes.clone())
                    .entry(name.clone())
                    .or_insert_with(|| value.clone());
            }
        }
        effective.assigned = assigned;
        effective
    }

    /// The index of the last item with this id.
    fn index(&self, id: HirId) -> Option<usize> {
        match &self.last {
            Some(last) => last.get(&id).copied(),
            None => usize::try_from(id.0)
                .ok()
                .filter(|&index| index < self.items.len()),
        }
    }

    fn get(&self, id: HirId) -> Option<&BTreeMap<String, HirValue>> {
        self.assigned
            .get(&id)
            .or_else(|| Some(&self.items[self.index(id)?].attributes))
    }

    /// Every item id once, with its effective attributes, in no order.
    fn iter(&self) -> impl Iterator<Item = (HirId, &BTreeMap<String, HirValue>)> {
        let ids: Box<dyn Iterator<Item = HirId>> = match &self.last {
            Some(last) => Box::new(last.keys().copied()),
            None => Box::new(self.items.iter().map(|item| item.id)),
        };
        ids.filter_map(|id| Some((id, self.get(id)?)))
    }
}

/// The 31-bit kind id of a kind or relation name.
#[must_use]
pub fn kind_id(name: &str) -> KindId {
    let mut bytes = Vec::from(&b"liminal:phase1:kind:v1\0"[..]);
    bytes.extend_from_slice(name.as_bytes());
    let hash = blake3::hash(&bytes);
    KindId(u32::from_be_bytes(hash.as_bytes()[..4].try_into().expect("four bytes")) | 0x8000_0000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use liminal_hir::{Annotation, AnnotationKind, HirDocument, HirItem};
    use liminal_id::{PathId, TransactionId};
    use liminal_revision::BasisPerspective;

    fn fixture() -> DebugGraphV1 {
        let source = SourceId::from_name("test-source");
        let hash = ContentHash::of(b"fixture");
        let holder = JurisdictionKey::Path(PathId("fixture.md".into()));
        let basis = WorkspaceBasis {
            transaction: TransactionId::new(),
            perspective: BasisPerspective::DurableOnly,
            components: BTreeMap::from([(
                holder.clone(),
                BasisComponent::FileContent {
                    path: PathId("fixture.md".into()),
                    hash,
                },
            )]),
        };
        let id = derived_node_id(source, "literal", &[0]);
        DebugGraphV1 {
            schema_version: 1,
            basis,
            holder,
            source: SourceBasis {
                source,
                content_hash: hash,
            },
            nodes: vec![Node {
                id,
                kind: KindId(1),
                payload: PayloadRef::None,
                revision: RevisionId(0),
                flags: NodeFlags::DERIVED,
            }],
            relations: Vec::new(),
            provenance: vec![DebugProvenanceV1 {
                subject: ProvenanceSubject::Node(id),
                source,
                content_hash: hash,
                range: SourceRange { start: 0, end: 7 },
                identity_grade: IdentityGrade::Anchored,
            }],
        }
    }

    pub(super) fn hir_fixture() -> (HirDocument, WorkspaceBasis) {
        let source = SourceId::from_name("test-source");
        let hash = ContentHash::of(b"fixture");
        let holder = JurisdictionKey::Path(PathId("fixture.md".into()));
        let basis = WorkspaceBasis {
            transaction: TransactionId::new(),
            perspective: BasisPerspective::DurableOnly,
            components: BTreeMap::from([(
                holder,
                BasisComponent::FileContent {
                    path: PathId("fixture.md".into()),
                    hash,
                },
            )]),
        };
        let range = SourceRange { start: 0, end: 7 };
        let root = HirItem {
            id: HirId(0),
            range,
            kind: HirItemKind::NodeConstruction {
                name: "root".into(),
            },
            attributes: BTreeMap::from([("id".into(), HirValue::String("root".into()))]),
            children: vec![HirId(1), HirId(2), HirId(3)],
        };
        let literal = HirItem {
            id: HirId(1),
            range,
            kind: HirItemKind::Literal {
                value: "value".into(),
            },
            attributes: BTreeMap::new(),
            children: Vec::new(),
        };
        let relation = HirItem {
            id: HirId(2),
            range,
            kind: HirItemKind::RelationConstruction {
                source: HirReference::Unresolved("root".into()),
                kind: "links".into(),
                target: HirReference::Unresolved("root".into()),
            },
            attributes: BTreeMap::new(),
            children: Vec::new(),
        };
        let reference = HirItem {
            id: HirId(3),
            range,
            kind: HirItemKind::Reference {
                target: HirReference::Unresolved("root".into()),
            },
            attributes: BTreeMap::new(),
            children: Vec::new(),
        };
        (
            HirDocument {
                basis: SourceBasis {
                    source,
                    content_hash: hash,
                },
                roots: vec![HirId(0)],
                items: vec![root, literal, relation, reference],
                source_map: liminal_hir::SourceMap {
                    basis: SourceBasis {
                        source,
                        content_hash: hash,
                    },
                    annotations: vec![Annotation {
                        kind: AnnotationKind::Form,
                        range,
                        hir: Some(HirId(0)),
                    }],
                },
            },
            basis,
        )
    }

    #[test]
    fn derived_ids_are_stable_and_path_sensitive() {
        let source = SourceId::from_name("stable");
        assert_eq!(
            derived_node_id(source, "literal", &[0]),
            derived_node_id(source, "literal", &[0])
        );
        assert_ne!(
            derived_node_id(source, "literal", &[0]),
            derived_node_id(source, "literal", &[1])
        );
    }

    #[test]
    fn debug_json_round_trips_and_enforces_framing() {
        let value = fixture();
        let bytes = serialize_debug_v1(&value).expect("fixture valid");
        assert!(bytes.ends_with(b"\n"));
        assert_eq!(
            deserialize_debug_v1(&bytes)
                .expect("round trip")
                .schema_version,
            1
        );
        assert!(deserialize_debug_v1(&bytes[..bytes.len() - 1]).is_err());
    }

    #[test]
    fn debug_json_rejects_unknown_field() {
        let value = fixture();
        let bytes = serialize_debug_v1(&value).expect("fixture valid");
        let mut json: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
        json.as_object_mut()
            .expect("object")
            .insert("extra".into(), serde_json::Value::Null);
        let mut altered = serde_json::to_vec_pretty(&json).expect("json");
        altered.push(b'\n');
        assert!(deserialize_debug_v1(&altered).is_err());
    }

    #[test]
    fn debug_validation_rejects_duplicate_and_missing_provenance() {
        let mut duplicate = fixture();
        duplicate.nodes.push(duplicate.nodes[0].clone());
        assert!(matches!(
            serialize_debug_v1(&duplicate),
            Err(DebugJsonError::Invalid(message)) if message.contains("duplicate node")
        ));

        let mut missing = fixture();
        missing.provenance.clear();
        assert!(matches!(
            serialize_debug_v1(&missing),
            Err(DebugJsonError::Invalid(message)) if message.contains("provenance")
        ));

        let mut wrong_hash = fixture();
        wrong_hash.source.content_hash = ContentHash::of(b"other");
        assert!(matches!(
            serialize_debug_v1(&wrong_hash),
            Err(DebugJsonError::Invalid(message)) if message.contains("hash mismatch")
        ));
    }

    #[test]
    fn resolve_materializes_relations_and_provenance_at_basis() {
        let (hir, basis) = hir_fixture();
        let resolved = resolve(&hir, &basis).expect("basis-selected HIR resolves");
        assert_eq!(resolved.diagnostics, [] as [ResolveDiagnostic; 0]);
        assert!(resolved.graph.nodes.len() >= 3);
        assert!(resolved.graph.relations.len() >= 3);
        assert_eq!(
            resolved.graph.provenance.len(),
            resolved.graph.nodes.len() + resolved.graph.relations.len()
        );
        assert!(
            resolved
                .graph
                .nodes
                .iter()
                .all(|node| node.flags.contains(NodeFlags::DERIVED))
        );
    }

    #[test]
    fn resolve_reports_unresolved_and_duplicate_symbols_and_rejects_wrong_basis() {
        let (mut hir, basis) = hir_fixture();
        hir.items[2].kind = HirItemKind::Reference {
            target: HirReference::Unresolved("missing".into()),
        };
        let unresolved = resolve(&hir, &basis).expect("unresolved refs are diagnostic");
        assert!(
            unresolved
                .diagnostics
                .iter()
                .any(|item| item.code == ResolveDiagnosticCode::UnresolvedReference)
        );

        hir.items.push(HirItem {
            id: HirId(4),
            range: SourceRange { start: 0, end: 7 },
            kind: HirItemKind::NodeConstruction {
                name: "other".into(),
            },
            attributes: BTreeMap::from([("id".into(), HirValue::String("root".into()))]),
            children: Vec::new(),
        });
        hir.roots.push(HirId(4));
        let duplicate = resolve(&hir, &basis).expect("duplicate IDs are diagnostic");
        assert!(
            duplicate
                .diagnostics
                .iter()
                .any(|item| item.code == ResolveDiagnosticCode::DuplicateExplicitId)
        );

        let mut wrong = basis;
        let holder = wrong.components.keys().next().cloned().unwrap();
        wrong.components.insert(
            holder,
            BasisComponent::FileContent {
                path: PathId("fixture.md".into()),
                hash: ContentHash::of(b"wrong"),
            },
        );
        assert!(matches!(
            resolve(&hir, &wrong),
            Err(ResolveError::BasisMismatch(_))
        ));
    }
}

/// Mutation kills for M17.5 finding F-08.
///
/// `cargo-mutants` found 34 survivors in this file — every one a validation or
/// projection defect the suite could not see. The headline case:
/// `sorted_relations` returning `vec![]`, so the derived graph reports **no
/// relations at all**, passed the entire 269-test workspace suite.
///
/// These are deliberately NEGATIVE and CONTENT tests: each pins a specific
/// seeded defect. A test here going green against a mutated build means the
/// mutant survived.
#[cfg(test)]
mod mutation_kills {
    use super::tests::hir_fixture;
    use super::*;
    use liminal_graph::{Relation, RelationFlags, Target};
    use liminal_hir::{HirId, HirItemKind, HirReference, HirValue};
    use liminal_id::{PathId, TransactionId};
    use liminal_revision::BasisPerspective;

    /// A two-node, two-relation graph with complete provenance.
    fn graph_with_relations() -> DebugGraphV1 {
        let source = SourceId::from_name("mutation-kill");
        let hash = ContentHash::of(b"mutation-kill");
        let holder = JurisdictionKey::Path(PathId("kill.md".into()));
        let basis = WorkspaceBasis {
            transaction: TransactionId::new(),
            perspective: BasisPerspective::DurableOnly,
            components: BTreeMap::from([(
                holder.clone(),
                BasisComponent::FileContent {
                    path: PathId("kill.md".into()),
                    hash,
                },
            )]),
        };
        let range = SourceRange { start: 0, end: 4 };
        let a = derived_node_id(source, "literal", &[0]);
        let b = derived_node_id(source, "literal", &[1]);
        let node = |id| Node {
            id,
            kind: KindId(1),
            payload: PayloadRef::None,
            revision: RevisionId(0),
            flags: NodeFlags::DERIVED,
        };
        let r1 = derived_relation_id(source, "links", "relation", &[0]);
        let r2 = derived_relation_id(source, "links", "relation", &[1]);
        let relation = |id, src, dst| Relation {
            id,
            source: src,
            target: Target::Node(dst),
            kind: KindId(2),
            payload: PayloadRef::None,
            revision: RevisionId(0),
            flags: RelationFlags(0),
            requires: None,
        };
        let prov = |subject| DebugProvenanceV1 {
            subject,
            source,
            content_hash: hash,
            range,
            identity_grade: IdentityGrade::Anchored,
        };
        DebugGraphV1 {
            schema_version: 1,
            basis,
            holder,
            source: SourceBasis {
                source,
                content_hash: hash,
            },
            nodes: vec![node(a), node(b)],
            relations: vec![relation(r1, a, b), relation(r2, b, a)],
            provenance: vec![
                prov(ProvenanceSubject::Node(a)),
                prov(ProvenanceSubject::Node(b)),
                prov(ProvenanceSubject::Relation(r1)),
                prov(ProvenanceSubject::Relation(r2)),
            ],
        }
    }

    /// Kills `replace sorted_relations -> Vec<Relation> with vec![]`.
    #[test]
    fn relations_survive_validation_and_round_trip_in_id_order() {
        let graph = graph_with_relations();
        validate_debug_graph(&graph).expect("well-formed graph validates");

        let bytes = serialize_debug_v1(&graph).expect("serializes");
        let back = deserialize_debug_v1(&bytes).expect("deserializes");
        assert_eq!(
            back.relations.len(),
            2,
            "round trip lost relations: {:?}",
            back.relations
        );

        let ordered = sorted_relations(&graph.relations);
        assert_eq!(ordered.len(), 2, "sorted_relations dropped relations");
        assert!(
            ordered[0].id <= ordered[1].id,
            "sorted_relations did not order by id"
        );
        let ids: BTreeSet<_> = ordered.iter().map(|r| r.id).collect();
        assert_eq!(ids.len(), 2, "sorted_relations collapsed distinct ids");
    }

    /// Kills the `delete !` on the duplicate-relation guard.
    #[test]
    fn duplicate_relation_id_is_rejected() {
        let mut graph = graph_with_relations();
        graph.relations[1].id = graph.relations[0].id;
        let err = validate_debug_graph(&graph).expect_err("duplicate relation must be rejected");
        assert!(
            format!("{err}").contains("duplicate relation"),
            "unexpected error: {err}"
        );
    }

    /// Kills `replace || with &&` and the `delete !`s on the dangling-endpoint
    /// guard. Source and target are checked SEPARATELY: with `&&` substituted,
    /// a single dangling side no longer trips the guard.
    #[test]
    fn dangling_relation_source_is_rejected() {
        let mut graph = graph_with_relations();
        graph.relations[0].source = derived_node_id(graph.source.source, "literal", &[99]);
        let err = validate_debug_graph(&graph).expect_err("dangling source must be rejected");
        assert!(
            format!("{err}").contains("dangling"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn dangling_relation_target_is_rejected() {
        let mut graph = graph_with_relations();
        graph.relations[0].target =
            Target::Node(derived_node_id(graph.source.source, "literal", &[99]));
        let err = validate_debug_graph(&graph).expect_err("dangling target must be rejected");
        assert!(
            format!("{err}").contains("dangling"),
            "unexpected error: {err}"
        );
    }

    /// Kills `replace + with -` on the provenance-count check.
    #[test]
    fn provenance_must_cover_every_node_and_relation() {
        let mut graph = graph_with_relations();
        graph
            .provenance
            .retain(|entry| matches!(entry.subject, ProvenanceSubject::Node(_)));
        let err =
            validate_debug_graph(&graph).expect_err("provenance must cover nodes AND relations");
        assert!(
            format!("{err}").contains("provenance") || format!("{err}").contains("missing"),
            "unexpected error: {err}"
        );
    }

    /// Kills the duplicate-provenance-subject guard.
    #[test]
    fn duplicate_provenance_subject_is_rejected() {
        let mut graph = graph_with_relations();
        graph.provenance[1].subject = graph.provenance[0].subject;
        let err = validate_debug_graph(&graph).expect_err("duplicate provenance must be rejected");
        assert!(
            format!("{err}").contains("duplicate provenance"),
            "unexpected error: {err}"
        );
    }

    /// Kills `replace || with &&` on the provenance/source consistency check.
    #[test]
    fn provenance_source_mismatch_is_rejected() {
        let mut graph = graph_with_relations();
        graph.provenance[0].source = SourceId::from_name("some-other-source");
        assert!(
            validate_debug_graph(&graph).is_err(),
            "provenance naming a foreign source must be rejected"
        );

        let mut graph = graph_with_relations();
        graph.provenance[0].content_hash = ContentHash::of(b"different bytes");
        assert!(
            validate_debug_graph(&graph).is_err(),
            "provenance carrying a foreign content hash must be rejected"
        );
    }

    /// Kills the three `== -> !=` mutants in `resolve` (parent lookup at the
    /// `hir.items.iter().find` site, child index, and root index).
    ///
    /// All three feed the containment relation's ORDINAL, carried as the
    /// relation payload. Nothing previously asserted that ordinal, so a
    /// resolver that attributed children to the wrong parent, or numbered
    /// them wrongly — was invisible. Document order is load-bearing: it is
    /// what a projection replays to reconstruct the document.
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one document exercising parent lookup, child index, and root \
                  index together is the point; splitting it would let a mutant \
                  survive in the seam between fixtures"
    )]
    fn containment_relations_carry_the_declared_document_order() {
        let source = SourceId::from_name("containment-order");
        let hash = ContentHash::of(b"containment-order");
        let holder = JurisdictionKey::Path(PathId("order.md".into()));
        let basis = WorkspaceBasis {
            transaction: TransactionId::new(),
            perspective: BasisPerspective::DurableOnly,
            components: BTreeMap::from([(
                holder,
                BasisComponent::FileContent {
                    path: PathId("order.md".into()),
                    hash,
                },
            )]),
        };
        let range = SourceRange { start: 0, end: 1 };
        let literal = |id: u32, value: &str| HirItem {
            id: HirId(id),
            range,
            kind: HirItemKind::Literal {
                value: value.to_owned(),
            },
            attributes: BTreeMap::new(),
            children: Vec::new(),
        };
        // Two ROOTS, the first of which owns three ordered children. This
        // exercises the parent-item lookup, the child-index path, and the
        // root-index fallback in one document.
        let parent = HirItem {
            id: HirId(0),
            range,
            kind: HirItemKind::NodeConstruction {
                name: "parent".into(),
            },
            attributes: BTreeMap::new(),
            children: vec![HirId(1), HirId(2), HirId(3)],
        };
        let second_root = HirItem {
            id: HirId(4),
            range,
            kind: HirItemKind::NodeConstruction {
                name: "tailroot".into(),
            },
            attributes: BTreeMap::new(),
            children: Vec::new(),
        };
        let hir = HirDocument {
            basis: SourceBasis {
                source,
                content_hash: hash,
            },
            roots: vec![HirId(0), HirId(4)],
            items: vec![
                parent,
                literal(1, "alphachild"),
                literal(2, "betachild"),
                literal(3, "gammachild"),
                second_root,
            ],
            source_map: liminal_hir::SourceMap {
                basis: SourceBasis {
                    source,
                    content_hash: hash,
                },
                annotations: Vec::new(),
            },
        };

        let resolved = resolve(&hir, &basis).expect("resolves");
        let ordinal_of = |target: NodeId| -> String {
            resolved
                .graph
                .relations
                .iter()
                .find(|relation| relation.target.node() == target)
                .map(|relation| match &relation.payload {
                    PayloadRef::Text(text) => text.clone(),
                    other => panic!("containment payload must be text, got {other:?}"),
                })
                .expect("every node must have an incoming containment relation")
        };

        // The three children must carry their DECLARED positions, 0/1/2.
        let child_nodes: Vec<NodeId> = [1u32, 2, 3]
            .iter()
            .map(|index| {
                let item = hir
                    .items
                    .iter()
                    .find(|candidate| candidate.id == HirId(*index))
                    .expect("child present");
                let path = &[*index];
                let _ = path;
                resolved
                    .graph
                    .nodes
                    .iter()
                    .find(|node| match &node.payload {
                        PayloadRef::Text(text) => text.contains(match &item.kind {
                            HirItemKind::Literal { value } => value.as_str(),
                            _ => unreachable!("children are literals"),
                        }),
                        _ => false,
                    })
                    .expect("child node present")
                    .id
            })
            .collect();

        assert_eq!(ordinal_of(child_nodes[0]), "0", "first child ordinal");
        assert_eq!(ordinal_of(child_nodes[1]), "1", "second child ordinal");
        assert_eq!(ordinal_of(child_nodes[2]), "2", "third child ordinal");

        // All three children must hang off ONE common parent — a parent
        // lookup that resolves wrongly scatters them across sources. Asserted
        // structurally rather than by matching payload text, so the test
        // cannot pass or fail for reasons unrelated to the resolver.
        let sources: BTreeSet<NodeId> = child_nodes
            .iter()
            .map(|child| {
                resolved
                    .graph
                    .relations
                    .iter()
                    .find(|relation| relation.target.node() == *child)
                    .expect("containment relation present")
                    .source
            })
            .collect();
        assert_eq!(
            sources.len(),
            1,
            "siblings were attributed to {} different parents",
            sources.len()
        );

        // The second ROOT takes its ordinal from `hir.roots`, exercising the
        // root-index fallback rather than a parent's children list.
        let second_node = resolved
            .graph
            .nodes
            .iter()
            .find(|node| match &node.payload {
                PayloadRef::Text(text) => text.contains("\"name\":\"tailroot\""),
                _ => false,
            })
            .expect("tail root present")
            .id;
        assert_eq!(
            ordinal_of(second_node),
            "1",
            "the tail root must carry root ordinal 1"
        );
    }

    /// Kills all three mutants on the duplicate-id guard in `resolve`
    /// (`!duplicates.contains(id)` → true / → false / `delete !`).
    ///
    /// This pins a real identity law, not just a diagnostic: a spelling that
    /// appears twice is AMBIGUOUS, so neither claimant may be promoted to
    /// `Explicit` identity or given the durable-id flag. Promoting a
    /// duplicate would hand two different nodes the same durable identity —
    /// exactly the false promise M07/M09 measured against.
    #[test]
    fn duplicated_explicit_ids_are_never_promoted_to_explicit_identity() {
        let (mut hir, basis) = hir_fixture();
        let source = source_basis(&hir).source;

        // Unique id first: promotion MUST happen, so a guard stuck at `false`
        // (or an inverted `!`) is visible.
        let unique = resolve(&hir, &basis).expect("resolves");
        let promoted = unique
            .graph
            .nodes
            .iter()
            .find(|node| node.id == explicit_node_id(source, "root"))
            .expect("a unique explicit id must produce an explicit node id");
        assert!(
            promoted.flags.contains(NodeFlags::HAS_DURABLE_ID),
            "a unique explicit id must carry the durable-id flag"
        );

        // Now duplicate that spelling on a second item.
        hir.items.push(HirItem {
            id: HirId(9),
            range: SourceRange { start: 0, end: 7 },
            kind: HirItemKind::NodeConstruction {
                name: "other".into(),
            },
            attributes: BTreeMap::from([("id".into(), HirValue::String("root".into()))]),
            children: Vec::new(),
        });
        hir.roots.push(HirId(9));

        let duplicated = resolve(&hir, &basis).expect("duplicate ids are diagnostic, not fatal");
        assert!(
            duplicated
                .graph
                .nodes
                .iter()
                .all(|node| node.id != explicit_node_id(source, "root")),
            "a duplicated spelling must not yield an explicit node id"
        );
        assert!(
            duplicated
                .graph
                .nodes
                .iter()
                .all(|node| !node.flags.contains(NodeFlags::HAS_DURABLE_ID)),
            "a duplicated spelling must not carry the durable-id flag"
        );
        assert!(
            duplicated
                .graph
                .provenance
                .iter()
                .all(|(_, entry)| entry.identity_grade != IdentityGrade::Explicit),
            "a duplicated spelling must not be graded Explicit"
        );
    }

    /// Kills `delete match arm BasisComponent::BufferGeneration{content_hash, ..}`
    /// in `validate_debug_graph`.
    ///
    /// Without that arm the basis hash falls through to `None`, so EVERY
    /// graph derived from an unsaved buffer fails validation with a spurious
    /// "basis/source hash mismatch". Nothing previously validated a graph on
    /// a buffer basis, so the whole dirty-buffer projection path — the one a
    /// live editor uses on every keystroke — was unverified.
    #[test]
    fn a_graph_derived_from_a_dirty_buffer_validates() {
        use liminal_id::{BufferId, ClientId, SessionEpoch};

        let mut graph = graph_with_relations();
        let holder = graph.holder.clone();
        let hash = graph.source.content_hash;

        // Re-seat the same document on a BufferGeneration basis: the buffer's
        // content hash IS the source hash, exactly as an unsaved edit would
        // present it.
        graph.basis.components.insert(
            holder.clone(),
            BasisComponent::BufferGeneration {
                client: ClientId::new(),
                buffer: BufferId::new(),
                epoch: SessionEpoch::default(),
                generation: 3,
                base_file_hash: Some(ContentHash::of(b"the saved bytes")),
                content_hash: Some(hash),
            },
        );
        validate_debug_graph(&graph)
            .expect("a graph derived from a dirty buffer must validate on its buffer basis");

        // And the check must still BITE on a buffer whose content hash
        // disagrees with the source it claims to derive from.
        graph.basis.components.insert(
            holder,
            BasisComponent::BufferGeneration {
                client: ClientId::new(),
                buffer: BufferId::new(),
                epoch: SessionEpoch::default(),
                generation: 3,
                base_file_hash: Some(ContentHash::of(b"the saved bytes")),
                content_hash: Some(ContentHash::of(b"a different buffer")),
            },
        );
        let err = validate_debug_graph(&graph)
            .expect_err("a buffer hash that disagrees with the source must be rejected");
        assert!(
            format!("{err}").contains("basis/source hash mismatch"),
            "unexpected error: {err}"
        );
    }

    /// Kills the deleted `FileContent` / `BufferGeneration` match arms in
    /// `basis_for_source`: each component kind must have its hash rebased to
    /// the exact source bytes, and the other fields preserved.
    #[test]
    fn basis_for_source_rebases_every_component_kind() {
        use liminal_id::{BufferId, ClientId, SessionEpoch};

        let holder = JurisdictionKey::Path(PathId("rebase.md".into()));
        let fresh = ContentHash::of(b"fresh bytes");
        let stale = ContentHash::of(b"stale bytes");

        let file_basis = WorkspaceBasis {
            transaction: TransactionId::new(),
            perspective: BasisPerspective::DurableOnly,
            components: BTreeMap::from([(
                holder.clone(),
                BasisComponent::FileContent {
                    path: PathId("rebase.md".into()),
                    hash: stale,
                },
            )]),
        };
        let rebased = basis_for_source(&file_basis, &holder, fresh).expect("file basis rebases");
        match rebased.components.get(&holder).expect("component present") {
            BasisComponent::FileContent { path, hash } => {
                assert_eq!(*hash, fresh, "FileContent hash was not rebased");
                assert_eq!(path.0, "rebase.md", "FileContent path was not preserved");
            }
            other => panic!("FileContent arm produced {other:?}"),
        }

        let buffer_basis = WorkspaceBasis {
            transaction: TransactionId::new(),
            perspective: BasisPerspective::DurableOnly,
            components: BTreeMap::from([(
                holder.clone(),
                BasisComponent::BufferGeneration {
                    client: ClientId::new(),
                    buffer: BufferId::new(),
                    epoch: SessionEpoch::default(),
                    generation: 7,
                    base_file_hash: Some(stale),
                    content_hash: Some(stale),
                },
            )]),
        };
        let rebased =
            basis_for_source(&buffer_basis, &holder, fresh).expect("buffer basis rebases");
        match rebased.components.get(&holder).expect("component present") {
            BasisComponent::BufferGeneration {
                content_hash,
                generation,
                base_file_hash,
                ..
            } => {
                assert_eq!(
                    *content_hash,
                    Some(fresh),
                    "BufferGeneration hash was not rebased"
                );
                assert_eq!(*generation, 7, "generation was not preserved");
                assert_eq!(
                    *base_file_hash,
                    Some(stale),
                    "base_file_hash was not preserved"
                );
            }
            other => panic!("BufferGeneration arm produced {other:?}"),
        }
    }

    /// Kills all five `compare_shape` mutants directly: the whole-function
    /// `Ok(())`, both deleted match arms, the `|| -> &&` on the object-key
    /// check, and the discriminant guard replaced with `false`. Driving it
    /// through `deserialize_debug_v1` cannot reach these — serde's
    /// `deny_unknown_fields` rejects first — so the function is exercised
    /// directly.
    #[test]
    fn compare_shape_rejects_every_structural_difference() {
        use serde_json::json;
        let ok = |a: serde_json::Value, b: serde_json::Value| compare_shape(&a, &b, "$").is_ok();
        let bad = |a: serde_json::Value, b: serde_json::Value| compare_shape(&a, &b, "$").is_err();

        assert!(
            ok(json!({"a": 1}), json!({"a": 1})),
            "identical shapes agree"
        );

        // Object: differing key COUNT, and same count with a differing NAME.
        // The second case is what `|| -> &&` would let through.
        assert!(bad(json!({"a": 1, "b": 2}), json!({"a": 1})), "extra key");
        assert!(bad(json!({"a": 1}), json!({"b": 1})), "renamed key");

        // Array length.
        assert!(bad(json!([1, 2]), json!([1])), "array length");

        // Type discriminant mismatch (kills the `false` guard replacement).
        assert!(bad(json!(1), json!("1")), "number vs string");
        assert!(bad(json!(null), json!(0)), "null vs number");
        assert!(bad(json!({"a": 1}), json!([1])), "object vs array");

        // Nested difference must still surface.
        assert!(
            bad(json!({"a": {"b": 1}}), json!({"a": {"b": "1"}})),
            "nested"
        );
    }

    /// Kills the seven `node_kind_name` / `form_name` mutants: constant
    /// returns (`""`, `"xyzzy"`) and the deleted match arms. Every spelling is
    /// pinned to a literal, so any substitution is visible.
    #[test]
    fn hir_kind_and_form_names_are_exact() {
        let literal = HirItemKind::Literal { value: "v".into() };
        let node = HirItemKind::NodeConstruction {
            name: "custom-name".into(),
        };
        let ordered = HirItemKind::OrderedBlock;
        let expression = HirItemKind::Expression {
            source: "1 + 1".into(),
        };
        let macro_call = HirItemKind::MacroInvocation {
            name: "m".into(),
            arguments: Vec::new(),
        };
        let reference = HirItemKind::Reference {
            target: HirReference::Unresolved("t".into()),
        };
        let relation = HirItemKind::RelationConstruction {
            source: HirReference::Unresolved("a".into()),
            kind: "links".into(),
            target: HirReference::Unresolved("b".into()),
        };
        let attribute = HirItemKind::AttributeAssignment {
            owner: None,
            name: "k".into(),
            value: HirValue::String("v".into()),
        };

        assert_eq!(node_kind_name(&literal), Some("literal"));
        assert_eq!(node_kind_name(&node), Some("custom-name"));
        assert_eq!(node_kind_name(&ordered), Some("ordered-block"));
        assert_eq!(node_kind_name(&expression), Some("expression"));
        assert_eq!(node_kind_name(&macro_call), Some("macro-invocation"));
        assert_eq!(node_kind_name(&reference), None);
        assert_eq!(node_kind_name(&relation), None);

        assert_eq!(form_name(&literal), "literal");
        assert_eq!(form_name(&node), "node-construction");
        assert_eq!(form_name(&relation), "relation-construction");
        assert_eq!(form_name(&attribute), "attribute-assignment");
        assert_eq!(form_name(&ordered), "ordered-block");
        assert_eq!(form_name(&reference), "reference");
        assert_eq!(form_name(&expression), "expression");
        assert_eq!(form_name(&macro_call), "macro-invocation");
    }

    /// Kills both `payload_for` constant-return mutants: the payload must
    /// carry the item's actual kind and attributes, not a fixed string.
    #[test]
    fn derived_payload_carries_kind_and_attributes() {
        let kind = HirItemKind::Literal {
            value: "carried-value".into(),
        };
        let attributes =
            BTreeMap::from([("colour".to_owned(), HirValue::String("blue".to_owned()))]);
        let payload = payload_for(&kind, &attributes).expect("payload encodes");
        assert!(
            payload.contains("carried-value"),
            "payload dropped the literal value: {payload}"
        );
        assert!(
            payload.contains("colour") && payload.contains("blue"),
            "payload dropped attributes: {payload}"
        );
        // Distinct inputs must not collapse to one payload.
        let other = payload_for(
            &HirItemKind::Literal {
                value: "different".into(),
            },
            &BTreeMap::new(),
        )
        .expect("payload encodes");
        assert_ne!(payload, other, "payload_for ignores its input");
    }

    /// Kills `replace | with ^` in `kind_id`: the high bit marks derived
    /// kinds and must be set for every name, which `^` cannot guarantee.
    #[test]
    fn derived_kind_ids_always_set_the_derived_high_bit() {
        for name in [
            "literal",
            "node-construction",
            "ordered-block",
            "expression",
            "macro-invocation",
            "",
        ] {
            let KindId(raw) = kind_id(name);
            assert_eq!(
                raw & 0x8000_0000,
                0x8000_0000,
                "kind_id({name:?}) lost the derived high bit: {raw:#x}"
            );
        }
        assert_ne!(
            kind_id("literal"),
            kind_id("expression"),
            "distinct kind names must not collide"
        );
    }

    /// Kills `replace nearest_owner -> Option<NodeId> with None`: an item
    /// nested below a node-bearing ancestor must resolve to that ancestor.
    #[test]
    fn nearest_owner_walks_up_to_the_owning_node() {
        let source = SourceId::from_name("owner-walk");
        let owner_node = derived_node_id(source, "node-construction", &[0]);
        let mut parents = IdMap::new(2);
        parents.insert(HirId(2), HirId(1));
        parents.insert(HirId(1), HirId(0));
        let mut node_for = IdMap::new(2);
        node_for.insert(HirId(0), owner_node);
        assert_eq!(
            nearest_owner(HirId(2), &parents, &node_for),
            Some(owner_node),
            "nearest_owner must walk transitively to the owning node"
        );
        assert_eq!(
            nearest_owner(HirId(0), &parents, &node_for),
            None,
            "a root with no node-bearing ancestor has no owner"
        );
    }

    /// Kills `replace || with &&` in `deserialize_debug_v1`'s framing check:
    /// a missing trailing LF and a doubled trailing LF must EACH be rejected.
    #[test]
    fn debug_json_framing_rejects_both_violations_independently() {
        let graph = graph_with_relations();
        let bytes = serialize_debug_v1(&graph).expect("serializes");
        deserialize_debug_v1(&bytes).expect("canonical framing decodes");

        // Assert the ERROR VARIANT, not merely that it errored. The
        // byte-exact canonical check further down subsumes framing on
        // accept/reject, so `is_err()` alone cannot tell the framing guard
        // from the canonical guard — and a `|| -> &&` mutation of the framing
        // guard survives an `is_err()` assertion. A framing violation must be
        // reported AS a framing violation.
        let mut missing = bytes.clone();
        assert_eq!(missing.pop(), Some(b'\n'), "canonical form ends with LF");
        assert!(
            matches!(
                deserialize_debug_v1(&missing),
                Err(DebugJsonError::Syntax(ref message)) if message.contains("trailing LF")
            ),
            "a missing trailing LF must be reported as a framing error, got {:?}",
            deserialize_debug_v1(&missing)
        );

        let mut doubled = bytes.clone();
        doubled.push(b'\n');
        assert!(
            matches!(
                deserialize_debug_v1(&doubled),
                Err(DebugJsonError::Syntax(ref message)) if message.contains("trailing LF")
            ),
            "a doubled trailing LF must be reported as a framing error, got {:?}",
            deserialize_debug_v1(&doubled)
        );
    }

    /// Kills `replace compare_shape -> Result<(), DebugJsonError> with Ok(())`
    /// and its `delete match arm` / `|| -> &&` variants.
    #[test]
    fn noncanonical_debug_json_is_rejected() {
        let graph = graph_with_relations();
        let bytes = serialize_debug_v1(&graph).expect("serializes");
        let mut value: serde_json::Value = serde_json::from_slice(&bytes).expect("parses");

        value
            .as_object_mut()
            .expect("top level is an object")
            .insert("unexpected".into(), serde_json::Value::Bool(true));
        let altered = serde_json::to_vec(&value).expect("re-encodes");
        assert!(
            deserialize_debug_v1(&altered).is_err(),
            "a document with an extra key must not decode as canonical"
        );

        let mut value: serde_json::Value = serde_json::from_slice(&bytes).expect("parses");
        if let Some(relations) = value.get_mut("relations").and_then(|v| v.as_array_mut()) {
            relations.pop();
            let altered = serde_json::to_vec(&value).expect("re-encodes");
            assert!(
                deserialize_debug_v1(&altered).is_err()
                    || deserialize_debug_v1(&altered)
                        .is_ok_and(|decoded| decoded.relations.len() == 1),
                "a truncated relation array must be detected, not silently accepted as full"
            );
        }
    }
}

/// Ids that must not change when the resolver changes. The goldens were
/// computed with the recursive resolver at 6641d1f2.
#[cfg(test)]
mod id_goldens {
    use super::*;
    use liminal_hir::HirDocument;
    use liminal_id::{PathId, TransactionId};
    use liminal_revision::BasisPerspective;

    pub(super) fn item(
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

    pub(super) fn node(name: &str) -> HirItemKind {
        HirItemKind::NodeConstruction {
            name: name.to_owned(),
        }
    }

    /// A HIR document whose items are reached more than once: `z` is a
    /// child of `x` and of `y` and also a root, and `w` is listed twice
    /// under `y`.
    pub(super) fn dag() -> (HirDocument, WorkspaceBasis) {
        let source = SourceId::from_name("dag.md");
        let hash = ContentHash::of(b"dag");
        let basis = SourceBasis {
            source,
            content_hash: hash,
        };
        let items = vec![
            item(0, node("a"), &[], &[1, 2, 6]),
            item(
                1,
                node("x"),
                &[("id", HirValue::String("named".into()))],
                &[3],
            ),
            item(
                2,
                node("y"),
                &[("level", HirValue::Integer(2))],
                &[3, 4, 4, 5],
            ),
            item(3, node("z"), &[], &[7]),
            item(4, node("w"), &[], &[]),
            item(
                5,
                HirItemKind::RelationConstruction {
                    source: HirReference::Resolved(HirId(2)),
                    kind: "points-at".into(),
                    target: HirReference::Unresolved("named".into()),
                },
                &[],
                &[],
            ),
            item(
                6,
                HirItemKind::Reference {
                    target: HirReference::Resolved(HirId(4)),
                },
                &[],
                &[],
            ),
            item(
                7,
                HirItemKind::Literal {
                    value: "text".into(),
                },
                &[],
                &[],
            ),
            item(8, node("unreached"), &[], &[]),
        ];
        let document = HirDocument {
            basis: basis.clone(),
            roots: vec![HirId(0), HirId(3)],
            items,
            source_map: liminal_hir::SourceMap {
                basis,
                annotations: Vec::new(),
            },
        };
        let holder = JurisdictionKey::Path(PathId("dag.md".into()));
        let workspace = WorkspaceBasis {
            transaction: TransactionId::from_uuid(Uuid::nil()),
            perspective: BasisPerspective::DurableOnly,
            components: BTreeMap::from([(
                holder,
                BasisComponent::FileContent {
                    path: PathId("dag.md".into()),
                    hash,
                },
            )]),
        };
        (document, workspace)
    }

    pub(super) fn listing(graph: &DerivedGraph) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        for node in &graph.nodes {
            let _ = writeln!(out, "node {} {:?}", node.id, node.payload);
        }
        for relation in &graph.relations {
            let _ = writeln!(
                out,
                "relation {} {} -> {:?} {:?}",
                relation.id, relation.source, relation.target, relation.payload
            );
        }
        out
    }

    #[test]
    fn dag_ids_match_the_recursive_resolver() {
        let (hir, basis) = dag();
        let resolved = resolve(&hir, &basis).expect("dag resolves");
        let actual = listing(&resolved.graph);
        assert_eq!(actual, DAG_GOLDEN, "\n{actual}");
    }

    const DAG_GOLDEN: &str = r#"node node:21d1d270-6762-5e2a-a387-ea1a3324c462 Text("{\"schema_version\":1,\"kind\":{\"node-construction\":{\"name\":\"a\"}},\"attributes\":{}}")
node node:3d155ece-d041-5b31-8929-7c980992d60a Text("{\"schema_version\":1,\"kind\":{\"node-construction\":{\"name\":\"w\"}},\"attributes\":{}}")
node node:5db171ab-b509-550c-a517-6a2b689f268b Text("{\"schema_version\":1,\"kind\":{\"node-construction\":{\"name\":\"x\"}},\"attributes\":{\"id\":{\"string\":\"named\"}}}")
node node:666e02a0-9384-5e0a-8074-11544af695ea Text("{\"schema_version\":1,\"kind\":{\"node-construction\":{\"name\":\"document\"}},\"attributes\":{}}")
node node:666e02a0-9384-5e0a-8074-11544af695ea Text("{\"schema_version\":1,\"kind\":{\"node-construction\":{\"name\":\"unreached\"}},\"attributes\":{}}")
node node:6f12576c-5eef-589a-97e9-3a04713bd4dc Text("{\"schema_version\":1,\"kind\":{\"node-construction\":{\"name\":\"z\"}},\"attributes\":{}}")
node node:a2362cc0-0a36-5cb6-a836-7ec27e542d85 Text("{\"schema_version\":1,\"kind\":{\"node-construction\":{\"name\":\"y\"}},\"attributes\":{\"level\":{\"integer\":2}}}")
node node:ab6d4ac4-a885-5efc-bce9-bc13e7010781 Text("{\"schema_version\":1,\"kind\":{\"literal\":{\"value\":\"text\"}},\"attributes\":{}}")
relation relation:15b0b9c0-7533-5240-8a97-a51e77854b3b node:21d1d270-6762-5e2a-a387-ea1a3324c462 -> Node(NodeId(a2362cc0-0a36-5cb6-a836-7ec27e542d85)) Text("1")
relation relation:30e669d1-6dc5-5846-8db0-af6d5e5ae036 node:666e02a0-9384-5e0a-8074-11544af695ea -> Node(NodeId(21d1d270-6762-5e2a-a387-ea1a3324c462)) Text("0")
relation relation:4eb0b938-4193-5241-a620-92089c52eb1f node:a2362cc0-0a36-5cb6-a836-7ec27e542d85 -> Node(NodeId(5db171ab-b509-550c-a517-6a2b689f268b)) Text("{\"schema_version\":1,\"kind\":{\"relation-construction\":{\"source\":{\"resolved\":2},\"kind\":\"points-at\",\"target\":{\"unresolved\":\"named\"}}},\"attributes\":{}}")
relation relation:5f8af843-241e-5bcc-925d-eb1ad23bb237 node:a2362cc0-0a36-5cb6-a836-7ec27e542d85 -> Node(NodeId(3d155ece-d041-5b31-8929-7c980992d60a)) Text("1")
relation relation:626c1a6e-066f-5876-90f0-fb284858a9f3 node:21d1d270-6762-5e2a-a387-ea1a3324c462 -> Node(NodeId(5db171ab-b509-550c-a517-6a2b689f268b)) Text("0")
relation relation:65e2f34a-c1c2-545e-ba6b-2258b746589e node:666e02a0-9384-5e0a-8074-11544af695ea -> Node(NodeId(666e02a0-9384-5e0a-8074-11544af695ea)) Text("0")
relation relation:8e010afd-3c83-5dfb-8a6f-cbfabeca0823 node:6f12576c-5eef-589a-97e9-3a04713bd4dc -> Node(NodeId(ab6d4ac4-a885-5efc-bce9-bc13e7010781)) Text("0")
relation relation:cbe1efe5-13c0-577a-9688-a5ca08989d9b node:21d1d270-6762-5e2a-a387-ea1a3324c462 -> Node(NodeId(3d155ece-d041-5b31-8929-7c980992d60a)) Text("{\"schema_version\":1,\"kind\":{\"reference\":{\"target\":{\"resolved\":4}}},\"attributes\":{}}")
relation relation:f5599f39-93d1-548b-9aaf-896df569e793 node:a2362cc0-0a36-5cb6-a836-7ec27e542d85 -> Node(NodeId(6f12576c-5eef-589a-97e9-3a04713bd4dc)) Text("0")
"#;
}

/// The resolver's bounds, the shared-id rule and document attributes.
#[cfg(test)]
mod resolve_bounds {
    use super::id_goldens::{dag, item, node};
    use super::*;
    use liminal_id::{PathId, TransactionId};
    use liminal_revision::BasisPerspective;

    fn document(name: &str, items: Vec<HirItem>, roots: &[u32]) -> (HirDocument, WorkspaceBasis) {
        let source = SourceId::from_name(name);
        let hash = ContentHash::of(name.as_bytes());
        let basis = SourceBasis {
            source,
            content_hash: hash,
        };
        let path = PathId(name.into());
        let workspace = WorkspaceBasis {
            transaction: TransactionId::from_uuid(Uuid::nil()),
            perspective: BasisPerspective::DurableOnly,
            components: BTreeMap::from([(
                JurisdictionKey::Path(path.clone()),
                BasisComponent::FileContent { path, hash },
            )]),
        };
        let hir = HirDocument {
            basis: basis.clone(),
            roots: roots.iter().copied().map(HirId).collect(),
            items,
            source_map: liminal_hir::SourceMap {
                basis,
                annotations: Vec::new(),
            },
        };
        (hir, workspace)
    }

    /// Run `test` on a thread with a 1 MiB stack, as on Windows.
    fn small_stack(test: impl FnOnce() + Send + 'static) {
        std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn(test)
            .expect("thread starts")
            .join()
            .expect("test passes on a 1 MiB stack");
    }

    fn chain(length: u32) -> (HirDocument, WorkspaceBasis) {
        let items = (0..length)
            .map(|id| {
                let children: &[u32] = if id + 1 < length { &[id + 1] } else { &[] };
                item(id, node("n"), &[], children)
            })
            .collect();
        document("chain.md", items, &[0])
    }

    #[test]
    fn a_million_long_chain_resolves_and_the_view_refuses_it() {
        small_stack(|| {
            let (hir, basis) = chain(1_000_000);
            let resolved = resolve(&hir, &basis).expect("a long chain resolves");
            assert_eq!(resolved.graph.nodes.len(), 1_000_001);
            let ids: BTreeSet<NodeId> = resolved.graph.nodes.iter().map(|n| n.id).collect();
            assert_eq!(ids.len(), 1_000_001, "every node has its own id");
            assert!(matches!(
                view::GraphView::new(&resolved.graph),
                Err(view::ViewError::TooDeep)
            ));
        });
    }

    #[test]
    fn paths_up_to_the_view_depth_keep_their_full_path_ids() {
        let (hir, basis) = chain(u32::try_from(FULL_PATH).unwrap() + 2);
        let resolved = resolve(&hir, &basis).unwrap();
        let source = hir.basis.source;
        for depth in [1, 2, FULL_PATH] {
            let path = vec![0; depth];
            let id = derived_node_id(source, "node-construction", &path);
            assert!(resolved.graph.nodes.iter().any(|n| n.id == id), "{depth}");
        }
        let deeper = derived_node_id(source, "node-construction", &vec![0; FULL_PATH + 1]);
        assert!(!resolved.graph.nodes.iter().any(|n| n.id == deeper));
    }

    #[test]
    fn a_cycle_is_an_error() {
        let (hir, basis) = document(
            "cycle.md",
            vec![
                item(0, node("a"), &[], &[1]),
                item(1, node("b"), &[], &[2]),
                item(2, node("c"), &[], &[0]),
            ],
            &[0],
        );
        assert_eq!(resolve(&hir, &basis), Err(ResolveError::Cycle(HirId(0))));
    }

    #[test]
    fn an_exponential_dag_exceeds_the_budget() {
        let items = (0..64)
            .map(|id| {
                let children: &[u32] = if id < 63 { &[id + 1, id + 1] } else { &[] };
                item(id, node("n"), &[], children)
            })
            .collect();
        let (hir, basis) = document("wide.md", items, &[0]);
        assert!(matches!(
            resolve(&hir, &basis),
            Err(ResolveError::TooLarge { .. })
        ));
    }

    #[test]
    fn a_wide_parent_resolves_quickly() {
        let width = 100_000_u32;
        let mut items = vec![item(0, node("list"), &[], &(1..=width).collect::<Vec<_>>())];
        items.extend((1..=width).map(|id| item(id, node("item"), &[], &[])));
        let (hir, basis) = document("wide.md", items, &[0]);
        // About a second in an unloaded debug build; the old quadratic
        // contains index took minutes. The bound leaves room for a busy
        // machine running other tests at the same time.
        let started = std::time::Instant::now();
        let resolved = resolve(&hir, &basis).unwrap();
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
        let view = view::GraphView::new(&resolved.graph).unwrap();
        let list = view.documents().next().unwrap().children().next().unwrap();
        let indices: Vec<u32> = list
            .children()
            .map(|child| child.contains_index(list).unwrap())
            .collect();
        assert_eq!(indices, (0..width).collect::<Vec<_>>());
    }

    /// Reserved attributes other than `liminal.shared: true` change payloads
    /// but no ids. `resolve` of the plain DAG is pinned to the golden ids by
    /// `id_goldens::dag_ids_match_the_recursive_resolver`.
    #[test]
    fn reserved_attributes_other_than_shared_keep_the_ids() {
        let ids = |graph: &DerivedGraph| {
            let nodes: Vec<_> = graph.nodes.iter().map(|n| n.id).collect();
            let relations: Vec<_> = graph
                .relations
                .iter()
                .map(|r| (r.id, r.source, r.target.clone()))
                .collect();
            (nodes, relations)
        };
        let (plain_hir, basis) = dag();
        let plain = resolve(&plain_hir, &basis).unwrap().graph;

        let mut hir = plain_hir.clone();
        for item in &mut hir.items {
            if matches!(item.id, HirId(1 | 2)) {
                item.attributes
                    .insert(reserved::SHARED.to_owned(), HirValue::Bool(false));
            }
        }
        let options = ResolveOptions {
            document_attributes: BTreeMap::from([
                (
                    reserved::DIALECT.to_owned(),
                    HirValue::String("commonmark@1".into()),
                ),
                (reserved::PATH.to_owned(), HirValue::String("dag.md".into())),
            ]),
        };
        let marked = resolve_with(&hir, &basis, &options).unwrap().graph;
        assert_ne!(plain, marked, "the attributes should reach the payloads");
        assert_eq!(ids(&plain), ids(&marked));

        // `liminal.shared: true` on the item with an `id` does change its id.
        hir.items[1]
            .attributes
            .insert(reserved::SHARED.to_owned(), HirValue::Bool(true));
        let shared = resolve_with(&hir, &basis, &options).unwrap().graph;
        assert!(shared.nodes.iter().any(|n| n.id == shared_node_id("named")));
        assert_ne!(ids(&plain), ids(&shared));
    }

    #[test]
    fn shared_nodes_get_the_same_id_in_every_document() {
        let shared = |name: &str| {
            let attributes = [
                ("id", HirValue::String("chess.position:k".into())),
                (reserved::SHARED, HirValue::Bool(true)),
            ];
            let items = vec![
                item(0, node("game"), &[], &[]),
                item(1, node("chess.position"), &attributes, &[]),
                item(
                    2,
                    node("named"),
                    &[("id", HirValue::String("x".into()))],
                    &[],
                ),
            ];
            let (hir, basis) = document(name, items, &[0, 1, 2]);
            resolve(&hir, &basis).unwrap().graph
        };
        let (a, b) = (shared("a.md"), shared("b.md"));
        let id = shared_node_id("chess.position:k");
        for graph in [&a, &b] {
            let node = graph.nodes.iter().find(|n| n.id == id).expect("shared id");
            assert!(node.flags.contains(NodeFlags::HAS_DURABLE_ID));
            assert_eq!(
                graph
                    .provenance
                    .get(&ProvenanceSubject::Node(id))
                    .expect("provenance")
                    .identity_grade,
                IdentityGrade::Explicit
            );
        }
        // An `id` without `liminal.shared` stays scoped to its source.
        let named = |graph: &DerivedGraph, source: &str| {
            let id = explicit_node_id(SourceId::from_name(source), "x");
            graph.nodes.iter().any(|n| n.id == id)
        };
        assert!(named(&a, "a.md") && named(&b, "b.md"));
    }

    /// An author's id that spells a shared node's id costs neither node its
    /// identity. Two author nodes with one id still both lose theirs.
    #[test]
    fn an_author_id_cannot_take_a_shared_nodes_id() {
        let name = "chess.position:k";
        let shared = [
            ("id", HirValue::String(name.into())),
            (reserved::SHARED, HirValue::Bool(true)),
        ];
        let author = [("id", HirValue::String(name.into()))];
        let items = vec![
            item(0, node("game"), &[], &[]),
            item(1, node("chess.position"), &shared, &[]),
            item(2, node("heading"), &author, &[]),
        ];
        let (hir, basis) = document("a.md", items, &[0, 1, 2]);
        let resolved = resolve(&hir, &basis).unwrap();
        let graph = &resolved.graph;
        let author_id = explicit_node_id(SourceId::from_name("a.md"), name);
        for id in [shared_node_id(name), author_id] {
            let node = graph
                .nodes
                .iter()
                .find(|n| n.id == id)
                .expect("explicit id");
            assert!(node.flags.contains(NodeFlags::HAS_DURABLE_ID));
        }
        assert!(
            !resolved
                .diagnostics
                .iter()
                .any(|d| d.code == ResolveDiagnosticCode::DuplicateExplicitId),
            "{:?}",
            resolved.diagnostics
        );

        let items = vec![
            item(0, node("heading"), &author, &[]),
            item(1, node("heading"), &author, &[]),
        ];
        let (hir, basis) = document("a.md", items, &[0, 1]);
        let resolved = resolve(&hir, &basis).unwrap();
        assert!(!resolved.graph.nodes.iter().any(|n| n.id == author_id));
        assert_eq!(
            resolved
                .diagnostics
                .iter()
                .filter(|d| d.code == ResolveDiagnosticCode::DuplicateExplicitId)
                .count(),
            2
        );
    }

    #[test]
    fn document_attributes_go_on_the_document_node() {
        let (hir, basis) = dag();
        let options = ResolveOptions {
            document_attributes: BTreeMap::from([(
                reserved::PATH.to_owned(),
                HirValue::String("dag.md".into()),
            )]),
        };
        let graph = resolve_with(&hir, &basis, &options).unwrap().graph;
        let view = view::GraphView::new(&graph);
        // The DAG's unreached item shares the document's id, so the view
        // sees a contains cycle; read the payload directly instead.
        assert!(view.is_err());
        let document = graph
            .nodes
            .iter()
            .find(|n| match &n.payload {
                PayloadRef::Text(text) => text.contains("\"document\""),
                _ => false,
            })
            .unwrap();
        assert_eq!(document.id, document_node_id(hir.basis.source));
        let PayloadRef::Text(text) = &document.payload else {
            unreachable!()
        };
        assert!(
            text.contains("\"liminal.path\":{\"string\":\"dag.md\"}"),
            "{text}"
        );
    }
}
