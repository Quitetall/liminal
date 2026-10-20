---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7d6-72e3-a81a-51f22a1ec521
role: work_order
jurisdiction: authored
order: 40
classification: internal
---

# Work Order

## Deliverables

1. Create backends/html as liminal-html with frozen role mapping, escaping table and full framing.
2. Produce deterministic source-ordered minimal block patches; compare independent patch application with a separately invoked fresh render.
3. Submit exact full-output snapshots to Brian for T1 acceptance by the stage S5 exit; activate only the two named render gates, at STAGE-004 after both features have landed and with recorded fail-proof, and preserve inventory.

## Frozen Surfaces

M22 Frozen surfaces and D22.1–D22.7, exact HtmlPatch fields and framing; no Pandoc, trusted raw HTML, hidden Basis reads or browser runtime.

The complete source obligation is retained even when this summary does not repeat its field list. Any missing implementation, test or accepted amendment is a recorded prerequisite gap, not permission to narrow scope. Under ADR-0023, work may proceed on a proposed amendment during stage S5, but no amendment may survive the stage exit unratified, and assertion edits are never batched.

## Stage Responsibilities

| Stage | Source coordinate | Tier | Work |
|---|---|---|---|
| STAGE-001 | M22.1 | T2 | Create `liminal-html` and implement the closed role mapping and exact escaping/framing rules |
| STAGE-002 | M22.2 | T1 | Render every full fixture, independently inspect hostile escaping, and accept exact snapshots |
| STAGE-003 | M22.3 | T2 | Implement Basis-bound block patches and independent patch application |
| STAGE-004 | M22.4 | T2 | Remove only the two named ignores and run both gates normally |
| STAGE-005 | M22.5 | T4 | Reconcile the Phase 1 implementation meter |

Under ADR-0023 these stages run in stage S5, the Phase 1 product scope, which builds the `backends/html` crate with incremental patches. AM-17.21 lifts the Phase 1 test quarantine. M22's frozen steps keep both gates ignored while M22.2 and M22.3 implement their features, running them with `--run-ignored ignored-only`, and STAGE-004 (M22.4) removes the two named ignores and runs both gates normally. The ignores are removed only after both features have landed, never while a gate passes only against the existing substrate (F-02), and the commit that removes them records proof that each gate fails when its feature is broken. ADR-0023 §4 un-ignores a test in the commit that implements its feature; the difference from M22's frozen step order is an explicit gap for Brian (see Basis, Assumptions). STAGE-002's snapshots are Liminal-authored goldens: they may land as provisional in the golden ledger, and Brian must accept them by the stage S5 exit. Milestone M1 feeds that stage's build exit, which never claims qualification; milestone M2's independent evidence comes from the unified pass.

## Autonomy and Escalation

Executor kind and responsibility tier are orthogonal (execution protocol §7). A non-decision T1 stage is planned for the most capable agent under the highest scrutiny, independent second review and required human sign-off; this neither lowers its tier nor grants power to approve. Human executor assignments identify actual Brian-owned decisions or golden/baseline acceptance. An agent may prepare a decision request and record a decision actually received, but may not supply that decision, authorize work, ratify a suite or verify its own work.

T1 semantic, constitutional, golden/baseline and phase/release decisions remain Brian's; central/root review owns high-scrutiny reasoning and finding verification. T2 implementation remains centrally reviewed. T3/T4 agents may transcribe, run approved commands and check inventory within frozen scope. The source step's tier is retained; a mechanical executor cannot assume its decider's authority. Independent reviewers must record real identity and separation facts when selected; none are invented here. Per-commit model review is suspended by owner decision (ADR-0023, SAS §101); model review runs when Brian requests it and as the unified pass's two blind reviews. Human review and T1 decisions are unchanged.

This draft authorizes no dispatch. After real authorization, stop on a frozen-API change, unresolved source conflict, missing required evidence, locked-corpus access need or undeclared scope. Keep the dormant HAQP baseline, packet v2 and the campaign evidence untouched (GAP-008 as applied by GAP-009; LIM-SAS-RQ-020); in the unified pass, qualification-invalidating changes require a fresh eligible baseline and full rerun.

## Rollback

Use an isolated authorized implementation branch. Revert only this intervention's implementation changes when required; retain historical source bytes, raw campaign/qualification evidence and adverse findings. Supersede or amend any subsequently authorized Warrant rather than editing its immutable contract.
