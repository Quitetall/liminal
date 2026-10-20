---
schema: oh.war/atom/v1
warrant_uuid: 01a15899-d281-758d-94e7-b4c260dd2eed
role: work_order
jurisdiction: authored
order: 40
classification: internal
---

# Work Order

## Scope

This Warrant touches:

- the four checks that read HEAD today: the `inventory` and `canaries` merge gates, and the durable-surface and concurrency censuses in `crates/liminal-xtask/src/haq.rs`;
- new workspace-wide censuses;
- the record of the pin.

It leaves alone:

- packet v2's bytes and its evidence under `conformance/haqp/`, which are read and never edited;
- the held-out corpus checks, which keep reading HEAD;
- the packet gate in `conformance/tests/phase0.rs` and its exact `#[ignore]` attribute;
- all lane, review and campaign evidence, which is kept as history;
- the instrument's generalization for the pass (LIM-SAS-RQ-026; LIM-WAR-0016).

## Deliverables

The design is ADR-0023's (§2, §3 and §5), and this list does not add to it. How each item is built is decided when the step is built and reviewed.

1. **The pin.** A recorded pin of the dormant baseline: its commit, tree and packet digest. Packet v2 stays byte-frozen at that commit, still `proposed`, `unratified`, `not-run`, stage `1a`. Brian chose the commit on 2026-10-20: `68b629c82ddd54988d24187c7174f7beee3610f8`, the commit the M17.7 merge receipt shows green, whose instrument inputs are byte-identical to F-96's fix commit `4218d76b`. He also decided that `scripts/haqp_*` freeze with packet v2, that the tests reading the pin run in the Linux host job, that `CrashPoint::all()` stays the frozen eight with later crash points in a separate registry, that the censuses report and never refuse, and that the pin is tagged `haqp/dormant-baseline` (stage index, S0 step 3).
2. **Merge gates retargeted.** The `inventory` and `canaries` merge gates verify the pinned baseline rather than HEAD. They stay in the merge profile (ADR-0022).
3. **Censuses retargeted.** The durable-surface census and the concurrency census verify the pinned baseline rather than HEAD.
4. **Negative controls on each retarget:**
   - a wrong pin refuses;
   - a tampered baseline refuses;
   - drift at HEAD does not change the verdict.
5. **Held-out checks on HEAD.** The held-out corpus checks keep reading HEAD.
6. **Classifying censuses.** New workspace-wide censuses of durable transitions, concurrency sites and runtime dependencies classify what the build adds, rather than freezing it.
7. **A compatibility surface.** The production APIs that `haq.rs` calls become a compatibility surface frozen in behaviour. New behaviour goes alongside them, as under AM-17.3.
8. **Dormancy kept until the pass:**
   - no HAQP lane, standing lane, blind review or packet flip runs (ADR-0023 §2);
   - a diagnostic dry run happens only at Brian's request, and is recorded as diagnostic, not qualification;
   - the packet gate keeps its exact `#[ignore]` attribute (AM-17.6);
   - all existing lane, review and campaign evidence is kept as history (GAP-008, as GAP-009 applies it).

`just ci` stays green with retries off on every commit that lands these (ADR-0023 §10). Nothing is muted or deleted (impact analysis).

## Frozen Surfaces

- Packet v2's bytes and its committed evidence, at the pin.
- The packet gate's exact `#[ignore]` attribute (AM-17.6).
- The behaviour of the production APIs that `haq.rs` calls.
- ADR-0020's text and thresholds, and the lines of ADR-0020 and ADR-0021 pinned by `crates/liminal-xtask/src/formal.rs`.
- AM-17.20's S1/S2/S3 bar and `finding_blocks`, and AM-17.19's ruling registry, `conformance/haqp/ruling-registry.json`.
- The merge profile's gate list: `inventory` and `canaries` stay in it (ADR-0022).
- The held-out corpus: never read, listed, hashed or tuned. Its checks keep reading HEAD.
- Every assertion. None is weakened, and no check is muted or deleted.

## Stage Responsibilities

| Stage | When | Tier | Work |
|---|---|---|---|
| STAGE-001 | Stage S0 | T1 | Pin the dormant baseline: commit, tree and packet digest |
| STAGE-002 | Stage S0 | T1 | Retarget the `inventory` and `canaries` merge gates to the pin, with their negative controls |
| STAGE-003 | Stage S0 | T1 | Retarget the durable-surface and concurrency censuses to the pin, with their negative controls |
| STAGE-004 | Stage S0 | T1 | Add the workspace-wide classifying censuses, and confirm the held-out checks still read HEAD |
| STAGE-005 | Stage S0 | T2 | Freeze the behaviour of the production APIs `haq.rs` calls as a compatibility surface |
| STAGE-006 | Stages S1–S19 and the use period | T2 | Keep the instrument dormant until the pass-entry ADR fixes the pass's profile |

STAGE-001 to STAGE-004 are T1 because they change what merge gates verify and edit test assertions, which protocol §7 makes a T1 moment. STAGE-001 to STAGE-005 land before stage S1 begins.

## Autonomy and Escalation

Executor kind and responsibility tier are orthogonal (execution protocol §7). An agent may build and land the pin, the retargets, their controls and the censuses under central review, and record what it observes. An agent may not:

- edit packet v2 or its evidence, or flip the packet gate;
- run a HAQP lane, standing lane or blind review, or a dry run Brian has not asked for;
- read, list, hash or tune the held-out corpus;
- weaken, mute or delete a check.

These are Brian's (T1): any question about which baseline to pin, each dry-run request, and any change to the dormancy design beyond ADR-0023 §3.

Stop and escalate when:

- a fifth check tied to HEAD turns up (A-001);
- the chosen baseline fails a retargeted check without edits to the packet (A-002);
- a retarget cannot carry all three negative controls;
- a census would have to freeze a set instead of classifying it;
- a stage needs to change behaviour that the compatibility surface freezes.

Under SAS §101 per-commit model review is suspended by owner decision; human review is unchanged (ADR-0023 §11). This draft authorizes no dispatch.

## Rollback

The retarget lands in its own commits and can be reverted alone. Packet v2 and its evidence are never edited, so a revert restores the HEAD-reading checks exactly. Once the build is under way those checks would turn `just ci` red, so the build pauses until the retarget is fixed. Records of the pin, the control runs and any dry run are kept.
