---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7c3-7f23-a3f8-24423e27a11b
role: assurance
jurisdiction: authored
order: 60
classification: internal
---

# Assurance

## Acceptance Obligations

Under ADR-0023, OBL-003 is evidenced in stage S0, and OBL-001 and OBL-002 only by the unified pass (stage Q); OBL-004 covers both. This draft disposes no obligation.

### OBL-001 — HAQP-1a and fresh blind findings support the proposed packet

- **scope:** The unified pass's eligible fixed clean base, the complete accepted stage-1a packet inventory it produces (M17.5), and that packet's delivery for Brian's adversarial review (M17.9).
- **evidence:** Fixed commit/tree, both execution lanes, command/toolchain/seed provenance, raw artifact hashes, all generated/fuzz/oracle/crash/canary evidence, distinct blind-review identities and prompts, each verified finding's AM-17.20 severity class, and zero unresolved verified findings (SAS §3), timed by LIM-WAR-0016's rule for findings (its A-007); the packet gate passing with the packet still `proposed` and unratified.

### OBL-002 — Missing evidence and false mutation claims block packet qualification

- **scope:** Seeded defects or omissions in a disposable copy of the pass's packet and its provenance checks.
- **evidence:** Observed refusals for wrong parent/tree, an omitted required artifact, unresolved verified findings, stale blind review, and a stage-1a claim of mutant kills; controls cannot edit the dormant baseline, the pass's base or the retained campaign evidence.

### OBL-003 — Phase GO and repository closeout remain separately evidenced

- **scope:** M17.6–M17.8, the historical amendment ledger and the actual named-test inventory. M17.9 moved to the unified pass and is evidenced under OBL-001.
- **evidence:** Brian's actual GO/NO-GO record (received: the GO in ADR-0024); `just ci` and `just gates` from the tree that records it (the M17.7 receipt and the M17.8 meter, clean source commit `68b629c8`); exact delta reconciliation against ADR-0024's results table, with the packet gate as the one named deferral; the ledger's disposition by ADR-0025 (proposed; accepted only after Brian rules on every Table B row); and proposed suite status. A missing GO or an undisposed blocking amendment prevents Phase 1 dispatch and Phase 0's build exit.

### OBL-004 — Independent evidence and scoped decisions control completion

- **scope:** Only this M17 intervention and its cited source obligations; no broader SAS claim. The unified pass's whole-system verdict belongs to LIM-SAS-RQ-026 and its program Warrant.
- **evidence:** Actual independent verifier findings and their disposition, complete bounded positive/refusal evidence, source-to-evidence reconciliation, and scoped human authorization and deliverable-specific decisions when received. An absent reviewer, unmet dependency or performer assertion cannot satisfy this obligation, and neither can the mere existence of the stage S0 records.

## Gate Adequacy

Adversarial question: could this intervention appear complete while omitting a source obligation, required refusal, independent oracle, real decision or qualifying artifact? The controls above must demonstrate that it cannot within the declared scope.

The new order adds a sharper form of the question: could the stage S0 records (the GO, the `just ci` receipt and the meter) be read as closing M17 while M17.5 and M17.9 wait for the pass? OBL-001 and OBL-002 take their evidence only from the pass, and the meter shows `Phase 0 M17: 1 deferred` until the packet gate flips.

Contract-adequacy review and execution of these controls are pending. No reviewer, attack result, outcome or disposition is asserted. Controlled-assurance checks may report these missing records as blockers; do not downgrade assurance or invent records to make the checker green.

## Residual Risk

Draft dependency and evidence references describe required observations: those for stage S0 cite existing records, and those for the unified pass describe future ones. Deterministic compilation establishes document structure only. Unavailable evidence remains unknown; independent review and actual authorized decisions remain required.

ADR-0023 discloses a limitation: no suite is qualified during the build, so until the pass the suite's ability to catch defects is argued, not measured, and defects in the foundations may surface late. Its reversal triggers stay in force.
