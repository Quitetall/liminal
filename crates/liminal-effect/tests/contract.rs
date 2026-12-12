//! The effect contract: equal work has an equal id, the BLUT plan has the
//! shape BLUT's `PlanSpec` reads, and only current receipts are recorded.

use std::collections::BTreeMap;

use liminal_effect::{Attached, Declared, Receipt, Request, Status, attach, blut_plan};
use liminal_hir::{
    HirDocument, HirId, HirItem, HirItemKind, HirValue, SourceBasis, SourceMap, SourceRange,
};
use serde_json::json;

fn request(fen: &str) -> Request {
    Request::new(
        "chess.eval",
        format!("chess.position:{fen}"),
        json!({ "fen": fen, "depth": 12 }),
        Declared {
            determinism: "BitExact".to_owned(),
            effect: "Pure".to_owned(),
            partiality: "Atomic".to_owned(),
        },
        "chess.evaluation",
        "chess.evaluates",
    )
}

fn document(subjects: &[&str]) -> HirDocument {
    let basis = SourceBasis {
        source: liminal_id::SourceId::from_name("doc"),
        content_hash: liminal_id::ContentHash::of(b"doc"),
    };
    let items: Vec<HirItem> = subjects
        .iter()
        .enumerate()
        .map(|(index, subject)| HirItem {
            id: HirId(u32::try_from(index).unwrap()),
            range: SourceRange { start: 0, end: 3 },
            kind: HirItemKind::NodeConstruction {
                name: "chess.position".to_owned(),
            },
            attributes: BTreeMap::from([(
                "id".to_owned(),
                HirValue::String(format!("chess.position:{subject}")),
            )]),
            children: Vec::new(),
        })
        .collect();
    HirDocument {
        roots: items.iter().map(|item| item.id).collect(),
        items,
        source_map: SourceMap {
            basis: basis.clone(),
            annotations: Vec::new(),
        },
        basis,
    }
}

fn ok(request: &Request) -> Receipt {
    Receipt {
        request: request.id.clone(),
        status: Status::Ok,
        output: json!({ "score": { "cp": 31 }, "best": "e2e4", "pv": ["e2e4", "e7e5"] }),
        runner: "test".to_owned(),
    }
}

#[test]
fn equal_work_has_an_equal_id_and_different_work_does_not() {
    assert_eq!(request("a").id, request("a").id);
    assert_ne!(request("a").id, request("b").id);
    assert_eq!(request("a").id.len(), 64);
}

#[test]
fn the_blut_plan_is_one_stage_per_request_with_no_edges() {
    let requests = [request("a"), request("b")];
    let plan = blut_plan("demo", &requests).unwrap();
    assert_eq!(plan["version"], 1);
    assert_eq!(plan["name"], "demo");
    assert_eq!(plan["edges"], json!([]));
    assert_eq!(plan["nodes"].as_array().unwrap().len(), 2);
    assert_eq!(plan["nodes"][0]["stage"], "uci_eval");
    assert_eq!(
        plan["nodes"][0]["args"],
        json!({ "fen": "a", "depth": 12, "request": requests[0].id })
    );
    // Only the fields BLUT's `PlanSpec` and `SpecNode` accept.
    let keys: Vec<&String> = plan.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["edges", "name", "nodes", "version"]);

    let mut unknown = request("a");
    unknown.kind = "media.transcode".to_owned();
    assert!(blut_plan("demo", &[unknown]).is_err());
}

#[test]
fn a_result_becomes_a_node_related_to_its_subject() {
    let mut hir = document(&["a"]);
    let requests = [request("a")];
    let outcome = attach(&mut hir, &requests, &[ok(&requests[0])]);
    assert_eq!(
        outcome,
        Attached {
            recorded: 1,
            ..Attached::default()
        }
    );
    let node = &hir.items[1];
    assert!(
        matches!(&node.kind, HirItemKind::NodeConstruction { name } if name == "chess.evaluation")
    );
    assert_eq!(node.attributes["score.cp"], HirValue::Integer(31));
    assert_eq!(node.attributes["best"], HirValue::String("e2e4".to_owned()));
    assert_eq!(
        node.attributes["runner"],
        HirValue::String("test".to_owned())
    );
    assert!(matches!(
        &hir.items[2].kind,
        HirItemKind::RelationConstruction { kind, target: liminal_hir::HirReference::Resolved(HirId(0)), .. }
            if kind == "chess.evaluates"
    ));
    assert_eq!(hir.roots, [HirId(0), HirId(1)]);
}

#[test]
fn a_shared_subject_comes_before_an_author_node_with_its_id() {
    let mut hir = document(&["a", "a"]);
    hir.items[0].attributes.insert(
        liminal_hir::reserved::SHARED.to_owned(),
        HirValue::Bool(true),
    );
    let requests = [request("a")];
    let outcome = attach(&mut hir, &requests, &[ok(&requests[0])]);
    assert_eq!(outcome.recorded, 1);
    let relation = hir.items.last().unwrap();
    assert!(
        matches!(
            &relation.kind,
            HirItemKind::RelationConstruction {
                target: liminal_hir::HirReference::Resolved(HirId(0)),
                ..
            }
        ),
        "{:?}",
        relation.kind
    );
}

#[test]
fn only_receipts_for_work_the_document_asks_for_now_are_recorded() {
    let mut hir = document(&["a", "b"]);
    let requests = [request("a"), request("b")];
    let old = ok(&request("the position before an edit"));
    let failed = Receipt {
        status: Status::Failed,
        ..ok(&requests[1])
    };
    let outcome = attach(&mut hir, &requests, &[old, failed]);
    assert_eq!(
        outcome,
        Attached {
            recorded: 0,
            stale: 1,
            failed: 1,
            missing: 1,
            conflicting: 0,
        }
    );
    assert_eq!(hir.items.len(), 2);
}

/// Of two different receipts for one request the first is recorded and the
/// second is counted; a repeat of the same receipt is not a conflict.
#[test]
fn the_first_of_two_receipts_for_one_request_is_recorded() {
    let requests = [request("a")];
    let first = ok(&requests[0]);
    let second = Receipt {
        output: json!({ "score": { "mate": 0 } }),
        ..ok(&requests[0])
    };
    let mut hir = document(&["a"]);
    let outcome = attach(
        &mut hir,
        &requests,
        &[first.clone(), first.clone(), second.clone()],
    );
    assert_eq!(
        outcome,
        Attached {
            recorded: 1,
            stale: 0,
            failed: 0,
            missing: 0,
            conflicting: 1,
        }
    );
    let recorded = hir
        .items
        .iter()
        .find(|item| item.attributes.contains_key("score.cp"));
    assert!(recorded.is_some(), "the first receipt is recorded");
    assert!(
        hir.items
            .iter()
            .all(|item| !item.attributes.contains_key("score.mate"))
    );
    let (results, outcome) = liminal_effect::Results::new(&requests, &[second, first]);
    assert_eq!(outcome.conflicting, 1);
    let found = results
        .about("chess.position:a", "chess.evaluation")
        .expect("a result");
    assert_eq!(found.output["score"]["mate"], 0);
}
