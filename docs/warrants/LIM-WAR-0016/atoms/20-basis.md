---
schema: oh.war/atom/v1
warrant_uuid: 01a1589d-deb6-713e-892c-61bda6dcc8b8
role: basis
jurisdiction: authored
order: 20
classification: internal
---

# Basis

## Requirements

This Warrant implements `sas://LIM-SAS-RQ-026`:

> Qualify the whole system once: HAQP-1a and HAQP-1b together at ADR-0020's thresholds as minimums for every family, judged by AM-17.20's severity bar, sharded within the eight-hour ceiling, then ratified phase by phase.

It contributes the pass: its preparation, its profile, its runs and reviews, its one verdict, and the evidence each phase's ratification needs. The contribution is partial. Ratification is Brian's decision, not this Warrant's deliverable, and this proposal never claims to fulfill the complete SAS.

Related SAS clauses:

- §2 GAP-009: RQ-005 and RQ-012 keep their text and are delivered by this pass.
- §3: the thresholds, as minimums for every family; mutation clauses run in the pass; gate canaries remain HAQP-1a evidence, run in the same pass; the eight-hour ceiling applies to each shard.
- §98: the pass qualifies every phase's build exit, and ratification follows phase by phase.
- §100: the first release follows the pass.
- §101: model review runs as the pass's two blind reviews.
- §106 LIM-SAS-RQ-017: preserve campaign evidence, and requalify whenever eligibility is invalidated.

## Governing Sources

