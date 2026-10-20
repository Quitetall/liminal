---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7c3-7f23-a3f8-24423e27a11b
role: basis
jurisdiction: authored
order: 20
classification: internal
---

# Basis

## Governing Sources

- `docs/execution/M17.md` — complete work order, including every frozen schema, algorithm, named gate, step, amendment and gap. AM-17.21 records the build-first disposition of M17.5–M17.9.
- `docs/sas/LIMINAL_Software_Architecture_Specification.md` — revision `0.2.0-proposed.1`, in particular §2 GAP-009, §3, §98 Phase 0, §101 and §106.
- `docs/migration/consolidation-policy.md`
- `docs/execution/00-protocol.md`
- `docs/adr/0020-require-high-assurance-phase-1-suite-qualification.md`
- `docs/adr/0021-stage-haqp-1-qualification-around-phase-1-authorization.md` — ADR-0023 supersedes its sequencing; its definitions of 1a and 1b stand.
- `docs/adr/0023-build-all-phases-first-and-qualify-once.md`
- `docs/adr/0024-phase-0-go-no-go-build-all-phases.md`
- `docs/migration/sas-0.2.0-acceptance-receipt.md`
- `docs/migration/sas-0.2.0-impact-analysis.md`
- `docs/execution/reviews/2026-10-20-merge-nXSsI5NC/` — the M17.7 receipt.
- `docs/adr/0025-close-the-phase-0-amendment-ledger.md` — proposed; it closes the Phase 0 amendment ledger once Brian has ruled on every row of its Table B and accepted it.
- `docs/execution/phase0-amendments.md`
- `docs/execution/phase1-suite-review.md`

## Authority

Before Brian accepted an exact SAS revision and digest, v4/R4 and accepted scoped amendments held authority. He later accepted `0.1.0-proposed.1` (`docs/migration/sas-acceptance-receipt.md`) and, with ADR-0023 on 2026-10-20, `0.2.0-proposed.1`, SHA-256 `b97917f641fbcfd5b7fb39436472644b1fdb64e533de8989d24c8a12de31f8e1` (`docs/migration/sas-0.2.0-acceptance-receipt.md`). Under SAS §1 that revision now governs. Its OpenWarrant revision record stays `proposed` until a signed response is ingested; none is supplied here.

Read the SAS authority and reconciliation clauses, GAP-009 in particular, alongside the complete incorporated source obligations. No historical source is edited here. The actual scoped authorizing decision is required before dispatch; this draft supplies none.

ADR-0023 takes effect only with SAS revision `0.2.0-proposed.1` accepted by digest and the superseding Warrants recorded (ADR-0023, last paragraph; SAS §101). Both conditions hold. The revision is accepted, and on 2026-10-20 Brian ruled that the superseding Warrants are recorded by committing them as unauthorized drafts ("Commit as drafts"). This revision was committed under that ruling, so ADR-0023 is in effect. S1's entry still waits for S0's dormancy step (stage index).

## Prerequisites

STAGE-002 to STAGE-004 had no preceding Liminal delivery Warrant. Existing M17.1–M17.4 evidence and accepted Phase 0 authority remain prerequisites.

Under ADR-0023, STAGE-001 and STAGE-005 also wait for the unified pass. It runs only after:

- every build stage, S1–S19, has reached its build exit (LIM-SAS-RQ-019);
- the use period's exit criteria hold and Brian calls the pass (LIM-SAS-RQ-025);
- a pass-entry ADR fixes the profile: packet v3, its families, and shards that each fit the eight-hour ceiling (ADR-0023 §9).

Until then the HAQP instrument stays dormant at a pinned baseline (LIM-SAS-RQ-020). Warrants that depend on this one, starting with LIM-WAR-0002, need Phase 0's build exit (SAS §98): STAGE-002 to STAGE-004, done under AM-17.21, and the ledger's disposition (ADR-0025; OBL-003). They do not wait for STAGE-001 or STAGE-005, which come after the build.

Dependency readiness requires the exact applicable deliverables, independent evidence and actual scoped authorization; the existence of a dependency manifest or green structural check is insufficient.

## Assumptions and Blocking Unknowns

- Brian accepted SAS `0.2.0-proposed.1` on 2026-10-20. Its OpenWarrant registration is pending because the repository has no `docs/authority/roles.toml`. This Warrant's authorization is pending; no acting roles or signatures are supplied.
- Candidate baseline, required reviews, actual gate outcomes and evidence eligibility must be observed at dispatch; for STAGE-001 and STAGE-005 that means at the unified pass's base.
- Frozen-source conflicts and stale absolute test-count predictions follow the accepted SAS's explicit gap dispositions; otherwise escalate to Brian. Preserve exact named tests, per-step deltas and thresholds.
- Missing accepted amendments, unavailable evidence, unexamined independence or unqualified dependency outcomes block their affected claim.
- Nothing done in stage S0 is qualification evidence. The M17.7 receipt records `qualification_established: false`.
- The build-first order holds while none of ADR-0023's reversal triggers fires. If one does, a later ADR re-sequences the work and this Warrant is amended again. ADR-0024's GO stands until a later ADR records a different decision by Brian.

## Draft allocation provenance

The draft was allocated by `war new` using the supplied OpenWarrant binary. Its journal actor is `agent://claude` because this build hard-codes that performer label in `Repository::performer`; the drafting session used Codex. The label is a tool default, not evidence of a distinct reviewer or human identity. The generated journal is retained unchanged.

## Revision 2026-10-20

This draft was revised for the build-first order:

- **ADR-0023**, accepted 2026-10-20: build Phases 1–12 first, use Liminal, then qualify once. M17.5 and M17.9 move to the unified pass; M17.7 and M17.8 close in stage S0.
- **ADR-0024**, accepted 2026-10-20: Brian's M17.6 GO under ADR-0023. It authorizes building Phases 1–12 and qualifies, ratifies and releases nothing.
- **SAS revision `0.2.0-proposed.1`**, accepted by digest with ADR-0023 (see Authority). Its GAP-009 and §98 move M17.5 and M17.9 to the unified pass and keep RQ-005's text.

Only what the new order made untrue or incomplete was changed. The title, the stage IDs, tiers and executor kinds, and the obligation headings are unchanged. The Warrant remains an unauthorized draft: it supplies no authorization, signature, acting role, resolution or obligation disposition, and the stage S0 work it cites was done under AM-17.21, not under this Warrant. A Claude Code agent session drafted this revision; that is not independent review.

This Warrant is an unauthorized draft, so the revision is made in place: OpenWarrant §31 amendment records cover revisions after authorization. On 2026-10-20 Brian ruled that committing the revised drafts records them ("Commit as drafts"); no agent signs or authorizes a Warrant. With this revision recorded, ADR-0023 is in effect (see Authority).
