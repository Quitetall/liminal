---
schema: oh.war/atom/v1
warrant_uuid: 01a15896-b2ec-74dd-a9c2-13a5d07299be
role: basis
jurisdiction: authored
order: 20
classification: internal
---

# Basis

## Requirements

This Warrant implements `sas://LIM-SAS-RQ-019`:

> Build Phases 1–12 before qualification in the order of the roadmap's stage index; end each stage with a non-qualifying build exit: demo on real data, gating tests flipped with recorded fail-proof, `just ci` receipt, accepted goldens and ADRs, and Brian's acknowledgement (ADR-0023).

It contributes the program-level part: the stage index, the entry packet that opens each stage, the build exit that closes it, and the record that every stage from S1 to S19 reached its exit in order. The contribution is partial. Each stage's deliverables belong to that stage's Warrants, and RQ-019 is met only when all of them reach their build exits. Qualification of what the build produces belongs to LIM-SAS-RQ-026.

Related SAS clauses:

- §2 GAP-009: build first, qualify once.
- §3: the M17.6 GO authorizes building Phases 1–12 and qualifies, ratifies and releases nothing.
- §98: later phases receive mechanical Warrants at their stage entries, and each phase exit is first reached as a non-qualifying build exit.
- §100: the first release follows the unified pass.
- §101: model review runs on Brian's request and as the pass's two blind reviews; human review and independent release gates remain required.

## Governing Sources

- `docs/sas/LIMINAL_Software_Architecture_Specification.md` — revision `0.2.0-proposed.1`: §2 GAP-009, §3, §98, §100, §101 and §106 (RQ-019).
- `docs/migration/sas-0.2.0-acceptance-receipt.md` and `docs/migration/sas-0.2.0-impact-analysis.md`.
- `docs/execution/M17.md` — AM-17.21 records the build-first disposition of M17 and of the amendments ADR-0023 replaces.
- `docs/execution/phase0-amendments.md` — AM-17.2's quarantine, which ADR-0023 lifts, and AM-17.3's addition-over-mutation rule.
- `docs/execution/00-protocol.md` — responsibility tiers and executor rules (§7).
- `docs/roadmap/PRODUCTION_ROADMAP.md` — the stage index under ADR-0023 §1, since `dcfe08e8`.
- `docs/adr/0025-close-the-phase-0-amendment-ledger.md` — proposed; it closes the Phase 0 amendment ledger, which S0's exit needs.
- `docs/execution/phases.md` and `docs/execution/M18.md` to `docs/execution/M24.md` — the historical phase breakdown and Phase 1's frozen work orders, which the stage Warrants carry.

## Decisions relied on

- **ADR-0023** (accepted 2026-10-20): the build order (§1), the lifted quarantine (§4), the build rule that replaces AM-17.20 clauses 1–3 (§6), build exits (§7), T1 during the build (§8), what stays binding (§10) and review (§11).
- **ADR-0024** (accepted 2026-10-20): Brian's M17.6 GO, which authorizes building Phases 1–12 in the order the stage index keeps.
- **ADR-0015 to ADR-0019**: they stay accepted with their exact text, which `conformance/tests/phase0.rs` requires. ADR-0015 is to be amended by AM-15.2 (the dialect contract), never superseded. ADR-0018's interpretive oracles remain, and ADR-0019 still requires one ADR per new dependency.
- **ADR-0020 and ADR-0021**: their text is unchanged, except ADR-0021's status line, which `68b629c8` changed to record that ADR-0023 supersedes its sequencing. Their pinned lines stay byte-identical (`crates/liminal-xtask/src/formal.rs`). ADR-0023 supersedes ADR-0021's sequencing only.

## Authority

Brian accepted SAS revision `0.2.0-proposed.1` (SHA-256 `b97917f641fbcfd5b7fb39436472644b1fdb64e533de8989d24c8a12de31f8e1`) together with ADR-0023 on 2026-10-20 (`docs/migration/sas-0.2.0-acceptance-receipt.md`). Under SAS §1 that revision governs. Its OpenWarrant revision record stays `proposed` because the repository has no authority register; none is created here.

ADR-0024's GO authorizes building Phases 1–12. It is a phase decision, not this Warrant's authorization, and it qualifies, ratifies and releases nothing. This Warrant's authorization is pending. This draft supplies no authorization, signature, acting role, resolution or acknowledgement.

