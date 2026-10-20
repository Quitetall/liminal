---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b800-7ef1-879c-209fe2912fc8
role: assurance
jurisdiction: authored
order: 60
classification: internal
---

# Assurance

## Acceptance Obligations

### OBL-001 — Release artifacts reproduce from the exact qualified baseline

- **scope:** The selected compiler release, accepted profile and declared build environments/targets only.
- **evidence:** Independent clean builds, artifact comparisons and hashes, exact source/toolchain/dependency pins, real usage smoke results, compatibility-limit docs and retained eligible both-stage evidence from the unified pass and parity evidence.

### OBL-002 — Unqualified or unsupported release inputs are refused

- **scope:** Altered pin/build artifact, omitted evidence, unsupported profile/document input, stale qualification after a source change, and build-exit evidence offered in place of the unified pass.
- **evidence:** Observed refusal controls and independent verification record; missing actual Brian release authorization blocks publication; first distribution never projects the complete SAS as fulfilled.

### OBL-003 — Independent evidence and scoped decisions control completion

- **scope:** Only this RELEASE intervention and its cited source obligations; no broader SAS claim.
- **evidence:** Actual independent verifier findings and their disposition, complete bounded positive/refusal evidence, source-to-evidence reconciliation, and scoped human authorization and deliverable-specific decisions when received. An absent reviewer, unmet dependency or performer assertion cannot satisfy this obligation.

### OBL-004 — Eligible qualification inputs precede release construction

- **scope:** The exact prerequisites and design contract of this bounded intervention.
- **evidence:** The exact proposed release source/profile, complete independent both-stage evidence from the unified pass (ADR-0023) and LIM-WAR-0011 parity evidence at the pass's qualified baseline, with baseline eligibility assessed and the actual bounded release construction design accepted by Brian before building release artifacts. This does not assert publication approval. Missing acceptance, unavailable dependency evidence or a changed design blocks the implementation/evidence milestone.

## Gate Adequacy

Adversarial question: could this intervention appear complete while omitting a source obligation, required refusal, independent oracle, real decision or qualifying artifact? The controls above must demonstrate that it cannot within the declared scope.

Contract-adequacy review and execution of these controls are pending. No reviewer, attack result, outcome or disposition is asserted. Controlled-assurance checks may report these missing records as blockers; do not downgrade assurance or invent records to make the checker green.

## Residual Risk

Draft dependency and evidence references describe required future observations. Deterministic compilation establishes document structure only. Unavailable evidence remains unknown; independent review and actual authorized decisions remain required. ADR-0023's disclosed limitation applies: no suite is qualified during the build, foundation defects may surface late, and nothing ships until after the unified pass.
