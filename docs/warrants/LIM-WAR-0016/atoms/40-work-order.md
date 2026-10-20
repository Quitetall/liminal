---
schema: oh.war/atom/v1
warrant_uuid: 01a1589d-deb6-713e-892c-61bda6dcc8b8
role: work_order
jurisdiction: authored
order: 40
classification: internal
---

# Work Order

## Scope

This Warrant touches:

- the qualification instrument, generalized for the pass during the use period;
- the pass-entry ADR's profile: packet v3, its families and its shards;
- the pass's runs, blind reviews, findings and fixes on one base;
- the packet gate's flip and the delivery of the suite for review;
- the evidence each phase's ratification needs.

It leaves alone:

- packet v2, byte-frozen as history at the dormant baseline;
- the held-out corpus, which stays protected, with no new access permission;
- ratification, pins and releases: Brian's decisions, and the work of LIM-WAR-0010 to LIM-WAR-0012.

## Deliverables

1. **Preparation, during the use period** (ADR-0023, Follow-ups). The instrument is generalized for the pass:
   - closed constants become digest-bound registries;
   - censuses cover the whole workspace;
   - the pass learns to shard and aggregate.

   Packet v3 is predeclared with its families. Shards are dry-run only at Brian's request (ADR-0023 §2).
2. **The pass-entry ADR,** accepted by Brian, fixing packet v3, its families, and shards that each fit the eight-hour ceiling (ADR-0023 §9; SAS §3). The plan at stage S0 expects about 16 families, one or more per phase and one per dialect group; the ADR decides.
3. **The pass,** on one fixed clean base, after Brian's call (LIM-SAS-RQ-025; LIM-WAR-0015). HAQP-1a and HAQP-1b run together over the whole system, with ADR-0021's stage definitions. Every threshold of SAS §3 applies as a minimum for every family:
   - a fixed clean source commit and tree, two execution lanes, a full rerun after the last verified defect, and exact command, toolchain, seed and artifact provenance;
   - bidirectional requirement/test coverage, with positive, negative, adversarial, Basis/provenance, replay and applicable fault/recovery evidence;
   - at least 64 semantic mutants; at least eight per critical family; no operator above 25%; 100% applicable nonduplicate nonequivalent kills. One survivor blocks. Exclusions need proof and the concurrence of both reviews. The mutation clauses execute in this pass;
   - gate canaries, which remain HAQP-1a evidence and run in the same pass;
   - five families, each with at least 100,000 accepted deterministic generated cases, a discard rate of at most 1%, independent metamorphic evidence, a 30-minute sanitizer fuzz campaign and at least 16 predeclared seeds; at least 150 target-minutes in total. The existing stricter packet inventory survives;
   - independent oracles; exhaustive registered reconciliation crash boundaries, injected before and after, with recovery repeated twice; runtime/registry equality. ADR-0021's explicit reconciliation-boundary criterion is kept and never broadened into a claim about every durable write;
   - two blind adversarial passes (item 4) and the eight-hour ceiling per shard (item 2);
   - fully coordinated residual risks, protected held-out corpora, and no new corpus access permission.

   SAS §3 states some of these as totals or as counts of families, and also makes every threshold a minimum for every family. The pass-entry ADR settles how each applies per family, but may not set any family below a §3 minimum; a reading that changes §3's meaning needs an accepted SAS revision (A-006). This draft does not interpret it.

   AM-17.19's R-007 deferral moves with HAQP-1b: whether P1-M042's named killing tests substantively kill its jurisdiction-threshold mutant is measured in this pass. R-007 stays ineffective until Brian's signed ruling commit is present.
4. **Two blind adversarial reviews,** from distinct identities and model families, each with at least 12 attempts and exact prompt and identity provenance. False-positive evidence is kept (SAS §3; ADR-0023 §11).
5. **Findings judged by AM-17.20's bar.** Each finding is verified at its cited coordinate and classed:
   - S1, a false pass, blocks until it is fixed or cleared by a signed exact-coordinate ruling (AM-17.19);
   - S2, a weak check, is recorded with an owner and milestone and fixed in a scheduled batch; it does not block the verdict;
   - S3, bookkeeping, is recorded and does not block the verdict.

   A missing class or reason counts as S1. Brian rules a disputed class. S2 findings are fixed before Brian ratifies the affected phase, and S3 findings in a batch afterwards. A fix that invalidates eligibility requires requalifying the final baseline (LIM-SAS-RQ-017). The pass-entry ADR, which Brian accepts, settles this timing within SAS §3 (A-007).
