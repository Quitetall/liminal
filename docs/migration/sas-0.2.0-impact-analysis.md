# Impact analysis: SAS 0.2.0-proposed.1

- **Revision:** `0.2.0-proposed.1`, SHA-256
  `b97917f641fbcfd5b7fb39436472644b1fdb64e533de8989d24c8a12de31f8e1`, predecessor
  `0.1.0-proposed.1` (accepted by Brian, see
  [sas-acceptance-receipt.md](sas-acceptance-receipt.md)).
- **Decision record:** [ADR-0023](../adr/0023-build-all-phases-first-and-qualify-once.md),
  build all phases first and qualify once. It is proposed.
- **Request:** [sas-0.2.0-acceptance-request.toml](sas-0.2.0-acceptance-request.toml),
  emitted by `war sas accept 0.2.0-proposed.1`.
- **State:** proposed. Until Brian accepts this exact digest, `0.1.0-proposed.1`
  governs, as SAS §1 requires.

SAS §101 requires this analysis for a semantic change. It lists everything the
revision touches and what each item needs before the revision can take effect.

## What changes in the document

Only the SAS's own clauses change. No incorporated source block is edited, and
`war sas diff` reports 8 requirements added, 0 removed and 0 retitled.

| Section | Change |
|---|---|
| §2 GAP-002 | Adds one sentence: its ordering is superseded by GAP-009, and its three separate human decisions stand |
| §2 GAP-009 (new) | The build-first order (detailed below this table) |
| §3 | The M17.6 GO authorizes building Phases 1–12 and qualifies, ratifies and releases nothing. ADR-0020's thresholds are sequenced by ADR-0023 into one unified pass, as minimums for every family. Mutation clauses run in that pass. The 8-hour ceiling applies to each shard when a pass-entry ADR divides the pass into shards |
| §98 | Later phases get Warrants at their stage entries. Each exit is first reached as a non-qualifying build exit. Phase 0 and Phase 1 gain one bullet each saying which obligations move to the pass; the original exit bullets are kept verbatim |
| §100 | The first release follows the unified pass instead of Phase 1 qualification |
| §101 | Per-commit model review is suspended by owner decision. Model review runs on Brian's request and as the pass's two blind reviews. Human review and independent release gates stay required |
| §106 | Adds LIM-SAS-RQ-019 through LIM-SAS-RQ-026 (listed below) |

GAP-009's operative interpretation:

- Brian's M17.6 GO is given under ADR-0023, before HAQP-1a.
- HAQP-1a and HAQP-1b run together once, after the build and the use period.
- RQ-005 and RQ-012 keep their text and are delivered by that pass.
- The HAQP instrument stays dormant at a pinned baseline.
- AM-17.2's quarantine lifts one test at a time, each with recorded fail-proof.

The new requirements:

| ID | Requirement |
|---|---|
| RQ-019 | Build Phases 1–12 in stage order, each stage ending in a build exit |
| RQ-020 | Keep the HAQP instrument dormant at a pinned baseline |
| RQ-021 | One dialect contract for every format |
| RQ-022 | Parse every input, with `lim survey` |
| RQ-023 | Chess domain |
| RQ-024 | CommonMark built twice, native and ported |
| RQ-025 | Use period |
| RQ-026 | One qualification pass for the whole system |

## Requirements whose evaluation point moves

| Requirement | Before | After |
|---|---|---|
| RQ-005 | M17 closes with HAQP-1a, then the M17.6 GO | The text is unchanged. The GO comes first, under ADR-0023. HAQP-1a, the independent reviews and qualified provenance are delivered by the unified pass |
| RQ-006 – RQ-011 | M18–M23 delivered after the GO under frozen work orders | Unchanged in scope. Delivered as stage S5 build exits under the same frozen work orders |
| RQ-012 | M24 aggregate, HAQP-1b, review, ratification | The M24 aggregate is a build exit. HAQP-1b, review and ratification are delivered by the unified pass |
| RQ-013 – RQ-015 | OpenWarrant interfaces accepted before the adapter; pins after interfaces | Unchanged. The adapter work is stage S6. Pins and parity evidence wait for the qualified base |
| RQ-016 | Release after Phase 1 qualification | Release after the unified pass |
| RQ-017 | Preserve the active campaign; requalify whenever eligibility is invalidated | Applies to the dormant baseline and to the unified pass |

