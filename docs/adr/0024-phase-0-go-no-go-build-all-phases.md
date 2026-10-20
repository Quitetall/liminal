# 0024. Phase 0 go/no-go: build all phases under ADR-0023

- **Status:** accepted
- **Date:** 2026-10-20
- **Deciders:** Brian (conversation, 2026-10-20: "GO for M17.6 under ADR-0023 BUILD
  ALL Phases under ADR-0023")
- **Related:** ADR-0013, ADR-0020, ADR-0021, ADR-0023; M17.6; SAS GAP-009,
  LIM-SAS-RQ-005, LIM-SAS-RQ-019;
  [acceptance receipt](../migration/sas-0.2.0-acceptance-receipt.md)

## Context

M17.6 asks Brian for a GO or NO-GO on Phase 0, recorded in the next free
accepted ADR. ADR-0023 changes the order around that decision. Brian accepted it
with SAS revision `0.2.0-proposed.1` in the same message that gives this
decision.

Under ADR-0023 the GO comes before the qualification it used to wait for. Two
pieces of Phase 0 evidence are produced by the one unified pass after every
phase has been built and used:

- the qualified HAQP-1a packet (M17.5);
- its delivery for review (M17.9).

Every other Phase 0 gate is active and passing.

## Decision

**GO**: Brian authorizes building Liminal's Phases 1–12 under ADR-0023, in the
order the roadmap's stage index keeps.

This decision qualifies, ratifies and releases nothing:

- The Phase 1 suite stays `proposed` and unratified.
- HAQP-1a and HAQP-1b run together in the unified pass.
- `phase1_suite_packet_is_complete_and_unratified` keeps its exact `#[ignore]`
  attribute until that pass flips it (AM-17.6).

The decision table below is bound by `phase0_go_no_go_adr_recorded`.

**What would falsify or reverse this:** any of ADR-0023's reversal triggers. A
later ADR recording a different decision by Brian supersedes this one.

## Final gate results

| Test | Result |
|---|---|
| `representation_fixture_rejects_malformed_cases` | PASS |
| `kernel_represents_six_examples_without_new_primitive` | PASS |
| `every_phase0_example_resolves_with_declared_identity` | PASS |
| `published_contract_matches_live_repair_and_basis_shapes` | PASS |
| `ilrp_fixture_inventory_covers_every_durable_boundary` | PASS |
| `transform_contract_schema_roundtrips_all_fields` | PASS |
| `transform_contract_schema_rejects_malformed_cases` | PASS |
| `projection_laws_and_identity_ceilings_are_frozen` | PASS |
| `phase1_boundary_adrs_are_accepted_and_unambiguous` | PASS |
| `sound_session_zero_diagnostics_items_and_authoring` | PASS |
| `phase0_fixture_inventory_is_versioned_and_owned` | PASS |
| `phase0_threat_model_covers_every_trust_boundary` | PASS |
| `prior_art_dispositions_are_accepted` | PASS |
| `real_cst_spike_oracle_handles_synthetic_cases` | PASS |
| `real_cst_anchor_recovery_report_matches_golden` | PASS |
| `real_cst_declared_level_never_exceeds_measurement` | PASS |
| `phase1_suite_packet_is_complete_and_unratified` | DEFERRED (ADR-0023) |
| `phase0_go_no_go_adr_recorded` | PASS |

`cargo nextest run -p liminal-conformance --test phase0` with the pinned pandoc
3.10.2 on this tree gives 17 passed and 1 skipped. The skipped test is the
packet gate.

## Meter

`just gates` on the tree that records this decision (M17.8):

```text
Phase 0 M17     1 deferred
Phase 1        31 deferred
Phase 1+        1 deferred
Phase 10        2 deferred
Phase 11        1 deferred
Phase 4         4 deferred
Phase 6         4 deferred
Phase 7         2 deferred
(passing now)  709 active

total backlog: 46 tests
```

This matches the results table. The table defers one Phase 0 test, and the
meter's `Phase 0 M17` backlog is 1. The other deferred tests belong to later
phases, and stages S1–S19 flip them as their features land.

## Consequences

- **Positive:** stage S1, the universal compiler skeleton, can begin once
  ADR-0023's dormancy step lands. The Phase 1 tests that AM-17.2 quarantined
  switch on as their features land, each with recorded fail-proof.
- **Negative:** Phase 0 closes with one named deferral, the packet gate. The
  meter shows it as `Phase 0 M17: 1 deferred` until the unified pass.
- **Follow-ups:**
  - M17.7: the final `just ci` receipt.
  - M17.8: the meter reconciled against this table.
  - The ADR closing the Phase 0 amendment ledger.
  - The superseding Warrants.
