---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7d1-7081-b846-87cd85197403
role: work_order
jurisdiction: authored
order: 40
classification: internal
---

# Work Order

## Deliverables

1. Provide one Formatter implementation retaining each source dialect and semantic graph.
2. Implement ordered all-Holder preflight and per-file atomic fmt replacement with exact partial-failure reporting; extend read-only check and expand through the same pipeline.
3. Prove idempotence, malformed-region retention, CLI bytes, error ordering and actual inventory reconciliation under all accepted M20 amendments.
4. Un-ignore `formatter_idempotence_law_holds` at M20.3 (STAGE-003), the frozen step that removes its ignore and implements the last of what it asserts, the exact CLI output; M20.1 runs it with `--run-ignored ignored-only`, as frozen. Record in the flipping commit proof that the gate fails when that feature is broken. It may not be flipped while it passes only against the existing substrate (ADR-0023 §4; F-02).

## Frozen Surfaces

M20 Frozen surfaces and D20.0–D20.7; sound lim check emits byte-empty stdout/stderr; expand emits M19 JSON and one LF; no workspace transaction is claimed for per-file writes.

The complete source obligation is retained even when this summary does not repeat its field list. Any missing implementation, test or accepted amendment is a recorded prerequisite gap, not permission to narrow scope.

Under ADR-0023, stages S1–S4 come before S5. S1 is planned to rework the shared compiler spine, including routing `check`, `fmt` and `expand` through the dialect registry. The debug JSON kind migration is not S1 work: the stage index decides it at S5's entry, through a Phase 1 amendment that Brian ratifies, as LIM-WAR-0003 records. A change to any surface frozen here still needs an accepted amendment, and that earlier work does not by itself deliver M20.

## Stage Responsibilities

| Stage | Source coordinate | Tier | Work |
|---|---|---|---|
| STAGE-001 | M20.1 | T2 | Implement the single CST-backed formatter and fold valid, malformed, semantic-preservation, and double-format assertions into the existing gate |
| STAGE-002 | M20.2 | T2 | Add `lim fmt` with ordered preflight and per-file atomic replacement |
| STAGE-003 | M20.3 | T2 | Extend `lim check` and add `lim expand` through the same pipeline |
| STAGE-004 | M20.4 | T4 | Reconcile the milestone meter |

These are this Warrant's own stages; all four run inside roadmap stage S5. They close with S5's build exit (ADR-0023 §7): a demo transcript on real data, gating tests flipped with fail-proof, a `just ci` receipt and the predicted `just gates` delta, accepted goldens and ADRs, roadmap actuals and Brian's acknowledgement. That exit never claims qualification, ratification or release. Within S5, a false pass found in this Warrant's active gate is fixed before the stage exits (ADR-0023 §6). A Liminal-authored golden may land provisional but must be accepted by the exit, and no amendment may survive the exit unratified (ADR-0023 §8).

## Autonomy and Escalation

Executor kind and responsibility tier are orthogonal (execution protocol §7). A non-decision T1 stage is planned for the most capable agent under the highest scrutiny, independent second review and required human sign-off; this neither lowers its tier nor grants power to approve. Human executor assignments identify actual Brian-owned decisions or golden/baseline acceptance. An agent may prepare a decision request and record a decision actually received, but may not supply that decision, authorize work, ratify a suite or verify its own work.

T1 semantic, constitutional, golden/baseline and phase/release decisions remain Brian's; central/root review owns high-scrutiny reasoning and finding verification. T2 implementation remains centrally reviewed. T3/T4 agents may transcribe, run approved commands and check inventory within frozen scope. The source step's tier is retained; a mechanical executor cannot assume its decider's authority. Independent reviewers must record real identity and separation facts when selected; none are invented here.

This draft authorizes no dispatch. After real authorization, stop on a frozen-API change, unresolved source conflict, missing required evidence, locked-corpus access need or undeclared scope. No qualifying evidence exists before the unified pass, and no step here claims any. Keep the campaign checkout and evidence untouched, and the dormant HAQP baseline as pinned (GAP-008, LIM-SAS-RQ-020). A change that invalidates the unified pass's eligibility requires a fresh base and a full rerun (LIM-SAS-RQ-017).

## Rollback

Use an isolated authorized implementation branch. Revert only this intervention's implementation changes when required; retain historical source bytes, raw campaign/qualification evidence and adverse findings. Supersede or amend any subsequently authorized Warrant rather than editing its immutable contract.
