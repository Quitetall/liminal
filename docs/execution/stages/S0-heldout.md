# S0 step 9: held-out walk fixes

Stage S0, step 9 (AM-S0.3). This is a build record. It is not qualification
evidence.

## Why this step exists

ADR-0023 item 10 keeps one rule binding through the build: the held-out corpus
`conformance/corpora/heldout/` is never read, hashed or tuned. Row 42 of the S1
entry packet found two active tests walking it. Brian moved the fix into S0
after an audit ("Fix in S0 after an audit (Recommended)", 2026-10-23).

The read-only audit of 2026-10-24 found 57 distinct sites that can list, read,
copy or check out the corpus:

| Group | Sites | What they are |
|---|---|---|
| A | A1–A4 | Unsanctioned access in active tests |
| B | B1–B25 | Tooling, scripts, recipes and CI |
| C | C1–C8 | Sanctioned readers |
| D | D1–D5 | Already have planned fixes |
| E | 15 | Structural; need no fix |

The report quotes no held-out file name. It is kept in
`/mnt/4tb/artifacts/liminal/keep/heldout-walk-audit-2026-10-24/`.

## Brian's rulings

Each ruling is quoted verbatim.

| Date | Question | Answer |
|---|---|---|
| 2026-10-24 | Which S0 fixes (A1–A4, B1–B4, the D3 prune) | "All of it in S0 (Recommended)" |
| 2026-10-24 | The closed list of automated held-out readers | "New ADR + guard (Recommended)" |
| 2026-10-24 | `liminal-5.3-spark/` | "Move it out, same disk (Recommended)" |
| 2026-10-24 | B20 trace archives, pass-entry list, pruned copies | "Accept all (Recommended)" |
| 2026-10-29 | AM-S0.1 and AM-S0.2 | "Approve (Recommended)", each |
| 2026-10-29 | The readers ADR | "Accept as drafted (Recommended)": ADR-0028 |
| 2026-10-30 | C1's and C2's content-free messages | "Library fix, T2 (Recommended)" |
| 2026-10-30 | B3's boundary file `conformance/corpora/Cargo.toml` | "Keep; note for pass entry (Recommended)" |
| 2026-10-30 | The guard's scope | "Pin Fixture and Text too (Recommended)" |
| 2026-10-30 | Callers of C4's functions | "Yes, C4 covers its callers (Recommended)" |
| 2026-10-30 | The `war` corpus walk | "Hold war; diagnose content-free (Recommended)" |
| 2026-10-30 | The replay slice panic | "Error, all corpora (Recommended)" |
| 2026-11-12 | The test pinning ancestor-walk redaction (AM-S0.4) | "A": rewrite it to expect the refusal |
| 2026-10-30 | rust-analyzer in the checkout | "Stop it now (Recommended)", then "Yes, disable it for liminal (Recommended)" |

## Commits

Every fix has a red run on the unfixed code and a fail-proof: the protecting
part is undone alone, the test fails, and the file is restored byte for byte.
Each commit message records all three.

| Site | Commit | Change |
|---|---|---|
| AM-S0.1 | `29b57933` | Ledger entry for A1 |
| A1 | `dd1ead82` | M05 token sweep skips the exact corpus path and follows no symlink |
| AM-S0.2 | `6163f6c3` | Ledger entry for A2 |
| A2 | `4baf099a` | Final gate's token sweep, the same way |
| AM-S0.3 | `799f1bc2` | Step 9 added to the S0 step table |
| ADR-0028 | `4c7a32c7` | The closed list of held-out readers C1–C8 |
| A3 | `f01b50d5` | The M09 report's git field runs `git --version`, reading no work tree |
| A4 | `d7e1e624` | The debt meter's `ls-files` excludes the corpus; its fallback walk skips it |
| B1 | `d1c34a32` | The tracked-size guard's listing excludes the corpus |
| B2 | `22aca31f` | The assurance runner's dirty probes are pathspec'd around the corpus |
| B3 | `b91628ae` | `include` plus a boundary `Cargo.toml` stop cargo doc's package walk above the corpora |
| B4 | `27449720` | rust-cache keys on named files, not a workspace glob |
| D3 | `8433163f` | The three haq test-tree walks skip the corpus and follow no symlink |
| B20 | `687aaced` | Five review trace archives leave HEAD; a guard keeps new ones out |
| C4 guard | `f02a3be0` | The alias scan refuses a held-out directory outside the canonical place |
| ADR-0028 guard | `5826f40a` | `heldout_readers.rs` pins every literal naming the corpus |
| C1 | `ebe66188` | A locked corpus's replay errors name no trace and quote no content |
| C2 | `3b4d87f5` | A bad manifest line is reported by number, not content |
| C1 follow-up | `cb50daee` | The lock is decided per trace; a locked replay's scratch is never retained |
| B20 follow-up | `6c9c9168` | Wider archive names, a token needle, blob-pinned scans |
| C4 follow-up | `2916ff8b` | Heldout-named symlinks refused; the refusal message is pinned |
| Guard follow-up | `4c41fab8` | References, definitions and parent walks are pinned too |
| Replay panic | `c56b2b17` | A splice off a char boundary is a replay error, not a panic |
| B20 second follow-up | `b3f878a5` | strace logs strip suffixes; archive symlinks refuse; scans read the index blob |
| C4 docs | `bd425a76` | The symlink boundary and a fourth known gap are stated |
| Guard second follow-up | `31098993` | Renames, wildcard parents and macro-declared holders are pinned |
| AM-S0.4 | `11b96d1f` | Ledger entry: a replay on an ancestor of the locked corpus refuses |
| C1 second follow-up | `e567e9a9` | The scratch choice is pinned; a locked label never names inside a version; ancestor walks refuse |
| C4 alias refusal | `6fc01bd0` | Alias paths print without names below a directory |

