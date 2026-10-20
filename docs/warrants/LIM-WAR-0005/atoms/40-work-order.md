---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7d3-7772-84b2-e3576e7e6073
role: work_order
jurisdiction: authored
order: 40
classification: internal
---

# Work Order

## Deliverables

1. Use exact Salsa 0.28.0 with default features disabled privately behind the frozen IncrementalCompiler seam.
2. Implement explicit source/Basis dependencies and deterministic queries without effects or hidden global inputs.
3. Prove incremental/full equivalence through the independent full compiler, diagnostics and M22 HTML when available; audit relevant and irrelevant component invalidation.
4. Un-ignore `incremental_equals_full_compile_law_holds` only after its feature has landed, with recorded proof in the flipping commit that it fails when the incremental path is broken. It may not be flipped while it passes only against the existing substrate (ADR-0023 §4; F-02). DG21.1 records that it does so today: the Phase 0 `ParagraphCompiler` satisfies it by construction. M21's frozen steps implement the incremental path at M21.3, which runs the gate with `--run-ignored ignored-only`, and remove its ignore at M21.4 (STAGE-004); how that order meets ADR-0023 §4 is an explicit gap for Brian (see Basis, Assumptions).

## Frozen Surfaces

M21 Frozen surfaces and D21.1–D21.7; independent full path cannot share incremental cache, changed-key set or expected-output builder; no persisted query database, daemon or new concurrency.

The complete source obligation is retained even when this summary does not repeat its field list. Any missing implementation, test or accepted amendment is a recorded prerequisite gap, not permission to narrow scope.

## Stage Responsibilities

| Stage | Source coordinate | Tier | Work |
|---|---|---|---|
| STAGE-001 | M21.1 | T4 | Add the exact private Salsa dependency wiring |
| STAGE-002 | M21.2 | T2 | Implement explicit source/Basis inputs and the fresh-database full oracle behind Liminal interfaces |
| STAGE-003 | M21.3 | T2 | Implement the incremental path and fold equality, invalidation, stale-Basis, malformed, and replay matrices into the existing gate |
| STAGE-004 | M21.4 | T2 | Remove only this gate's ignore and rerun it normally |
| STAGE-005 | M21.5 | T4 | Reconcile the milestone meter |

These are this Warrant's own stages; all five run inside roadmap stage S5. They close with S5's build exit (ADR-0023 §7): a demo transcript on real data, gating tests flipped with fail-proof, a `just ci` receipt and the predicted `just gates` delta, accepted goldens and ADRs, roadmap actuals and Brian's acknowledgement. That exit never claims qualification, ratification or release. Within S5, a false pass found in this Warrant's active gate is fixed before the stage exits (ADR-0023 §6). When work stops for a needed amendment, the amendment may be recorded as proposed and work may then continue (AM-17.16), except that a change to a threshold, denominator, golden, qualification stage, or the freeze and termination rules halts until Brian decides. No amendment may survive the exit unratified, and assertion edits are never batched (ADR-0023 §8).

## Autonomy and Escalation

Executor kind and responsibility tier are orthogonal (execution protocol §7). A non-decision T1 stage is planned for the most capable agent under the highest scrutiny, independent second review and required human sign-off; this neither lowers its tier nor grants power to approve. Human executor assignments identify actual Brian-owned decisions or golden/baseline acceptance. An agent may prepare a decision request and record a decision actually received, but may not supply that decision, authorize work, ratify a suite or verify its own work.

T1 semantic, constitutional, golden/baseline and phase/release decisions remain Brian's; central/root review owns high-scrutiny reasoning and finding verification. T2 implementation remains centrally reviewed. T3/T4 agents may transcribe, run approved commands and check inventory within frozen scope. The source step's tier is retained; a mechanical executor cannot assume its decider's authority. Independent reviewers must record real identity and separation facts when selected; none are invented here.

This draft authorizes no dispatch. After real authorization, stop on a frozen-API change, unresolved source conflict, missing required evidence, locked-corpus access need or undeclared scope. No qualifying evidence exists before the unified pass, and no step here claims any. Keep the campaign checkout and evidence untouched, and the dormant HAQP baseline as pinned (GAP-008 as applied by GAP-009; LIM-SAS-RQ-020). In the unified pass, a change that invalidates eligibility requires a fresh eligible baseline and a full rerun (LIM-SAS-RQ-017).

## Rollback

Use an isolated authorized implementation branch. Revert only this intervention's implementation changes when required; retain historical source bytes, raw campaign/qualification evidence and adverse findings. Supersede or amend any subsequently authorized Warrant rather than editing its immutable contract.
