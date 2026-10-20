---
schema: oh.war/atom/v1
warrant_uuid: 01a1589d-deb6-713e-892c-61bda6dcc8b8
role: intent
jurisdiction: authored
order: 10
classification: internal
---

# Intent

## Problem

Liminal's suite has never been qualified. M17.5's HAQP-1a began on 2026-07-21 and ran through 26 archived lanes, from 2026-09-05 to 2026-10-07, without passing. AM-17.15 recorded 138 defects across twenty-three lanes, mostly in the qualifier itself. Mutation had already moved from HAQP-1a to HAQP-1b at M24, because a suite that has not been written cannot be mutation-tested (ADR-0021, as ADR-0023 recalls it).

The gap shows in three places:

- `conformance/haqp/packet.json` is still `proposed`, `unratified`, `not-run`, stage `1a`;
- `phase1_suite_packet_is_complete_and_unratified` in `conformance/tests/phase0.rs` keeps its exact `#[ignore]` attribute, and ADR-0024's table shows it `DEFERRED (ADR-0023)`;
- `just gates` reports `Phase 0 M17: 1 deferred`.

Under ADR-0023 nothing is qualified, ratified or released until one pass qualifies the whole system. No record yet fixes that pass's profile, its scope or how it reaches its one verdict.

## Desired Outcome

After the use period's exit criteria hold and Brian calls the pass (LIM-SAS-RQ-025; LIM-WAR-0015), one pass qualifies the whole system:

- it runs on one fixed clean base, in shards that each fit the eight-hour ceiling, and aggregates them to one verdict;
- HAQP-1a and HAQP-1b run together, and every family meets ADR-0020's thresholds as minimums (SAS §3);
- two blind adversarial reviews from distinct model families attack it, AM-17.20's bar classes every verified finding, and no S1 is left unresolved;
- S2 findings are fixed before Brian ratifies the affected phase and S3 findings in a batch afterwards, on the timing the pass-entry ADR settles (see Basis, A-007);
- every shard reruns in full after the last verified defect is fixed;
- the pass flips the packet gate (M17.5) and delivers the suite for Brian's review (M17.9);
- Brian then ratifies phase by phase, each ratification a separate decision.

A reader can check each item against the pass's records: the base, the shard manifests and timings, the per-family evidence, the review records and the findings record.

## Non-goals

- No pin or release. LIM-WAR-0010 (pins), LIM-WAR-0011 (parity) and LIM-WAR-0012 (release) follow the pass, and each release needs Brian's separate decision (SAS §100).
- No ratification. That is Brian's decision; this Warrant delivers the evidence for it.
- No change to a threshold, a golden, AM-17.20's classes or AM-17.19's ruling scope.
- No say in when the use period ends (LIM-SAS-RQ-025; LIM-WAR-0015).
- No new corpus access. The held-out corpus stays protected.

## SAS and Roadmap Traceability

`sas://LIM-SAS-RQ-026`; `roadmap://LIM-PHASE-0/unified-pass`. Contribution is partial: this proposal never claims to fulfill the complete SAS.

LIM-SAS-RQ-005 and RQ-012 keep their text and are delivered by this pass (SAS GAP-009). The parts of the pass that discharge them are recorded in their own Warrants: M17.5 and M17.9 in LIM-WAR-0001, and HAQP-1b with its review and ratification in LIM-WAR-0008.

The pass covers every phase, so no single phase reference fits, and OpenWarrant's roadmap grammar has no stage keyword. The reference names Phase 0, as the other program Warrants recorded in stage S0 do. The pass also delivers Phase 0's two open steps, M17.5 and M17.9 (SAS §98).