The audit counted four trace archives; five were tracked.

## Outside the repository

- `liminal-5.3-spark/` was renamed to `~/Projects/liminal/archive/liminal-5.3-spark`
  on 2026-10-24, as one rename on one filesystem.
- Claude Code's rust-analyzer LSP ran `cargo check` in the checkout and walks
  package roots (audit B17). It was stopped on 2026-10-30 and disabled for
  liminal in `.claude/settings.local.json`.
- `war check` stats every tracked corpus file. OpenWarrant's `check_work` runs
  `git diff ... HEAD --` with an empty pathspec when a repository has no work
  journals. Filed as OpenWarrant issue #365. OpenWarrant's reproduction showed
  that git also re-reads racily clean entries, so a run can open held-out files
  as well as stat them: 51 file syscalls on a 25-file corpus, one of them an
  openat. The fix is PR #366, which makes 0 such calls and adds a trace2
  regression test. It merged on 2026-10-31 and shipped in OpenWarrant
  1.0.0-alpha.6. On 2026-11-12, with alpha.7 installed, `war check --generated`
  and `war admin compile` each made 0 file syscalls naming the corpus, counted
  through a stream filter. That meets the condition of Brian's hold, so war is
  in use again. The audit's B18, that `war admin compile` reads held-out names
  from the git index and log, showed no corpus access in the same count.
- C1 replays that panicked under machine load on 2026-10-22 and 2026-10-24
  left four retained scratch directories holding held-out trace setup files,
  each named after a held-out trace id. They were deleted unread on
  2026-10-30. The C1 follow-up stops a locked replay's scratch from being
  retained. No CI log or receipt kept holds those names.

## Left for the pass-entry ADR

These land at Q's entry, or are ruled on there. None blocks the build.

- **Copies of the tree** (Brian: "copies are built from pruned trees"):
  - B7 `run_mutants_repo` and B8 `verify_mutant_evidence_replay` (full worktree
    copies and whole-tree status);
  - B14 `auth_git_add_worktree`;
  - B15 `just mutants`, which should use `--in-place` or a pruned-copy prepare
    step.
- **Whole-tree git status and refreshes on the qualified path:**
  - B9 `verify_provenance`;
  - the frozen lane scripts B21–B23, which break the dormant pin if edited, so
    they need a re-pin or a thaw.
- **B10:** `locked_corpus_identities("conformance/corpora")`, called by
  `locked_corpus_write` and `corpus_identity_touched`. Brian ruled these are C4
  callers. Review them at Q, with one cached walk and no names in errors.
- **B11:** `resolved_corpus_paths_digest_from` resolves traced held-out paths
  before classifying them.
- **B24:** `resolve_corpus_paths` (frozen) resolves link targets through
  held-out components.
- **B25:** the blind reviewer's read-only sandbox does not confine reads
  (frozen).
- **B3's boundary file:** `conformance/corpora/Cargo.toml` is a tracked file
  under `conformance/corpora` that `is_locked_acceptance_path` treats as locked
  acceptance corpora. Packet v3 must account for it.
- **The audit's "not exact" notes:**
  - C1 replays every trace on every CI run, while D11.7 names one scorecard
    run;
  - C2's walk follows symlinks;
  - C4 walks the tree twice.
