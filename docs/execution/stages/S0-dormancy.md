# S0 step 3: HAQP dormancy record

This file records how stage S0's dormancy step is built. The step follows the
synthesized design (sections 3–9) of the `haqp-dormancy-design` workflow,
under ADR-0023 §3, LIM-SAS-RQ-020 and LIM-WAR-0014. Brian's decisions of
2026-10-20 are listed in the stage index under S0 step 3. Every new control
lands with recorded fail-proof: the guarded check is stubbed, the test is seen
to fail, and the file is restored byte for byte.

## Commit 1: foundations, no verdict change

`crates/liminal-xtask/src/haq/dormant.rs` adds the following:

- the pin record type;
- a sanitized git runner;
- the cache resolver;
- the held-out-free materializer, with its copy verification and content
  manifest;
- the frozen-surface and compatibility checks;
- the gate's open path, steps 1–9;
- the byte-exact canary comparison.

`verify_inventory_repo` takes `(baseline, head)`. Only the held-out alias scan
reads `head`, and every caller still passes one root twice, so no verdict
changes.

Tests are the 20 in `haq::dormant::tests`. All are portable and run on
fixture repositories, never on the real repository or its corpus.

Fail-proof, as follows:

- **Implementer pass:** 87 stubs were applied one at a time, and 86 made their
  guarding test fail. The 87th was the copy's own `git status` check; a later
  test made it provable.
- **Review-fix pass:** 12 more guards were proven the same way. One stubbed
  run or removal per guard made its test fail, as the table shows.

| Guard | Test that fails when it is removed |
|---|---|
| user attributes file ignored (`core.attributesFile=/dev/null`) | `the_sanitized_git_ignores_the_users_attributes_and_excludes` |
| user ignore file ignored (`core.excludesFile=/dev/null`) | same |
| every frozen file hashed against HEAD | `the_frozen_surface_is_enforced_at_head` |
| frozen file mode (exec bit) | `the_frozen_surface_hashes_every_file_and_reads_only_its_paths` |
| `^{commit}` answer equals the pinned id (annotated tag) | `a_pin_naming_no_commit_is_refused` |
| git 2.32 minimum | `git_older_than_2_32_is_refused` |
| unconflicted index (stage 0) | `a_tampered_baseline_checkout_is_refused` (`index-stage`) |
| the copy's own `git status` | `the_copy_status_refuses_what_a_matching_manifest_hides` |
| separate build lock | `an_open_baseline_holds_its_cache_shared` |
| no blank authority entry | `each_pin_field_is_bound_to_its_source` (`authority-blank`) |

The adversarial review found 15 issues: 6 important and 9 minor. All were fixed:

- **Sanitization:** user and system attributes and ignore files are no longer
  read, stat checks use git's defaults, and git 2.32 is the minimum.
- **Frozen surface:** step 7 needs no object from P, so it runs on a depth-1
  clone. It hashes every frozen file against HEAD with its mode, and compares
  the packet with the compiled authority. Step 6 binds the record's frozen
  oids to P.
- **Locking:** a separate build lock means a cold build no longer queues
  behind open baselines.
- **Cache base:** created non-recursively, so a planted symlink is refused
  and never chmodded.
- **Fixtures:** created with `--object-format=sha1`.
- **Accept cases:** build output under the copy's `target/` is accepted, and
  churn outside the frozen paths, in the locked corpus included, is ignored.

## Commit 2: the pin (STAGE-001)

`verification/assurance/haqp-dormant-baseline.json` pins P,
`68b629c82ddd54988d24187c7174f7beee3610f8`, as Brian chose on 2026-10-20. The
pin record says:

- **Tree:** `3fb7eea7…`.
- **Packet v2:** blob `b1cd9354…`, BLAKE3 `534b9743…`, typed digest
  `3f946eca…`.
- **Frozen oids:** the ten paths in `FROZEN_PATHS`.
- **Toolchain:** 1.97.1.
- **Compatibility:** the eight crash points.
- **Attestation:** the M17.7 merge receipt, SHA-256 `4c5f8f7b…`.
- **Held-out-free copy:** T′ `58044522…` and C′ `c7301811…`; 942 files,
  16 executables, 362,753,874 bytes; manifest BLAKE3 `c302530e…`.

The copy's counts equal the design workflow's independent measurement.
`DORMANT_AUTHORITY` in `dormant.rs` is the compiled second key.

