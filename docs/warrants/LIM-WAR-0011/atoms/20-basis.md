---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7fa-7291-a24d-ced6a633a34e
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

Before acceptance of the exact proposed SAS revision/digest, v4/R4 and accepted scoped amendments retained authority. Brian has since accepted SAS revision `0.2.0-proposed.1`, SHA-256 `b97917f641fbcfd5b7fb39436472644b1fdb64e533de8989d24c8a12de31f8e1`, on 2026-10-20 (receipt `docs/migration/sas-0.2.0-acceptance-receipt.md`). It succeeds the accepted `0.1.0-proposed.1` and, under SAS §1, now governs; its OpenWarrant revision record stays `proposed` until an authority register exists. Read its authority and reconciliation clauses, GAP-009 included, alongside the complete incorporated source obligations. No historical source is edited here. ADR-0024's M17.6 GO authorizes building Phases 1–12; it qualifies, ratifies and releases nothing, so it does not authorize this Warrant. The actual scoped authorizing decision is required before dispatch; this draft supplies none.

ADR-0023 takes effect only with SAS revision `0.2.0-proposed.1` accepted by digest and the superseding Warrants recorded (ADR-0023, last paragraph; SAS §101). Both conditions hold. The revision is accepted, and on 2026-10-20 Brian ruled that the superseding Warrants are recorded by committing them as unauthorized drafts ("Commit as drafts"). This revision was committed under that ruling, so ADR-0023 is in effect. S1's entry still waits for S0's dormancy step (stage index).

## Prerequisites

LIM-WAR-0010

The unified qualification pass (ADR-0023; LIM-SAS-RQ-026): parity evidence counts only on the qualified base after that pass, and LIM-WAR-0010's pins wait for the same base.

Dependency readiness requires the exact applicable deliverables, independent evidence and actual scoped authorization; the existence of a dependency manifest or green structural check is insufficient.

## Assumptions and Blocking Unknowns

- SAS acceptance was pending when this draft was written. Brian has since accepted the SAS, most recently revision `0.2.0-proposed.1` on 2026-10-20; its OpenWarrant revision record stays `proposed` until an authority register exists. This Warrant's authorization is still pending; no acting roles or signatures are supplied.
- Candidate baseline, required reviews, actual gate outcomes and evidence eligibility must be observed at dispatch.
- Frozen-source conflicts and stale absolute test-count predictions follow the proposed SAS explicit gap dispositions after acceptance; otherwise escalate to Brian. Preserve exact named tests, per-step deltas and thresholds.
- Missing accepted amendments, unavailable evidence, unexamined independence or unqualified dependency outcomes block their affected claim.
- The stage index's use period runs the OpenWarrant corpus against the existing compiler as a diagnostic, and LIM-WAR-0015 plans those runs as parity checks recorded as observations. They come before any observable declaration exists. SAS §100 orders byte observables and semantic IR fields declared before the comparison, and LIM-SAS-RQ-015 requires them predeclared. Whether a diagnostic run counts as such a comparison is not disposed by an exact accepted coordinate, so it is an explicit gap under SAS §1. Owner: Brian (T1), when he accepts the use period's material (LIM-WAR-0015, STAGE-002). Evidence needed: his ruling. Affected requirement: LIM-SAS-RQ-015. Blocked: any use-period run that compares Liminal's output with the oracle, until he rules.

## External coordination boundary

`OW-WAR-0040` is an external OpenWarrant program-phase compatibility prerequisite in `/mnt/4tb/openwarrant-liminal-phases`, based on OpenWarrant source revision `8bc3978`. This is a prose source coordinate, not an invented federation URI, enterprise ID, resolution or release pin. Re-observe its real accepted revision, evidence and authorized outcome before using it for integration eligibility.

## Draft allocation provenance

The draft was allocated by `war new` using the supplied OpenWarrant binary. Its journal actor is `agent://claude` because this build hard-codes that performer label in `Repository::performer`; the drafting session used Codex. The label is a tool default, not evidence of a distinct reviewer or human identity. The generated journal is retained unchanged.

## Revision 2026-10-20

On 2026-10-20 Brian accepted ADR-0023 (build all phases first; qualify once) with SAS revision `0.2.0-proposed.1`, SHA-256 `b97917f641fbcfd5b7fb39436472644b1fdb64e533de8989d24c8a12de31f8e1`, and gave the M17.6 GO under ADR-0023, recorded in ADR-0024. The receipt is `docs/migration/sas-0.2.0-acceptance-receipt.md`. The impact analysis, `docs/migration/sas-0.2.0-impact-analysis.md`, amends this Warrant's dependency to the unified pass. This revision:

- runs this Warrant's comparisons only on the qualified base after the unified pass, with LIM-SAS-RQ-015 unchanged, and keeps OBL-004: accepted observables are fixed before any parity comparison;
- records that the stage index builds the parity harness in stage S6, which runs no comparison, and records as an explicit gap for Brian whether the use period's diagnostic runs over the OpenWarrant corpus may precede the declaration;
- adds the unified pass to the prerequisites, and updates the Authority section, the SAS-acceptance assumption and the campaign-preservation rule to match.

ADR-0023 supersedes ADR-0021's sequencing; ADR-0021's definitions of HAQP-1a and HAQP-1b stand. The GO authorizes building Phases 1–12 and qualifies, ratifies and releases nothing. This Warrant remains an unauthorized draft: it supplies no acting role, signature, authorization, acceptance or resolution.

This Warrant is an unauthorized draft, so the revision is made in place: OpenWarrant §31 amendment records cover revisions after authorization. On 2026-10-20 Brian ruled that committing the revised drafts records them ("Commit as drafts"); no agent signs or authorizes a Warrant. With this revision recorded, ADR-0023 is in effect (see Authority).
