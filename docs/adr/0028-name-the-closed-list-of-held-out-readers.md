# 0028. Name the closed list of held-out corpus readers

- **Status:** accepted
- **Date:** 2026-10-29
- **Deciders:** Brian
- **Accepted:** by Brian ("Accept as drafted (Recommended)"), recorded
  2026-10-29.
- **Related:** ADR-0023 item 10; `docs/execution/00-protocol.md` §5.14; M11
  (D11.6, D11.7, M11.8, exit gate); M12 gate 9; the F-44 ruling; AM-11.1,
  AM-11.2; the held-out walk audit of 2026-10-24
  (`/mnt/4tb/artifacts/liminal/keep/heldout-walk-audit-2026-10-24/`)

## Context

ADR-0023 item 10 keeps one rule binding through the build: "The held-out
corpus is never read, hashed or tuned." Read literally, no code may open
`conformance/corpora/heldout/`. Yet the project's own protocol has always
named code that does: the M11 graduation tests read every trace, the
manifest check hashes every file, M12's gate 9 checks the split, the alias
scan lists and canonicalizes the tree, the F-44 ruling's sparse worktrees
carry its index entries, and two ceremony bins created the manifest and the
scorecard. The held-out walk audit of 2026-10-24 found these eight readers
sanctioned by name (its group C) and others that were not (groups A and B,
fixed in S0 under Brian's rulings of 2026-10-23 and 2026-10-24). Nothing
states which readers the rule admits, so a new reader cannot be told from a
sanctioned one, and two of the sanctioned readers can echo corpus content in
a failure message, against M16.2's "no corpus content emitted".

Brian ruled on the audit's question on 2026-10-24: "New ADR + guard
(Recommended)".

## Decision

We will read ADR-0023 item 10 as admitting exactly the readers below, each
only in its stated access class, and nothing else in the repository may list,
stat, read, hash or copy anything under `conformance/corpora/heldout/`.

| # | Reader | Access class | Sanction |
|---|---|---|---|
| C1 | `conformance/tests/slo.rs` `heldout_run`, used by the three M11 graduation tests | read every trace, write nothing | M11 exit gate, D11.7, M11.8, F-44 |
| C2 | `conformance/tests/classes/trace_replay.rs` `heldout_manifest_locked`, through `harness.rs` `verify_heldout_manifest` and `collect_hashes` | list, read and hash, write nothing | §5.14, M11 frozen surface and exit gate |
| C3 | `conformance/tests/gate_final.rs` `denominators_frozen_and_split_locked` | the split check gate 9 names | M12 gate 9 |
| C4 | `crates/liminal-xtask/src/haq.rs` `verify_locked_corpus_has_no_aliases` and `locked_corpus_identities` | list, lstat, canonicalize; read no content | F-34/A07, F-64, F-65, F-44, ADR-0023 §3 |
| C5 | `haq.rs` `add_sparse_worktree` | index entries only (skip-worktree); materialize nothing | F-44 |
| C6 | `scripts/haqp_fuzz_campaign.sh`, its sparse build root | as C5 | F-44 |
| C7 | `conformance/src/bin/gen_manifest.rs` | hash once, at a version's locking ceremony, by hand | AM-11.1, D11.6, D11.7 |
| C8 | `conformance/src/bin/scorecard.rs` | read once per profile, by hand | M11.8, AM-11.2 |

Every reader's output carries no corpus content: no file contents, no parse
errors quoted from the corpus, and no held-out file names beyond the version
directory. No agent or person reads the corpus by any route, these readers
included, and no tool output from a reader is used to tune anything.

A guard test pins the list: it finds every code path in `crates/`,
`conformance/src`, `conformance/tests`, `conformance/spikes`, `scripts/` and
the `justfile` that names the locked directory, and it fails unless each is
one of C1–C8 or an exact-path exclusion that keeps a walk out of it (such as
AM-S0.1's). Adding a reader therefore takes a new ADR.

**What would falsify or reverse this:** a reader outside the list found in
active code after the guard lands; a sanctioned reader shown to emit corpus
content in CI output; or the corpus shown to have shaped an implementation
through any reader's output.

## Consequences

- **Positive:** The binding rule has a checkable meaning. A new reader fails CI
  instead of passing unseen, as the two agenda sweeps did.
- **Negative:** The list must change by ADR whenever a sanctioned reader is
  added, moved or renamed.
- **Follow-ups:**
  - The guard test lands in its own commit after this ADR (T2).
  - C1's and C2's failure messages become content-free. Each is an edit to an
    existing test's message text, so each is its own AM-S0.n entry for Brian's
    ruling (build-amendments Rule 5).
  - The audit's "not exact" notes on C1, C2 and C4 (C1 replays every trace on
    every CI run while D11.7 names one scorecard run; C2 follows symlinks; C4
    walks the tree twice) go to the pass-entry ADR list.
  - R-001 is not relied on until it is re-signed; F-44 and M11 carry the
    sanctions above.

## Alternatives considered

- **Supersede ADR-0023 item 10** — rejected because the rule does not change:
  the corpus is still never read by anyone or tuned against. Only the code
  that the protocol already sanctioned is named.
- **Leave it to the pass-entry ADR** — rejected by Brian on 2026-10-24. Until
  the list exists, nothing tells a new reader from a sanctioned one, and the
  audit found four active tests among the unsanctioned.
- **Move the M11 graduation tests out of `just ci`** — rejected by the F-44
  ruling (its option 2).
