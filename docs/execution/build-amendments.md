# Build amendments

**Status:** accepted 2026-10-20 by Brian ("Accept (Recommended)"). ADR-0023
item 8 sets the rule it applies, but ADR-0023 names no amendment ledger for the
build. It stays open through stage Q and closes as **Closing** says.

This ledger records amendments to the stage plans of the build: stages S0–S19,
the use period U and the unified pass Q. It adds to the amendment procedure in
`docs/execution/00-protocol.md` §2 and does not replace it. Work orders keep
their own amendment IDs and their phase ledgers.

## What goes where

A stage plan belongs to the stage's T1 entry packet (ADR-0023 items 1 and 8).
Writing it is not an amendment. Changing it after Brian accepts the packet is.

| Change | Recorded in | ID |
|---|---|---|
| A stage plan in `docs/execution/stages/`, including the assertions of the gating tests it names and its predicted `just gates` delta. S0's plan is its step table in the stage index (`docs/roadmap/PRODUCTION_ROADMAP.md`) | This ledger, and the plan under the same ID | `AM-S<stage>.<n>` |
| An M-numbered work order: M17's open steps (M17.5, M17.9), M18–M24 or a later order | The order's **Amendments** section and the active phase ledger, `docs/execution/phase<n>-amendments.md` (`docs/execution/00-protocol.md` §2, §6, §8) | `AM-<milestone>.<n>` |
| ADR-0015 | Its **Amendments** section, as AM-15.1 is. `docs/migration/sas-0.2.0-impact-analysis.md` plans AM-15.2 as an amendment to ADR-0015, never a supersession | `AM-15.<n>` |
| Any other accepted ADR | A new ADR (`docs/adr/README.md`). Two checks limit how a pinned ADR may change: `conformance/tests/phase0.rs` requires ADR-0015 to ADR-0019 to stay accepted with their decision text, and `crates/liminal-xtask/src/formal.rs` hash-pins line ranges in ADR-0020 and ADR-0021, so only their status lines change | — |
| A new golden | Not an amendment (Rule 5) | — |

- The Phase 0 ledger, `docs/execution/phase0-amendments.md`, is closed by
  [ADR-0025](../adr/0025-close-the-phase-0-amendment-ledger.md), accepted
  2026-10-20.
- Under `docs/execution/00-protocol.md` §2, Phase 1's ledger is
  `docs/execution/phase1-amendments.md`, which S0 creates. The stage index
  lists the Phase 1 amendment ledger among the decisions at S5's entry.
- M17's open steps, M17.5 and M17.9, stay open until the unified pass. With
  the Phase 0 ledger closed, an amendment to them is recorded in M17.md's
  **Amendments** section as AM-17.22 and up, and stage Q's exit packet lists
  each for Brian's ruling (Brian, 2026-10-20: "M17.md, ruled at Q (Recommended)").
- A change that touches both a stage plan and a work order gets an ID in each
  record, and each record cites the other. `AM-S` IDs appear only in stage
  plans and here.

## Entry format

```text
AM-S<stage>.<n> (<YYYY-MM-DD>, <decider>): <one-sentence decision>.

Rationale: <the finding or need behind it; why the accepted plan cannot stand>.

Touches: <repository-relative files>; <test names>.
```

| Part | Meaning |
|---|---|
| `<stage>`, `<n>` | The stage whose plan changes (`0`–`19`, `U` or `Q`), then a count from 1 within it: `AM-S0.1`, `AM-S3.1`, `AM-SU.1`, `AM-SQ.1` |
| `<YYYY-MM-DD>` | The date the entry is recorded |
| `<decider>` | `Brian` if he decided it, with his words quoted in the rationale. Otherwise `proposed under AM-17.16`, never for a change Rule 3's first condition excludes. Never an agent |
| Later decision | Appended below a proposed entry as `Ratified <YYYY-MM-DD> by Brian: "<his words>".`, or the same line with `Reverted` |

An entry recorded with `Brian` as decider is ratified on its date. Only a
proposed entry takes a later `Ratified` or `Reverted` line.

## Rules

1. **Append-only.** Entry text is never edited or deleted. A changed decision
   is a new entry that cites the one it replaces. The **Awaiting Brian's
   decision** list is the only part that changes.
2. **Brian decides.** Any new amendment promotes the moment to T1
   (`docs/execution/00-protocol.md` §7, blanket rule 2). Only Brian ratifies or
   reverts an entry. Agents quote his words and never supply a decision.
