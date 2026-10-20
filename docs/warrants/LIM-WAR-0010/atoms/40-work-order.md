---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7f3-7ff2-a166-3d23930852b4
role: work_order
jurisdiction: authored
order: 40
classification: internal
---

# Work Order

## Deliverables

1. Bind the accepted protocol, canonical IR and supported document subset into one explicit compiler profile and compatibility contract.
2. Record actual immutable compiler/OpenWarrant source revisions, dependency locks, toolchains and complete OpenWarrant corpus inventory/digests only after those inputs exist, on the qualified base after the unified pass (ADR-0023).
3. Validate deterministic profile selection and reproducibility on a clean checkout; define the bounded pin-update/requalification procedure.

## Frozen Surfaces

LIM-WAR-0009 accepted design precedes this profile. No invented version number, source SHA, corpus size, default field set or unconstrained latest dependency may masquerade as a pin.

Under ADR-0023 the unified pass's qualified base also precedes the pins. A build exit, a use-period commit and the dormant HAQP baseline (LIM-SAS-RQ-020) are not that base. The pass-entry ADR's profile (packet v3, its families and shards) is a qualification profile, not this compiler profile.

The complete source obligation is retained even when this summary does not repeat its field list. Any missing implementation, test or accepted amendment is a recorded prerequisite gap, not permission to narrow scope.

## Stage Responsibilities

| Stage | Source coordinate | Tier | Work |
|---|---|---|---|
| STAGE-001 | sas://LIM-SAS-RQ-014 | T2 | Design one compiler profile and the complete pin manifest from LIM-WAR-0009 accepted interfaces |
| STAGE-002 | sas://LIM-SAS-RQ-014 | T1 | Brian accepts the exact profile design and enumerated qualification inputs before immutable pins are captured |
| STAGE-003 | sas://LIM-SAS-RQ-014 | T2 | On the qualified base after the unified pass, capture real compiler/OpenWarrant source revisions, dependency locks, toolchains and complete corpus inventory digests |
| STAGE-004 | sas://LIM-SAS-RQ-014 | T3 | Reproduce profile selection in a clean environment and run missing/mutable/drifting-pin refusal controls |
| STAGE-005 | sas://LIM-SAS-RQ-014 | T4 | Reconcile every pinned input and corpus member and retain exact provenance and replay instructions |
| STAGE-006 | sas://LIM-SAS-RQ-014 | T1 | Obtain independent profile/pin verification and Brian's actual scoped acceptance before LIM-WAR-0011 parity evidence |

The design stages STAGE-001 and STAGE-002 must finish the M1 acceptance checkpoint before STAGE-003 implementation can be dispatched. M2 must finish positive/refusal evidence before STAGE-006 independent acceptance. Under ADR-0023 the whole Warrant's dependency moves to the unified pass (impact analysis; the stage index places it after Q). M1 follows LIM-WAR-0009's M3, whose independent evidence comes from the pass, and its OBL-004 evidence names the pass's verdict and qualified base; M2 and M3 run only on that base. Accepting the design freezes no pin.

## Autonomy and Escalation

Executor kind and responsibility tier are orthogonal (execution protocol §7). A non-decision T1 stage is planned for the most capable agent under the highest scrutiny, independent second review and required human sign-off; this neither lowers its tier nor grants power to approve. Human executor assignments identify actual Brian-owned decisions or golden/baseline acceptance. An agent may prepare a decision request and record a decision actually received, but may not supply that decision, authorize work, ratify a suite or verify its own work.

T1 semantic, constitutional, golden/baseline and phase/release decisions remain Brian's; central/root review owns high-scrutiny reasoning and finding verification. T2 implementation remains centrally reviewed. T3/T4 agents may transcribe, run approved commands and check inventory within frozen scope. The source step's tier is retained; a mechanical executor cannot assume its decider's authority. Independent reviewers must record real identity and separation facts when selected; none are invented here.

This draft authorizes no dispatch. After real authorization, stop on a frozen-API change, unresolved source conflict, missing qualifying evidence, locked-corpus access need or undeclared scope. Keep the dormant HAQP baseline and its evidence untouched (SAS GAP-008, applied to that baseline by GAP-009); qualification-invalidating changes require a fresh eligible baseline and a full rerun of the unified pass (LIM-SAS-RQ-017).

## Rollback

Use an isolated authorized implementation branch. Revert only this intervention's implementation changes when required; retain historical source bytes, raw campaign/qualification evidence and adverse findings. Supersede or amend any subsequently authorized Warrant rather than editing its immutable contract.
