//! The effect contract.
//!
//! Liminal reads documents and builds a graph. It does not run things. When
//! a document calls for work with an effect — evaluating a chess position
//! with an engine, say — Liminal writes a [`Request`] and a runner outside
//! Liminal does the work and writes a [`Receipt`]. Liminal then records the
//! result in the graph as a node derived from the receipt.
//!
//! The two sides exchange files and run as separate programs:
//!
//! ```text
//! document ──lim──▶ requests.json ──runner──▶ receipts.json ──lim──▶ graph
//! ```
//!
//! A runner is anything that honours the files. BLUT is the intended one:
//! [`blut_plan`] writes the requests as a BLUT plan, one stage per request,
//! so BLUT schedules, caches and contains the work. Liminal carries a
//! request's [`Declared`] properties as data for the runner and does not
//! interpret them.
//!
//! A request's [`Request::id`] is the hash of what is asked. A receipt is
//! only used while the document still asks for exactly that: change the
//! input and the old receipt no longer applies.

use std::collections::{BTreeMap, HashMap};

use liminal_hir::{
    Annotation, AnnotationKind, HirDocument, HirId, HirItem, HirItemKind, HirReference, HirValue,
};
use liminal_id::ContentHash;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Version of the request and receipt files.
pub const CONTRACT_VERSION: u32 = 1;

/// What the requester declares about a piece of work, in BLUT's vocabulary.
/// Liminal passes these on; the runner enforces them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Declared {
    /// `BitExact`, `NumericallyEquivalent`, `Seeded` or `Nondeterministic`.
    pub determinism: String,
    /// `Pure`, `Idempotent`, `Transactional`, `AtMostOnce` or `AtLeastOnce`.
    pub effect: String,
    /// `Atomic` or `ExplicitGaps`.
    pub partiality: String,
}

/// One piece of work Liminal wants done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// Hash of `kind` and `input`: equal work has an equal id.
    pub id: String,
    /// What kind of work, such as `chess.eval`.
    pub kind: String,
    /// The id of the node the result is about, such as
    /// `chess.position:<position>`.
    pub subject: String,
    /// Everything the runner needs. The result depends on nothing else.
    pub input: Value,
    /// What the work is declared to be.
    pub declared: Declared,
    /// The kind of node the result becomes, such as `chess.evaluation`.
    pub result_kind: String,
    /// The kind of relation from the result to the subject.
    pub relation: String,
}

impl Request {
    /// A request whose id is derived from its kind and input.
    #[must_use]
    pub fn new(
        kind: &str,
        subject: String,
        input: Value,
        declared: Declared,
        result_kind: &str,
        relation: &str,
    ) -> Self {
        // `serde_json` writes object keys in sorted order, so equal inputs
        // have equal bytes.
        let canonical = serde_json::json!({ "kind": kind, "input": input }).to_string();
        let hash = ContentHash::of(canonical.as_bytes());
        let id = hash.to_hex();
        Self {
            id,
            kind: kind.to_owned(),
            subject,
            input,
            declared,
            result_kind: result_kind.to_owned(),
            relation: relation.to_owned(),
        }
    }
}

/// The requests file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Requests {
    /// [`CONTRACT_VERSION`].
    pub version: u32,
    /// The work, without duplicates, in document order.
    pub requests: Vec<Request>,
}

/// How a piece of work ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    /// Done; `output` holds the result.
    Ok,
    /// Done in part; `output` says what is missing.
    Gap,
    /// Not done; `output` says why.
    Failed,
}

/// What a runner reports for one request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    /// The [`Request::id`] this answers.
    pub request: String,
    /// How it ended.
    pub status: Status,
    /// The result. Scalars and lists become attributes of the result node;
    /// nested objects are flattened with dotted names.
    pub output: Value,
    /// Who did the work, such as `Stockfish 19 via lim` or a BLUT run id.
    pub runner: String,
}

/// The receipts file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipts {
    /// [`CONTRACT_VERSION`].
    pub version: u32,
    /// One receipt per request the runner handled.
    pub receipts: Vec<Receipt>,
}

