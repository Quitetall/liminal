---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7e5-7190-9879-8fc830d60965
role: assurance
jurisdiction: authored
order: 60
classification: internal
---

# Assurance

## Acceptance Obligations

### OBL-001 — Both HAQP stages qualify the Phase 1 suite at the unified pass's base

- **scope:** All seven D24.1 tests, conditional migration trigger, the unified pass's fixed clean base and complete ADR-0020/0021 inventories.
- **evidence:** Eligibility audit of the pass's base, full rerun after the last verified defect with no skips or retries, just ci/gates, at least 64 semantic mutants, per-family minimum eight, operator maximum 25%, 100% applicable kill evidence and proof plus both review concurrences for every exclusion. In the pass these thresholds are minimums for every family (SAS §3).

### OBL-002 — Incomplete or circular qualification is refused

- **scope:** A surviving applicable mutant, missing killing test, unsupported exclusion, omitted aggregate member, implicit migration activation, stage-1a-only ratification claim, or a qualification or ratification claim made from a build exit.
- **evidence:** Observed refusal for each planted invalid case; missing killing tests/API changes require an accepted amendment before execution rather than relaxation of the frozen gate.

### OBL-003 — Final ratification is an actual separate human decision

- **scope:** Final independently reviewed both-stage packet from the unified pass and Brian's suite-ratification decision.
- **evidence:** Two fresh independent pass records with zero unresolved verified findings (SAS §3), timed by LIM-WAR-0016's rule for findings (its A-007), and the actual decision when received; no agent edits packet status or substitutes the M17.6 GO, a green aggregate, the S5 build exit or Brian's acknowledgement of it, or SAS acceptance for ratification.

### OBL-004 — Independent evidence and scoped decisions control completion

- **scope:** Only this M24 intervention and its cited source obligations; no broader SAS claim.
- **evidence:** Actual independent verifier findings and their disposition, complete bounded positive/refusal evidence, source-to-evidence reconciliation, and scoped human authorization and deliverable-specific decisions when received. An absent reviewer, unmet dependency or performer assertion cannot satisfy this obligation.

### OBL-005 — The S5 aggregate build exit is exact and claims no qualification

- **scope:** All seven D24.1 tests, the conditional migration trigger, `just ci`, `just gates` and the suite packet's status at stage S5's build exit.
- **evidence:** One aggregate run from S5's fixed clean exit tree in which every D24.1 test passes with zero skips, retries or filtered-out members; the no-trigger migration check, or the active branch under an accepted persisted-format ADR; `just ci` and `just gates` receipts after the last fix, with the meter reconciled against named requirements (GAP-003); the packet status reported unchanged beside them; and Brian's acknowledgement of the exit when received. No record of the exit claims qualification, ratification or release.

## Gate Adequacy

Adversarial question: could this intervention appear complete while omitting a source obligation, required refusal, independent oracle, real decision or qualifying artifact? The controls above must demonstrate that it cannot within the declared scope.

Under ADR-0023 this includes a green S5 build exit read as completion: the Warrant stays open until the unified pass and Brian's ratification.

Contract-adequacy review and execution of these controls are pending. No reviewer, attack result, outcome or disposition is asserted. Controlled-assurance checks may report these missing records as blockers; do not downgrade assurance or invent records to make the checker green.

## Residual Risk

Draft dependency and evidence references describe required future observations. Deterministic compilation establishes document structure only. Unavailable evidence remains unknown; independent review and actual authorized decisions remain required.

Between the S5 build exit and the unified pass no suite is qualified, so the Phase 1 suite's ability to catch defects is argued, not measured; ADR-0023 discloses this limitation.
