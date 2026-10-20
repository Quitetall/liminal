---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7f3-7ff2-a166-3d23930852b4
role: assurance
jurisdiction: authored
order: 60
classification: internal
---

# Assurance

## Acceptance Obligations

### OBL-001 — The selected profile binds all real qualification inputs

- **scope:** One accepted interface/profile and its complete actual compiler/OpenWarrant source, toolchain, dependency and corpus pins.
- **evidence:** Accepted profile artifact, exact resolvable revisions/locks/digests, complete inventory and clean-environment reproduction of profile selection.

### OBL-002 — Pin drift and undeclared inputs prevent qualification

- **scope:** Missing/mutable pins, digest drift, a corpus omission/addition, unsupported profile/version, environment mismatch, and a pin taken from any base other than the unified pass's qualified base.
- **evidence:** Observed refusal controls for each applicable mismatch with exact expected/observed coordinates; no fallback profile or synthesized pin.

### OBL-003 — Independent evidence and scoped decisions control completion

- **scope:** Only this PROFILE intervention and its cited source obligations; no broader SAS claim.
- **evidence:** Actual independent verifier findings and their disposition, complete bounded positive/refusal evidence, source-to-evidence reconciliation, and scoped human authorization and deliverable-specific decisions when received. An absent reviewer, unmet dependency or performer assertion cannot satisfy this obligation.

### OBL-004 — Accepted interfaces and dependency evidence precede exact profile pinning

- **scope:** The exact prerequisites and design contract of this bounded intervention.
- **evidence:** The actual accepted LIM-WAR-0009 interface/design revision and independently assessed eligibility of its required deliverables; the unified pass's recorded verdict and the exact qualified base (commit and tree) the pins are taken from (ADR-0023); the concrete profile design and enumerated inputs carry Brian's actual semantic acceptance before exact pins are captured. Missing acceptance, unavailable dependency evidence, a base the unified pass has not qualified or a changed design blocks the implementation/evidence milestone.

## Gate Adequacy

Adversarial question: could this intervention appear complete while omitting a source obligation, required refusal, independent oracle, real decision or qualifying artifact? The controls above must demonstrate that it cannot within the declared scope.

Contract-adequacy review and execution of these controls are pending. No reviewer, attack result, outcome or disposition is asserted. Controlled-assurance checks may report these missing records as blockers; do not downgrade assurance or invent records to make the checker green.

## Residual Risk

Draft dependency and evidence references describe required future observations. Deterministic compilation establishes document structure only. Unavailable evidence remains unknown; independent review and actual authorized decisions remain required. Under ADR-0023 the pins wait for every build stage, the use period and the unified pass, so an interface or input accepted earlier may change before they are captured; a changed design then blocks capture until it is accepted again (OBL-004).