`haq baseline pin` wrote the record. Every value is derived from git objects,
the receipt and the compiled crash points. Before writing, it built the copy
and ran the dormant inventory and a canary replay there. The replay was
byte-identical to P's `canaries.json`, and reopening the copy afterwards
verified it unchanged. `haq baseline show` and `prepare` and the
`haq-baseline-*` recipes come with the record.

New tests, each fail-proven:

| Test | Runs | Fails when |
|---|---|---|
| `the_pin_matches_the_compiled_authority` | portable | the compiled packet BLAKE3 moves |
| `the_pin_names_the_receipted_baseline` | portable | the receipt's commit check is removed |
| `the_pin_record_rederives_from_git` | host (full history) | a record field (toolchain) is edited |
| `the_materialized_baseline_matches_its_manifest` | host | the record's manifest digest is edited |

The local tag `haqp/dormant-baseline` names P. Brian pushes it.

## Commit 3: CI plumbing

The host job proves the pin is reachable and prepares the copy once. The
`inventory` gate moves to the host job. The runner and recipes prepare the copy
before any host test.

**Open defect seen during this commit's CI.** The first `just ci` run on
`3134f11b` failed in the threaded step:
`crash_evidence_must_match_an_independent_replay` hit `Text file busy`. Its
nested `cargo run --bin crash-evidence` relinked a binary that another test in
the same process was executing. It is the harness race the macOS hang
investigation diagnosed, a nested cargo build inside the test path. The
re-run passed. Retries stay off, and the race is not accepted. Commit 4 runs
the crash replays on binaries `haq baseline prepare` builds in the copy before
any test starts. The post-dormancy harness fix takes cargo out of every test
path.

## Commit 4: retargeted tests (STAGE-002, STAGE-003)

`repo_root()` is renamed `head_root()`, so every caller in `haq::tests` had to
pick one of three roots:

| Root | What it is | Tests | Runs |
|---|---|---|---|
| `baseline_root()` | the verified copy B, opened once per process with the compiled authority | 35 that read production sources, the lockfile, crate walks, seeds or builds; they judge P | host |
| `frozen_root()` | the live checkout, once the frozen surface is shown to hold at HEAD | 97 whose inputs are frozen files, HEAD's commit id and the instrument's own source | portable, depth-1 safe |
| `head_root()` | HEAD | the 8 on `HEAD_READING_TESTS` | as before |

The 8 HEAD readers are:

- the held-out protections;
- the gate attribute;
- the instrument's structure and oracle coordinates;
- HEAD's CI toolchain policy;
- the sanitizer replay;
- the inventory gate, which reads HEAD only for the held-out alias scan.

The host filter gains the 32 baseline tests it did not already list.

`head_root_is_read_only_by_the_closed_list` parses `haq.rs` with `syn` and
follows calls through the module's helpers, so `HEAD_READING_TESTS` and
`FROZEN_READING_TESTS` name exactly the tests that read those roots. It was
fail-proven three ways, each time restoring the file byte for byte:

- pointing `packet_from_repo` at `head_root` fails it;
- a module-level `const` naming a root is refused;
- a `const` or a `macro_rules!` that reaches a root one hop away is refused.

The test edits are root swaps only. After the root helpers are mapped to one
token, 146 of the 152 hunks in `haq.rs` are identical. The other six:

- five add code: the replay lock, the replay's environment, the root
  helpers, and the closed lists with their test;
- one is the verdict's ordered edit (§6, table H): the sanitizer replay
  replays the pin's commit instead of HEAD's, so one persistent canonical
  build serves every HEAD.

No assertion, `expect` or panic text changed.

The crash replays are handled in four places:

- **Prebuilds.** `haq baseline prepare` builds `crash-evidence` and `lim-toy`
  in B with the exact argv of the code that runs them, then re-verifies the
  copy. A replay then compiles and links nothing.
- **Environment.** `verify_crash_replay` drops `RUSTUP_TOOLCHAIN` and pins
  `CARGO_TARGET_DIR` to the root's own `target/`.
- **In-process lock.** `verify_crash_replay` holds a process-wide lock from
  the spawn to the read-back.
- **Across processes.** nextest's `baseline-heavy` group runs the three heavy
  tests one at a time.