No requirement's text is removed or reworded.

## Decision records

- **ADR-0020:** text unchanged. ADR-0023 widens its scope from Phase 1 to the
  whole system. `crates/liminal-xtask/src/formal.rs` hash-pins its lines, and they
  stay byte-identical.
- **ADR-0021:** only its status line changes, to record that ADR-0023 supersedes
  its sequencing. Its definitions of 1a and 1b stand, and `formal.rs` pins those
  lines.
- **ADR-0015:** amended later by AM-15.2 (the dialect contract), never
  superseded. `conformance/tests/phase0.rs` requires it to stay accepted with its
  exact decision text.
- **New:**
  - ADR-0023, this decision.
  - The M17.6 GO under ADR-0023.
  - An ADR closing the Phase 0 amendment ledger.
- **M17 amendments ADR-0023 replaces:**
  - AM-17.2 (the quarantine);
  - AM-17.4's M17.5 criterion;
  - AM-17.11's freeze, which becomes dormancy;
  - AM-17.20 clauses 1–3.

  These are recorded as AM-17.21 in `docs/execution/M17.md`.

## Warrants

| Warrant | Disposition |
|---|---|
| LIM-WAR-0001 (close M17 with HAQP-1a) | Amend: M17 closes with the GO under ADR-0023, and HAQP-1a moves to the unified pass |
| LIM-WAR-0002 – 0007 (M18–M23) | Amend their basis: they are authorized by the GO under ADR-0023 and delivered as stage S5 build exits. Scope unchanged |
| LIM-WAR-0008 (M24 and HAQP-1b) | Amend: the M24 aggregate is a build exit, and HAQP-1b runs in the unified pass |
| LIM-WAR-0009 (OpenWarrant boundary) | Amend its placement to stage S6. RQ-013's acceptance order is unchanged |
| LIM-WAR-0010 – 0012 (pins, parity, release) | Amend their dependency to the unified pass |
| RQ-019, RQ-020, RQ-025, RQ-026 | New program Warrants, recorded in stage S0 |
| RQ-021 – RQ-024 | New Warrants at the S1–S4 stage entries |

The twelve Warrants are unauthorized drafts. OpenWarrant §31 amendment records
cover revisions after authorization, so each draft is revised in place. On
2026-10-20 Brian ruled that committing the revised drafts and the program
Warrants records them ("Commit as drafts"). No agent signs or authorizes a
Warrant. (This paragraph first said amendment records would be started with
`war sign amend` and signed by a human.)

## Tests, gates and evidence

- **`just ci`:**
  - The `inventory` and `canaries` gates verify the dormant baseline, with
    negative controls (RQ-020).
  - The census tests that read the live tree move to the baseline.
  - New workspace-wide censuses classify what the build adds.
  - Nothing is muted or deleted.
- **`conformance/tests/phase0.rs`:**
  - `phase0_go_no_go_adr_recorded` is implemented against the GO ADR's final-gate
    table, then flipped.
  - `phase1_suite_packet_is_complete_and_unratified` keeps its exact `#[ignore]`
    attribute (AM-17.6) until the pass.
- **Evidence:**
  - Packet v2 stays byte-frozen at the dormant baseline, still `proposed`,
    `unratified`, `not-run`, stage `1a`.
  - All existing lane, review and campaign evidence is kept as historical
    evidence.
- **Spec debt meter:** the M17 deferrals become one named deferral,
  `Phase 0 M17: 1 deferred`.

## Risks this revision introduces

- **No qualified suite during the build.** This is ADR-0023's disclosed
  limitation. Mitigation:
  - differential oracles and the per-dialect laws harness from stage S1;
  - fail-proof for every flipped test;
  - the reversal triggers in ADR-0023.
- **Foundation defects found late.** Mitigation: an S1 found in an active test is
  fixed before its stage exits, and a foundation S1 that forces rework across
  phases reverses this decision toward staged qualification.
- **T1 load.** Stage entry and exit packets batch Brian's decisions. External
  suite goldens are accepted once per suite version.