ADR-0023 takes effect only with SAS revision `0.2.0-proposed.1` accepted by digest and the superseding Warrants recorded (ADR-0023, last paragraph; SAS §101). Both conditions hold. The revision is accepted, and on 2026-10-20 Brian ruled that the superseding Warrants, the program Warrants for RQ-019, RQ-020, RQ-025 and RQ-026 among them, are recorded by committing them as unauthorized drafts ("Commit as drafts"). They were committed under that ruling, so ADR-0023 is in effect. S1 enters once S0's dormancy step has landed, through its T1 entry packet.

## Prerequisites

- Done: ADR-0023 and SAS `0.2.0-proposed.1` accepted, and the GO recorded in ADR-0024.
- Stage S1 enters through its T1 entry packet once S0's dormancy step (LIM-SAS-RQ-020; LIM-WAR-0014) has landed and the superseding Warrants are recorded, so that ADR-0023 is in effect (ADR-0024, Consequences; ADR-0023, last paragraph; SAS §101). That is the stage index's condition. S0's other exit items, among them Brian's acceptance of ADR-0025, which closes the Phase 0 amendment ledger (LIM-WAR-0001), are due by S0's exit, not by S1's entry. S1 builds groundwork under its own Warrant; Phase 1's delivery Warrants, LIM-WAR-0002 to LIM-WAR-0008, are dispatched at S5 and need Phase 0's build exit (LIM-WAR-0001).
- Each later stage starts after the previous stage's build exit, unless the stage index records that two stages may overlap.

Dependency readiness requires the exact applicable deliverables, independent evidence and actual scoped authorization; the existence of a dependency manifest or green structural check is insufficient. A build exit is not qualification and does not make a dependency qualified.

## Assumptions

- **A-001 (high):** ADR-0023 and ADR-0024 stand, and none of ADR-0023's reversal triggers has fired. If one fires, a later ADR re-sequences the work, and this Warrant is amended or superseded. That is a blocking unknown for every stage not yet started.
- **A-002 (medium):** the planned stage order in the work order matches the stage index, which landed at `dcfe08e8`. The index governs; where the two differ, the work order is amended to match it.
- **A-003 (medium):** later phases' stage Warrants are authored at their stage entries and carry their phases' complete obligations (SAS §98). This Warrant does not restate those obligations.
- **A-004 (medium):** Brian can make each stage's entry and exit decisions in time. The impact analysis names T1 load as a risk and batches the decisions into entry and exit packets.
- **A-005 (high):** `just gates` remains the meter of active and deferred tests, so each stage can predict its delta and reconcile it at the exit.

## Constraints

- Each stage's implementation files are governed by that stage's Warrants. This Warrant governs only the stage index, the entry and exit packets and the order of stages.
- Several of LIM-WAR-0001 to LIM-WAR-0012 cite `docs/roadmap/PRODUCTION_ROADMAP.md`, which has held the stage index since `dcfe08e8`. The index names those Warrants in its Warrants table without linking to their atoms. The roadmap it replaced, with its links and historical rows, stays in git history, last revised at `dd3a110b`, and the index's Historical record keeps the facts that remain true.
- The HAQP instrument and its evidence belong to LIM-WAR-0014 (LIM-SAS-RQ-020) while dormant, and to LIM-WAR-0016 (LIM-SAS-RQ-026) in the pass.

## Draft allocation provenance

`war plan new --preset feature` (OpenWarrant `war 1.0.0-alpha.4`) allocated this draft on 2026-10-20 with profile `delivery`. The preset writes `assurance_level = "basic"`; the manifest was changed to `controlled` to match LIM-WAR-0001 to LIM-WAR-0012, because the command has no assurance option. There is no roadmap record for `war plan roadmap assign` to write into (`war plan roadmap` reports "no roadmap record at docs/roadmap; this program still reads SAS §98"), so the `[[implements]]` and `[[roadmap]]` entries were written into the manifest by hand, as in the existing Warrants. The journal's actor is `agent://claude`, the tool's default performer label; a Claude Code agent session drafted this Warrant. That is not independent review or a human identity. The generated journal is retained unchanged.
