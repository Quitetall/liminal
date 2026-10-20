---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7c9-7f31-9cc2-098f7d32db3e
role: assurance
jurisdiction: authored
order: 60
classification: internal
---

# Assurance

## Acceptance Obligations

### OBL-001 — Source and CST satisfy the complete frozen M18 contract

- **scope:** M18 selected-Holder source API, constrained frontend and declared bounds.
- **evidence:** Exact dependency lock, positive byte-exact emission, source Basis validation, all existing M18 milestone gates and malformed_source_never_panics_and_round_trips with no skips or weakening; recorded proof that the gate fails when its feature is broken, so it is never flipped while it passes only against the existing substrate (ADR-0023 §4; F-02).

### OBL-002 — Invalid loading and unsafe parsing never fabricate source

- **scope:** Invalid UTF-8, range/Basis violations, every parser bound, malformed syntax and unsupported constructs in declared fixtures.
- **evidence:** Typed load/range/bound refusals without panic or byte loss; lossless OPAQUE/ERROR retention for unsupported syntax rather than invented semantics; fixture bytes and replay results.

### OBL-003 — Independent evidence and scoped decisions control completion

- **scope:** Only this M18 intervention and its cited source obligations; no broader SAS claim.
- **evidence:** Actual independent verifier findings and their disposition from the unified pass (ADR-0023 §9), complete bounded positive/refusal evidence, source-to-evidence reconciliation, and scoped human authorization and deliverable-specific decisions when received, among them the GO under ADR-0023, which ADR-0024 records, and Brian's acknowledgement of the stage S5 build exit. An absent reviewer, unmet dependency, performer assertion or build exit alone cannot satisfy this obligation.

## Gate Adequacy

Adversarial question: could this intervention appear complete while omitting a source obligation, required refusal, independent oracle, real decision or qualifying artifact, or on the strength of its stage S5 build exit or of a gate that passes only against the existing substrate? The controls above must demonstrate that it cannot within the declared scope.

Contract-adequacy review and execution of these controls are pending. No reviewer, attack result, outcome or disposition is asserted. Controlled-assurance checks may report these missing records as blockers; do not downgrade assurance or invent records to make the checker green.

## Residual Risk

Draft dependency and evidence references describe required future observations. Deterministic compilation establishes document structure only. Unavailable evidence remains unknown; independent review and actual authorized decisions remain required.

Under ADR-0023 no suite is qualified during the build, so until the unified pass the suite's ability to catch an M18 defect is argued, not measured. Later stages build on M18's source and CST, so a defect here may surface late; an S1-severity defect in this foundation that forces rework across phases already built on it is one of ADR-0023's reversal triggers.
