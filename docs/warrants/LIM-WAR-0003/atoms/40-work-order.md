---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7ce-7ea0-8c2c-69cd2cd64f7c
role: work_order
jurisdiction: authored
order: 40
classification: internal
---

# Work Order

## Deliverables

1. Implement exact SourceBasis-bound annotations/maps and the complete HIR schemas, not only graph lowering.
2. Lower compact and explicit syntax into all eight frozen forms while preserving spelling, unresolved references, symbolic defaults and provenance.
3. Implement separate Basis-bound derived resolution, frozen deterministic IDs, strict debug JSON v1 and compact/explicit canonical round-trip law.

## Frozen Surfaces

Every M19 Frozen surface, D19.0–D19.8, complete schema and algorithm; external source retains Jurisdiction, derived graph cannot become a Holder, macro invocation is represented without execution, full production Basis equality remains exact.

The complete source obligation is retained even when this summary does not repeat its field list. Any missing implementation, test or accepted amendment is a recorded prerequisite gap, not permission to narrow scope.

These surfaces stay frozen while S1 lays its groundwork. `SourceDialect`, the v1 `KindId` recipe, the D19.6 ID recipes and stable debug JSON v1 change only through a Phase 1 amendment that Brian ratifies, for example to carry namespaced kinds in debug JSON; the debug JSON kind migration is decided at the S5 entry. Under ADR-0023 §8 an amendment may proceed as proposed, but none may survive a stage exit unratified.

## Stage Responsibilities

| Stage | Source coordinate | Tier | Work |
|---|---|---|---|
| STAGE-001 | M19.1 | T3 | Implement annotations, exact SourceMap validation, and the eight-form HIR schema |
| STAGE-002 | M19.2 | T2 | Lower compact and explicit CSTs into one deterministic HIR without executing macros |
| STAGE-003 | M19.3 | T2 | Resolve HIR into a Basis-bound derived graph with Anchored provenance and deterministic IDs |
| STAGE-004 | M19.4 | T2 | Implement strict stable-debug-JSON v1 and the canonical explicit emitter |
| STAGE-005 | M19.5 | T2 | Fill and flip only the existing canonical round-trip gate |
| STAGE-006 | M19.6 | T3 | Run full repository verification |
| STAGE-007 | M19.7 | T4 | Close milestone |

These are this Warrant's own stages, M19.1–M19.7. All of them run in program stage S5, Phase 1 product scope, where the SAS 0.2.0 impact analysis places M18–M23. S1's groundwork is not M19 delivery: a gate that passes only against that groundwork or the existing substrate may not be flipped (ADR-0023 §4). STAGE-005 flips `canonical_round_trip_law_holds` with recorded proof that it fails when its feature is broken. A false pass found in an active test is fixed before S5 exits (ADR-0023 §6). STAGE-007 closes M19's part of the S5 build exit, which claims no qualification, ratification or release (ADR-0023 §7; LIM-SAS-RQ-019).

## Autonomy and Escalation

Executor kind and responsibility tier are orthogonal (execution protocol §7). A non-decision T1 stage is planned for the most capable agent under the highest scrutiny, independent second review and required human sign-off; this neither lowers its tier nor grants power to approve. Human executor assignments identify actual Brian-owned decisions or golden/baseline acceptance. An agent may prepare a decision request and record a decision actually received, but may not supply that decision, authorize work, ratify a suite or verify its own work.

T1 semantic, constitutional, golden/baseline and phase/release decisions remain Brian's; central/root review owns high-scrutiny reasoning and finding verification. T2 implementation remains centrally reviewed. T3/T4 agents may transcribe, run approved commands and check inventory within frozen scope. The source step's tier is retained; a mechanical executor cannot assume its decider's authority. Independent reviewers must record real identity and separation facts when selected; none are invented here. Per-commit model review is suspended by owner decision (SAS §101; ADR-0023 §11): model review runs on Brian's request and as the unified pass's two blind reviews, and human review and T1 decisions are unchanged.

This draft authorizes no dispatch. Work starts only after real authorization, and no earlier than the S5 entry packet. Once started, stop on a frozen-API change, unresolved source conflict, missing required evidence, locked-corpus access need or undeclared scope. Brian's GO (ADR-0024) authorizes building M19 once ADR-0023 is in effect; it does not authorize this Warrant. Missing qualifying evidence stops only a qualification claim, and the S5 build exit makes none. Keep the dormant HAQP baseline untouched, along with the preserved campaign checkout and evidence (GAP-008, GAP-009, LIM-SAS-RQ-020). A change that invalidates the unified pass's eligibility requires a fresh eligible baseline and a full rerun (LIM-SAS-RQ-017).

## Rollback

Use an isolated authorized implementation branch. Revert only this intervention's implementation changes when required; retain historical source bytes, raw campaign/qualification evidence and adverse findings. Supersede or amend any subsequently authorized Warrant rather than editing its immutable contract.