- `docs/adr/0023-build-all-phases-first-and-qualify-once.md` — §2, §5, §9, §11, the reversal triggers, and the follow-up that generalizes the instrument during the use period.
- `docs/adr/0020-require-high-assurance-phase-1-suite-qualification.md` and `docs/adr/0021-stage-haqp-1-qualification-around-phase-1-authorization.md`.
- `docs/adr/0024-phase-0-go-no-go-build-all-phases.md` — the packet gate deferred to the pass.
- `docs/sas/LIMINAL_Software_Architecture_Specification.md` — revision `0.2.0-proposed.1`: §2 GAP-008 and GAP-009, §3, §98, §100, §101 and §106.
- `docs/migration/sas-0.2.0-impact-analysis.md` and `docs/migration/sas-0.2.0-acceptance-receipt.md`.
- `docs/execution/M17.md` — AM-17.4 (the definitions of HAQP-1a and HAQP-1b), AM-17.6 (the packet gate's single `#[ignore]`), AM-17.19 (exact-coordinate rulings and the R-007 deferral), AM-17.20 (the severity bar) and AM-17.21.
- The instrument as it stands: `crates/liminal-xtask/src/haq.rs` (including `finding_blocks`), `scripts/haqp_qualify.sh`, `scripts/haqp_blind_review.py`, `conformance/haqp/packet.json` (packet v2) and `conformance/haqp/ruling-registry.json`.

## Decisions relied on

- **ADR-0023** (accepted 2026-10-20): one unified pass after the build and the use period, covering HAQP-1a and HAQP-1b together over the whole system.
- **ADR-0020**: the thresholds, which apply in the pass as minimums for every family. ADR-0023 widens its scope from Phase 1 to the whole system without changing its text.
- **ADR-0021**: the definitions of stages 1a and 1b keep their meaning. ADR-0023 supersedes only its sequencing.
- **ADR-0024**: the packet gate shows `DEFERRED (ADR-0023)` until this pass flips it.

## Authority

Brian accepted SAS revision `0.2.0-proposed.1` (SHA-256 `b97917f641fbcfd5b7fb39436472644b1fdb64e533de8989d24c8a12de31f8e1`) together with ADR-0023 on 2026-10-20 (`docs/migration/sas-0.2.0-acceptance-receipt.md`). Under SAS §1 that revision governs. Its OpenWarrant revision record stays `proposed` because the repository has no authority register; none is created here.

SAS acceptance, the M17.6 GO and final suite ratification remain three separate human decisions (SAS §3). This Warrant's authorization is pending. This draft supplies no authorization, signature, acting role, ruling, ratification or resolution.

## Prerequisites

- The build: every stage from S1 to S19 at its acknowledged build exit (LIM-SAS-RQ-019; LIM-WAR-0013).
- The use period's exit criteria hold, and Brian calls the pass (LIM-SAS-RQ-025; LIM-WAR-0015). No run of the pass starts before the call.
- The dormant instrument held until the pass-entry ADR (LIM-SAS-RQ-020; LIM-WAR-0014).
- The pass-entry ADR, accepted by Brian, fixing packet v3, its families and its shards (ADR-0023 §9).

The preparation (STAGE-001) runs during the use period, before the call. A dry run of the shards before the pass is a diagnostic dry run, so it happens only on Brian's request (ADR-0023 §2).

Dependency readiness requires the exact applicable deliverables, independent evidence and actual scoped authorization; the existence of a dependency manifest or green structural check is insufficient.

## Assumptions

- **A-001 (medium):** the pass-entry ADR can divide the pass into shards that each fit the eight-hour ceiling. A shard that overruns twice blocks ratification and requires the recorded corrective process (SAS §3), and it is one of ADR-0023's reversal triggers.
- **A-002 (medium):** two blind reviewers with distinct identities and model families will be available. Their real identity and separation facts are recorded when they are selected; none are invented here.
- **A-003 (high):** ADR-0020's thresholds and ADR-0021's stage definitions stay unchanged until the pass. `crates/liminal-xtask/src/formal.rs` pins their lines.
- **A-004 (medium):** generalizing the instrument finishes during the use period. Its design is decided when it is built, within ADR-0023's follow-up; this draft does not design it.
- **A-005 (medium):** the base stays eligible for the whole pass. Any change after it, a verified defect fix included, makes a new base, and every shard reruns in full on that base (SAS §3; LIM-SAS-RQ-017).
- **A-006 (blocking unknown):** SAS §3 states some thresholds as totals or as counts of families (at least 64 semantic mutants; five families of at least 100,000 cases; at least 150 target-minutes in total), and also makes every threshold "a minimum for every family". ADR-0023 §9 gives the pass-entry ADR the profile only: packet v3, its families and its shards. That ADR settles how each threshold applies per family, but it may not set any family below a SAS §3 minimum. A reading that changes §3's meaning, such as treating the 64-mutant floor as a total instead of a per-family minimum, needs an accepted SAS revision (SAS §101; ADR-0023 §10). Owner: Brian (T1). This draft does not interpret §3, and the pass cannot start until the question is settled within those limits.
- **A-007 (blocking unknown):** SAS §3 requires zero unresolved verified findings and a full rerun after the last verified defect, while LIM-SAS-RQ-026 and ADR-0023 §9 judge findings by AM-17.20's bar, under which an unresolved S1 blocks and an S2 or S3 does not. The stage S0 plan and the stage index fix S2 findings before Brian ratifies the affected phase and S3 findings in a batch afterwards. A fix after the verdict may change the qualified source, so LIM-SAS-RQ-017 applies: a change that invalidates eligibility requires requalifying the final baseline. The pass-entry ADR, which Brian accepts, settles this timing; it cannot lower SAS §3, and a reading that changes §3's meaning needs an accepted SAS revision. LIM-WAR-0001 (OBL-001) and LIM-WAR-0008 (OBL-003) follow the same rule. Owner: Brian (T1). The pass cannot start until the ADR settles it.

## Constraints

- Files this Warrant touches: the instrument (`crates/liminal-xtask/src/haq.rs`, `scripts/haqp_qualify.sh`, `scripts/haqp_blind_review.py` and related scripts), packet v3 and its evidence, the pass-entry ADR, the findings record, and the packet gate in `conformance/tests/phase0.rs`, of which AM-17.6 allows exactly one change: lifting its `#[ignore]`.
- Other Warrants: LIM-WAR-0014 holds the dormant baseline until the pass-entry ADR, and packet v2 remains history. LIM-WAR-0001 records M17.5 and M17.9. LIM-WAR-0008 records HAQP-1b with its review and ratification. LIM-WAR-0010 to LIM-WAR-0012 follow the pass.

## Draft allocation provenance

`war plan new --preset feature` (OpenWarrant `war 1.0.0-alpha.4`) allocated this draft on 2026-10-20 with profile `delivery`. The preset writes `assurance_level = "basic"`; the manifest was changed to `controlled` to match LIM-WAR-0001 to LIM-WAR-0012, because the command has no assurance option. There is no roadmap record for `war plan roadmap assign` to write into, so the `[[implements]]` and `[[roadmap]]` entries were written into the manifest by hand, as in the existing Warrants. The journal's actor is `agent://claude`, the tool's default performer label; a Claude Code agent session drafted this Warrant. That is not independent review or a human identity. The generated journal is retained unchanged.
