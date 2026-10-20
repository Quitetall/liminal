---
schema: oh.war/atom/v1
warrant_uuid: 01a15899-d281-758d-94e7-b4c260dd2eed
role: basis
jurisdiction: authored
order: 20
classification: internal
---

# Basis

## Requirements

This Warrant implements `sas://LIM-SAS-RQ-020`:

> Keep the HAQP instrument dormant during the build: packet v2 byte-frozen at a pinned baseline, merge gates verifying that baseline with negative controls, held-out protections reading HEAD, and workspace-wide censuses classifying new durable, concurrent and dependency surfaces.

It contributes the whole dormancy design and its upkeep until the pass. The contribution is recorded as partial, as in every Warrant of this corpus: the requirement holds only while the build lasts, so it is evidenced stage by stage, and this proposal never claims to fulfill the complete SAS.

Related SAS clauses:

- §2 GAP-009: the instrument stays dormant at a pinned baseline, and GAP-008's preservation applies to the dormant baseline.
- §3: HAQP thresholds are unchanged and run in the unified pass; the held-out corpora stay protected.
- §106 LIM-SAS-RQ-017: preserve campaign evidence and requalify whenever eligibility is invalidated. The impact analysis applies it to the dormant baseline and to the pass.

## Governing Sources

- `docs/adr/0023-build-all-phases-first-and-qualify-once.md` — §2 (qualification stops), §3 (the instrument goes dormant), §5 (the packet gate), §10 (what stays binding), and the rejected alternative of keeping packet v2 live.
- `docs/adr/0024-phase-0-go-no-go-build-all-phases.md` — stage S1 can begin once the dormancy step lands. The stage index also requires the superseding Warrants recorded first, so that ADR-0023 is in effect.
- `docs/sas/LIMINAL_Software_Architecture_Specification.md` — revision `0.2.0-proposed.1`: §2 GAP-008 and GAP-009, §3, §106.
- `docs/migration/sas-0.2.0-impact-analysis.md` — "Tests, gates and evidence": the gates verify the dormant baseline with negative controls, the live-tree census tests move to the baseline, new censuses classify, and nothing is muted or deleted.
- `docs/execution/M17.md` — AM-17.6 (the packet gate's single `#[ignore]`), AM-17.11 (the freeze, which becomes dormancy) and AM-17.21.
- `docs/execution/phase0-amendments.md` — AM-17.3, addition over mutation.
- The instrument as it stands: `conformance/haqp/packet.json` and `conformance/haqp/evidence/`; the checks in `crates/liminal-xtask/src/haq.rs`; the merge profile in `crates/liminal-xtask/src/assurance.rs`; the `haq-inventory` and `haq-canaries` recipes in `justfile`.

## Decisions relied on

- **ADR-0023** (accepted 2026-10-20): the dormancy design, stated in §3 and followed here without adding to it.
- **ADR-0024** (accepted 2026-10-20): the GO, and the condition that the build waits for this step.
- **ADR-0020**: text and thresholds unchanged. Its §7 forbids a per-edit qualification tax, which is why packet v2 does not stay live.
- **ADR-0021**: its definitions of HAQP-1a and HAQP-1b stand. ADR-0023 supersedes only its sequencing.
- **ADR-0022**: the merge profile and its mandatory gate baseline. The `inventory` and `canaries` gates stay in the profile; they are retargeted, not removed.

## Authority

Brian accepted SAS revision `0.2.0-proposed.1` (SHA-256 `b97917f641fbcfd5b7fb39436472644b1fdb64e533de8989d24c8a12de31f8e1`) together with ADR-0023 on 2026-10-20 (`docs/migration/sas-0.2.0-acceptance-receipt.md`). Under SAS §1 that revision governs. Its OpenWarrant revision record stays `proposed` because the repository has no authority register; none is created here.

ADR-0024's GO authorizes building Phases 1–12; it qualifies, ratifies and releases nothing, and it is not this Warrant's authorization. This Warrant's authorization is pending. This draft supplies no authorization, signature, acting role or resolution.

## Prerequisites

- Done: ADR-0023 and SAS `0.2.0-proposed.1` accepted, and the GO recorded in ADR-0024.
- Done: F-96's three S3 findings were fixed before the instrument goes dormant (`4218d76b`), so that no F-96 finding is open at the dormant baseline. Packet v2's residual risks RISK-001 to RISK-007 stay recorded, and under AM-17.11 a recorded finding still bars any claim that the qualifier is without defect.
- This Warrant's first milestone is itself a prerequisite of stage S1 (ADR-0024, Consequences).

Dependency readiness requires the exact applicable deliverables, independent evidence and actual scoped authorization; the existence of a dependency manifest or green structural check is insufficient.

## Assumptions

- **A-001 (high):** the four checks named in the intent are all the `just ci` checks that tie packet v2 to HEAD, as ADR-0023 §3 lists them. If the retarget finds another, that is a discovered gap (execution protocol §3): record it and take it to Brian before stage S1 begins.
- **A-002 (medium):** the baseline chosen at the dormancy step passes every retargeted check without edits to packet v2 or its evidence. If it does not, the choice of baseline is a T1 question for Brian, not a reason to edit the packet.
- **A-003 (medium):** the held-out corpus checks keep reading HEAD without change, because the retarget does not touch them.
- **A-004 (medium):** classifying censuses can be added without turning `just ci` red, because they classify what the build adds instead of freezing it. An unclassified backlog stays visible, and full classification is due by the use period's exit (LIM-SAS-RQ-025; LIM-WAR-0015).
- **A-005 (high):** nothing in the build needs a HAQP lane or the packet gate before the pass. A diagnostic dry run needs Brian's request (ADR-0023 §2).

## Constraints

- Files this Warrant touches: the checks in `crates/liminal-xtask/src/haq.rs`, the merge profile in `crates/liminal-xtask/src/assurance.rs` (changes require ADR-0022 review), and `justfile`. `conformance/haqp/**` is read, never edited. The packet gate in `conformance/tests/phase0.rs` is not touched.
- Other Warrants: LIM-WAR-0001 owns M17.5's packet work in the pass, and LIM-WAR-0016 (LIM-SAS-RQ-026) generalizes the instrument during the use period. Stage Warrants that change production code the instrument calls add behaviour alongside it, under AM-17.3's rule.

## Draft allocation provenance

`war plan new --preset feature` (OpenWarrant `war 1.0.0-alpha.4`) allocated this draft on 2026-10-20 with profile `delivery`. The preset writes `assurance_level = "basic"`; the manifest was changed to `controlled` to match LIM-WAR-0001 to LIM-WAR-0012, because the command has no assurance option. There is no roadmap record for `war plan roadmap assign` to write into, so the `[[implements]]` and `[[roadmap]]` entries were written into the manifest by hand, as in the existing Warrants. The journal's actor is `agent://claude`, the tool's default performer label; a Claude Code agent session drafted this Warrant. That is not independent review or a human identity. The generated journal is retained unchanged.
