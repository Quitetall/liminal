---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b800-7ef1-879c-209fe2912fc8
role: work_order
jurisdiction: authored
order: 40
classification: internal
---

# Work Order

## Deliverables

1. Produce reproducible compiler builds from the exact accepted source/toolchain/dependency pins and record artifact hashes and replay commands.
2. Package version/profile pins, supported invocation examples, installation/usage documentation, supported document limits and explicit unsupported-input behavior.
3. Retain eligible Phase 0/1 qualification evidence, which the unified pass now produces (ADR-0023), and full-corpus parity evidence; after the pass, obtain independent release verification and Brian's actual release decision before publication.

## Frozen Surfaces

No release claim without complete eligible upstream qualification and independent verification. Under ADR-0023 that qualification is the unified pass: nothing is released before it, and a build exit never claims qualification or release. Release version/artifact names are fixed only when actual release inputs exist. Distribution does not authorize daemon, later domains, AI, plugins or other roadmap phases.

The complete source obligation is retained even when this summary does not repeat its field list. Any missing implementation, test or accepted amendment is a recorded prerequisite gap, not permission to narrow scope.

## Stage Responsibilities

| Stage | Source coordinate | Tier | Work |
|---|---|---|---|
| STAGE-001 | sas://LIM-SAS-RQ-016 | T2 | Design the bounded release build and packaging procedure from exact qualified source/profile inputs |
| STAGE-002 | sas://LIM-SAS-RQ-016 | T1 | Brian accepts the release construction scope and eligible evidence baseline; this is not publication approval |
| STAGE-003 | sas://LIM-SAS-RQ-016 | T2 | Build reproducible compiler artifacts and package exact version/profile pins, usage documentation and compatibility limits |
| STAGE-004 | sas://LIM-SAS-RQ-016 | T3 | Run real installation/usage smoke scenarios and unsupported-input, altered-artifact and missing-evidence refusal controls |
| STAGE-005 | sas://LIM-SAS-RQ-016 | T4 | Retain reproducible build comparisons, artifact hashes, exact pins and eligible both-stage and parity evidence |
| STAGE-006 | sas://LIM-SAS-RQ-016 | T1 | Obtain independent release verification and Brian's actual release decision before publication |

No stage is dispatched before the Basis prerequisites hold, including the unified pass. The design stages STAGE-001 and STAGE-002 must finish the M1 acceptance checkpoint before STAGE-003 implementation can be dispatched. M2 must finish positive/refusal evidence before STAGE-006 independent acceptance.

## Autonomy and Escalation

Executor kind and responsibility tier are orthogonal (execution protocol §7). A non-decision T1 stage is planned for the most capable agent under the highest scrutiny, independent second review and required human sign-off; this neither lowers its tier nor grants power to approve. Human executor assignments identify actual Brian-owned decisions or golden/baseline acceptance. An agent may prepare a decision request and record a decision actually received, but may not supply that decision, authorize work, ratify a suite or verify its own work.

T1 semantic, constitutional, golden/baseline and phase/release decisions remain Brian's; central/root review owns high-scrutiny reasoning and finding verification. T2 implementation remains centrally reviewed. T3/T4 agents may transcribe, run approved commands and check inventory within frozen scope. The source step's tier is retained; a mechanical executor cannot assume its decider's authority. Independent reviewers must record real identity and separation facts when selected; none are invented here.

This draft authorizes no dispatch. After real authorization, stop on a frozen-API change, unresolved source conflict, missing qualifying evidence, locked-corpus access need or undeclared scope. Keep active campaign checkout untouched; under ADR-0023 this applies to the dormant HAQP baseline and to the unified pass (GAP-009, LIM-SAS-RQ-017). Qualification-invalidating changes require a fresh eligible baseline and full rerun.

## Rollback

Use an isolated authorized implementation branch. Revert only this intervention's implementation changes when required; retain historical source bytes, raw campaign/qualification evidence and adverse findings. Supersede or amend any subsequently authorized Warrant rather than editing its immutable contract.
