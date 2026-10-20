---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7e5-7190-9879-8fc830d60965
role: work_order
jurisdiction: authored
order: 40
classification: internal
---

# Work Order

## Deliverables

1. At stage S5's build exit, run all seven D24.1 tests together from the fixed clean exit tree with zero skips, retries or filtered-out members; retain the conditional persisted-format branch without implicit activation; run `just ci` and `just gates` after the last fix; and report the suite packet's status unchanged beside that evidence (M24.1–M24.5). This is a build exit under ADR-0023: it claims no qualification, ratification or release.
2. In the unified pass (stage Q), complete every ADR-0020 mutation clause deferred verbatim by ADR-0021, together with HAQP-1a: at least 64 semantic mutants, at least eight per critical family, no operator over 25%, and 100% applicable nonduplicate nonequivalent kills. In that pass these thresholds are minimums for every family (SAS §3).
3. In the unified pass, independently review both-stage evidence and each exclusion proof through the pass's two blind reviews; judge findings by AM-17.20's severity bar, with exact-coordinate rulings under AM-17.19; reconcile just ci, just gates, amendment dispositions and exact inventory at the pass's base; present final suite ratification to Brian only after these prerequisites.

## Frozen Surfaces

M24 D24.1–D24.5 stay frozen. Accepted ADR-0021 overrode M24's circular introductory wording (AM-24.1); ADR-0023 and SAS GAP-009 now supersede that sequencing, and ADR-0021's definitions of HAQP-1a and HAQP-1b stand. The M17.6 GO (ADR-0024) authorizes building Phases 1–12 and qualifies, ratifies and releases nothing. The seven-test aggregate is a build exit in stage S5; HAQP-1b runs with HAQP-1a in the unified pass; final suite ratification follows that pass. Seven-test aggregate does not replace mutation work or ratify itself, and its build exit qualifies nothing. Source count predictions are historical, not permission to weaken checks.

Packet v2 stays byte-frozen at the dormant baseline, still `proposed`, `unratified`, `not-run`, stage `1a`. The packet gate `phase1_suite_packet_is_complete_and_unratified` keeps its exact `#[ignore]` attribute until the unified pass flips it (AM-17.6). The pass-entry ADR fixes packet v3, its families and its shards.

The complete source obligation is retained even when this summary does not repeat its field list. Any missing implementation, test or accepted amendment is a recorded prerequisite gap, not permission to narrow scope.

## Stage Responsibilities

| Stage | When | Source coordinate | Tier | Work |
|---|---|---|---|---|
| STAGE-001 | S5 build exit | M24.1 | T2 | Run the exact seven-test Phase 1 aggregate |
| STAGE-002 | S5 build exit | M24.2 | T1 | Verify the authored no-trigger migration branch |
| STAGE-003 | S5 build exit | M24.3 | T2 | Run the complete repository continuous lane after the last fix |
| STAGE-004 | S5 build exit | M24.4 | T4 | Reconcile the final Phase 1 meter |
| STAGE-008 | S5 build exit | M24.5 | T1 | Report suite authority separately from gate health at the S5 build exit |
| STAGE-005 | Unified pass (Q) | ADR-0021 HAQP-1b; ADR-0023 | T2 | Execute every frozen mutation clause with full rerun and exact exclusion proof |
| STAGE-006 | Unified pass (Q) | ADR-0020 §6; ADR-0021; ADR-0023 | T1 | Obtain independent blind review of both stages and verify every finding centrally |
| STAGE-007 | Unified pass (Q) | M24.5; ADR-0021; ADR-0023 | T1 | Report authority separately and present final suite ratification to Brian after both-stage qualification |

## Autonomy and Escalation

Executor kind and responsibility tier are orthogonal (execution protocol §7). A non-decision T1 stage is planned for the most capable agent under the highest scrutiny, independent second review and required human sign-off; this neither lowers its tier nor grants power to approve. Human executor assignments identify actual Brian-owned decisions or golden/baseline acceptance. An agent may prepare a decision request and record a decision actually received, but may not supply that decision, authorize work, ratify a suite or verify its own work.

T1 semantic, constitutional, golden/baseline and phase/release decisions remain Brian's; central/root review owns high-scrutiny reasoning and finding verification. T2 implementation remains centrally reviewed. T3/T4 agents may transcribe, run approved commands and check inventory within frozen scope. The source step's tier is retained; a mechanical executor cannot assume its decider's authority. Independent reviewers must record real identity and separation facts when selected; none are invented here.

During the build, model review runs only when Brian requests it; the unified pass keeps its two blind reviews from distinct model families, and human review and T1 decisions are unchanged (SAS §101, ADR-0023).

This draft authorizes no dispatch. After real authorization, stop on a frozen-API change, unresolved source conflict, missing qualifying evidence, locked-corpus access need or undeclared scope. Keep the dormant HAQP baseline and the retained campaign evidence untouched (GAP-008, as GAP-009 applies it); qualification-invalidating changes require a fresh eligible baseline and full rerun. No HAQP lane, standing lane, blind review or packet flip runs before the unified pass, which starts only when the use period's exit criteria hold and Brian calls it; a diagnostic dry run happens only on Brian's request (ADR-0023).

## Rollback

Use an isolated authorized implementation branch. Revert only this intervention's implementation changes when required; retain historical source bytes, raw campaign/qualification evidence and adverse findings. Supersede or amend any subsequently authorized Warrant rather than editing its immutable contract.