3. **Proposed entries.** AM-17.16 in `docs/execution/M17.md` lets an amendment
   be recorded as proposed while work continues, and ADR-0023 item 8 keeps it
   for the build. Its three conditions bind every proposed entry here:
   1. It may not change "a threshold, denominator, golden, qualification
      stage, or the freeze and termination rules". ADR-0023 turned AM-17.11's
      freeze into dormancy. Such a change cannot be recorded as proposed. The
      affected work stops until Brian decides, and the entry is recorded with
      his decision.
   2. It is recorded with the finding that triggered it and its exact text. Its
      ID is listed under **Awaiting Brian's decision** until his decision is
      appended.
   3. "The packet may not flip to qualified while any amendment is
      unratified."
4. **Nothing proposed outlives a stage exit.** ADR-0023 item 8 lets no
   amendment survive a stage exit unratified. Before a stage exits, Brian
   ratifies or reverts each proposed entry. These are the two dispositions
   `docs/execution/00-protocol.md` §2 names. The stage's exit packet lists every
   amendment that is open or was recorded during the stage, whether here, in a
   work order, in a phase ledger or in ADR-0015, with Brian's decision on each.
5. **Assertions and goldens.** Assertion edits are never batched (ADR-0023
   item 8). Here, each is its own entry with its own decision from Brian, even
   inside an entry or exit packet. "Golden" in these rules means an accepted
   golden, and changing one falls under Rule 3's first condition. A new golden
   is not an amendment. Under ADR-0023 item 8, a Liminal-authored golden may
   land as provisional in a golden ledger and must be accepted by the stage's
   exit, and an external suite's goldens are accepted once per suite version.
   Accepting a golden is T1 (ADR-0023 item 8; `docs/execution/00-protocol.md`
   §7, blanket rule 1).
6. **Every entry names what it touches:** each file by repository-relative path
   and each test by name. Following `docs/execution/00-protocol.md` §6, it
   lands in its own commit, before the code that needs it. The subject is
   `S<stage> amendment AM-S<stage>.<n>: <summary>`.
7. **Limits.** No amendment weakens a test or edits `spec/v4/`. None opens,
   reads, edits, hashes or tunes against anything under
   `conformance/corpora/heldout/` (`docs/execution/00-protocol.md` §5.14;
   ADR-0023 item 10). None changes anything else ADR-0023 item 10 keeps
   binding. Ratifying an amendment qualifies, ratifies or releases nothing
   else.

## Closing

This ledger closes after stage Q exits. Brian accepts an immutable ADR that
lists every entry with its disposition, as each phase ledger is closed
(`docs/execution/00-protocol.md` §2). By then every entry has been ratified or
reverted at its own stage's exit (Rule 4).

## Awaiting Brian's decision

None.

## Entries

```text
AM-S0.1 (2026-10-29, Brian): no_agenda_symbols's walk skips the one exact
directory conformance/corpora/heldout and follows no symlink.

Rationale: The sweep recurses crates/ and conformance/ with read_dir and
reads every .rs file it meets (conformance/tests/milestones/m05.rs:186-188,
225-250), so it lists and stats the locked corpus and reads any .rs file in
it. 00-protocol §5.14 and ADR-0023 item 10 forbid that. The held-out walk
audit of 2026-10-24 found it (site A1). Brian ruled on S1 decision row 42,
"Fix in S0 after an audit (Recommended)", and on the audit, "All of it in S0
(Recommended)". The skip is a scope boundary of one exact
repository-relative path, compared before any stat. It is not a residue
allowance: AM-12.4's rule that only two exact coordinates may hold the token
is unchanged, and no prefix, wildcard, substring or whole-file allowance is
added. The files skipped are corpus data the test was never allowed to read,
and no source file of crates/ or conformance/ outside it leaves the sweep.
The swept trees hold no tracked symlink today, so not following symlinks
changes nothing the sweep reads now and closes the alias route. M05.md stays
unedited, as the S1 packet's sweep widenings (AM-S1.4) leave their work
orders. Brian approved this text: "Approve (Recommended)".

Touches: conformance/tests/milestones/m05.rs; no_agenda_symbols,
scan_for_needle, new test the_token_sweep_skips_the_locked_corpus.
```

## Open amendments outside this ledger

