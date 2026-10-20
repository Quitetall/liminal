---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7c3-7f23-a3f8-24423e27a11b
role: work_order
jurisdiction: authored
order: 40
classification: internal
---

# Work Order

## Deliverables

ADR-0023 splits this work between stage S0 and the unified pass (stage Q); AM-17.21 records the split in M17. M17.5 and M17.9 move to the pass because ADR-0023 qualifies once, on the built and used system, instead of measuring a plan for code that does not exist yet.

1. Preserve the M17.5 campaign checkout and retain its final source commit, tree, raw artifacts and hashes, with all lane, review and campaign evidence, as history. GAP-009 applies GAP-008's preservation to the dormant baseline. Assess eligibility before reusing any of it in the pass.
2. Done in stage S0 under AM-17.21:
   - Brian gave the separate M17.6 decision on 2026-10-20: GO under ADR-0023. ADR-0024 records it. Its final-gate table shows 17 PASS and the packet gate `DEFERRED (ADR-0023)`, and `phase0_go_no_go_adr_recorded` is un-ignored and passes.
   - M17.7: `just ci` passed all 18 merge gates, with retries disabled, on clean source commit `68b629c82ddd54988d24187c7174f7beee3610f8`, the tree that records ADR-0024. The receipt is `docs/execution/reviews/2026-10-20-merge-nXSsI5NC/receipt.json`; it records `qualification_established: false`.
   - M17.8: on that tree `just gates` reads 709 active, `Phase 0 M17: 1 deferred` and 46 total deferred, matching ADR-0024's results table.
3. Still due in stage S0: reconcile the Phase 0 amendment ledger. ADR-0025, the follow-up that ADR-0023 and ADR-0024 name, is recorded as proposed. It closes the ledger only once Brian has ruled on every row of its Table B and accepted it; until then the ledger stays open, and S0 cannot exit (ADR-0023 §8).
4. In the unified pass, complete HAQP-1a from the pass's fixed clean base, including every accepted ADR-0020 obligation except §3's mutation clauses. ADR-0021 assigns those clauses to HAQP-1b, which runs in the same pass; gate canaries remain HAQP-1a evidence.
5. In the pass, obtain two fresh blind adversarial passes from distinct model families, verify each finding at its cited coordinate, judge it by AM-17.20's severity bar, fix verified defects and rerun in full after the last verified defect.
6. In the pass, produce the proposed, unratified stage-1a packet and flip the packet gate (M17.5); the meter's `Phase 0 M17: 1 deferred` clears with that flip (ADR-0024). Then deliver the proposed suite for Brian's adversarial review (M17.9).

## Frozen Surfaces

ADR-0020 thresholds, which apply in the pass as minimums for every family, and ADR-0021's definitions of stages 1a and 1b (ADR-0023 supersedes only its sequencing); exact parent/tree eligibility and allowed metadata-child changes; no Phase 1 authorization, qualification or suite ratification inferred from tests. The GO authorizes building only. AM-17.8 defines registrable reconciliation boundaries without weakening registry/source equality.

Until the pass:

- `phase1_suite_packet_is_complete_and_unratified` keeps its exact `#[ignore]` attribute (AM-17.6);
- packet v2 stays byte-frozen at the dormant baseline, still `proposed`, `unratified`, `not-run`, stage `1a` (ADR-0023 §3);
- no HAQP lane, standing lane, blind review or packet flip runs, and diagnostic dry runs happen only on Brian's request (ADR-0023 §2).

The complete source obligation is retained even when this summary does not repeat its field list. Any missing implementation, test or accepted amendment is a recorded prerequisite gap, not permission to narrow scope.

## Stage Responsibilities

| Stage | Source coordinate | Tier | Where and state | Work |
|---|---|---|---|---|
| STAGE-001 | M17.5 | T1 | Unified pass; open | Complete HAQP-1a, independently verify fresh blind findings, produce the proposed packet and flip the packet gate |
| STAGE-002 | M17.6 | T1 | Stage S0; done under AM-17.21 (ADR-0024) | Obtain user GO/NO-GO on Phase 0, record the next free accepted ADR, and flip its gate |
| STAGE-003 | M17.7 | T1 | Stage S0; done under AM-17.21 (receipt above) | Run full repository verification |
| STAGE-004 | M17.8 | T4 | Stage S0; done under AM-17.21 (meter above) | Reconcile final meter |
| STAGE-005 | M17.9 | T1 | Unified pass; open | Deliver the proposed suite for Brian's adversarial review; the GO is already recorded separately (ADR-0024), and final suite ratification follows the pass, phase by phase |

## Autonomy and Escalation

Executor kind and responsibility tier are orthogonal (execution protocol §7). A non-decision T1 stage is planned for the most capable agent under the highest scrutiny, independent second review and required human sign-off; this neither lowers its tier nor grants power to approve. Human executor assignments identify actual Brian-owned decisions or golden/baseline acceptance. An agent may prepare a decision request and record a decision actually received, but may not supply that decision, authorize work, ratify a suite or verify its own work.

T1 semantic, constitutional, golden/baseline and phase/release decisions remain Brian's; central/root review owns high-scrutiny reasoning and finding verification. T2 implementation remains centrally reviewed. T3/T4 agents may transcribe, run approved commands and check inventory within frozen scope. The source step's tier is retained; a mechanical executor cannot assume its decider's authority. Independent reviewers must record real identity and separation facts when selected; none are invented here. Under SAS §101 per-commit model review is suspended by owner decision: model review runs on Brian's request and as the pass's two blind reviews, and human review and T1 decisions are unchanged (ADR-0023 §11).

This draft authorizes no dispatch. After real authorization, stop on a frozen-API change, unresolved source conflict, missing qualifying evidence, locked-corpus access need or undeclared scope. Keep the campaign checkout and its evidence untouched; GAP-009 applies GAP-008's preservation to the dormant baseline. In the pass, qualification-invalidating changes require a fresh eligible base and full rerun.

## Rollback

Use an isolated authorized implementation branch. Revert only this intervention's implementation changes when required; retain historical source bytes, raw campaign/qualification evidence and adverse findings. Supersede or amend any subsequently authorized Warrant rather than editing its immutable contract.
