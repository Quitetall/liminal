---
schema: oh.war/atom/v1
warrant_uuid: 01a1589b-e6ca-758d-8a9b-8c6595f251e3
role: basis
jurisdiction: authored
order: 20
classification: internal
---

# Basis

## Requirements

This Warrant implements `sas://LIM-SAS-RQ-025`:

> Use Liminal on real material before qualification, and start the unified pass only when the use period's exit criteria hold and Brian calls it.

It contributes the use period's terms (material, bug ledger and exit criteria), the use itself with its fixes, the exit report, and the record of Brian's call. The contribution is partial: this proposal never claims to fulfill the complete SAS. The second half of the requirement binds the pass as well, so LIM-WAR-0016 (LIM-SAS-RQ-026) also refuses to start before the call.

Related SAS clauses:

- §2 GAP-009: every phase is built, then Liminal is used, then HAQP-1a and HAQP-1b run together in one pass.
- §3: the held-out corpora stay protected, and no new corpus access permission is granted.
- §100: nothing is released before the pass.

## Governing Sources

- `docs/adr/0023-build-all-phases-first-and-qualify-once.md` — the Decision ("built through every phase, 1 to 12, then used, then qualified once"), §9 and the reversal triggers.
- `docs/sas/LIMINAL_Software_Architecture_Specification.md` — revision `0.2.0-proposed.1`: §2 GAP-009, §3, §100 and §106 (RQ-025).
- `docs/migration/sas-0.2.0-impact-analysis.md` and `docs/migration/sas-0.2.0-acceptance-receipt.md`.
- `docs/execution/M17.md` — AM-17.20's S1/S2/S3 bar for qualification findings, which the use period's bug classes follow in spirit.
- `docs/roadmap/PRODUCTION_ROADMAP.md` — the stage index, whose U entry records this period's terms.

## Decisions relied on

- **ADR-0023** (accepted 2026-10-20): build, use, then qualify once; the pass starts after the use period's exit criteria hold and Brian calls it.
- **ADR-0024** (accepted 2026-10-20): the GO for the build that precedes this period. It qualifies, ratifies and releases nothing.

## Authority

Brian accepted SAS revision `0.2.0-proposed.1` (SHA-256 `b97917f641fbcfd5b7fb39436472644b1fdb64e533de8989d24c8a12de31f8e1`) together with ADR-0023 on 2026-10-20 (`docs/migration/sas-0.2.0-acceptance-receipt.md`). Under SAS §1 that revision governs. Its OpenWarrant revision record stays `proposed` because the repository has no authority register; none is created here.

This Warrant's authorization is pending. This draft supplies no authorization, signature, acting role or resolution, and it neither accepts the exit criteria nor calls the pass.

## Prerequisites

- The build: every stage from S1 to S19 at its acknowledged build exit (LIM-SAS-RQ-019; LIM-WAR-0013). In the stage index the use period U follows S19.
- The dormant instrument holds through this period (LIM-SAS-RQ-020; LIM-WAR-0014).
- Brian accepts the exit criteria before any use counts toward them. Material that earlier stages already support may be used before S19's exit; whether that use counts is for the accepted criteria to say. The proposed duration criterion counts it, and requires at least four weeks after the last stage's exit.

Dependency readiness requires the exact applicable deliverables, independent evidence and actual scoped authorization; the existence of a dependency manifest or green structural check is insufficient.

## Assumptions

- **A-001 (medium):** the exit criteria Brian accepts are close to those proposed in the work order. Those come from the stage S0 plan, not from an accepted record. This is a blocking unknown: until Brian accepts criteria, the period cannot close and the pass cannot be called.
- **A-002 (medium):** the stage exits deliver what the material needs. Notes in Neovim need the daemon and editor workflow (stage S8); chess needs stage S3; the OpenWarrant corpus needs stage S6 and the existing OpenWarrant compiler. Material that is not usable is named in the exit report, not counted.
- **A-003 (medium):** Brian's material can be used without risking its loss. Real data loss is one of ADR-0023's reversal triggers. How the material is protected during use is settled when the terms are accepted (STAGE-002); this draft does not choose a mechanism.
- **A-004 (medium):** Brian has time for regular use. The duration criterion assumes it, and the exit report shows the use actually recorded.

## Constraints

- Files this Warrant touches: the use period's entry in the stage index (shared with LIM-WAR-0013), the bug ledger, and fixes across the workspace, each with its regression test. It never writes `spec/v4` and never reads, lists, hashes or tunes the held-out corpus.
- Other Warrants: a fix in a stage's area respects that stage Warrant's frozen surfaces. LIM-WAR-0014 keeps the instrument dormant through this period. LIM-WAR-0016 (LIM-SAS-RQ-026) prepares the pass during it. Parity checks run on the OpenWarrant corpus during use are observations, not LIM-WAR-0011's parity evidence, which waits for the qualified base after the pass. They run only if Brian rules that they may precede LIM-WAR-0011's observable declaration (the explicit gap recorded there).

## Draft allocation provenance

`war plan new --preset feature` (OpenWarrant `war 1.0.0-alpha.4`) allocated this draft on 2026-10-20 with profile `delivery`. The preset writes `assurance_level = "basic"`; the manifest was changed to `controlled` to match LIM-WAR-0001 to LIM-WAR-0012, because the command has no assurance option. There is no roadmap record for `war plan roadmap assign` to write into, so the `[[implements]]` and `[[roadmap]]` entries were written into the manifest by hand, as in the existing Warrants. The journal's actor is `agent://claude`, the tool's default performer label; a Claude Code agent session drafted this Warrant. That is not independent review or a human identity. The generated journal is retained unchanged.
