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
