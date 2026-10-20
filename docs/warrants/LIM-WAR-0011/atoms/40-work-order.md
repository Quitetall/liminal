---
schema: oh.war/atom/v1
warrant_uuid: 01a07471-b7fa-7291-a24d-ced6a633a34e
role: work_order
jurisdiction: authored
order: 40
classification: internal
---

# Work Order

## Deliverables

1. Predeclare and review byte observables and semantic canonical-IR observables from the accepted interfaces before running either comparison; retain the declaration revision and digest.
2. Execute both the existing OpenWarrant compiler oracle and Liminal adapter over the entire pinned corpus with complete input/output/provenance retention.
3. Require zero byte differences and zero semantic differences independently, full coverage and reproducible replay; independently inspect seeded-difference and missing-document refusals.

Under ADR-0023, these comparisons run only on the qualified base after the unified pass, and only after Brian has accepted the observable declaration (STAGE-002); LIM-SAS-RQ-015 is unchanged. The stage index places construction of the parity harness in stage S6. Building the harness, and testing it on synthetic inputs, compares no Liminal output with the oracle over the corpus, and no such comparison runs before the declaration is accepted. No result obtained before the declaration, a use-period diagnostic included, justifies omitting, deleting or normalizing away an observable.

## Frozen Surfaces

Whole pinned corpus; no sampling, post-comparison observable deletion, output normalization that removes declared bytes, expected-output construction shared with the adapter, substitution of semantic equivalence for byte parity, or substitution of a run made before the pass or before the accepted declaration for evidence on the qualified base.

The complete source obligation is retained even when this summary does not repeat its field list. Any missing implementation, test or accepted amendment is a recorded prerequisite gap, not permission to narrow scope.

## Stage Responsibilities

| Stage | Source coordinate | Tier | Work |
|---|---|---|---|
| STAGE-001 | sas://LIM-SAS-RQ-015 | T2 | Design exhaustive byte and semantic observable declarations from the accepted profile and complete pinned corpus |
| STAGE-002 | sas://LIM-SAS-RQ-015 | T1 | Brian accepts the observable declaration and independent oracle boundary before either compiler comparison |
| STAGE-003 | sas://LIM-SAS-RQ-015 | T2 | Execute the existing OpenWarrant oracle and Liminal adapter over the entire pinned corpus and compare both axes |
| STAGE-004 | sas://LIM-SAS-RQ-015 | T3 | Run byte-only/semantic differences, omitted/extra document, empty-set and corrupted-output refusal controls |
| STAGE-005 | sas://LIM-SAS-RQ-015 | T4 | Reconcile full corpus coverage, prior declaration digest, zero differences on both axes and reproducible replay evidence |
| STAGE-006 | sas://LIM-SAS-RQ-015 | T1 | Obtain independent full-corpus parity assessment and Brian's actual scoped acceptance before release construction |

The design stages STAGE-001 and STAGE-002 must finish the M1 acceptance checkpoint before STAGE-003 implementation can be dispatched. M2 must finish positive/refusal evidence before STAGE-006 independent acceptance.

Under ADR-0023, STAGE-003 to STAGE-005 run on the qualified base after the unified pass, with LIM-WAR-0010's pins, which wait for the same base. A parity run before the pass, a use-period diagnostic included, is not evidence for any stage here.

## Autonomy and Escalation

Executor kind and responsibility tier are orthogonal (execution protocol §7). A non-decision T1 stage is planned for the most capable agent under the highest scrutiny, independent second review and required human sign-off; this neither lowers its tier nor grants power to approve. Human executor assignments identify actual Brian-owned decisions or golden/baseline acceptance. An agent may prepare a decision request and record a decision actually received, but may not supply that decision, authorize work, ratify a suite or verify its own work.

T1 semantic, constitutional, golden/baseline and phase/release decisions remain Brian's; central/root review owns high-scrutiny reasoning and finding verification. T2 implementation remains centrally reviewed. T3/T4 agents may transcribe, run approved commands and check inventory within frozen scope. The source step's tier is retained; a mechanical executor cannot assume its decider's authority. Independent reviewers must record real identity and separation facts when selected; none are invented here.

This draft authorizes no dispatch. After real authorization, stop on a frozen-API change, unresolved source conflict, missing qualifying evidence, locked-corpus access need or undeclared scope. Keep the campaign checkout and evidence untouched at the dormant HAQP baseline (SAS GAP-008, GAP-009); qualification-invalidating changes require a fresh eligible baseline and full rerun.

## Rollback

Use an isolated authorized implementation branch. Revert only this intervention's implementation changes when required; retain historical source bytes, raw campaign/qualification evidence and adverse findings. Supersede or amend any subsequently authorized Warrant rather than editing its immutable contract.