**Commit 3's defect after this commit.** Cargo still runs inside a replay. On
this machine `build.build-dir` sits on another filesystem from B, so each
cargo run re-copies both binaries (remove, then write) even when nothing
compiles. The lock and the group keep a replay from executing a binary
another replay is rewriting, and the lock also covers the replay file, which
is written in place at a fixed path. The race is closed for these tests.
Cargo leaves the test path only with the post-dormancy harness fix.

## Commit 5: the dormant gates (STAGE-002)

`haq verify-inventory` and `haq run-canaries` now judge the pinned
baseline. The recipe names and argv (`haq-inventory`, `haq-canaries`) and the
assurance runner ids (`inventory`, `canaries`) are unchanged.

| Subcommand | Recipe | Dispatches to | Writes |
|---|---|---|---|
| `haq verify-inventory` | `haq-inventory` | `dormant::verify_dormant_inventory` | `target/haqp/dormant/inventory.json` |
| `haq run-canaries` | `haq-canaries` | `dormant::run_dormant_canaries` | `target/haqp/dormant/canaries.json` |
| `haq verify` | `haq-verify` | `verify_qualified_repo`, unchanged | nothing |

Both gates open the committed pin with `baseline_open`, which takes the
gate's open path (steps 1–9) with the compiled authority. The inventory gate
then runs `verify_inventory_repo(B, live)`: every check judges the copy B,
and only the held-out alias scan reads the live checkout. The canaries gate
runs the dormant inventory, replays every canary at B, and requires the
replay to equal B's `canaries.json` byte for byte. A mismatch names the
first canary that differs. Both subcommands' doc strings cite ADR-0023 §3
and LIM-SAS-RQ-020.

The live `run_canaries_repo`, `verify_qualified_repo` and
`verify_inventory_repo` are unchanged, for the pass.

**Reports.** Both are build output under `target/`. Tracked evidence is
never written.

- `inventory.json` holds the schema `liminal-haqp-dormant-inventory-v1`,
  the authority, the pin's commit and tree, packet v2's blob, SHA-256,
  BLAKE3 and typed digest, the copy's manifest BLAKE3, and the verdict
  `passed`. It names no filesystem path, so every checkout that judges one
  pin writes the same 663 bytes.
- `canaries.json` holds the replay bytes: all 33 canaries, equal to P's
  `canaries.json` (13,777 bytes).

A report is written whole: to a staging sibling, then renamed into place.
The staging name carries the process id and a per-process sequence number.
Threaded `cargo test` runs two inventory-gate tests in one process. With the
process id alone they shared one staging file, so one writer could rename the
other's away. A failed write removes its own staging file. A refused run
removes the stale report, so the file stands only for a run that passed.

`the_inventory_gate_accepts_the_committed_tree` now calls
`dormant::verify_dormant_inventory(&head_root())`. Its `expect` text is
unchanged. It still reads HEAD, so it stays on `HEAD_READING_TESTS`. That
call target is the only edit to an existing test. It no longer calls
`baseline_root()`, so its host-filter entry moves from the baseline group to
the dormant-baseline header.

**New controls**, from verdict §7, plus
`concurrent_report_writes_never_share_a_staging_file` for the report
writer. Each was fail-proven: one guard stubbed, the test seen to fail, the
file restored byte for byte (SHA-256 compared).

