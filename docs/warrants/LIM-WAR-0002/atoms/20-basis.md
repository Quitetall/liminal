---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7c9-7f31-9cc2-098f7d32db3e
role: basis
jurisdiction: authored
order: 20
classification: internal
---

# Basis

## Governing Sources

- `docs/execution/M18.md` — complete work order, including every frozen schema, algorithm, named gate, step, amendment and gap.
- `docs/sas/LIMINAL_Software_Architecture_Specification.md`
- `docs/migration/consolidation-policy.md`
- `docs/execution/00-protocol.md`
- `docs/adr/0020-require-high-assurance-phase-1-suite-qualification.md`
- `docs/adr/0021-stage-haqp-1-qualification-around-phase-1-authorization.md` — its HAQP-1a and HAQP-1b definitions stand; ADR-0023 supersedes its sequencing.
- `docs/adr/0023-build-all-phases-first-and-qualify-once.md` — build every phase first, then use Liminal, then qualify once.
- `docs/adr/0024-phase-0-go-no-go-build-all-phases.md` — Brian's M17.6 GO under ADR-0023.
- `docs/migration/sas-0.2.0-acceptance-receipt.md` and `docs/migration/sas-0.2.0-impact-analysis.md` — acceptance of SAS `0.2.0-proposed.1` and this Warrant's disposition.
- `docs/execution/M17.md` AM-17.21 — M17's dispositions under ADR-0023, including the lifted Phase 1 test quarantine.

## Authority

Before acceptance of the exact proposed SAS revision/digest, v4/R4 and accepted scoped amendments retain authority. Brian accepted SAS revision `0.2.0-proposed.1` by digest on 2026-10-20, so under SAS §1 it now governs. Read its authority/reconciliation clauses, including GAP-009, alongside the complete incorporated source obligations. No historical source is edited here. Brian's actual M17.6 GO is required before Phase 1 execution; he gave it on 2026-10-20 under ADR-0023, and ADR-0024 records it. That GO authorizes building Phases 1–12, M18 included; it qualifies, ratifies and releases nothing. Final suite ratification occurs only after the unified pass, which runs HAQP-1a and HAQP-1b together after the build and the use period (ADR-0023 §9).

ADR-0023 takes effect only with SAS revision `0.2.0-proposed.1` accepted by digest and the superseding Warrants recorded (ADR-0023, last paragraph; SAS §101). Both conditions hold. The revision is accepted, and on 2026-10-20 Brian ruled that the superseding Warrants are recorded by committing them as unauthorized drafts ("Commit as drafts"). This revision was committed under that ruling, so ADR-0023 is in effect. S1's entry still waits for S0's dormancy step (stage index).

## Prerequisites

LIM-WAR-0001

From LIM-WAR-0001 this delivery needs Phase 0's build exit: M17's remaining obligations and the M17.6 GO (SAS §98; ADR-0024). M17.5 and M17.9 (the qualified HAQP-1a packet and fresh blind-review dispositions) move to the unified pass and do not gate this build. The delivery also needs stage S1's dialect contract and compact dialect, built under stage S1's own Warrant, and stage S5's entry packet.

Dependency readiness requires the exact applicable deliverables, their build-exit evidence and actual scoped authorization; the existence of a dependency manifest or green structural check is insufficient. Independent evidence for every dependency comes from the unified pass.

## Assumptions and Blocking Unknowns

- SAS `0.2.0-proposed.1` is accepted; its OpenWarrant registration is pending. The GO under ADR-0023 authorizes the M18 work once ADR-0023 is in effect (see Authority), but this Warrant's own authorization is pending: it remains an unauthorized draft, and no acting roles or signatures are supplied.
- Candidate baseline, required reviews, actual gate outcomes and evidence eligibility must be observed at dispatch.
- Frozen-source conflicts and stale absolute test-count predictions follow the accepted SAS's explicit gap dispositions, GAP-003 and GAP-009 among them; otherwise escalate to Brian. Preserve exact named tests, per-step deltas and thresholds.
- Missing accepted amendments, unavailable evidence, unexamined independence or unqualified dependency outcomes block their affected claim. Until the unified pass no dependency is qualified and no blind independent review runs (ADR-0023 §§2, 11), so unqualified outcomes and unexamined independence block qualification and completion claims, not the stage S5 build exit.

## Draft allocation provenance

The draft was allocated by `war new` using the supplied OpenWarrant binary. Its journal actor is `agent://claude` because this build hard-codes that performer label in `Repository::performer`; the drafting session used Codex. The label is a tool default, not evidence of a distinct reviewer or human identity. The generated journal is retained unchanged.

## Revision 2026-10-20

On 2026-10-20 Brian accepted ADR-0023 and SAS revision `0.2.0-proposed.1` (SHA-256 `b97917f641fbcfd5b7fb39436472644b1fdb64e533de8989d24c8a12de31f8e1`), and gave the M17.6 GO under ADR-0023, which ADR-0024 records. Before this revision the draft gated M18 on the whole of LIM-WAR-0001, HAQP-1a included, and placed final suite ratification after M24 HAQP-1b under ADR-0021. As the impact analysis's Warrants table directs, this revision changes the draft's order, not its scope:

- the GO under ADR-0023 authorizes building M18;
- M18 is delivered in stage S5; stage S1 first builds the dialect contract and the compact dialect against the M18 D-clauses;
- the exit is a build exit, which qualifies, ratifies and releases nothing;
- M18's HAQP evidence, the blind reviews and suite ratification move to the unified pass.

The frozen surfaces, named gate, steps and tiers are unchanged. This Warrant remains an unauthorized draft: the GO authorizes the work, not this Warrant, and no authorization, acceptance, signature or resolution is recorded for it. The journal's original event is unchanged. This section describes the revision; it is not the revision's record.

This Warrant is an unauthorized draft, so the revision is made in place: OpenWarrant §31 amendment records cover revisions after authorization. On 2026-10-20 Brian ruled that committing the revised drafts records them ("Commit as drafts"); no agent signs or authorizes a Warrant. With this revision recorded, ADR-0023 is in effect (see Authority).
