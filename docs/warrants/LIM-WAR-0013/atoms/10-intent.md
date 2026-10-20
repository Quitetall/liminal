---
schema: oh.war/atom/v1
warrant_uuid: 01a15896-b2ec-74dd-a9c2-13a5d07299be
role: intent
jurisdiction: authored
order: 10
classification: internal
---

# Intent

## Problem

Until 2026-10-20 Liminal qualified before it built. M17.5 (HAQP-1a) had to pass before Brian's M17.6 GO, and the GO came before any Phase 1 work. M17.5 began on 2026-07-21 and went through 26 archived lanes and about 500 commits without passing. It was measuring a predeclared plan for a compiler that does not exist yet (ADR-0023, Context).

ADR-0023 reverses the order: build Phases 1–12, use Liminal, then qualify once. ADR-0024 records Brian's GO under it, which authorizes building Phases 1–12 in the order the roadmap's stage index keeps. No Warrant yet carries that order or the rule that ends each stage. The gap shows in two places:

- The stage index landed in stage S0 at `dcfe08e8`, outside any Warrant. It replaced a roadmap that ordered the first delivery qualification-first: M18 waited for "M17.6 GO and M17 closeout", and M24 carried HAQP-1b and suite ratification. Its status table recorded then that the superseding Warrants were not yet recorded. They were recorded as committed drafts on Brian's ruling of 2026-10-20 ("Commit as drafts"), which put ADR-0023 in effect.
- `just gates` on the tree that records ADR-0024 reports 46 deferred tests, 31 of them Phase 1's. ADR-0024 says stages S1–S19 flip them as their features land, but no Warrant tracks that.

No record says what opens a stage, what a stage must show before the next one starts, or that a stage's exit claims no qualification.

## Desired Outcome

Phases 1–12 are built before any qualification, in the stage index's order, S1 to S19. Each stage opens with an entry packet. Each closes with a build exit that holds the six items of ADR-0023 §7 and claims no qualification, ratification or release. Every gating test flipped during the build has recorded proof that it fails when its feature is broken. When Brian acknowledges the S19 build exit, the build is done, and the use period follows it in the stage index (LIM-SAS-RQ-025; LIM-WAR-0015).

A reader can check this without the author:

- the stage index lists S0–S19, the use period U and the pass Q, with each stage's recorded actuals;
- each of S1–S19 has an entry packet committed before the stage's first build commit;
- each of S1–S19 has an exit record holding all six items, Brian's acknowledgement among them;
- each test flipped during the build names its fail-proof;
- no exit record claims qualification, ratification or release.

## Non-goals

- This Warrant does not build any stage's features. Stage Warrants do: the Warrants for LIM-SAS-RQ-021 to RQ-024, created at the S1–S4 entries; LIM-WAR-0002 to LIM-WAR-0009 at S5 and S6; and the mechanical Warrants that later phases receive at their stage entries (SAS §98).
- It qualifies, ratifies and releases nothing. The unified pass (LIM-SAS-RQ-026; LIM-WAR-0016) qualifies, Brian ratifies phase by phase, and releases follow the pass (SAS §100).
- It does not keep the HAQP instrument dormant (LIM-SAS-RQ-020; LIM-WAR-0014) or run the use period (LIM-SAS-RQ-025; LIM-WAR-0015).
- It does not decide any stage's T1 questions. It says where they are decided: at that stage's entry or exit, by Brian.

## SAS and Roadmap Traceability

`sas://LIM-SAS-RQ-019`; `roadmap://LIM-PHASE-0/build-stages`. Contribution is partial: this proposal never claims to fulfill the complete SAS. RQ-019 is met only when every stage's own Warrants have reached their build exits.

The roadmap reference names Phase 0 for a tool reason. OpenWarrant's roadmap reference grammar accepts phases 0–10 and has no stage keyword. `war check` refuses `LIM-PHASE-11` and `LIM-PHASE-12` because this program has no roadmap record that declares them, and it cannot parse `LIM-PHASE--1`. The program Warrants for LIM-SAS-RQ-019, RQ-020, RQ-025 and RQ-026 (LIM-WAR-0013 to LIM-WAR-0016) are recorded in stage S0, the stage that closes Phase 0's build exit, so each uses Phase 0 with a topic slug. Once a roadmap record declares Liminal's phases, `war plan roadmap assign` can change the reference while this Warrant is unsigned.