- **C4 guard's known gaps:**
  - copies under any directory named `target` or `.git` are not seen;
  - renamed copies are not detected;
  - a directory whose path is not UTF-8 is neither walked nor refused;
  - a symlink of any other name, including one pointing above an out-of-tree
    copy, is neither followed nor refused.
- **C2 and C7, non-UTF-8 names:** `collect_hashes` skips an entry whose name is
  not UTF-8. Such a file could be added to a locked version without a drift
  error. The fix, a content-free refusal, changes which trees the frozen
  `verify_heldout_manifest` accepts, so it waits for the pass entry. The C2 fix
  (`3b4d87f5`) changed only that function's error text, under Brian's ruling
  of 2026-10-30. The manifest format and the lines it accepts are unchanged.
- **A replay of `conformance/corpora/heldout` itself** counts as locked, so it
  does not refuse. It folds every version into one scorecard labelled
  `heldout`, though its errors stay content-free. A symlink alias under another
  name is not seen by the name-based lock either.
- **The B20 guard's other compressions:** an allowed access archive compressed
  as `.gz`, `.xz`, `.bz2` or `.lz4` fails the guard closed, because no decoder
  for those exists here. Packet v3's evidence should stay `.zst`.
- **The rest of the `dormant` canaries consumers** listed in
  `S0-dormancy.md`.

## Not scheduled

The audit's other tooling sites stay as they are until a stage needs them. Each
proposed fix is T2.

| Site | What it does | Proposed fix |
|---|---|---|
| B5 | `scan_staged` via `ToyWorkspace::open` lists, reads and may delete staged files under any root it is given | Refuse held-out entries |
| B6 | `liminald exec`/`recover` hash every file under the root, `.` by default | Require the workspace argument; skip held-out entries |
| B12 | `write_seed_corpus_repo` creates the directory before checking the target | Check the closed target set first |
| B13 | `dormant_check_receipt` reads the `--receipt` path before the locked-path check | Run the shape predicate first |
| B16 | `cargo insta review`'s undiscovered-snapshot hint walks `conformance/` | `warn_undiscovered: false` |
| B17 | Serena and rust-analyzer walk package roots | Exclude dirs; this session's rust-analyzer is disabled for liminal |
| B18 | `war admin compile`'s score reads held-out names from the git index and log | `[score] compile = false`. Alpha.7 made no corpus access on 2026-11-12 |

## How the guard reads ADR-0028

The guard (`crates/liminal-xtask/tests/heldout_readers.rs`) pins literals,
references and reader definitions:

- **Literals:** every literal or script line naming the locked directory, or a
  walk root at its parent `conformance/corpora`.
- **References:** every use of a constant that holds the locked path, and every
  use of a sanctioned reader function.
- **Definitions:** every reader function, by file and item.

Each entry carries a class:

- **Reader(n)** for C1–C8. Under Brian's C4 ruling, a reader function's class
  belongs to the function, so its callers carry it too. The guard applies the
  same principle to every reader.
- **Exclusion:** an exact-path skip, a pathspec exclude or a refusal check.
- **Fixture** and **Text**, as Brian ruled: mentions that touch nothing in the
  real corpus.

Pinned lines of the frozen C6 script are only read, never edited.

## Residuals and disclosures

- **Index refreshes:** a whole-tree `git status`, a work-tree `git diff` or a
  `git commit` (with or without paths) lstats every tracked corpus file.
  - From batch 2 on, agents committed through index plumbing to avoid that.
  - Ordinary commits and pushes still do it.
- **Trace archive history:** the removed archives remain in git history.
  History is not rewritten, because the dormant pin must stay reachable and
  force-pushes are not allowed.
- **A4:** the debt meter does not fail closed when git detection fails. An
  existing test relies on the empty `.git` case.
- **B1 on macOS:** the size guard sizes files with GNU `stat -c`, so on macOS it
  checks nothing. CI runs it only on Linux.
- **Names in local transcripts:** 116 held-out file names, quoted by audit
  verifiers, remain in local session transcripts. Scrubbing them is Brian's
  call.
- **Corpus touches during this step:**
  - several `war` runs stat'ed the corpus, and through git's racily-clean
    re-read they may have opened corpus files (no content reached any output);
  - one agent's `git diff --stat -- crates/liminal-xtask conformance`
    lstat'ed it;
  - one strace of `war` was written to scratch and deleted unread;
  - the later `war` diagnosis streamed through a classifier that printed only
    counts and path classes;
  - two held-out trace ids appeared in an agent report while the retained
    scratch was found.