/// The BLUT stage that does each kind of work. The stages live in a BLUT
/// cookbook, on BLUT's side of the boundary.
#[must_use]
pub fn blut_stage(kind: &str) -> Option<&'static str> {
    match kind {
        "chess.eval" => Some("uci_eval"),
        _ => None,
    }
}

/// The requests as a BLUT plan (`PlanSpec` version 1): one node per request,
/// no edges, so BLUT may run them in any order and caches each by its args.
/// A node's args are the request's input plus its id under `request`.
///
/// # Errors
///
/// Names the first request kind that no BLUT stage does.
pub fn blut_plan(name: &str, requests: &[Request]) -> Result<Value, String> {
    let mut nodes = Vec::with_capacity(requests.len());
    for request in requests {
        let stage = blut_stage(&request.kind)
            .ok_or_else(|| format!("no BLUT stage does `{}`", request.kind))?;
        let mut args = match &request.input {
            Value::Object(fields) => fields.clone(),
            other => serde_json::Map::from_iter([("input".to_owned(), other.clone())]),
        };
        args.insert("request".to_owned(), Value::String(request.id.clone()));
        nodes.push(serde_json::json!({ "stage": stage, "args": args }));
    }
    Ok(serde_json::json!({ "name": name, "nodes": nodes, "edges": [], "version": 1 }))
}

/// What [`attach`] did with a set of receipts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Attached {
    /// Results recorded in the document.
    pub recorded: usize,
    /// Receipts for work the document no longer asks for.
    pub stale: usize,
    /// Receipts that report a failure; nothing is recorded for them.
    pub failed: usize,
    /// Requests that have no receipt yet.
    pub missing: usize,
    /// Receipts for a request that already had a different receipt; the
    /// first one for each request is used and these are not.
    pub conflicting: usize,
}

fn flatten(prefix: &str, value: &Value, out: &mut BTreeMap<String, HirValue>) {
    fn scalar(value: &Value) -> HirValue {
        match value {
            Value::Null => HirValue::Null,
            Value::Bool(b) => HirValue::Bool(*b),
            Value::Number(n) => n
                .as_i64()
                .map_or_else(|| HirValue::String(n.to_string()), HirValue::Integer),
            Value::String(s) => HirValue::String(s.clone()),
            Value::Array(items) => HirValue::List(items.iter().map(scalar).collect()),
            Value::Object(_) => HirValue::String(value.to_string()),
        }
    }
    match value {
        Value::Object(fields) => {
            for (key, inner) in fields {
                let name = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten(&name, inner, out);
            }
        }
        other => {
            let name = if prefix.is_empty() { "value" } else { prefix };
            out.insert(name.to_owned(), scalar(other));
        }
    }
}

/// The requests that have a usable receipt (`ok` or `gap`), with it, and the
/// counts of the rest. Receipts for work not in `requests` are stale. Of
/// several receipts for one request the first is used; each later one that
/// says something else is counted as conflicting.
fn usable<'a>(
    requests: &'a [Request],
    receipts: &'a [Receipt],
) -> (Vec<(&'a Request, &'a Receipt)>, Attached) {
    let mut outcome = Attached::default();
    let wanted: HashMap<&str, &Request> = requests.iter().map(|r| (r.id.as_str(), r)).collect();
    let mut by_request: HashMap<&str, &Receipt> = HashMap::new();
    for receipt in receipts {
        if !wanted.contains_key(receipt.request.as_str()) {
            outcome.stale += 1;
            continue;
        }
        match by_request.entry(&receipt.request) {
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(receipt);
            }
            std::collections::hash_map::Entry::Occupied(entry) => {
                if *entry.get() != receipt {
                    outcome.conflicting += 1;
                }
            }
        }
    }
    let mut found = Vec::new();
    for request in requests {
        match by_request.get(request.id.as_str()) {
            None => outcome.missing += 1,
            Some(receipt) if receipt.status == Status::Failed => outcome.failed += 1,
            Some(receipt) => found.push((request, *receipt)),
        }
    }
    (found, outcome)
}

/// One result, as a renderer sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The kind of result, such as `chess.evaluation`.
    pub kind: String,
    /// The receipt's output.
    pub output: Value,
    /// Who did the work.
    pub runner: String,
    /// The work was done only in part.
    pub gap: bool,
}

