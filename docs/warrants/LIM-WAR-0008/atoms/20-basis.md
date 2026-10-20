---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7e5-7190-9879-8fc830d60965
role: basis
jurisdiction: authored
order: 20
classification: internal
---

# Basis

## Governing Sources

- `docs/execution/M24.md` — complete work order, including every frozen schema, algorithm, named gate, step, amendment and gap.
- `docs/sas/LIMINAL_Software_Architecture_Specification.md` — revision `0.2.0-proposed.1`; GAP-009, §3 and §98 Phase 1 carry the build-first order for this Warrant.
- `docs/migration/consolidation-policy.md`
- `docs/execution/00-protocol.md`
- `docs/adr/0020-require-high-assurance-phase-1-suite-qualification.md`
- `docs/adr/0021-stage-haqp-1-qualification-around-phase-1-authorization.md` — its definitions of HAQP-1a and HAQP-1b stand; ADR-0023 supersedes its sequencing.
- `docs/adr/0023-build-all-phases-first-and-qualify-once.md`
- `docs/adr/0024-phase-0-go-no-go-build-all-phases.md`
- `docs/execution/M17.md` — AM-17.21 records the M17 dispositions under ADR-0023.
- `docs/migration/sas-0.2.0-acceptance-receipt.md`
- `docs/migration/sas-0.2.0-impact-analysis.md` — its Warrants table gives this Warrant's disposition.
- `docs/roadmap/PRODUCTION_ROADMAP.md` — becomes the stage index under ADR-0023: S0–S19, then the use period U, then the pass Q.
- `docs/execution/phase1-suite-review.md` — packet v2, which ADR-0023 keeps byte-frozen at the dormant baseline.

## Authority

Brian accepted SAS revision `0.2.0-proposed.1` (SHA-256 `b97917f641fbcfd5b7fb39436472644b1fdb64e533de8989d24c8a12de31f8e1`) together with ADR-0023 on 2026-10-20 (`docs/migration/sas-0.2.0-acceptance-receipt.md`). Under SAS §1 that revision now governs; before SAS acceptance, v4/R4 and accepted scoped amendments held authority. Read the SAS authority and reconciliation clauses, including GAP-009, alongside the complete incorporated source obligations. No historical source is edited here.

SAS acceptance, the M17.6 GO and final suite ratification remain three separate human decisions (SAS §3). Brian gave the M17.6 GO under ADR-0023 on 2026-10-20, recorded in ADR-0024; it authorizes building Phases 1–12 and qualifies, ratifies and releases nothing. Under ADR-0023 and GAP-009 the M24 seven-test aggregate is a non-qualifying build exit in stage S5, and HAQP-1b runs with HAQP-1a in the unified pass (stage Q) after stages S0–S19 and the use period. Final suite ratification occurs only after that pass. ADR-0023 supersedes ADR-0021's sequencing; ADR-0021's definitions of HAQP-1a and HAQP-1b stand.

ADR-0023 takes effect only with SAS revision `0.2.0-proposed.1` accepted by digest and the superseding Warrants recorded (ADR-0023, last paragraph; SAS §101). Both conditions hold. The revision is accepted, and on 2026-10-20 Brian ruled that the superseding Warrants are recorded by committing them as unauthorized drafts ("Commit as drafts"). This revision was committed under that ruling, so ADR-0023 is in effect. S1's entry still waits for S0's dormancy step (stage index).

## Prerequisites

LIM-WAR-0007

Dependency readiness requires the exact applicable deliverables, independent evidence and actual scoped authorization; the existence of a dependency manifest or green structural check is insufficient.

Under ADR-0023 the S5 build exit needs LIM-WAR-0007's M23 deliverables, delivered earlier in the same stage. The stage Q work needs every stage from S0 to S19 through its build exit, the use period's exit criteria met and Brian's call to start the pass (LIM-SAS-RQ-025), and the pass-entry ADR that fixes packet v3, its families and its shards within the eight-hour ceiling.

## Assumptions and Blocking Unknowns

- Brian accepted SAS `0.2.0-proposed.1` on 2026-10-20. Its OpenWarrant registration stays pending until the owner establishes the authority register. This Warrant's authorization is pending; no acting roles or signatures are supplied.
- Candidate baseline, required reviews, actual gate outcomes and evidence eligibility must be observed at dispatch.
- Frozen-source conflicts and stale absolute test-count predictions follow the SAS's explicit gap dispositions (GAP-003, GAP-005, GAP-009); otherwise escalate to Brian. Preserve exact named tests, per-step deltas and thresholds.
- Missing accepted amendments, unavailable evidence, unexamined independence or unqualified dependency outcomes block their affected claim.
- During the build every dependency reaches only a non-qualifying build exit. That blocks qualification and ratification claims until the unified pass; it does not block the S5 build exit, which makes neither claim.

## Draft allocation provenance

The draft was allocated by `war new` using the supplied OpenWarrant binary. Its journal actor is `agent://claude` because this build hard-codes that performer label in `Repository::performer`; the drafting session used Codex. The label is a tool default, not evidence of a distinct reviewer or human identity. The generated journal is retained unchanged.

## Revision 2026-10-20

This revision follows the build-first order Brian accepted on 2026-10-20: ADR-0023, the M17.6 GO in ADR-0024, and SAS revision `0.2.0-proposed.1`. The M24 seven-test aggregate becomes a non-qualifying build exit in stage S5 (milestone M1, with M24.5's status report as STAGE-008 and the exit's evidence as OBL-005). HAQP-1b, independent review, both-stage evidence and suite ratification move to the unified pass, stage Q (milestones M2 and M3). Named tests, thresholds, tiers and scope are unchanged. The Warrant remains an unauthorized draft: the GO authorizes the build work, not this Warrant, and this revision authorizes, signs, accepts and resolves nothing. The journal is unchanged, because `war note` refuses a directory Warrant (`ticket.unknown`). This section describes the revision; it is not the revision's record.

This Warrant is an unauthorized draft, so the revision is made in place: OpenWarrant §31 amendment records cover revisions after authorization. On 2026-10-20 Brian ruled that committing the revised drafts records them ("Commit as drafts"); no agent signs or authorizes a Warrant. With this revision recorded, ADR-0023 is in effect (see Authority).
