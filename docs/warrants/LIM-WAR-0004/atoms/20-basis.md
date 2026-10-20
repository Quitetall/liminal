---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7d1-7081-b846-87cd85197403
role: basis
jurisdiction: authored
order: 20
classification: internal
---

# Basis

## Governing Sources

- `docs/execution/M20.md` — complete work order, including every frozen schema, algorithm, named gate, step, amendment and gap.
- `docs/sas/LIMINAL_Software_Architecture_Specification.md` — revision `0.2.0-proposed.1`, accepted by Brian on 2026-10-20 (`docs/migration/sas-0.2.0-acceptance-receipt.md`).
- `docs/migration/consolidation-policy.md`
- `docs/execution/00-protocol.md`
- `docs/adr/0020-require-high-assurance-phase-1-suite-qualification.md`
- `docs/adr/0021-stage-haqp-1-qualification-around-phase-1-authorization.md` — its definitions of HAQP-1a and HAQP-1b stand; ADR-0023 supersedes its sequencing.
- `docs/adr/0023-build-all-phases-first-and-qualify-once.md` — build every phase first, then use Liminal, then qualify once.
- `docs/adr/0024-phase-0-go-no-go-build-all-phases.md` — Brian's M17.6 GO under ADR-0023.
- `docs/execution/M17.md` AM-17.21 — records ADR-0023's changes to M17, including the end of AM-17.2's Phase 1 test quarantine.
- `docs/adr/0025-close-the-phase-0-amendment-ledger.md` — accepted 2026-10-20; Brian ratified AM-20.1 in its Table B.
- `docs/execution/phase1-amendments.md` — the Phase 1 amendment ledger, which takes any follow-up M20 amendment.

## Authority

Brian accepted SAS revision `0.2.0-proposed.1` by digest on 2026-10-20; under SAS §1 it is the governing specification. Before any SAS revision was accepted, v4/R4 and accepted scoped amendments held authority. Read the SAS authority and reconciliation clauses (§§1–3, including GAP-009) alongside the complete incorporated source obligations. No historical source is edited here.

Brian gave the M17.6 GO on 2026-10-20 under ADR-0023, and ADR-0024 records it. Under SAS §3 the GO authorizes building Phases 1–12, M20 among them, in the stage index's order; it qualifies, ratifies and releases nothing. It is a phase decision, not this Warrant's authorization. Final suite ratification follows the unified pass, in which HAQP-1a and HAQP-1b run together once after stages S0–S19 and the use period; ratification then proceeds phase by phase (SAS GAP-009, LIM-SAS-RQ-026). M20's introductory prerequisite (authorization at M17.6 after HAQP-1a, ratification after M24 HAQP-1b) is reconciled by SAS GAP-002, whose ordering GAP-009 supersedes.

ADR-0023 takes effect only with SAS revision `0.2.0-proposed.1` accepted by digest and the superseding Warrants recorded (ADR-0023, last paragraph; SAS §101). Both conditions hold. The revision is accepted, and on 2026-10-20 Brian ruled that the superseding Warrants are recorded by committing them as unauthorized drafts ("Commit as drafts"). This revision was committed under that ruling, so ADR-0023 is in effect. S1's entry still waits for S0's dormancy step (stage index).

## Prerequisites

LIM-WAR-0003

M20 is built in stage S5, reached in the stage index's order (LIM-SAS-RQ-019), after M19's deliverables have landed. S5 opens with its entry packet: a stage plan, born-ignored gating tests, the ADRs and RFCs it needs, and its dependency admissions (ADR-0023 §1).

Dependency readiness requires the exact applicable deliverables, their evidence and actual scoped authorization; the existence of a dependency manifest or green structural check is insufficient. During the build that evidence includes the dependency's gating tests, flipped with recorded fail-proof (ADR-0023 §4). The dependency's independent evidence is delivered by the unified pass.

## Assumptions and Blocking Unknowns

- Brian accepted SAS `0.2.0-proposed.1` on 2026-10-20. Its OpenWarrant registration is pending, because no `docs/authority/roles.toml` exists. This Warrant's authorization is pending; no acting roles or signatures are supplied.
- Candidate baseline, required reviews, actual gate outcomes and evidence eligibility must be observed at dispatch.
- Frozen-source conflicts and stale absolute test-count predictions follow the accepted SAS's explicit gap dispositions; otherwise escalate to Brian. Preserve exact named tests, per-step deltas and thresholds.
- Missing accepted amendments, unavailable evidence, unexamined independence or unqualified dependency outcomes block their affected claim. Until the unified pass no dependency is qualified and no blind review runs (ADR-0023 §§2 and 11), so unqualified outcomes and unexamined independence block qualification and completion claims, not the S5 build exit.
- AM-20.1 (adding `lim fmt` and `lim expand` and extending `lim check`) is recorded in M20.md as proposed, to be ratified only with the Phase 1 suite, and M20's exit criteria require it ratified with the suite before implementation begins. Under ADR-0023 the suite is ratified only after the unified pass, so that criterion cannot hold as written. GAP-002 and GAP-009 reconcile M20's introductory prerequisite, not this criterion. The commands already exist: `ee3d3823` (2026-08-11) added them to `crates/liminal-cli/src/main.rs` while AM-20.1 was still proposed. ADR-0023 §8 lets no amendment survive a stage exit unratified, so AM-20.1 needs Brian's ruling before S0 exits. Brian ratified it in ADR-0025's Table B on 2026-10-20. The follow-up AM-20.2, which restates the exit criterion to match, is in M20.md and `docs/execution/phase1-amendments.md`, proposed under AM-17.16. Owner: Brian (T1). Evidence needed: his ratification of AM-20.2. Affected requirement: LIM-SAS-RQ-008. Blocked: S0's exit, and this Warrant's STAGE-001 until AM-20.2 is ratified.

## Draft allocation provenance

The draft was allocated by `war new` using the supplied OpenWarrant binary. Its journal actor is `agent://claude` because this build hard-codes that performer label in `Repository::performer`; the drafting session used Codex. The label is a tool default, not evidence of a distinct reviewer or human identity. The generated journal is retained unchanged.

## Revision 2026-10-20

Revised for the build-first order. On 2026-10-20 Brian accepted SAS revision `0.2.0-proposed.1` (SHA-256 `b97917f641fbcfd5b7fb39436472644b1fdb64e533de8989d24c8a12de31f8e1`) and ADR-0023, and gave the M17.6 GO under ADR-0023, recorded in ADR-0024. As the impact analysis (`docs/migration/sas-0.2.0-impact-analysis.md`) disposes for LIM-WAR-0002–0007, M20 is now built in stage S5 and ends in that stage's non-qualifying build exit; HAQP-1a and HAQP-1b run together once, in the unified pass after stages S0–S19 and the use period. Before this revision the basis required the GO before Phase 1 execution and placed final suite ratification after M24 HAQP-1b under ADR-0021. Scope, frozen surfaces, the named gate, steps and tiers are unchanged. The revision adds the fail-proof rule for flipping the gate (ADR-0023 §4) and routes AM-20.1 to Brian's ruling in ADR-0025's Table B, due before S0 exits (ADR-0023 §8).

The Warrant remains an unauthorized draft. This revision signs, authorizes, accepts and resolves nothing.

This Warrant is an unauthorized draft, so the revision is made in place: OpenWarrant §31 amendment records cover revisions after authorization. On 2026-10-20 Brian ruled that committing the revised drafts records them ("Commit as drafts"); no agent signs or authorizes a Warrant. With this revision recorded, ADR-0023 is in effect (see Authority).
