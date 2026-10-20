---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7d6-72e3-a81a-51f22a1ec521
role: basis
jurisdiction: authored
order: 20
classification: internal
---

# Basis

## Governing Sources

- `docs/execution/M22.md` — complete work order, including every frozen schema, algorithm, named gate, step, amendment and gap.
- `docs/sas/LIMINAL_Software_Architecture_Specification.md` — revision `0.2.0-proposed.1`, accepted by Brian on 2026-10-20.
- `docs/migration/sas-0.2.0-acceptance-receipt.md` — Brian's acceptance of that revision and of ADR-0023.
- `docs/migration/sas-0.2.0-impact-analysis.md` — its Warrants table gives this Warrant's disposition.
- `docs/migration/consolidation-policy.md`
- `docs/execution/00-protocol.md`
- `docs/adr/0020-require-high-assurance-phase-1-suite-qualification.md`
- `docs/adr/0021-stage-haqp-1-qualification-around-phase-1-authorization.md` — its definitions of HAQP-1a and HAQP-1b stand; ADR-0023 supersedes its sequencing.
- `docs/adr/0023-build-all-phases-first-and-qualify-once.md` — build all phases first, then use Liminal, then qualify once.
- `docs/adr/0024-phase-0-go-no-go-build-all-phases.md` — Brian's M17.6 GO under ADR-0023.

## Authority

Brian accepted SAS revision `0.2.0-proposed.1` (SHA-256 `b97917f641fbcfd5b7fb39436472644b1fdb64e533de8989d24c8a12de31f8e1`) on 2026-10-20. Under SAS §1 it is now the governing specification; before that acceptance, v4/R4 and accepted scoped amendments retained authority. Read its authority and reconciliation clauses, including GAP-009, alongside the complete incorporated source obligations. No historical source is edited here. Brian's M17.6 GO, given under ADR-0023 and recorded in ADR-0024, authorizes building Phases 1–12 in the order of the roadmap's stage index; it qualifies, ratifies and releases nothing. M22 is built in stage S5, the Phase 1 product scope, in the `backends/html` crate, and is delivered as a non-qualifying stage S5 build exit (LIM-SAS-RQ-019). HAQP-1a and HAQP-1b then run together once, in the unified pass after stages S0–S19 and the use period (LIM-SAS-RQ-025, LIM-SAS-RQ-026). Final suite ratification follows that pass, phase by phase.

ADR-0023 takes effect only with SAS revision `0.2.0-proposed.1` accepted by digest and the superseding Warrants recorded (ADR-0023, last paragraph; SAS §101). Both conditions hold. The revision is accepted, and on 2026-10-20 Brian ruled that the superseding Warrants are recorded by committing them as unauthorized drafts ("Commit as drafts"). This revision was committed under that ruling, so ADR-0023 is in effect. S1's entry still waits for S0's dormancy step (stage index).

## Prerequisites

LIM-WAR-0005

Dependency readiness requires the exact applicable deliverables and actual scoped authorization; the existence of a dependency manifest or green structural check is insufficient. Under ADR-0023, M22's build begins with the stage S5 entry packet and needs LIM-WAR-0005's applicable deliverables built, with their gating tests active and their fail-proof recorded. The dependency's independent evidence comes from the unified pass; it is required before this Warrant's completion claim, not before its build.

## Assumptions and Blocking Unknowns

- Brian accepted SAS revision `0.2.0-proposed.1` on 2026-10-20. Its OpenWarrant registration stays pending until an authority register exists, so the tool still reports the revision as proposed. This Warrant's authorization is pending; no acting roles or signatures are supplied.
- Candidate baseline, required reviews, actual gate outcomes and evidence eligibility must be observed at dispatch.
- Frozen-source conflicts and stale absolute test-count predictions follow the accepted SAS's explicit gap dispositions; otherwise escalate to Brian. Preserve exact named tests, per-step deltas and thresholds.
- Missing accepted amendments, unavailable evidence, unexamined independence or unqualified dependency outcomes block their affected claim.
- ADR-0023 §4 un-ignores each quarantined test "in the commit that implements its feature". M22's frozen steps implement full rendering at M22.2 and block patches at M22.3, each running its gate with `--run-ignored ignored-only`, and remove both ignores in a later step, M22.4. No exact accepted coordinate disposes of the difference, so it is an explicit gap under SAS §1. Owner: Brian (T1), at S5's entry with the Phase 1 amendment ledger. Evidence needed: his ruling and, if it moves the flips into M22.2 and M22.3, a Phase 1 amendment restating the frozen commands of M22.2 to M22.4. Affected requirements: LIM-SAS-RQ-010 and LIM-SAS-RQ-019. Blocked: the two flips (STAGE-004) until he rules.

## Draft allocation provenance

The draft was allocated by `war new` using the supplied OpenWarrant binary. Its journal actor is `agent://claude` because this build hard-codes that performer label in `Repository::performer`; the drafting session used Codex. The label is a tool default, not evidence of a distinct reviewer or human identity. The generated journal is retained unchanged.

## Revision 2026-10-20

Revised to follow the build-first order of ADR-0023. Brian accepted ADR-0023 and SAS revision `0.2.0-proposed.1` on 2026-10-20, and gave the M17.6 GO under ADR-0023, recorded in ADR-0024. M22 moves into stage S5, which builds the `backends/html` crate, and its qualification moves to the unified pass. This supersedes the earlier sequencing, under which the GO waited for HAQP-1a and final suite ratification followed M24 HAQP-1b under ADR-0021. Scope and the frozen M22 work order are unchanged; the revision records the timing of the two flips against M22's frozen steps as an explicit gap for Brian. This Warrant remains an unauthorized draft: the GO authorizes building, not this Warrant, and no role, signature or authorization is supplied here. The journal is unchanged, because `war note` accepts only light Warrants and their items. This section describes the revision; it is not the revision's record.

This Warrant is an unauthorized draft, so the revision is made in place: OpenWarrant §31 amendment records cover revisions after authorization. On 2026-10-20 Brian ruled that committing the revised drafts records them ("Commit as drafts"); no agent signs or authorizes a Warrant. With this revision recorded, ADR-0023 is in effect (see Authority).
