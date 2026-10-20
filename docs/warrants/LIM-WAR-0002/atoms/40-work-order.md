---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7c9-7f31-9cc2-098f7d32db3e
role: work_order
jurisdiction: authored
order: 40
classification: internal
---

# Work Order

## Deliverables

1. Implement the frozen Utf8HolderView/SourceBasis source-loading and slicing contract and exact ropey/rowan dependencies.
2. Implement the Liminal-owned, bounded lossless error-tolerant CST and exact emitter for every constrained frontend construct in D18.6.
3. Activate only authorized M18 gates and reconcile all existing M18 milestone coverage, malformed-source law, just ci and named-test deltas.

Under ADR-0023 these are delivered in stage S5 of the roadmap's stage index, under M18's unchanged frozen text. The exit is a build exit (ADR-0023 §7; LIM-SAS-RQ-019): a demo transcript on real data; the gate flipped with recorded fail-proof; a `just ci` receipt and the predicted `just gates` delta; any goldens and ADRs accepted; roadmap actuals recorded; and Brian's acknowledgement. A build exit never claims qualification, ratification or release. M18's HAQP evidence comes from the unified pass, which runs HAQP-1a and HAQP-1b together.

## Frozen Surfaces

M18 Frozen surfaces, D18.1–D18.6, full Data schemas and Algorithms; rowan stays private; maximum source bytes, nesting 256 and errors 1024 retain their exact typed-bound behavior. They stay frozen whichever stage touches them: stage S1 builds the dialect contract alongside them, not in their place.

The complete source obligation is retained even when this summary does not repeat its field list. Any missing implementation, test or accepted amendment is a recorded prerequisite gap, not permission to narrow scope. During the build an amendment may proceed as proposed, but none may survive the stage S5 exit unratified (ADR-0023 §8).

## Stage Responsibilities

STAGE-001 to STAGE-006 are this Warrant's steps M18.1–M18.6, not roadmap stages. Stage S1, under its own Warrant, builds the dialect contract (LIM-SAS-RQ-021) and the compact dialect against the M18 D-clauses; that work feeds these steps, and counts toward them only through the evidence this Warrant records at its stage S5 build exit. The gate is un-ignored in the commit that implements its feature, with recorded proof that it fails when that feature is broken, and never while it passes only against the existing substrate (ADR-0023 §4; F-02).

| Stage | Source coordinate | Tier | Work |
|---|---|---|---|
| STAGE-001 | M18.1 | T4 | Pin `ropey = "=1.6.1"` and `rowan = "=0.16.1"` in the workspace and consuming crates |
| STAGE-002 | M18.2 | T3 | Implement `SourceBasis`, `Utf8HolderView`, and fail-closed loading exactly as specified |
| STAGE-003 | M18.3 | T2 | Implement the bounded Liminal-owned rowan language, coarse scan, parser, recovery, and exact emitter |
| STAGE-004 | M18.4 | T2 | Fill and flip only the existing malformed-source gate |
| STAGE-005 | M18.5 | T3 | Run full repository verification |
| STAGE-006 | M18.6 | T4 | Close milestone |

## Autonomy and Escalation

Executor kind and responsibility tier are orthogonal (execution protocol §7). A non-decision T1 stage is planned for the most capable agent under the highest scrutiny, independent second review and required human sign-off; this neither lowers its tier nor grants power to approve. Human executor assignments identify actual Brian-owned decisions or golden/baseline acceptance. An agent may prepare a decision request and record a decision actually received, but may not supply that decision, authorize work, ratify a suite or verify its own work.

T1 semantic, constitutional, golden/baseline and phase/release decisions remain Brian's; central/root review owns high-scrutiny reasoning and finding verification. T2 implementation remains centrally reviewed. T3/T4 agents may transcribe, run approved commands and check inventory within frozen scope. The source step's tier is retained; a mechanical executor cannot assume its decider's authority. Independent reviewers must record real identity and separation facts when selected; none are invented here. Per-commit model review is suspended by owner decision (SAS §101; ADR-0023 §11): model review runs on Brian's request and as the unified pass's two blind reviews, and human review and T1 decisions are unchanged.

This draft authorizes no dispatch. Work starts only after real authorization, and no earlier than stage S5's entry packet. Once started, stop on a frozen-API change, unresolved source conflict, missing required evidence, locked-corpus access need or undeclared scope. The GO under ADR-0023 (ADR-0024) authorizes building M18 once ADR-0023 is in effect; it does not authorize this Warrant. A false pass found in an active test is fixed before stage S5 exits (ADR-0023 §6). Keep the dormant HAQP baseline and all campaign evidence untouched (LIM-SAS-RQ-020; GAP-008 now applies to the dormant baseline). In the unified pass, qualification-invalidating changes still require a fresh eligible baseline and full rerun (LIM-SAS-RQ-017).

## Rollback

Use an isolated authorized implementation branch. Revert only this intervention's implementation changes when required; retain historical source bytes, raw campaign/qualification evidence and adverse findings. Supersede or amend any subsequently authorized Warrant rather than editing its immutable contract.
