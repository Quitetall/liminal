---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7df-7062-8c69-bd19f6e47bf5
role: work_order
jurisdiction: authored
order: 40
classification: internal
---

# Work Order

## Deliverables

1. Execute all seven D23.1 targets with at least 16 predeclared non-locked seeds each and sanitizer-enabled 31-minute campaigns: 217 target-minutes total.
2. Retain every minimized failure with exact hash/metadata and replay it through fuzz_regressions_stay_fixed.
3. Capture exactly 30 independent raw samples for each of seven D23.3 benchmarks on the recorded reference environment; obtain separate T1 baseline acceptance and enforce inclusive median +10% and p95 +15% limits.

Under ADR-0023 these are stage S5 build-exit evidence. M23 Algorithm 2 calls the 31-minute campaigns its qualification run, but they qualify nothing (ADR-0023 §7). Qualifying fuzz evidence comes from the unified pass at its own fixed base, where ADR-0020's thresholds are minimums for every family (SAS §3).

## Frozen Surfaces

Full M23 work order including AM-23.2 inventory: cst_parse, format_idempotent, canonical_round_trip, incremental_full_equivalence, html_render, graph_interchange_codec, ilrp_recovery. No locked-corpus access, post-failure exclusion, retry or implicit persisted-format activation.

The complete source obligation is retained even when this summary does not repeat its field list. Any missing implementation, test or accepted amendment is a recorded prerequisite gap, not permission to narrow scope.

Stage S5's per-dialect fuzz and bench gates do not widen or rename this inventory. It stays exactly the seven D23.1 targets and the seven D23.3 benchmarks, with M23's seed rule, sample count and thresholds. Changing any of them needs an explicit amendment, never a silent edit; it may proceed as proposed but must be ratified before S5 exits (ADR-0023 §8). The seven-target inventory itself rests on AM-23.2, which M23.md records only as the label "D23.1 (AM-23.2)", with no amendment text or status. ADR-0025, proposed, asks Brian to rule on it in its Table B before S0 exits (ADR-0023 §8), and the seven-target inventory stands or falls with that ruling.

## Stage Responsibilities

| Stage | Source coordinate | Tier | Work |
|---|---|---|---|
| STAGE-001 | M23.1 | T2 | Implement the seven frozen fuzz targets and seed manifest |
| STAGE-002 | M23.2 | T3 | Run the `cst_parse` sanitizer campaign |
| STAGE-003 | M23.3 | T3 | Run the `format_idempotent` sanitizer campaign |
| STAGE-004 | M23.4 | T3 | Run the `canonical_round_trip` sanitizer campaign |
| STAGE-005 | M23.5 | T3 | Run the `incremental_full_equivalence` sanitizer campaign |
| STAGE-006 | M23.6 | T3 | Run the `html_render` sanitizer campaign |
| STAGE-007 | M23.6a | T3 | Run the `graph_interchange_codec` sanitizer campaign |
| STAGE-008 | M23.6b | T3 | Run the `ilrp_recovery` sanitizer campaign |
| STAGE-009 | M23.7 | T2 | Replay committed minimized failures and flip the existing regression test |
| STAGE-010 | M23.8 | T2 | Implement the real Phase 1 cold-start benchmark |
| STAGE-011 | M23.9 | T2 | Implement the real Phase 1 memory benchmark |
| STAGE-012 | M23.10 | T2 | Implement the sampler, baseline verifier, and comparator recipes |
| STAGE-013 | M23.11 | T3 | Capture 30-sample candidate benchmark evidence |
| STAGE-014 | M23.12 | T1 | Accept the initial Phase 1 benchmark baseline after inspecting all samples |
| STAGE-015 | M23.13 | T2 | Enforce the frozen benchmark regression policy |
| STAGE-016 | M23.14 | T2 | Run the complete repository continuous lane after the last fix |
| STAGE-017 | M23.15 | T4 | Reconcile the milestone meter without activating migration |

All seventeen Warrant stages run inside roadmap stage S5. Under ADR-0023 §4, STAGE-009 un-ignores `fuzz_regressions_stay_fixed` in the commit that implements its replay, with recorded proof that the test fails when replay is broken. It may not flip while it passes only against the existing substrate (F-02). A false pass found in an active test is fixed before S5 exits (ADR-0023 §6). Milestone M1 feeds S5's build exit, which never claims qualification; milestone M2's independent evidence comes from the unified pass.

## Autonomy and Escalation

Executor kind and responsibility tier are orthogonal (execution protocol §7). A non-decision T1 stage is planned for the most capable agent under the highest scrutiny, independent second review and required human sign-off; this neither lowers its tier nor grants power to approve. Human executor assignments identify actual Brian-owned decisions or golden/baseline acceptance. An agent may prepare a decision request and record a decision actually received, but may not supply that decision, authorize work, ratify a suite or verify its own work.

T1 semantic, constitutional, golden/baseline and phase/release decisions remain Brian's; central/root review owns high-scrutiny reasoning and finding verification. T2 implementation remains centrally reviewed. T3/T4 agents may transcribe, run approved commands and check inventory within frozen scope. The source step's tier is retained; a mechanical executor cannot assume its decider's authority. Independent reviewers must record real identity and separation facts when selected; none are invented here. Per-commit model review is suspended by owner decision (ADR-0023 §11; SAS §101): model review runs when Brian requests it and as the unified pass's two blind reviews. Human review and T1 decisions are unchanged.

This draft authorizes no dispatch. After real authorization, stop on a frozen-API change, unresolved source conflict, missing required evidence, locked-corpus access need or undeclared scope. Keep the dormant HAQP baseline (packet v2, byte-frozen at its pinned commit) and all campaign evidence untouched (GAP-008 as GAP-009 applies it; LIM-SAS-RQ-020). Qualification-invalidating changes require a fresh eligible baseline and full rerun; under ADR-0023 that requalification happens in the unified pass (LIM-SAS-RQ-017).

## Rollback

Use an isolated authorized implementation branch. Revert only this intervention's implementation changes when required; retain historical source bytes, raw campaign/qualification evidence and adverse findings. Supersede or amend any subsequently authorized Warrant rather than editing its immutable contract.
