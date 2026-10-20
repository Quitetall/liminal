# 0023. Build all phases first; qualify once

- **Status:** accepted
- **Accepted:** 2026-10-20 by Brian, with SAS revision `0.2.0-proposed.1`
  ([receipt](../migration/sas-0.2.0-acceptance-receipt.md))
- **Date:** 2026-10-20
- **Deciders:** Brian (conversation, 2026-10-20: "I want to build all of liminal
  first, use it, fix the bugs, then run one major pass."; build scope "Every
  phase, then pass"; qualification "Freeze, qualify once")
- **Related:** ADR-0013, ADR-0015, ADR-0018, ADR-0019, ADR-0020, ADR-0021,
  ADR-0022; M17 AM-17.2, AM-17.4, AM-17.6, AM-17.11, AM-17.13–AM-17.20; SAS §§1–3,
  98, 100, 101, 106; LIM-WAR-0001–0012

## Context

The current order qualifies before it builds. M17.5 (HAQP-1a) must pass before
Brian's M17.6 GO, and the GO must come before Phase 1 work. M17.5 began on
2026-07-21. Since then it has gone through:

- 26 archived lanes, between 2026-09-05 and 2026-10-07;
- about 500 commits;
- one hundred finding entries.

It has not passed. AM-17.15 recorded 138 defects across twenty-three lanes,
mostly in the qualifier itself. The latest lane (F-96) found two S1s, both
since fixed.

ADR-0021 already named the underlying problem for mutation: a suite that has
not been written cannot be mutation-tested. The same holds for the whole
qualification today. It measures a predeclared plan for a compiler that does
not exist, and every repair to the instrument moves the base it must be
measured on.

## Decision

Liminal is built through every phase, 1 to 12, then used, then qualified once.

1. **Order.** All Phases 1–12 are built before any qualification. The order is
   kept in `docs/roadmap/PRODUCTION_ROADMAP.md`, which becomes a stage index
   (S0–S19, then a use period U, then the pass Q). Each stage begins with an
   entry packet: a stage plan, born-ignored gating tests, the ADRs and RFCs it
   needs, and its dependency admissions.
2. **Qualification stops.** Nothing in this list runs until the pass:
   - HAQP lanes;
   - the standing lane;
   - blind reviews;
   - packet flips.

   Diagnostic dry runs happen only on Brian's request.
3. **The instrument goes dormant; it is not deleted.**
   - Packet v2 stays byte-frozen at the dormant baseline commit, still
     `proposed`, `unratified`, `not-run`, stage `1a`.
   - These checks verify that pinned baseline (commit, tree, packet digest)
     rather than HEAD:
     - the `inventory` and `canaries` merge gates;
     - the durable-surface census;
     - the concurrency census.
   - Each retarget carries negative controls:
     - a wrong pin refuses;
     - a tampered baseline refuses;
     - drift at HEAD does not change the verdict.
   - The held-out corpus checks keep reading HEAD.
   - New workspace-wide censuses of durable transitions, concurrency sites and
     runtime dependencies classify what the build adds rather than freezing
     it.
   - The production APIs `haq.rs` calls become a compatibility surface frozen
     in behaviour. New behaviour goes alongside them, as under AM-17.3.
4. **The Phase 1 test quarantine lifts.** AM-17.2's quarantine ends. Each
   quarantined test is un-ignored in the commit that implements its feature,
   with recorded proof that the test fails when that feature is broken. A test
   may not be flipped while it passes only against the existing substrate
   (F-02).
5. **M17.**
   - M17.5 and M17.9 move to the unified pass.
   - M17.6 is Brian's GO under this decision, recorded in its own ADR. That
     ADR's final-gate table shows the packet gate `DEFERRED (ADR-0023)`.
   - M17.7 and M17.8 close in stage S0.
   - The packet gate keeps its exact `#[ignore]` attribute (AM-17.6) until
     the pass flips it.
6. **AM-17.20.** The S1/S2/S3 bar and `finding_blocks` are unchanged.
   - Its clauses 1–3 become one build rule: a false pass found in an active
     test is fixed before that stage exits.
   - Its clause 4 becomes the unified pass.
7. **Build exits are not qualification.** Every stage ends with:
   - a demo transcript on real data;
   - gating tests flipped, each with fail-proof;
   - a `just ci` receipt and the predicted `just gates` delta;
   - goldens and ADRs accepted;
   - roadmap actuals recorded;
   - Brian's acknowledgement.

   A build exit never claims qualification, ratification or release.
8. **T1 during the build.**
   - Each stage has an entry packet and an exit packet.
   - Goldens from an external suite (the CommonMark spec, perft tables) are
     accepted once per suite version.
   - Liminal-authored goldens may land as provisional in a golden ledger, and
     must be accepted by the stage's exit.
   - Amendments may proceed as proposed (AM-17.16), but none may survive a
     stage exit unratified.
   - Assertion edits are never batched.
9. **The unified pass.** It runs after the use period's exit criteria hold and
   Brian calls it.
   - It covers HAQP-1a and HAQP-1b together, over the whole system.
   - ADR-0020's thresholds apply as minimums to every family.
   - ADR-0021's stage definitions keep their meaning.
   - AM-17.20's bar judges findings.
   - Exact-coordinate rulings follow AM-17.19.
   - A pass-entry ADR fixes the profile: packet v3, its families, and shards
     that each fit the 8-hour ceiling.
10. **What stays binding.**
    - `just ci` is green on every commit, with retries off, and no test is
      weakened.
    - `spec/v4` is never edited.
    - The SAS changes only by accepted revision.
    - The held-out corpus is never read, hashed or tuned.
    - ADR-0018's interpretive oracles remain.
    - ADR-0019 still requires one ADR per new dependency.
    - Nothing is released before the pass.
11. **Review.** Per-commit model review is suspended by owner decision. SAS
    revision `0.2.0-proposed.1` records that, replacing §101's last sentence.
    The pass keeps two blind reviews from distinct model families, and human
    review and T1 decisions are unchanged.

This decision supersedes ADR-0021's sequencing. ADR-0021's definitions of 1a and
1b stand, and only its status line changes. It widens ADR-0020's scope from
Phase 1 to the whole system without changing ADR-0020's text. It replaces:

- AM-17.2's quarantine;
- AM-17.4's M17.5 criterion;
- AM-17.11's freeze, which becomes dormancy;
- AM-17.20's clauses 1–3.

It takes effect only with SAS revision `0.2.0-proposed.1` accepted by digest and
the superseding Warrants recorded, as SAS §101 requires.

**What would falsify or reverse this:**

- **An S1 in a foundation forces rework across phases already built on it.**
  The response is to qualify the foundations in stages.
- **No 4-week window free of S1 arrives within 6 months of the build's end.**
- **A release becomes necessary.** The response is a partial pass for that
  subset.
- **A shard of the pass overruns its ceiling twice.**
- **Real data is lost while Liminal is in use.**

## Consequences

- **Positive:**
  - Features land at build speed.
  - Tests switch on with the code they test.
  - Mutation evidence is measured against the real system rather than a plan.
  - One pass, at one base, replaces a lane per qualifier repair.
- **Negative:** this is a disclosed limitation. For the whole build no suite is
  qualified, so the suite's ability to catch defects is argued, not measured.
  Defects in the foundations may surface late, and nothing ships until after
  the pass.
- **Follow-ups:**
  - SAS revision `0.2.0-proposed.1` with impact analysis, and the superseding
    Warrants.
  - The dormancy retarget and the new censuses.
  - The M17.6 GO ADR, and an ADR closing the Phase 0 ledger.
  - The roadmap rewrite.
  - Generalizing the instrument during the use period: closed constants become
    digest-bound registries, censuses cover the whole workspace, and the pass
    learns to shard and aggregate.

## Alternatives considered

- **Finish HAQP-1a first** — rejected because three months and 26 lanes have
  not converged, and the instrument is measuring a plan.
- **Qualify each phase before the next** — the safest order. It is kept as the
  reversal path, and rejected now because it puts the slowest step between
  every pair of phases.
- **Keep packet v2 live and maintain it on every edit** — rejected because it
  is the per-edit qualification tax ADR-0020 §7 forbids, and it would turn CI
  red on the first dependency or parser edit.
- **Build a usable first release, qualify it, then continue** — offered on
  2026-10-20. Brian chose to build every phase first.