/// The results that apply to a document, looked up by the subject they are
/// about. Renderers use this to show results next to what they describe.
#[derive(Debug, Clone, Default)]
pub struct Results {
    by_subject: HashMap<String, Vec<Found>>,
}

impl Results {
    /// No results.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// The results of `receipts` for the work in `requests`, with the counts
    /// of receipts that could not be used.
    #[must_use]
    pub fn new(requests: &[Request], receipts: &[Receipt]) -> (Self, Attached) {
        let (found, mut outcome) = usable(requests, receipts);
        let mut by_subject: HashMap<String, Vec<Found>> = HashMap::new();
        for (request, receipt) in found {
            by_subject
                .entry(request.subject.clone())
                .or_default()
                .push(Found {
                    kind: request.result_kind.clone(),
                    output: receipt.output.clone(),
                    runner: receipt.runner.clone(),
                    gap: receipt.status == Status::Gap,
                });
            outcome.recorded += 1;
        }
        (Self { by_subject }, outcome)
    }

    /// The first result of `kind` about `subject`.
    #[must_use]
    pub fn about(&self, subject: &str, kind: &str) -> Option<&Found> {
        self.by_subject
            .get(subject)?
            .iter()
            .find(|found| found.kind == kind)
    }

    /// Whether there are no results.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_subject.is_empty()
    }
}

/// Record receipts in a lowered document. For each request that has an `ok`
/// or `gap` receipt, a node of the request's result kind is added as a root,
/// with the receipt's output as attributes and a relation to the subject.
///
/// Only receipts for `requests`, the work the document asks for now, are
/// used. The rest are counted as stale.
pub fn attach(document: &mut HirDocument, requests: &[Request], receipts: &[Receipt]) -> Attached {
    let (found, mut outcome) = usable(requests, receipts);
    // The subject with a request's id is the last node with that id, except
    // that a shared node comes before any other: an id an author writes,
    // such as Markdown's `{#chess.position:k}`, cannot take a request's
    // subject from the shared node.
    let mut subjects = HashMap::<String, (bool, HirId, liminal_hir::SourceRange)>::new();
    for item in &document.items {
        let Some(HirValue::String(id)) = item.attributes.get("id") else {
            continue;
        };
        let shared = matches!(
            item.attributes.get(liminal_hir::reserved::SHARED),
            Some(HirValue::Bool(true))
        );
        if !matches!(subjects.get(id), Some((true, ..)) if !shared) {
            subjects.insert(id.clone(), (shared, item.id, item.range));
        }
    }
    for (request, receipt) in found {
        let Some(&(_, subject, range)) = subjects.get(&request.subject) else {
            outcome.stale += 1;
            continue;
        };
        let mut attributes = BTreeMap::new();
        flatten("", &receipt.output, &mut attributes);
        attributes.insert("request".to_owned(), HirValue::String(request.id.clone()));
        attributes.insert(
            "runner".to_owned(),
            HirValue::String(receipt.runner.clone()),
        );
        if receipt.status == Status::Gap {
            attributes.insert("gap".to_owned(), HirValue::Bool(true));
        }
        let next = || HirId(u32::try_from(document.items.len()).unwrap_or(u32::MAX));
        let node = next();
        let relation = HirId(node.0 + 1);
        document.items.push(HirItem {
            id: node,
            range,
            kind: HirItemKind::NodeConstruction {
                name: request.result_kind.clone(),
            },
            attributes,
            children: vec![relation],
        });
        document.items.push(HirItem {
            id: relation,
            range,
            kind: HirItemKind::RelationConstruction {
                source: HirReference::Resolved(node),
                kind: request.relation.clone(),
                target: HirReference::Resolved(subject),
            },
            attributes: BTreeMap::new(),
            children: Vec::new(),
        });
        document.roots.push(node);
        for id in [node, relation] {
            document.source_map.annotations.push(Annotation {
                kind: AnnotationKind::Provenance,
                range,
                hir: Some(id),
            });
        }
        outcome.recorded += 1;
    }
    document
        .source_map
        .annotations
        .sort_by_key(|a| (a.range.start, a.range.end, a.kind, a.hir));
    outcome
}
