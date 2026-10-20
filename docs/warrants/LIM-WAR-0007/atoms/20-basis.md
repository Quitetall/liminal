---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7df-7062-8c69-bd19f6e47bf5
role: basis
jurisdiction: authored
order: 20
classification: internal
---

# Basis

## Governing Sources

- `docs/execution/M23.md` — complete work order, including every frozen schema, algorithm, named gate, step, amendment and gap.
- `docs/sas/LIMINAL_Software_Architecture_Specification.md`
- `docs/migration/consolidation-policy.md`
- `docs/execution/00-protocol.md`
- `docs/adr/0020-require-high-assurance-phase-1-suite-qualification.md` — its thresholds apply in the unified pass, as minimums for every family (SAS §3).
- `docs/adr/0021-stage-haqp-1-qualification-around-phase-1-authorization.md` — its definitions of HAQP-1a and HAQP-1b stand; ADR-0023 supersedes its sequencing.
- `docs/adr/0023-build-all-phases-first-and-qualify-once.md` — build every phase first, then use Liminal, then qualify once.
- `docs/adr/0024-phase-0-go-no-go-build-all-phases.md` — Brian's M17.6 GO under ADR-0023.
- `docs/migration/sas-0.2.0-acceptance-receipt.md` and `docs/migration/sas-0.2.0-impact-analysis.md` — the acceptance of SAS `0.2.0-proposed.1` and this Warrant's disposition.
- `docs/roadmap/PRODUCTION_ROADMAP.md` — the central roadmap, which ADR-0023 makes the stage index (S0–S19, then the use period U and the pass Q).
- `docs/adr/0025-close-the-phase-0-amendment-ledger.md` — accepted 2026-10-20; Brian ratified AM-23.2 in its Table B.

## Authority

Before acceptance of the exact proposed SAS revision/digest, v4/R4 and accepted scoped amendments retained authority. Brian has since accepted SAS revision `0.2.0-proposed.1`, SHA-256 `b97917f641fbcfd5b7fb39436472644b1fdb64e533de8989d24c8a12de31f8e1`, on 2026-10-20. It succeeds the accepted `0.1.0-proposed.1` and, under SAS §1, is the governing specification. Read its authority and reconciliation clauses, GAP-009 included, alongside the complete incorporated source obligations. No historical source is edited here.

Phase 1 execution required Brian's M17.6 GO. He gave it on 2026-10-20 under ADR-0023, and ADR-0024 records it. The GO authorizes building Phases 1–12 in the order of the roadmap's stage index, this M23 work included; it qualifies, ratifies and releases nothing (SAS §3). The work is delivered in stage S5 under the unchanged M23 work order, and is first reached as a non-qualifying build exit (SAS §98; LIM-SAS-RQ-019).

Final suite ratification no longer follows M24 HAQP-1b under ADR-0021. It follows the unified pass, in which HAQP-1a and HAQP-1b run together over the whole system after the build and the use period, and it goes phase by phase (ADR-0023 §9; SAS §98; LIM-SAS-RQ-026). M23.md's status line keeps the old order as history (authorization after HAQP-1a, ratification after HAQP-1b at M24); GAP-009 governs the order now.

ADR-0023 takes effect only with SAS revision `0.2.0-proposed.1` accepted by digest and the superseding Warrants recorded (ADR-0023, last paragraph; SAS §101). Both conditions hold. The revision is accepted, and on 2026-10-20 Brian ruled that the superseding Warrants are recorded by committing them as unauthorized drafts ("Commit as drafts"). This revision was committed under that ruling, so ADR-0023 is in effect. S1's entry still waits for S0's dormancy step (stage index).

## Prerequisites

LIM-WAR-0006

Dependency readiness requires the exact applicable deliverables, independent evidence and actual scoped authorization; the existence of a dependency manifest or green structural check is insufficient.

Under ADR-0023 the work also waits for its place in the stage order. Stage S5 opens with its entry packet: a stage plan, born-ignored gating tests, the ADRs and RFCs it needs, and its dependency admissions. LIM-WAR-0006 is also delivered in stage S5, so during the build its readiness means its deliverables built, with their gating tests active and fail-proof recorded. Its blind reviews and qualification come in the unified pass. They are not readiness conditions during the build, but this Warrant's completion claim still needs them.

## Assumptions and Blocking Unknowns

- Brian accepted SAS `0.2.0-proposed.1` and gave the M17.6 GO on 2026-10-20. OpenWarrant registration of that revision and any OpenWarrant authorization of this Warrant remain pending; no acting roles or signatures are supplied.
- Candidate baseline, required reviews, actual gate outcomes and evidence eligibility must be observed at dispatch.
- Frozen-source conflicts and stale absolute test-count predictions follow the accepted SAS's explicit gap dispositions, GAP-009 included; otherwise escalate to Brian. Preserve exact named tests, per-step deltas and thresholds.
- Missing accepted amendments, unavailable evidence, unexamined independence or unqualified dependency outcomes block their affected claim.

## Draft allocation provenance

The draft was allocated by `war new` using the supplied OpenWarrant binary. Its journal actor is `agent://claude` because this build hard-codes that performer label in `Repository::performer`; the drafting session used Codex. The label is a tool default, not evidence of a distinct reviewer or human identity. The generated journal is retained unchanged.

## Revision 2026-10-20

This revision applies the build-first order. On 2026-10-20 Brian accepted ADR-0023 with SAS revision `0.2.0-proposed.1` and gave the M17.6 GO under ADR-0023, recorded in ADR-0024. Following the SAS 0.2.0 impact analysis and SAS §98:

- this Warrant's work is delivered in roadmap stage S5 and first reached as part of its non-qualifying build exit;
- its scope is unchanged;
- the unified pass qualifies it.

Stage S5's fuzz and bench gates are per-dialect; they leave the frozen M23 inventory unchanged. That inventory's seven fuzz targets rest on AM-23.2, which Brian ratified in ADR-0025's Table B on 2026-10-20.

The revision updates the Authority, Prerequisites and Assumptions above, and the matching statements in the intent, work order and assurance atoms. It signs, authorizes, accepts and resolves nothing. The GO authorizes building this work; it is not an authorization of this Warrant, and none is supplied here. This Warrant remains an unauthorized draft. The journal is unchanged: this build of `war` journals notes only on light Warrants and items, and appends no event by hand.

This Warrant is an unauthorized draft, so the revision is made in place: OpenWarrant §31 amendment records cover revisions after authorization. On 2026-10-20 Brian ruled that committing the revised drafts records them ("Commit as drafts"); no agent signs or authorizes a Warrant. With this revision recorded, ADR-0023 is in effect (see Authority).
