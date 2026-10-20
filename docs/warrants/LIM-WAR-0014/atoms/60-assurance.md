---
schema: oh.war/atom/v1
warrant_uuid: 01a15899-d281-758d-94e7-b4c260dd2eed
role: assurance
jurisdiction: authored
order: 60
classification: internal
---

# Assurance

## Acceptance Obligations

OBL-001 to OBL-003 are settled when the dormancy step lands in stage S0 (milestone M1). OBL-004 is settled when the pass-entry ADR fixes the pass's profile (M2). OBL-005 covers the whole Warrant. This draft disposes no obligation.

### OBL-001 — The merge gates and censuses verify the pinned baseline, and their negative controls refuse

- **scope:** The `inventory` and `canaries` merge gates, the durable-surface census and the concurrency census, as retargeted.
- **evidence:** Each check's verdict bound to the pinned commit, tree and packet digest, and `just ci` green on the dormant tooling with retries off (for the inventory gate, `cargo run -p liminal-xtask -- haq verify-inventory`). Observed refusals for a wrong pin, including one that names no commit, and for a tampered baseline. The same verdict with drift seeded at HEAD in a disposable copy: an edit at a mutant-anchored coordinate, and a new runtime dependency. The controls never edit the real baseline, packet v2 or the retained campaign evidence.

### OBL-002 — The held-out protections keep reading HEAD

- **scope:** The held-out corpus checks in `just ci`.
- **evidence:** After the retarget, the checks still read the HEAD tree, unchanged in what they read. A violation seeded at HEAD in a disposable copy is refused, without reading, listing or hashing the held-out corpus.

### OBL-003 — The workspace-wide censuses classify what the build adds, without freezing it

- **scope:** The new censuses of durable transitions, concurrency sites and runtime dependencies, over the whole workspace.
- **evidence:** Each census's report, covering the whole workspace and giving each entry its classification. A durable transition, a concurrency site and a runtime dependency, each seeded in a disposable copy, appear in their census; none turns `just ci` red merely by being new, and none is silently dropped. Full classification is checked at the use period's exit, not here.

### OBL-004 — The instrument stays dormant and unchanged in behaviour until the pass

- **scope:** From the dormancy step to the pass-entry ADR.
- **evidence:**
  - packet v2's digest equals the pin at every stage exit, and its status is still `proposed`, `unratified`, `not-run`, stage `1a`;
  - the packet gate's exact `#[ignore]` attribute is unchanged;
  - no HAQP lane, standing lane, blind review or packet flip is dated in the period, and every dry run is recorded as diagnostic and as requested by Brian;
  - the compatibility surface's behaviour is unchanged: the existing `haq.rs` tests over those APIs pass with no edit to their assertions.

  A tampered packet is refused (OBL-001).

### OBL-005 — Independent evidence and scoped decisions control completion

- **scope:** Only this Warrant's dormancy claims. Qualification belongs to LIM-WAR-0016 (LIM-SAS-RQ-026).
- **evidence:** Actual independent verification of the retarget and its controls, and Brian's decisions as received, such as dry-run requests or a ruling on the baseline. An absent reviewer, unmet dependency or performer assertion cannot satisfy this obligation. A dormant check's verdict is not qualification evidence.

## Gate Adequacy

Adversarial question: could the dormant checks stay green while verifying nothing? Three ways that could happen, and the control for each:

- A retargeted check accepts any pin. The wrong-pin control refuses.
- It reads HEAD after all, or passes on a baseline nobody can read. The drift control and a pin naming no commit expose both.
- The pinned packet is altered. The tampered-baseline control refuses.

A second question: could dormancy hide a held-out regression or a dangerous new surface? The held-out checks stay on HEAD (OBL-002), and the censuses report every new durable transition, concurrency site and runtime dependency (OBL-003).

Contract-adequacy review and execution of these controls are pending. No reviewer, attack result, outcome or disposition is asserted. Controlled-assurance checks may report these missing records as blockers; do not downgrade assurance or invent records to make the checker green.

## Residual Risk

The dormant checks verify a baseline that HEAD drifts away from. They say nothing about code built after the pin. That is ADR-0023's disclosed limitation: for the whole build no suite is qualified.

The instrument does not run as a qualifier for the whole build and use period. Rot would show when it is generalized during the use period and dry-run before the pass (LIM-SAS-RQ-026; LIM-WAR-0016). Behaviour added alongside the compatibility surface is not measured until the pass, which must cover it.
