---
schema: oh.war/atom/v1
warrant_uuid: 01a1589b-e6ca-758d-8a9b-8c6595f251e3
role: assurance
jurisdiction: authored
order: 60
classification: internal
---

# Assurance

## Acceptance Obligations

OBL-001 to OBL-003 are settled by the use itself (milestone M2), OBL-004 by the exit and Brian's call (M3). OBL-005 covers the whole Warrant. This draft disposes no obligation.

### OBL-001 — Liminal is used on real material for the accepted duration

- **scope:** The material Brian accepts at STAGE-002.
- **evidence:** Dated use records for each kind of material, adding up to the accepted duration (proposed: at least 8 weeks across all the material, at least 4 of them after the last stage's build exit). Material not used is named in the exit report and not counted. A duration claim the use records do not support is refused.

### OBL-002 — Every bug found in use is recorded and handled by its class

- **scope:** The bug ledger and the fixes it cites.
- **evidence:** Each entry's input hash, Basis, dialect, class, regression test and fix commit. Each regression test fails on the fix's parent and passes after it. Each S1 was handled at once, with its test written red first; S2 and S3 batches are dated. A fix with no ledger entry, or an entry whose test does not fail before the fix, is refused as a fix. As under AM-17.20, a missing class counts as S1, and a disputed class waits for Brian's ruling.

### OBL-003 — Use never harms the protected material

- **scope:** Brian's material, `spec/v4` and the held-out corpus.
- **evidence:** The docs site runs read-only and writes nothing to `spec/v4`. No use reads, lists, hashes or tunes the held-out corpus. The protection settled at STAGE-002 is in place for Brian's material. Any data loss is an S1 entry, reported to Brian at once as an ADR-0023 reversal trigger. A seeded attempt in a disposable copy to write `spec/v4` through the docs site, or to make a use read the held-out corpus, is refused.

### OBL-004 — The pass starts only when every accepted criterion holds and Brian calls it

- **scope:** The exit report and Brian's call.
- **evidence:** Each accepted criterion's measured value and evidence, at one recorded commit, and Brian's call as received. A criterion not met, or measured at a different commit, blocks the call; the report records a near miss as not met. No work of the pass (LIM-SAS-RQ-026; LIM-WAR-0016) starts before the call.

### OBL-005 — Independent evidence and scoped decisions control completion

- **scope:** Only this Warrant's use-period claims. Qualification belongs to LIM-WAR-0016 (LIM-SAS-RQ-026).
- **evidence:** Actual independent verification of the ledger and the exit report, and Brian's decisions as received. An absent reviewer, unmet dependency or performer assertion cannot satisfy this obligation. Use-period evidence is not qualification evidence.

### OBL-006 — The use period's terms and exit criteria are accepted before any use counts

- **scope:** The use period's section of the stage index and this Warrant's exit criteria.
- **evidence:** The stage index's use-period section, and Brian's recorded acceptance of the exit criteria, dated before the first week of use that counts toward OBL-001. Use before that acceptance does not count.

## Gate Adequacy

Adversarial question: could the use period look complete while the use was thin, bugs were fixed off the ledger, an S1 was classed down to keep the 4-week window, or the criteria were measured at different commits? The controls:

- per-material, dated use records (OBL-001);
- red-first regression tests and a ledger entry for every fix (OBL-002);
- AM-17.20's default toward S1, and Brian's ruling on any dispute (OBL-002);
- one recorded commit for the whole exit report (OBL-004).

Contract-adequacy review and execution of these controls are pending. No reviewer, attack result, outcome or disposition is asserted. Controlled-assurance checks may report these missing records as blockers; do not downgrade assurance or invent records to make the checker green.

## Residual Risk

Use covers the material chosen. Inputs outside it are covered only by the pass's generated cases, fuzzing and differential oracles.

The exit criteria are proposed, not accepted (A-001). Until Brian accepts them, the period has no closing point.

Real data loss and a missing S1-free window are reversal triggers of ADR-0023. If either fires, the order itself is reconsidered, not just this Warrant.
