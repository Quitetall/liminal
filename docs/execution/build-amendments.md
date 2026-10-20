# Build amendments

**Status:** proposed in stage S0. It takes no entry until Brian accepts it
(T1). ADR-0023 item 8 sets the rule it applies, but ADR-0023 names no
amendment ledger for the build. Once accepted, it stays open through stage Q
and closes as **Closing** says.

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

- The Phase 0 ledger, `docs/execution/phase0-amendments.md`, stays open until
  Brian accepts the ADR that closes it. ADR-0023 and ADR-0024 name that ADR as
  a follow-up.
- Under `docs/execution/00-protocol.md` §2, Phase 1's ledger is
  `docs/execution/phase1-amendments.md`, which S0 creates. The stage index
  lists the Phase 1 amendment ledger among the decisions at S5's entry.
- Once the Phase 0 ledger closes, `docs/execution/00-protocol.md` §2 names no
  ledger for an amendment to M17's open steps, which stay open until the
  unified pass. Where such an amendment goes is Brian's decision (T1).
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

No entries yet.

## Open amendments outside this ledger

At commit `68b629c8`, two amendments to Phase 1 work orders sit in no ledger.
They amend work orders, so they are not entries here.

| ID | Where | Record |
|---|---|---|
| AM-20.1 | `docs/execution/M20.md` | "proposed; ratified only with the Phase 1 suite". M20's exit criteria say it "is ratified with the suite before implementation begins". Under ADR-0023, suite ratification is delivered by the unified pass (SAS §98, Phase 1), after M20 is built, so that cannot happen as written |
| AM-23.2 | `docs/execution/M23.md` | Only a label on D23.1. M23's **Amendments** section has no AM-23.2 entry, and no status is recorded |

ADR-0023 item 8 lets no amendment survive a stage exit unratified, and S0's
exit is the next one. Where and how each is disposed is Brian's decision (T1).
