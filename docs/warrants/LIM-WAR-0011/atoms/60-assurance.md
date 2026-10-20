---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7fa-7291-a24d-ced6a633a34e
role: assurance
jurisdiction: authored
order: 60
classification: internal
---

# Assurance

## Acceptance Obligations

### OBL-001 — Complete corpus parity is zero on both declared axes

- **scope:** Every pinned corpus document and every predeclared byte/semantic observable under the exact accepted profile.
- **evidence:** Prior observable declaration digest/time ordering, oracle independence audit, exact corpus coverage reconciliation, per-document retained outputs/hashes, zero byte differences, zero semantic differences and reproducible full-corpus replay. This evidence counts only when produced on the qualified base after the unified pass (ADR-0023); a parity run before the pass, a use-period diagnostic included, is not evidence.

### OBL-002 — Differences and omissions cannot report parity

- **scope:** Seeded byte-only change, seeded semantic change, missing/extra document, unsupported input, corrupted output and profile/pin drift.
- **evidence:** Observed refusal for each predeclared control with exact discrepancy coordinates; checker itself cannot claim parity for empty comparison sets or a silently normalized difference. As with OBL-001, a refusal counts only when observed on the qualified base after the unified pass.

### OBL-003 — Independent evidence and scoped decisions control completion

- **scope:** Only this PARITY intervention and its cited source obligations; no broader SAS claim.
- **evidence:** Actual independent verifier findings and their disposition, complete bounded positive/refusal evidence, source-to-evidence reconciliation, and scoped human authorization and deliverable-specific decisions when received. An absent reviewer, unmet dependency, performer assertion or non-qualifying stage S6 build exit (ADR-0023), including Brian's acknowledgement of that exit, cannot satisfy this obligation.

### OBL-004 — Accepted observables are fixed before any parity comparison

- **scope:** The exact prerequisites and design contract of this bounded intervention.
- **evidence:** The accepted LIM-WAR-0010 profile/corpus manifest and an independently reviewed prior declaration of every byte and semantic observable, retained with its digest before running either compiler comparison. Missing acceptance, unavailable dependency evidence or a changed design blocks the implementation/evidence milestone.

## Gate Adequacy

Adversarial question: could this intervention appear complete while omitting a source obligation, required refusal, independent oracle, real decision or qualifying artifact? The controls above must demonstrate that it cannot within the declared scope.

Contract-adequacy review and execution of these controls are pending. No reviewer, attack result, outcome or disposition is asserted. Controlled-assurance checks may report these missing records as blockers; do not downgrade assurance or invent records to make the checker green.

## Residual Risk

Draft dependency and evidence references describe required future observations. Deterministic compilation establishes document structure only. Unavailable evidence remains unknown; independent review and actual authorized decisions remain required.

Under ADR-0023 no suite is qualified during the build, and this Warrant runs no comparison before the pass. If Brian rules that the use period's diagnostic runs over the OpenWarrant corpus may go ahead (see Basis, Assumptions), their results will be known before the declaration is made. Four controls then guard the declaration: its exhaustiveness, the rule that no earlier result justifies dropping an observable, independent review, and Brian's acceptance at STAGE-002.
