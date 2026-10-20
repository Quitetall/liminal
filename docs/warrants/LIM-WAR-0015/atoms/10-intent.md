---
schema: oh.war/atom/v1
warrant_uuid: 01a1589b-e6ca-758d-8a9b-8c6595f251e3
role: intent
jurisdiction: authored
order: 10
classification: internal
---

# Intent

## Problem

Under ADR-0023 Liminal is built, then used, then qualified once. SAS LIM-SAS-RQ-025 makes the use a requirement, and ADR-0023 §9 starts the unified pass only "after the use period's exit criteria hold and Brian calls it". No record yet says:

- what material Liminal is used on;
- how a bug found in use is recorded, classed and fixed;
- what the exit criteria are. ADR-0023 and the SAS name them without listing them.

Without these, the pass could start on a system nobody has used on real material, or the use period could run on with no point at which it is done.

Two of ADR-0023's reversal triggers also fall in this period: no 4-week window free of S1 within 6 months of the build's end, and real data lost while Liminal is in use. Nothing yet watches for either.

## Desired Outcome

After Brian acknowledges the S19 build exit, Liminal is used on real material until the use period's exit criteria hold. When this Warrant is done:

- Brian accepted the exit criteria before use began, and the stage index records them;
- every bug found in use is in the bug ledger with its input hash, Basis, dialect, class, regression test and fix commit;
- the exit report gives each accepted criterion's measured value and evidence, all at one recorded commit;
- Brian's call to start the unified pass is recorded as he gave it.

A reader can check this from the stage index, the ledger, the exit report and the recorded call.

## Non-goals

- It qualifies nothing. Use-period evidence is not qualification evidence; the unified pass qualifies (LIM-SAS-RQ-026; LIM-WAR-0016).
- It does not prepare or run the pass. Generalizing the instrument and predeclaring packet v3 are the pass's preparation under LIM-WAR-0016 (LIM-SAS-RQ-026), done during this period.
- It adds no stage scope. New features belong to a stage; fixes made in use carry regression tests.
- It releases nothing (SAS §100).
- It does not accept the exit criteria or call the pass. Both are Brian's.

## SAS and Roadmap Traceability

`sas://LIM-SAS-RQ-025`; `roadmap://LIM-PHASE-0/use-period`. Contribution is partial: this proposal never claims to fulfill the complete SAS.

The use period is not a SAS phase, and OpenWarrant's roadmap grammar has no stage keyword. The reference therefore names Phase 0, as the other program Warrants recorded in stage S0 do. The use period gates the pass, which delivers Phase 0's open steps M17.5 and M17.9 (SAS §98).
