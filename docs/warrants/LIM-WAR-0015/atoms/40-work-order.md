---
schema: oh.war/atom/v1
warrant_uuid: 01a1589b-e6ca-758d-8a9b-8c6595f251e3
role: work_order
jurisdiction: authored
order: 40
classification: internal
---

# Work Order

## Scope

This Warrant touches:

- the use period's terms, recorded in the stage index;
- the bug ledger;
- fixes for bugs found in use, each with its regression test;
- the exit report and the record of Brian's call.

It leaves alone:

- stage scope: no new features;
- the dormant instrument (LIM-WAR-0014) and the pass's preparation (LIM-SAS-RQ-026; LIM-WAR-0016);
- `spec/v4`, the held-out corpus and releases.

## Deliverables

1. **The use period's terms,** recorded in the stage index before any use counts: the material, the bug ledger's location and fields, and the exit criteria as Brian accepts them. The planned material:
   - Brian's daily notes in Neovim: format on save, backlinks, tasks and AI context;
   - this repository's docs, as a read-only site and traceability graph that never writes `spec/v4` and never reads the held-out corpus;
   - chess: PGN collections, Lichess puzzles and evaluations, and the UCI engine resolver;
   - the OpenWarrant corpus, checked for parity with the existing compiler. These checks are observations, not LIM-WAR-0011's parity evidence. They come before LIM-WAR-0011's observable declaration, so whether they may run is an explicit gap recorded there, for Brian to rule on when he accepts the material (STAGE-002).
2. **The bug ledger.** Each entry records the input hash, Basis, dialect, class, regression test and fix commit. The planned classes:

   | Class | Meaning | Handling |
   |---|---|---|
   | S1 | Liminal says something untrue or harms data: loss, silent repair, undeclared loss, nondeterminism, an illegal move accepted, held-out access | Stop and fix, with the regression test written red first |
   | S2 | A visible failure with no false success | Fixed in weekly batches |
   | S3 | Cosmetic or bookkeeping | Fixed in fortnightly batches |

   As under AM-17.20, a bug is S2 or S3 only when no false success follows from it; otherwise it is S1. Brian rules a disputed class.
3. **Fixes.** Each fix has a regression test that fails on the fix's parent commit and passes after it. `just ci` stays green with retries off.
4. **The exit report.** Each accepted criterion's measured value and evidence, all measured at one recorded commit. Material that could not be used is named, not counted.
5. **Brian's call** to start the unified pass, recorded as he gave it, or his decision to continue the period.

The proposed exit criteria come from the stage S0 plan. They bind only once Brian accepts them (STAGE-002):

- at least 8 weeks of use across all the material, at least 4 of them after the last stage's build exit;
- zero open S1, and no new S1 for 4 weeks;
- no deferred test except those an ADR names;
- all laws green;
- differential oracles agree 100% on the development corpora;
- 2 weeks of clean fuzz smoke runs;
- no provisional goldens and no unratified amendments;
- the censuses fully classified (LIM-SAS-RQ-020; LIM-WAR-0014);
- a traceability dry run, run at Brian's request (ADR-0023 §2), at 100% in both directions;
- packet v3 predeclared, with dry-run shards, run at Brian's request, within the eight-hour ceiling (LIM-SAS-RQ-026; LIM-WAR-0016);
- feature freeze.

## Frozen Surfaces

- `spec/v4` is never written, and the held-out corpus is never read, listed, hashed or tuned (ADR-0023 §10; SAS §3).
- `just ci` stays green with retries off; no test is weakened, and assertion edits are never batched.
- The dormant instrument, packet v2 and the packet gate's exact `#[ignore]` attribute (LIM-WAR-0014; AM-17.6).
- Each stage Warrant's frozen surfaces, which a fix in its area respects.
- The exit criteria, once accepted. Only Brian changes them.
- The ledger's history. Entries are corrected by appending, never rewritten.

## Stage Responsibilities

| Stage | Executor | Tier | Work |
|---|---|---|---|
| STAGE-001 | Agent | T1 | Prepare the use period's terms in the stage index: material, bug ledger and proposed exit criteria |
| STAGE-002 | Brian | T1 | Accept or change the exit criteria and the material, and settle how his material is protected, before any use counts |
| STAGE-003 | Agent | T2 | Use Liminal on the material with Brian, keep the bug ledger, and fix each bug by its class |
| STAGE-004 | Agent | T1 | Measure every accepted criterion at one recorded commit and write the exit report |
| STAGE-005 | Brian | T1 | Call the unified pass, or continue the period |

In STAGE-003 an assertion edit makes the moment T1 (protocol §7, blanket rule 2). An S1 does too, under this Warrant's bug-ledger classes: work stops until it is fixed, with its test written red first.

## Autonomy and Escalation

Executor kind and responsibility tier are orthogonal (execution protocol §7). An agent may:

- use Liminal on this repository's docs, the chess material and the OpenWarrant corpus;
- record ledger entries, fix an S1 at once with its test written red first, and fix S2 and S3 in batches;
- measure the criteria and write the exit report. The traceability and shard dry runs among them run only at Brian's request (ADR-0023 §2).

These are Brian's (T1): accepting or changing the exit criteria and the material, ruling a disputed class, and calling the pass. An agent records them as received and never supplies them.

Stop and report to Brian at once when:

- real data is lost while Liminal is in use (one of ADR-0023's reversal triggers);
- anything reads the held-out corpus or writes `spec/v4`;
- six months pass after the build's end with no 4-week window free of S1 (another reversal trigger);
- a fix would need new stage scope, a frozen-API change or a golden change.

Under SAS §101 per-commit model review is suspended by owner decision; human review is unchanged (ADR-0023 §11). This draft authorizes no dispatch.

## Rollback

Each fix lands in its own commit with its regression test and can be reverted alone; reverting reopens its ledger entry. Ledger entries, exit reports and records of Brian's decisions are corrected by appending dated entries, never rewritten. If ADR-0023 is reversed, a later ADR decides what happens to the use period, and this Warrant is amended or superseded.