| Test | Runs | Stub | Failure seen |
|---|---|---|---|
| `the_dormant_gates_compose_the_pinned_checks` | portable | `main.rs` sends `VerifyInventory` to `verify_inventory_repo` again | "must dispatch to …dormant::verify_dormant_inventory" |
| same | | the byte comparison removed from `dormant_canaries` | "must call dormant_canary_replay_matches" |
| same | | `verify_requirement_sources` given `head` | "only the held-out alias scan may read head" |
| same | | step 5 dropped from the open path | "must make exactly verdict §3.3's checks, in order" |
| same | | `dormant_canaries` also writes B's `canaries.json` with `fs::write` | "may write only through the report writer" |
| same | | `std::fs::write(live.join("conformance/haqp/evidence/canaries.json"), &replay)` in `dormant_canaries` | "uses the live checkout other than by handing it whole to a function" |
| same | | the same write to B's tracked `canaries.json` spelled `std::fs::write`, `fs::File::create` or `fs::OpenOptions` (three stubs) | "the dormant gates may write only through the report writer" |
| same | | `super::read_packet(live)` in `dormant_canaries` | "hands the live checkout to [(\"super::read_packet\", 0)]" |
| same | | an `fs::write` in `locked_corpus_identities`, inside the alias scan | "the held-out alias scan must only read the live checkout" |
| same | | `crate::repo_root()` in `dormant_canaries` | "finds a checkout through crate::repo_root" |
| same | | `dormant_report_path` joined to `conformance/haqp/evidence` | "a report path is the live checkout joined to DORMANT_REPORT_DIR" |
| same | | `crate::repo_root()` in `haq.rs`'s `run_canary_suite` | "reach run_canary_suite in haq.rs, which finds a checkout it was not handed: [\"calls crate::repo_root\"]" |
| same | | `fs::write("conformance/haqp/evidence/canaries.json", b"")` in `run_canary_suite` | "writes a fixed path" |
| same | | `std::env::current_dir()` in `is_qualification_canary`, two calls deep | "reach is_qualification_canary … calls std::env::current_dir" |
| same | | `env!("CARGO_MANIFEST_DIR")` in `read_packet` | "names CARGO_MANIFEST_DIR" |
| same | | `fs::OpenOptions::new().append(true).open(Utf8Path::new("conformance/haqp/evidence/canaries.json"))` in `run_canary_suite` | "opens a fixed path: .open(Utf8Path :: new (\"conformance/haqp/evidence/canaries.json\"))" |
| `concurrent_report_writes_never_share_a_staging_file` | portable | the staging name is the process id only | "two writes of one report in one process must stage in different files" |
| `the_running_instrument_keeps_its_oracles_independent` | portable | a dead helper named `declared` in `dormant.rs` that calls `liminal_jurisdiction::` | "independent_oracle_source_repair reaches the production path it judges" |
| `the_dormant_gates_accept_the_pinned_baseline` | host | the report writer writes nothing | "the canaries gate wrote its replay: … NotFound" |
| same | | a newline added to the published replay | "must be P's committed canaries.json byte for byte" |
| same | | the canaries gate also writes `README.md` (restored byte for byte) | "the dormant gates changed the tracked tree" |
| same | | the canaries gate rewrites `README.md` with the bytes it already holds | "the dormant gates wrote tracked files, though git status shows no change in their content … [\"README.md\"]" |
| `a_wrong_pin_refuses_the_dormant_gates` | host | step 3's commit check passes everything | zeros: "names no commit in" not seen |
| same | | step 4's tree check passes everything | HEAD's tree refused at materialization, not by "pin tree" |
| same | | step 6's SHA-256 check passes everything | "packet-sha256: … accepted what it must refuse" |
| same | | step 2's authority commit check passes everything | zeros: "but the compiled authority names" not seen |
| `a_consistent_pin_off_the_main_line_is_refused` | host | the ancestry check passes everything | "accepted what it must refuse" |
| `object_replacement_cannot_substitute_the_baseline` | host | `GIT_NO_REPLACE_OBJECTS=1` dropped from the sanitized git | "packet sha256: … hashes to bfc6d6e8…" |
| `drift_at_head_does_not_change_the_dormant_verdict` | host | `verify_requirement_sources` given `head` | "the dormant inventory passes: requirement P1-R008 …" |
| same | | oracle independence returns `Ok(())` for the mirror's tree | "the unpinned check accepted HEAD's drift" |
| `the_held_out_check_still_reads_head` | host | the alias scan removed from `verify_inventory_repo` | "accepted what it must refuse" |
| same | | the alias scan's "is missing" check passes everything | "locked corpus must resolve", not "is missing" |

One stub did not count. Returning `Ok(())` from oracle independence for
every tree failed the drift test inside canary C28, before the bite half.
The stub was scoped to the mirror's tree and proven again.


**How the controls see a write to tracked evidence.** A review found that
the first version of both halves missed a write of the replay to
`conformance/haqp/evidence/canaries.json`. The structural walk only knew
writers spelled `fs::…`. The accept test only compared `git status`, and a
replay that matched P's evidence rewrites that file with the bytes it
already holds. Both halves were rebuilt:

- **Writes, however spelled.** The structural test walks every `dormant.rs`
  function the two gates reach, except `baseline_open`, which builds only in
  the cache. A call is a write if it is a `std::fs` writer named through
  `fs::` or `std::fs::` or imported bare; `File::create`, `create_new` or
  `options`; or an `OpenOptions` or `DirBuilder`. Only
  `dormant_write_report` and `dormant_withdraw_report` may write. Both start
  from `dormant_report_path`, which is `live` joined to
  `target/haqp/dormant`.
