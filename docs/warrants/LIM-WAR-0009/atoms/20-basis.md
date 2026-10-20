---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7f0-7d72-83b7-7cd4017226fd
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

Before acceptance of the exact proposed SAS revision/digest, v4/R4 and accepted scoped amendments retained authority. Brian has since accepted SAS revision `0.2.0-proposed.1`, SHA-256 `b97917f641fbcfd5b7fb39436472644b1fdb64e533de8989d24c8a12de31f8e1`, on 2026-10-20. It succeeds the accepted `0.1.0-proposed.1` and, under SAS §1, now governs. Read its authority and reconciliation clauses, GAP-009 included, alongside the complete incorporated source obligations. No historical source is edited here. The actual scoped authorizing decision is required before dispatch; this draft supplies none.

ADR-0023 takes effect only with SAS revision `0.2.0-proposed.1` accepted by digest and the superseding Warrants recorded (ADR-0023, last paragraph; SAS §101). Both conditions hold. The revision is accepted, and on 2026-10-20 Brian ruled that the superseding Warrants are recorded by committing them as unauthorized drafts ("Commit as drafts"). This revision was committed under that ruling, so ADR-0023 is in effect. S1's entry still waits for S0's dormancy step (stage index).

## Prerequisites

LIM-WAR-0008

Dependency readiness requires the exact applicable deliverables, independent evidence and actual scoped authorization; the existence of a dependency manifest or green structural check is insufficient.

Under ADR-0023, what the stage S6 work needs from LIM-WAR-0008 is its M24 aggregate at stage S5's build exit, with its gating tests active and fail-proof recorded. LIM-WAR-0008's HAQP-1b, review and ratification are delivered by the unified pass. They are not readiness conditions for the S6 work, but this Warrant's completion claim still needs them.

## Assumptions and Blocking Unknowns

- SAS acceptance was pending when this draft was written. Brian has since accepted the SAS, most recently revision `0.2.0-proposed.1` on 2026-10-20; its OpenWarrant revision record stays `proposed` until an authority register exists. This Warrant's authorization is still pending; no acting roles or signatures are supplied.
- Candidate baseline, required reviews, actual gate outcomes and evidence eligibility must be observed at dispatch.
- Frozen-source conflicts and stale absolute test-count predictions follow the proposed SAS explicit gap dispositions after acceptance; otherwise escalate to Brian. Preserve exact named tests, per-step deltas and thresholds.
- Missing accepted amendments, unavailable evidence, unexamined independence or unqualified dependency outcomes block their affected claim.

## External coordination boundary

`OW-WAR-0040` is an external OpenWarrant program-phase compatibility prerequisite in `/mnt/4tb/openwarrant-liminal-phases`, based on OpenWarrant source revision `8bc3978`. This is a prose source coordinate, not an invented federation URI, enterprise ID, resolution or release pin. Re-observe its real accepted revision, evidence and authorized outcome before using it for integration eligibility.

## Draft allocation provenance

The draft was allocated by `war new` using the supplied OpenWarrant binary. Its journal actor is `agent://claude` because this build hard-codes that performer label in `Repository::performer`; the drafting session used Codex. The label is a tool default, not evidence of a distinct reviewer or human identity. The generated journal is retained unchanged.

## Revision 2026-10-20

This revision applies the build-first order. On 2026-10-20 Brian accepted ADR-0023 (build all phases first; qualify once) with SAS revision `0.2.0-proposed.1` (receipt `docs/migration/sas-0.2.0-acceptance-receipt.md`), and gave the M17.6 GO under ADR-0023, recorded in ADR-0024. The GO authorizes building Phases 1–12 in the order of the roadmap's stage index and qualifies, ratifies and releases nothing. Following the impact analysis (`docs/migration/sas-0.2.0-impact-analysis.md`) and SAS §§98 and 100:

- the Warrant's build work moves from "after Phase 1 qualification" to stage S6, after stage S5's build exit;
- LIM-SAS-RQ-013's order is unchanged: Brian accepts the protocol, canonical IR and supported-document semantics before adapter implementation;
- stage S6 ends in a non-qualifying build exit, the unified pass qualifies the work, and nothing is released before that pass.

The deliverables, stages, tiers and milestones are unchanged. The revision updates the Governing Sources, Authority, Prerequisites and Assumptions above and the matching statements in the intent, work order and assurance atoms. ADR-0023 supersedes ADR-0021's sequencing; ADR-0021's definitions of HAQP-1a and HAQP-1b stand. This revision signs, authorizes, accepts and resolves nothing. The GO is not an authorization of this Warrant, and none is supplied here. This Warrant remains an unauthorized draft. The journal is unchanged: this build of `war` journals notes only on light Warrants and items, and appends no event by hand.

This Warrant is an unauthorized draft, so the revision is made in place: OpenWarrant §31 amendment records cover revisions after authorization. On 2026-10-20 Brian ruled that committing the revised drafts records them ("Commit as drafts"); no agent signs or authorizes a Warrant. With this revision recorded, ADR-0023 is in effect (see Authority).