6. **Full rerun.** After the last verified defect is fixed, every shard reruns in full on the base that contains the fix, and the shards aggregate to one verdict.
7. **The flip.** On a qualifying verdict the pass lifts exactly one `#[ignore]`, on `phase1_suite_packet_is_complete_and_unratified`, and changes nothing else in `conformance/tests/phase0.rs` (AM-17.6). That completes M17.5. The suite then goes to Brian for review (M17.9). LIM-WAR-0001 records both, and the meter's `Phase 0 M17: 1 deferred` clears.
8. **Evidence for ratification, phase by phase.** Each phase's evidence from the pass is assembled for Brian's separate ratification decision (SAS §98). Phase 1's HAQP-1b part is recorded under LIM-WAR-0008.

## Frozen Surfaces

- ADR-0020's text and thresholds, and ADR-0021's definitions of 1a and 1b; `crates/liminal-xtask/src/formal.rs` pins their lines.
- AM-17.20's classes and `finding_blocks`.
- AM-17.19's ruling scope and the closed registry `conformance/haqp/ruling-registry.json`. A ruling change stays out of force until it is signed against the pinned signer registry.
- Packet v2 and its evidence, as history.
- Once the pass starts: its base, packet v3 and the instrument. Only a verified defect fix changes the base, and every fix forces a full rerun.
- `spec/v4`, the held-out corpus, goldens and every assertion.

## Stage Responsibilities

| Stage | Executor | Tier | Work |
|---|---|---|---|
| STAGE-001 | Agent | T1 | During the use period, generalize the instrument and predeclare packet v3 and its families |
| STAGE-002 | Brian | T1 | Accept the pass-entry ADR: packet v3, its families, and shards within the ceiling |
| STAGE-003 | Agent | T1 | After Brian's call, run HAQP-1a and HAQP-1b together over every family on one fixed clean base |
| STAGE-004 | Agent | T1 | Run the two blind reviews and verify each finding at its cited coordinate |
| STAGE-005 | Brian | T1 | Rule disputed classes and sign any exact-coordinate ruling |
| STAGE-006 | Agent | T1 | Fix verified defects, rerun every shard in full after the last fix, aggregate one verdict, and flip the packet gate |
| STAGE-007 | Brian | T1 | Ratify phase by phase, each ratification a separate decision, once that phase's S2 findings are fixed |

## Autonomy and Escalation

Everything in this Warrant is T1. Executor kind and responsibility tier are orthogonal (execution protocol §7). An agent may:

- build the generalized instrument under central review;
- run the pass after Brian's call, run the blind reviews and verify their findings;
- fix verified defects and record decisions as Brian gives them.

An agent may not supply a ruling, a disputed class, a ratification or a release decision, change a threshold, golden or frozen API, access the held-out corpus, or start the pass before Brian's call.

These are Brian's: the pass-entry ADR, each dry-run request, disputed classes, signed rulings, the corrective process after a second ceiling overrun, each phase's ratification, and every release decision.

Stop and escalate when:

- a shard overruns its ceiling. A second overrun blocks ratification and is one of ADR-0023's reversal triggers;
- an S1 in a foundation forces rework across phases already built on it. ADR-0023's response is to qualify the foundations in stages;
- a finding would need a threshold, golden or frozen-API change;
- the work would need held-out access;
- the base loses eligibility.

Under SAS §101 per-commit model review is suspended by owner decision. The pass keeps its two blind reviews from distinct model families, and human review and T1 decisions are unchanged (ADR-0023 §11). Reviewers' real identity and separation facts are recorded when they are selected; none are invented here. This draft authorizes no dispatch.

## Rollback

The pass never edits its base. Fixes land as new commits, and each forces a full rerun. A pass that does not qualify leaves the packet gate ignored and the suite unratified, and its runs, reviews, findings and false positives are kept as evidence. If ADR-0023 is reversed, for example toward staged qualification, a later ADR decides what follows, and this Warrant is amended or superseded.