- **The live checkout, followed.** A gate function may hand `live` whole to
  `baseline_open`, to `verify_inventory_repo` as `head`, or to a `dormant.rs`
  function whose own parameter is `live`. Nothing else may use it. A count of
  the `live` tokens, macro arguments included, refuses a join into a path, a
  binding to another name, or a method call. `head` reaches only the alias
  scan. Followed through `haq.rs`, the alias scan writes nothing.
- **No checkout found another way.** Every `haq.rs` function the gates reach
  is walked by name: 120 of them, from the canary suite to the alias
  scan. None may call `repo_root`, read or set the working directory, name
  `CARGO_MANIFEST_DIR`, or write or open a fixed path. These functions write
  their own scratch and the copy B. They have no way to name the live
  checkout.
- **Content-independent at run time.** The accept test records each tracked
  file's device, inode, mode, size, and modification and change times. That
  covers every tracked file outside the corpora, `canaries.json` included.
  After both gates, each must be unchanged.

The run-time stub rewrote `README.md`, not `canaries.json`, because
`conformance/haqp` is frozen. The snapshot treats every tracked file alike.

Some writes are still not seen:

- syn leaves macros opaque, so a call inside a macro is not followed. The
  `live` count and the ambient-name scan do read macro tokens.
- A relative path built at run time, such as a `format!`, is not a fixed
  path to the walk.
- A spawned process's working directory is not examined.

On the real checkout, the stat snapshot sees any of these change a tracked
file. Under `cargo test` the working directory is `crates/liminal-xtask`.
There, a relative write would land on an untracked path and go unseen.

How the host controls work:

- **Seam.** The mirror and wrong-pin cases go through `dormant_open_for_gate`
  with the compiled authority, the open path `baseline_open` uses. The
  committed record is never edited.
- **Cache.** Each host test first opens the real copy from the real
  checkout. A mirror then only opens it. The orphan and replacement tests
  build their own copy in scratch.
- **Mirrors.** A scratch repository borrows the real objects through
  `alternates`. D0 is a child of P whose tree is T′ plus a fabricated
  placeholder `conformance/corpora/heldout/placeholder.md`. No tree that
  holds the corpus is read, listed or checked out.
- **Wrong pins.** A pin naming no commit (zeros, P's tree id, the packet's
  blob id) is refused by the compiled authority, and by step 3 when the
  authority agrees with the record. The pin true of `4218d76b^` (packet blob
  `4fa6ed17…`) passes steps 2–6 against its own authority. Step 7, HEAD's
  frozen surface, then refuses it. Its copy fields stay the record's; no
  case reaches step 9.
- **Orphan.** An orphan commit of P's tree, with its own C′, is refused with
  "is not an ancestor of HEAD". A merge that puts it on HEAD's line and keeps
  D0's tree lets the same pin open, so ancestry was the only refusal.
- **Replacement.** The replace ref is made after D0 is checked out. The open
  path then materializes a fresh copy from the mirror.

The drift, with each coordinate checked at P first:

| Drift | At P | Adaptation |
|---|---|---|
| a line above P1-M001's anchor | `crates/liminal-format/src/lib.rs:341`, read from the packet | none |
| the oracle renamed, plus an alias | `incremental_paragraph_oracle` in `crates/liminal-query/src/lib.rs` | `use liminal_source::paragraph::parse as p;` appended |
| D19.1 reworded, plus a second site | `docs/execution/M19.md:52` | "ephemeral" becomes "durable" |
| `salsa` | absent from `Cargo.lock` | added to `crates/liminal-query/Cargo.toml` and `Cargo.lock` |
| a `dialects/x` member | P has no `dialects/` and no such member glob | `"dialects/*"` added to the workspace members |
| a line above `crash.rs:34` | `crates/liminal-daemon/src/crash.rs:34` is the `Mutex<` the concurrency evidence names | none |
| one `txn.commit` removed | `crates/liminal-daemon/src/runner.rs:74` | none |
| the `#[ignore]` lifted | `conformance/tests/classes/migration.rs:7` | none |

D is committed as a child of D0, so both reports come from one mirror: D0
without the drift, D with it. Both are byte-identical across the drift.

