---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7ce-7ea0-8c2c-69cd2cd64f7c
role: basis
jurisdiction: authored
order: 20
classification: internal
---

# Basis

## Governing Sources

- `docs/execution/M19.md` — complete work order, including every frozen schema, algorithm, named gate, step, amendment and gap.
- `docs/sas/LIMINAL_Software_Architecture_Specification.md` — revision `0.2.0-proposed.1`.
- `docs/migration/consolidation-policy.md`
- `docs/execution/00-protocol.md`
- `docs/adr/0020-require-high-assurance-phase-1-suite-qualification.md`
- `docs/adr/0021-stage-haqp-1-qualification-around-phase-1-authorization.md` — its definitions of HAQP-1a and HAQP-1b stand; ADR-0023 supersedes its sequencing.
- `docs/adr/0023-build-all-phases-first-and-qualify-once.md`
- `docs/adr/0024-phase-0-go-no-go-build-all-phases.md`
- `docs/migration/sas-0.2.0-impact-analysis.md` — its Warrants table gives this Warrant's disposition.
- `docs/execution/M17.md` AM-17.21 — M17's dispositions under ADR-0023, including the lifted Phase 1 test quarantine.

## Authority

SAS revision `0.2.0-proposed.1` (SHA-256 `b97917f641fbcfd5b7fb39436472644b1fdb64e533de8989d24c8a12de31f8e1`) governs. Brian accepted it with ADR-0023 on 2026-10-20 (`docs/migration/sas-0.2.0-acceptance-receipt.md`); its OpenWarrant revision record keeps the state `proposed` until an authority register exists. It succeeds `0.1.0-proposed.1`, which Brian accepted after this Warrant was drafted (`docs/migration/sas-acceptance-receipt.md`); until then v4/R4 and accepted scoped amendments retained authority. Read the SAS authority and reconciliation clauses (§§1–3, including GAP-009) alongside the complete incorporated source obligations. No historical source is edited here.

Brian's M17.6 GO (ADR-0024, 2026-10-20) authorizes building Phases 1–12 under ADR-0023, M19 included. It qualifies, ratifies and releases nothing. HAQP-1a and HAQP-1b run together once, in the unified pass after stages S0–S19 and the use period, and suite ratification follows that pass phase by phase. ADR-0023 supersedes the earlier order, in which the GO was to follow HAQP-1a and final suite ratification was to follow M24 HAQP-1b under ADR-0021.

ADR-0023 takes effect only with SAS revision `0.2.0-proposed.1` accepted by digest and the superseding Warrants recorded (ADR-0023, last paragraph; SAS §101). Both conditions hold. The revision is accepted, and on 2026-10-20 Brian ruled that the superseding Warrants are recorded by committing them as unauthorized drafts ("Commit as drafts"). This revision was committed under that ruling, so ADR-0023 is in effect. S1's entry still waits for S0's dormancy step (stage index).

## Prerequisites

LIM-WAR-0002

M18 and M19 are both delivered in stage S5, and M19 lowers M18's CST. Stage S1 comes earlier and lays the lowering-table and namespaced-kind groundwork M19 builds on: LIM-SAS-RQ-021's declarative lowering to the eight syntax forms and its namespaced, versioned kinds. The Warrant for LIM-SAS-RQ-021 is recorded at the S1 entry.

Dependency readiness requires the exact applicable deliverables, their evidence and actual scoped authorization; the existence of a dependency manifest or green structural check is insufficient. During the build that evidence includes M18's gating tests, flipped with recorded fail-proof (ADR-0023 §4), and M19's work also waits for the S5 entry packet. M18's independent evidence is delivered by the unified pass; only qualification claims wait for it.

## Assumptions and Blocking Unknowns

- Brian has accepted the SAS (see Authority). This Warrant's authorization is pending; no acting roles or signatures are supplied.
- Candidate baseline, required reviews, actual gate outcomes and evidence eligibility must be observed at dispatch.
- Frozen-source conflicts and stale absolute test-count predictions follow the accepted SAS's explicit gap dispositions (§2, including GAP-003 and GAP-009); otherwise escalate to Brian. Preserve exact named tests, per-step deltas and thresholds.
- Missing accepted amendments, unavailable evidence, unexamined independence or unqualified dependency outcomes block their affected claim.
- Nothing is qualified until the unified pass. Unexamined independence and unqualified dependency outcomes therefore block qualification, ratification and release claims, which the S5 build exit never makes; they do not block the build.

## Draft allocation provenance

The draft was allocated by `war new` using the supplied OpenWarrant binary. Its journal actor is `agent://claude` because this build hard-codes that performer label in `Repository::performer`; the drafting session used Codex. The label is a tool default, not evidence of a distinct reviewer or human identity. The generated journal is retained unchanged.

## Revision 2026-10-20

Revised for the build-first order. Brian accepted ADR-0023 (build all phases first; qualify once) and SAS revision `0.2.0-proposed.1` on 2026-10-20, and ADR-0024 records his M17.6 GO under ADR-0023. As the SAS 0.2.0 impact analysis directs, M19 keeps its scope and frozen work order and is delivered in stage S5. Stage S1 first lays the lowering-table and namespaced-kind groundwork. M19 is qualified once, in the unified pass. The Warrant remains an unauthorized draft: this revision records no authorization, signature, acting role, acceptance or resolution.

This Warrant is an unauthorized draft, so the revision is made in place: OpenWarrant §31 amendment records cover revisions after authorization. On 2026-10-20 Brian ruled that committing the revised drafts records them ("Commit as drafts"); no agent signs or authorizes a Warrant. With this revision recorded, ADR-0023 is in effect (see Authority).