AM-20.1 (M20) and AM-23.2 (M23), the two Phase 1 work-order amendments that sat
in no ledger at commit `68b629c8`, were ratified by Brian in ADR-0025, Table B, on
2026-10-20. AM-23.2's text is now in M23.md's **Amendments** section. AM-20.2,
the follow-up that restates M20's exit criterion, is in M20.md and
`docs/execution/phase1-amendments.md`; Brian ratified it on 2026-10-20. They
amend work orders, so they are not entries here.

```text
AM-S0.2 (2026-10-29, Brian): overlay_debt_visible_without_agenda's walk skips
the one exact directory conformance/corpora/heldout and follows no symlink.

Rationale: The sweep recurses crates/ and conformance/ with read_dir and
reads every .rs file it meets, panicking on one it cannot read
(conformance/tests/gate_final.rs:131-150, 565-567), so it lists and stats the
locked corpus and reads any .rs file in it. 00-protocol §5.14 and ADR-0023
item 10 forbid that. The held-out walk audit of 2026-10-24 found it (site
A2). Brian ruled on S1 decision row 42, "Fix in S0 after an audit
(Recommended)", and on the audit, "All of it in S0 (Recommended)". As in
AM-S0.1, the skip is a scope boundary of one exact repository-relative path,
compared before any stat, and not a residue allowance: AM-12.4's two exact
coordinates are unchanged. No source file outside the corpus leaves the
sweep, and the swept trees hold no tracked symlink today. M12.md stays
unedited, as AM-S1.5 leaves it. Brian approved this text: "Approve
(Recommended)".

Touches: conformance/tests/gate_final.rs; overlay_debt_visible_without_agenda,
scan_token_hits, new test the_final_token_sweep_skips_the_locked_corpus.
```

```text
AM-S0.3 (2026-10-29, Brian): S0 gains step 9, the held-out walk fixes, and
S0's exit waits for it.

Rationale: S1 decision row 42 found two active tests that walk the held-out
corpus, and Brian moved the fix into S0: "Fix in S0 after an audit
(Recommended)" (2026-10-23). The audit of 2026-10-24 found 57 sites, and he
ruled on its four questions: "All of it in S0 (Recommended)", "New ADR + guard
(Recommended)", "Move it out, same disk (Recommended)" and "Accept all
(Recommended)". Step 9 holds that work, one commit each with a red test
first:
- A1 and A2 (AM-S0.1, AM-S0.2);
- A3 (the M09 spike's git describe --dirty) and A4 (the debt meter's
  git ls-files and fallback walk);
- B1-B4: the tracked-size guard, the assurance runner's whole-tree git
  status and diff, cargo doc's fingerprint walk, and rust-cache's glob;
- the prune of the three haq walkers the audit names under D3;
- the readers ADR and its guard;
- the removal of the four review trace archives at HEAD, with a guard;
- an alias-scan guard against a non-canonical held-out directory;
- the pass-entry list's additions.
C1's and C2's content-free failure messages are separate entries, each for
Brian's ruling.

Touches: docs/roadmap/PRODUCTION_ROADMAP.md (S0 step table, S0 exit,
blockers); each step 9 commit names its own files and tests.
```

```text
AM-S0.4 (2026-11-12, Brian): a replay on an ancestor of the locked corpus
refuses, and the test that pinned the old behaviour expects the refusal.

Rationale: pipeline::tests::a_locked_trace_below_an_unlocked_root_names_no_
trace_and_quotes_no_content (conformance/src/pipeline.rs, added in
cb50daee) builds root/dev/ok.trace.ndjson and
root/heldout/v9/<trace> and expects run(root) to report the locked trace by
position. ADR-0028 admits C1 and C8 only on the locked version itself. A run
on an ancestor read held-out traces and folded them into one scorecard with
dev traces. The test pinned that behaviour, so it must change with the fix.
It changes to expect run(root) to return the ancestor-walk refusal on the
same layout, and it keeps its no-secretname and no-sentinel checks. On
2026-11-12 Brian was offered "(a) T1 / AM-S0.n entry (Recommended): rewrite
that test to expect the refusal on its layout, keeping its no-secretname and
no-sentinel checks", and answered "A".

Touches: conformance/src/pipeline.rs;
pipeline::tests::a_locked_trace_below_an_unlocked_root_names_no_trace_and_
quotes_no_content, corpus_traces, run.
```