The bite half checks that the same drift changes each unpinned verdict:

- `verify_inventory_repo(D, D)` refuses. It stops at the requirement sources
  (D19.1), which run before the mutant coordinates.
- "does not name family anchor" is asserted on the mutant coordinates
  directly.
- Oracle independence, the requirement sources and the durable census
  (`runner.rs`) each refuse at D.
- Every one of these accepts D0, so each refusal is the drift's.

`the_held_out_check_still_reads_head` drifts the same way. An alias into the
placeholder makes the dormant inventory and canaries refuse. Removing the
placeholder makes the inventory refuse with "is missing". The copy of P
holds no corpus.

CI: the six host controls join the host filter under the dormant-baseline
header. nextest's `baseline-heavy` group gains five of them. The accept,
drift, replacement and orphan tests replay the canaries or build a copy. The
held-out test checks D0's corpus-free tree (about 360 MB) out in a mirror, as
the orphan test does. Only `a_wrong_pin_refuses_the_dormant_gates` stays
outside the group: it refuses every case before step 9. A named nextest
profile takes the default profile's overrides after its own, so under
`--profile ci` these tests keep the group's 120 s × 3, not the profile's
60 s × 3. The partition check counts 743 tests: 53 host and 690 portable.

**Left for the pass-entry ADR.** These consumers expect `just haq-canaries`
to write tracked evidence, which the dormant gate no longer does. None was
changed:

- `RESOLUTION_COMMANDS` (`haq.rs:3717`) lets a resolution receipt claim
  `just haq-canaries`, and `verify_resolution_command_ran` runs it in a
  worktree at the claimed commit.
- `scope_lane_command` (`haq.rs:7528`) maps the `canaries` corpus scope to
  `just haq-canaries`, run under strace.
- `scripts/haqp_qualify.sh:177-180` (frozen) runs the `canaries` stage and
  hashes `conformance/haqp/evidence/canaries.json` as its artifact; its
  comment says that stage "writes the final canaries.json".
- `scripts/haqp_flip_packet.py` (frozen) reads `evidence/canaries.json` at
  the flip, so it relies on that stage's write.
- `verify_canary_evidence` (`haq.rs:1282`), on the qualified path, tells the
  operator to "run `just haq-canaries`" when the committed `canaries.json`
  is missing. That command no longer writes it.
- `docs/execution/00-concurrent-session-handoff.md:61-67`, "Two evidence
  files are regenerated, not edited", gives
  `cargo run -p liminal-xtask -- haq run-canaries` as the way to regenerate
  `conformance/haqp/evidence/canaries.json`.

The pass needs a live writer for these, or the dormancy retired. The live
`run_canaries_repo` stays for that purpose.

**Measured host-test times**, on this machine. It was shared with other
projects' builds throughout. The live checkout also holds the untracked
`liminal-5.3-spark/` (5.17 million inodes), which the held-out alias scan
walks: that walk dominates every gate run on the real checkout. A CI clone
has no such directory.

| Test | Alone | In `cargo nextest run -p liminal-xtask` |
|---|---|---|
| `the_dormant_gates_accept_the_pinned_baseline` | 47.7 s | 105.5 s |
| `a_wrong_pin_refuses_the_dormant_gates` | 1.7 s | 2.3 s |
| `a_consistent_pin_off_the_main_line_is_refused` | 9.4 s | 102.2 s |
| `object_replacement_cannot_substitute_the_baseline` | 8.3 s | 95.6 s |
| `drift_at_head_does_not_change_the_dormant_verdict` | 64.6 s | 155.8 s |
| `the_held_out_check_still_reads_head` | 42.5 s | 47.6 s |
| `the_inventory_gate_accepts_the_committed_tree` (call target changed) | 103.9 s | 56.9 s |

The two portable controls took 0.26 s
(`the_dormant_gates_compose_the_pinned_checks`) and 9.0 s
(`the_running_instrument_keeps_its_oracles_independent`). The whole
`liminal-xtask` nextest run passed 365 of 365 tests in 673.7 s. The threaded
`cargo test -p liminal-xtask --all-features --lib` passed 305 of 305 in
775.9 s. The nextest column is that final run. Through the binary, `haq verify-inventory` took 118 s and
`haq run-canaries` 80 s. After both, `git status` of the tracked files was
unchanged.
