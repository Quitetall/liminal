//! Run a plan file written by `lim effects plan` and produce the receipts
//! file `lim compile --receipts` reads.
//!
//! Each node of the plan runs as its own one-node BLUT plan, in one job
//! directory, so every request is cached on its own: run the same plan
//! again and nothing is recomputed. A node that fails gets a `failed`
//! receipt; the others still run.
//!
//! The receipts format is Liminal's (`crates/liminal-effect`, version 1). It
//! is written here from its JSON shape, not from Liminal's types: the two
//! programs share files, not code.

use std::path::Path;

use anyhow::{Context, Result, bail};
use blut::framework::Registry;
use blut::framework::executor::{ExecCtx, execute_plan};
use blut::framework::plan_spec::PlanSpec;
use serde_json::{Value, json};

use crate::uci::Evaluation;

/// The receipts-file version this writes.
pub const RECEIPTS_VERSION: u32 = 1;

/// What a run did, besides the receipts.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RunSummary {
    /// Requests run.
    pub requests: usize,
    /// Requests answered from BLUT's cache.
    pub cached: usize,
    /// Requests that failed.
    pub failed: usize,
}

fn receipt(request: &str, status: &str, output: Value, runner: &str) -> Value {
    json!({ "request": request, "status": status, "output": output, "runner": runner })
}

/// Run every node of `plan` with BLUT in `job_dir` and return the receipts
/// file as JSON.
///
/// # Errors
///
/// Fails if the plan file is malformed, has edges or fan-outs (Liminal's
/// plans have neither), or names a stage this cookbook does not have.
pub async fn run_plan(
    registry: &Registry,
    plan: &Value,
    job_dir: &Path,
) -> Result<(Value, RunSummary)> {
    let spec: PlanSpec =
        serde_json::from_value(plan.clone()).context("the plan is not a BLUT plan file")?;
    if !spec.edges.is_empty() || !spec.expansions.is_empty() {
        bail!("a Liminal plan has independent nodes only: no edges and no fan-outs");
    }
    std::fs::create_dir_all(job_dir).with_context(|| format!("create {}", job_dir.display()))?;
    let runner = format!("BLUT {} cookbook liminal", blut_version());
    let mut summary = RunSummary::default();
    let mut receipts = Vec::with_capacity(spec.nodes.len());
    for (index, node) in plan["nodes"].as_array().into_iter().flatten().enumerate() {
        let request = node["args"]["request"]
            .as_str()
            .with_context(|| format!("node {index} has no `request` id"))?
            .to_owned();
        let single = json!({
            "name": format!("{}-{index}", spec.name),
            "nodes": [node],
            "edges": [],
            "version": spec.version,
        });
        let single: PlanSpec = serde_json::from_value(single)?;
        let compiled = single
            .compile(registry)
            .with_context(|| format!("node {index} of the plan"))?;
        summary.requests += 1;
        match execute_plan(compiled, ExecCtx::new(job_dir.to_path_buf())).await {
            Ok(result) => {
                summary.cached += result.n_cache_hits;
                let evaluation: Evaluation = result
                    .final_output
                    .context("the stage returned nothing")?
                    .into_typed()
                    .map_err(|error| anyhow::anyhow!("decode the stage output: {error}"))?;
                let runner = format!("{} via {runner}", evaluation.engine);
                let output = json!({
                    "score": evaluation.score(),
                    "pov": evaluation.pov,
                    "depth": evaluation.depth,
                    "best": evaluation.best,
                    "pv": evaluation.pv,
                    "engine": evaluation.engine,
                });
                receipts.push(receipt(&request, "ok", output, &runner));
            }
            Err(error) => {
                summary.failed += 1;
                let output = json!({ "reason": format!("{error:#}") });
                receipts.push(receipt(&request, "failed", output, &runner));
            }
        }
    }
    let file = json!({ "version": RECEIPTS_VERSION, "receipts": receipts });
    Ok((file, summary))
}

fn blut_version() -> &'static str {
    // The engine version this cookbook is pinned to (Cargo.toml).
    "0.2.0-alpha.2"
}
