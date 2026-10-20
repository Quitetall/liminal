---
schema: oh.war/atom/v1
warrant_uuid: 01a1589d-deb6-713e-892c-61bda6dcc8b8
role: assurance
jurisdiction: authored
order: 60
classification: internal
---

# Assurance

## Acceptance Obligations

OBL-001 to OBL-004 are settled by the pass's one verdict (milestone M3), OBL-005 by the evidence delivered for ratification (M4). OBL-006 covers the whole Warrant. This draft disposes no obligation.

### OBL-001 — One fixed clean base and one verdict for the whole system

- **scope:** Every family the pass-entry ADR fixes, and every shard of the pass.
- **evidence:** The base's commit and tree. Both execution lanes. Exact command, toolchain, seed and artifact provenance for each shard. An aggregate that names every shard and every family once, all on the same base. The aggregate refuses a shard result from another base, a missing shard and a missing family.

### OBL-002 — ADR-0020's thresholds hold as minimums for every family

- **scope:** Every family of packet v3, and AM-17.19's R-007 deferral.
- **evidence:** For each family:
  - bidirectional requirement/test coverage;
  - its mutants, their operators' shares, and their kills, with every exclusion's proof and both reviews' concurrence;
  - canaries for every gate;
  - its accepted generated cases and discard rate, its metamorphic evidence, and its fuzz campaign with predeclared seeds;
  - its independent oracles, crash boundaries injected before and after with recovery repeated twice, and runtime/registry equality.

  Each is measured against every SAS §3 minimum, as the pass-entry ADR applies it to that family without lowering it (A-006). Also the total target-minutes, and the R-007 measurement. A family below any minimum is reported as not qualified; one survivor blocks; the verdict never averages across families.

### OBL-003 — Two blind reviews and AM-17.20's bar judge every finding

- **scope:** Both reviews and every finding they raise.
- **evidence:** Distinct identities and model families, at least 12 attempts each, with exact prompt and identity provenance. Each finding verified at its cited coordinate, with its class and, for S2 or S3, its `false_pass_ruled_out` reason. Zero unresolved S1 at the verdict: each S1 is fixed or cleared by a signed exact-coordinate ruling (AM-17.19). Each S2 recorded with an owner and milestone and fixed before Brian ratifies the affected phase, and each S3 recorded and fixed in a batch afterwards, with requalification wherever a fix invalidates eligibility (LIM-SAS-RQ-017), on the timing the pass-entry ADR settles within SAS §3's zero unresolved verified findings (A-007). False-positive evidence kept. `finding_blocks` is seen to count a missing or unknown class, or a missing or token reason, as S1.

### OBL-004 — Every shard fits the ceiling, and the pass reruns in full after the last verified defect

- **scope:** Every shard run, from the first run to the final verdict.
- **evidence:** Each shard's time against the eight-hour ceiling. The record of any overrun and, after a second, the block on ratification and the corrective process (SAS §3). A full rerun of every shard on the base that contains the last fix. A verdict built from runs older than the last fix is refused.

### OBL-005 — The pass delivers its named parts, and ratification follows phase by phase

- **scope:** M17.5 and M17.9 (LIM-WAR-0001), HAQP-1b with its review and ratification evidence (LIM-WAR-0008), and each phase's evidence for ratification.
- **evidence:** The packet gate flipped by lifting exactly its one `#[ignore]` (AM-17.6), and the meter's `Phase 0 M17` deferral cleared. The suite delivered for Brian's review. Each phase's evidence handed over once that phase's S2 findings are fixed (A-007), and Brian's ratification decisions as received, one per phase. No ratification, pin or release is inferred from the verdict alone.

### OBL-006 — Independent evidence and scoped decisions control completion

- **scope:** Only this Warrant's pass claims.
- **evidence:** Actual independent verification of the pass's records, and Brian's decisions as received. An absent reviewer, unmet dependency or performer assertion cannot satisfy this obligation. The pass's own blind reviews are evidence within it; they do not verify this Warrant.

### OBL-007 — The instrument is generalized and packet v3 predeclared before Brian calls the pass

- **scope:** The use-period tooling work (sharding and aggregation, digest-bound registries, workspace-wide censuses) and packet v3.
- **evidence:** The tooling commits with their tests, and packet v3 committed with its families before the pass-entry ADR is proposed. Any dry run of the shards happens only at Brian's request (ADR-0023 §2).

### OBL-008 — Brian accepts the pass-entry ADR before any run of the pass

- **scope:** The pass-entry ADR (ADR-0023 §9).
- **evidence:** The pass-entry ADR fixing packet v3, its families and its shards within the eight-hour ceiling, accepted by Brian before the first run of the pass.

## Gate Adequacy

Adversarial question: could the pass report one qualified verdict while a family never ran, a shard ran on another base, a survivor was excluded without proof, a finding was classed down, a shard overran its ceiling, or the final runs predate the last fix? The controls:

- OBL-001's aggregate refuses mixed bases and missing shards or families;
- OBL-002 applies every minimum per family and lets one survivor block;
- OBL-003 relies on `finding_blocks` defaulting toward S1, and on Brian's rulings;
- OBL-004 keeps timing and rerun records.

A second question: could the packet flip be read as ratification or release? OBL-005 refuses that reading, as SAS §3 does.

Contract-adequacy review and execution of these controls are pending. No reviewer, attack result, outcome or disposition is asserted. Controlled-assurance checks may report these missing records as blockers; do not downgrade assurance or invent records to make the checker green.

## Residual Risk

The pass qualifies the system at its base and nothing after it. Later changes need a fresh eligible base and a full rerun (LIM-SAS-RQ-017). Behaviour outside every family the pass-entry ADR defines is not qualified.

ADR-0023 discloses that defects in the foundations may surface late, and the pass is where they would. An S1 in a foundation that forces rework across phases is a reversal trigger, and the response is to qualify the foundations in stages. A blind review can miss what it does not attack; the mutation, generated-case, fuzz and crash evidence are the other checks.
