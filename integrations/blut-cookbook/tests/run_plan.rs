//! The cookbook against plan files shaped like `lim effects plan` output.

use blut_cookbook_liminal::receipts::run_plan;
use blut_cookbook_liminal::registry;
use serde_json::{Value, json};

fn plan(nodes: &[(&str, &str, u32)]) -> Value {
    let nodes: Vec<Value> = nodes
        .iter()
        .map(|(fen, request, depth)| {
            json!({ "stage": "uci_eval", "args": { "fen": fen, "depth": depth, "request": request } })
        })
        .collect();
    json!({ "name": "liminal-test", "nodes": nodes, "edges": [], "version": 1 })
}

fn have_stockfish() -> bool {
    std::process::Command::new("stockfish")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .spawn()
        .map(|mut child| {
            let _ = child.kill();
            let _ = child.wait();
        })
        .is_ok()
}

#[test]
fn the_cookbook_offers_the_stage_liminal_names() {
    let registry = registry();
    assert!(registry.find_erased_stage("uci_eval").is_some());
    assert!(registry.find_erased_stage("media.transcode").is_none());
}

#[tokio::test]
async fn a_plan_with_edges_or_an_unknown_stage_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut with_edge = plan(&[("8/8/8/8/8/8/8/K6k w - - 0 1", "a", 1); 2]);
    with_edge["edges"] = json!([[0, 1]]);
    assert!(run_plan(&registry(), &with_edge, dir.path()).await.is_err());
    let mut unknown = plan(&[("8/8/8/8/8/8/8/K6k w - - 0 1", "a", 1)]);
    unknown["nodes"][0]["stage"] = json!("media.transcode");
    assert!(run_plan(&registry(), &unknown, dir.path()).await.is_err());
}

#[tokio::test]
async fn a_bad_request_gets_a_failed_receipt_and_the_rest_still_run() {
    if !have_stockfish() {
        eprintln!("skipped: no `stockfish` on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let plan = plan(&[
        ("not a position", "bad", 4),
        ("6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1", "good", 4),
    ]);
    let (receipts, summary) = run_plan(&registry(), &plan, dir.path()).await.unwrap();
    assert_eq!((summary.requests, summary.failed), (2, 1));
    assert_eq!(receipts["receipts"][0]["status"], "failed");
    assert_eq!(receipts["receipts"][1]["status"], "ok");
}

/// The receipts file has exactly the shape Liminal's `liminal-effect`
/// version 1 reads, a second run comes from BLUT's cache, and its receipts
/// are byte-identical.
#[tokio::test]
async fn receipts_match_liminals_format_and_a_rerun_is_cached() {
    if !have_stockfish() {
        eprintln!("skipped: no `stockfish` on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let plan = plan(&[
        ("6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1", "mate-in-one", 8),
        ("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", "start", 8),
    ]);
    let (first, summary) = run_plan(&registry(), &plan, dir.path()).await.unwrap();
    assert_eq!((summary.requests, summary.cached, summary.failed), (2, 0, 0));

    let keys = |value: &Value| -> Vec<String> {
        value.as_object().unwrap().keys().cloned().collect()
    };
    assert_eq!(keys(&first), ["receipts", "version"]);
    assert_eq!(first["version"], 1);
    let mate = &first["receipts"][0];
    assert_eq!(keys(mate), ["output", "request", "runner", "status"]);
    assert_eq!(mate["request"], "mate-in-one");
    assert_eq!(mate["status"], "ok");
    assert_eq!(mate["output"]["score"], json!({ "mate": 1 }));
    assert_eq!(mate["output"]["best"], "d1d8");
    assert!(mate["runner"].as_str().unwrap().contains("via BLUT"));

    let (second, summary) = run_plan(&registry(), &plan, dir.path()).await.unwrap();
    assert_eq!(summary.cached, 2);
    assert_eq!(first, second);
}
