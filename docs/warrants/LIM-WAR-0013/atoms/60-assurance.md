---
schema: oh.war/atom/v1
warrant_uuid: 01a15896-b2ec-74dd-a9c2-13a5d07299be
role: assurance
jurisdiction: authored
order: 60
classification: internal
---

# Assurance

## Acceptance Obligations

OBL-001 to OBL-004 are settled once every stage from S1 to S19 has reached its build exit (milestone M5). OBL-005 covers the whole Warrant. This draft disposes no obligation.

### OBL-001 — Stages run in the stage index's order, each opened by an entry packet

- **scope:** The stage index and stages S1 to S19.
- **evidence:** The stage index with its changelog. For each stage, an entry packet committed before the stage's first build commit, holding a stage plan, born-ignored gating tests, the ADRs and RFCs it needs and its dependency admissions, one ADR per new dependency. The stage Warrants created at the entry (SAS §98). A stage found to have started without its entry packet, or out of the index's order without a change Brian recorded in the changelog, is a recorded defect and cannot exit until it is resolved.

### OBL-002 — Every gating test flipped during the build carries recorded fail-proof

- **scope:** Every test un-ignored during stages S1 to S19, the Phase 1 tests AM-17.2 quarantined included. The packet gate is excluded: it keeps its exact `#[ignore]` attribute until the pass (AM-17.6).
- **evidence:** For each flip, the commit that implements the feature and flips the test, and a recorded run in which the test fails with that feature broken. A test that passes only against the existing substrate is not flipped (F-02). A flip with no fail-proof record is refused at the stage's exit.

### OBL-003 — Each stage ends in a complete build exit that claims no qualification

- **scope:** The build exits of stages S1 to S19.
- **evidence:** For each exit, the six items of ADR-0023 §7:
  - the demo transcript on real data;
  - the flips with their fail-proof;
  - the `just ci` receipt with retries off, and the predicted `just gates` delta reconciled with the measured one;
  - goldens and ADRs accepted, with no provisional golden and no unratified amendment surviving the exit;
  - the roadmap actuals;
  - Brian's acknowledgement as received.

  No false pass found in an active test is still open at the exit (ADR-0023 §6). An exit record that lacks an item, has an unreconciled meter delta, or claims qualification, ratification or release is refused as an exit.

### OBL-004 — The binding rules hold on every commit of the build

- **scope:** Every commit from S1's entry to S19's exit.
- **evidence:** `just ci` green on each commit with retries off. No test weakened, and no batched assertion edit. `spec/v4` unedited. The SAS changed only by accepted revision. The held-out corpus never read, hashed or tuned. ADR-0018's interpretive oracles retained. Nothing released. A held-out read, list, hash or tune, or a `spec/v4` write, stops the work and is reported to Brian at once: held-out access is an ADR-level event (protocol §5), held-out drift is answered by a new corpus version and never by an edit, and a `spec/v4` write breaks ADR-0023 §10. Any other violation found, such as a red `just ci` or a weakened test, is a defect fixed before its stage exits. No violation is ever recorded as accepted.

### OBL-005 — Independent evidence and scoped decisions control completion

- **scope:** Only this program Warrant's ordering and build-exit claims. Each stage's deliverables belong to its stage Warrants, and their qualification belongs to LIM-WAR-0016 (LIM-SAS-RQ-026).
- **evidence:** Actual independent verification of the stage index and the exit records, and Brian's decisions and acknowledgements as received. An absent reviewer, unmet dependency or performer assertion cannot satisfy this obligation. A build exit, Brian's acknowledgement included, is not qualification.

### OBL-006 — The stage index stays current from S0 to the use period

- **scope:** The stage index, `docs/roadmap/PRODUCTION_ROADMAP.md`, from stage S0 until the use period begins.
- **evidence:** The stage index at every stage entry and build exit: the stage's status, the decisions taken at its entry, and its actuals at its exit, each in the commit that records the event, with an entry in the append-only changelog. An index that lags a recorded entry or exit, or an edited earlier changelog entry, fails this obligation.

### OBL-007 — Stages S1 to S4 each close with an acknowledged build exit

- **scope:** Stages S1 (dialect contract), S2 (parse everything), S3 (chess) and S4 (CommonMark, both tracks).
- **evidence:** For each stage, the exit packet OBL-003 names, its actuals in the stage index, and Brian's acknowledgement of the exit. A stage whose exit lacks any part of its packet stays open.

### OBL-008 — Stages S5 and S6 each close with an acknowledged build exit, and nothing is released

- **scope:** Stage S5 (Phase 1 product scope, M18-M24) and stage S6 (the OpenWarrant compiler).
- **evidence:** For each stage, the exit packet OBL-003 names, its actuals in the stage index, and Brian's acknowledgement of the exit. S6's exit records that no compiler distribution was released (SAS §100; ADR-0023 §10).

### OBL-009 — Stages S7 to S19 each close with an acknowledged build exit

- **scope:** Stages S7 to S19, Phases 2 to 12 in the stage index's order.
- **evidence:** For each stage, the exit packet OBL-003 names, its actuals in the stage index, and Brian's acknowledgement of the exit.

## Gate Adequacy

Adversarial question: could the build look complete in order while a stage skipped its entry packet, a test was flipped without fail-proof or against the existing substrate alone, an exit record lacked one of its six items, or an exit implied qualification? OBL-001 and OBL-003 compare each stage's entry and exit records against the stage index. OBL-002 requires a failing run for every flip. `just gates` makes an unpredicted or unreconciled flip visible as a meter delta.

A second question: could Brian's acknowledgement be taken as qualification? OBL-003 and OBL-005 refuse that reading, and SAS §3 and ADR-0023 §7 state it.

Contract-adequacy review and execution of these controls are pending. No reviewer, attack result, outcome or disposition is asserted. Controlled-assurance checks may report these missing records as blockers; do not downgrade assurance or invent records to make the checker green.

## Residual Risk

ADR-0023 discloses the main limitation: for the whole build no suite is qualified, so the suite's ability to catch defects is argued, not measured. Defects in the foundations may surface late, and nothing ships until after the pass. Its reversal triggers stay in force.

The planned stage scopes and sizes are estimates. Each exit re-estimates the rest from actuals, and the stage index records the changes. The T1 load of two decision packets per stage is a risk the impact analysis names; stages wait for Brian rather than proceed without his decisions.

Draft dependency and evidence references describe required future observations. Deterministic compilation establishes document structure only.
