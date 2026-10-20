---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b800-7ef1-879c-209fe2912fc8
role: basis
jurisdiction: authored
order: 20
classification: internal
---

# Basis

## Governing Sources

- `docs/sas/LIMINAL_Software_Architecture_Specification.md`
- `docs/migration/consolidation-policy.md`
- `docs/execution/00-protocol.md`
- `docs/adr/0020-require-high-assurance-phase-1-suite-qualification.md`
- `docs/adr/0021-stage-haqp-1-qualification-around-phase-1-authorization.md`
- `docs/adr/0023-build-all-phases-first-and-qualify-once.md`
- `docs/adr/0024-phase-0-go-no-go-build-all-phases.md`

## Authority

Before acceptance of an exact SAS revision/digest, v4/R4 and accepted scoped amendments retained authority. Brian has since accepted SAS revision `0.1.0-proposed.1` and then, on 2026-10-20, revision `0.2.0-proposed.1` (SHA-256 `b97917f641fbcfd5b7fb39436472644b1fdb64e533de8989d24c8a12de31f8e1`; receipt `docs/migration/sas-0.2.0-acceptance-receipt.md`). Under SAS §1 that revision now governs. Its OpenWarrant revision record stays `proposed` because no authority register exists yet. Read the SAS authority/reconciliation clauses alongside the complete incorporated source obligations. No historical source is edited here. ADR-0024's M17.6 GO authorizes building Phases 1–12; it qualifies, ratifies and releases nothing, so it does not authorize this Warrant. The actual scoped authorizing decision is required before dispatch; this draft supplies none.

ADR-0023 takes effect only with SAS revision `0.2.0-proposed.1` accepted by digest and the superseding Warrants recorded (ADR-0023, last paragraph; SAS §101). Both conditions hold. The revision is accepted, and on 2026-10-20 Brian ruled that the superseding Warrants are recorded by committing them as unauthorized drafts ("Commit as drafts"). This revision was committed under that ruling, so ADR-0023 is in effect. S1's entry still waits for S0's dormancy step (stage index).

## Prerequisites

LIM-WAR-0011

Under ADR-0023 this Warrant also depends on the unified qualification pass (LIM-SAS-RQ-026). That pass runs after stages S0–S19 and the use period, once the use period's exit criteria hold and Brian calls it (LIM-SAS-RQ-025). No stage of this Warrant starts before the pass has qualified the release baseline and LIM-WAR-0011's parity evidence exists at that baseline.

Dependency readiness requires the exact applicable deliverables, independent evidence and actual scoped authorization; the existence of a dependency manifest or green structural check is insufficient. A build exit is not qualification and does not make a dependency ready (ADR-0023).

## Assumptions and Blocking Unknowns

- This Warrant's authorization is pending; no acting roles or signatures are supplied. SAS acceptance was also pending when this draft was written; Brian has since given it (see Authority).
- Nothing is released before the unified pass (ADR-0023). If a release becomes necessary sooner, ADR-0023's reversal response is a partial pass for that subset. That needs a new decision by Brian; this draft supplies none.
- Candidate baseline, required reviews, actual gate outcomes and evidence eligibility must be observed at dispatch.
- Frozen-source conflicts and stale absolute test-count predictions follow the proposed SAS explicit gap dispositions after acceptance; otherwise escalate to Brian. Preserve exact named tests, per-step deltas and thresholds.
- Missing accepted amendments, unavailable evidence, unexamined independence or unqualified dependency outcomes block their affected claim.

## External coordination boundary

`OW-WAR-0040` is an external OpenWarrant program-phase compatibility prerequisite in `/mnt/4tb/openwarrant-liminal-phases`, based on OpenWarrant source revision `8bc3978`. This is a prose source coordinate, not an invented federation URI, enterprise ID, resolution or release pin. Re-observe its real accepted revision, evidence and authorized outcome before using it for integration eligibility.

## Draft allocation provenance

The draft was allocated by `war new` using the supplied OpenWarrant binary. Its journal actor is `agent://claude` because this build hard-codes that performer label in `Repository::performer`; the drafting session used Codex. The label is a tool default, not evidence of a distinct reviewer or human identity. The generated journal is retained unchanged.

## Revision 2026-10-20

This Warrant now follows the build-first order of ADR-0023 (build all phases first, qualify once). Brian accepted ADR-0023 on 2026-10-20 together with SAS revision `0.2.0-proposed.1`, and gave the M17.6 GO under it, recorded in ADR-0024. Phases 1–12 are built first, then used, then qualified once: HAQP-1a and HAQP-1b run together in one unified pass (SAS GAP-009, §3, LIM-SAS-RQ-026). The release follows that pass (SAS §100) and Brian's separate release decision. LIM-SAS-RQ-016's text is unchanged; only its evaluation point moves, from Phase 1 qualification to the unified pass (`docs/migration/sas-0.2.0-impact-analysis.md`). ADR-0023 supersedes ADR-0021's sequencing, and ADR-0021's definitions of HAQP-1a and HAQP-1b stand.

Scope, stages, tiers and milestones are unchanged. The edits record the accepted SAS revision, name the unified pass as the source of qualification evidence, add the pass as a prerequisite, and add build-exit evidence to the release inputs that are refused. This Warrant remains an unauthorized draft: it supplies no authorization, signature, acting role, resolution or release decision.

This Warrant is an unauthorized draft, so the revision is made in place: OpenWarrant §31 amendment records cover revisions after authorization. On 2026-10-20 Brian ruled that committing the revised drafts records them ("Commit as drafts"); no agent signs or authorizes a Warrant. With this revision recorded, ADR-0023 is in effect (see Authority).
