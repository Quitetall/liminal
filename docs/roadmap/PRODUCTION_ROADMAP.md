# Liminal production roadmap

The build-first stage index under
[ADR-0023](../adr/0023-build-all-phases-first-and-qualify-once.md). It keeps the
order of the work (LIM-SAS-RQ-019), the decisions each stage needs, and what
each stage actually took.

## Status at 2026-10-20

| Item | State |
|---|---|
| SAS | `0.2.0-proposed.1`, SHA-256 `b97917f641fbcfd5b7fb39436472644b1fdb64e533de8989d24c8a12de31f8e1`, accepted by Brian on 2026-10-20 ([receipt](../migration/sas-0.2.0-acceptance-receipt.md)) and governing (SAS §1). OpenWarrant registration is pending, so the machine view still reports `proposed`. The SAS file's own header line still reads "Revision: `0.1.0-proposed.1`. State: proposed; acceptance pending". That line is part of the bytes Brian accepted by digest, so it changes only through a new accepted revision (SAS §101; ADR-0023 §10). |
| [ADR-0023](../adr/0023-build-all-phases-first-and-qualify-once.md) | Accepted 2026-10-20: build Phases 1–12, use Liminal, then qualify once. In effect since its last condition was met on 2026-10-20: the superseding Warrants were recorded (SAS §101), committed as unauthorized drafts on Brian's ruling ("Commit as drafts"). |
| [ADR-0024](../adr/0024-phase-0-go-no-go-build-all-phases.md) | Brian's M17.6 GO under ADR-0023. 17 Phase 0 gates PASS; the packet gate is `DEFERRED (ADR-0023)`. |
| [M17](../execution/M17.md) | M17.6, M17.7 and M17.8 done. The meter reads 709 active and 46 deferred, of which `Phase 0 M17` is 1. M17.5 and M17.9 moved to the unified pass (AM-17.21). |
| Stage | S0 in progress. ADR-0023 is in effect, so S1 starts once S0's dormancy step has landed. |
| Qualification, ratification, release | None. Packet v2 (`conformance/haqp/packet.json`) is `proposed`, `unratified`, `not-run`, stage `1a`. The Phase 1 suite is unratified. Until the pass there are no HAQP lanes, no standing lane, no blind reviews and no packet flips, and diagnostic dry runs happen only at Brian's request (ADR-0023 §2). Nothing is released before the pass. |

## The stage cycle

Every stage runs one cycle (ADR-0023 §§1, 7, 8). Its entry packet and its exit
packet are both T1 (§8).

1. **Entry packet (T1):** a stage plan under `docs/execution/stages/`,
   born-ignored gating tests, the ADRs and RFCs it needs, dependency admissions
   (one ADR per dependency, ADR-0019) and its Warrants (SAS §98).
2. **Build:** a test is un-ignored in the commit that implements its feature,
   with recorded fail-proof, never while it passes only on existing substrate
   (F-02). A false pass found in an active test is fixed before the stage exits.
3. **Build exit (exit packet, T1):** a demo transcript on real data; gating
   tests flipped with fail-proof; a `just ci` receipt and the predicted `just
   gates` delta; Brian's acceptance of each golden and ADR, and his
   ratification or reversion of each proposed amendment; actuals recorded here;
   Brian's acknowledgement. **A build exit never claims qualification,
   ratification or release.**

External-suite goldens (the CommonMark spec, perft tables) are accepted once per
suite version. Liminal-authored goldens may land as provisional in a golden
ledger and must be accepted by Brian before the stage exits (ADR-0023 §8).
Amendments may proceed as proposed under AM-17.16, within its first condition:
a change to a threshold, denominator, golden, qualification stage, or the freeze
and termination rules still halts for Brian's decision. No amendment survives
an exit unratified, and assertion edits are never batched.

**Always binding** (ADR-0023 §§2, 10–11; SAS §101):

- `just ci` is green on every commit, with retries off, and no test is
  weakened.
- `spec/v4` is never edited, and the SAS changes only by accepted revision.
- The held-out corpus is never read, hashed or tuned.
- ADR-0018's interpretive oracles remain, and ADR-0019 requires one ADR per new
  dependency.
- Until the pass there are no HAQP lanes, no standing lane, no blind reviews
  and no packet flips. Diagnostic dry runs happen only at Brian's request.
- Nothing is released before the pass, and independent release gates remain
  required.
- Per-commit model review is suspended by owner decision. Model review runs when
  Brian requests it and as the pass's two blind reviews. Human review is
  unchanged.
- T1 decisions are Brian's; T2 design stays centrally reviewed; T3/T4
  transcription and checks are delegated.

## Stage index

Stage numbers are not severity classes; findings are written "S1 finding".
RQ-002 (preserve source obligations, stable IDs, tiers and the crosswalk)
applies to every stage, S0 to Q, and RQ-019 to every stage S1–S19; neither is
repeated. Bare numbers such as §121 are spec v4 Part XXIII open questions
(`docs/execution/phases.md`).

| # | Stage and scope | SAS phase | Requirements | Decide at entry (T1) | Size |
|---|---|---|---|---|---|
| S0 | **Governance reset; close Phase 0's build exit.** Decision records, F-96's three S3 findings fixed, HAQP dormancy, M17 closeout except M17.5 and M17.9 (moved to Q), Warrants, this index | 0 | RQ-001, RQ-003, RQ-005 (GO, amendments), RQ-017, RQ-020 | ADR-0023, SAS `0.2.0-proposed.1`, GO: given 2026-10-20 | 1–2 wk |
| S1 | **Universal compiler skeleton.** `crates/liminal-dialect` (manifest, kind pages, `SyntaxSink`, `EventBuf`, registry); CST sinks and `SpanCover`; lowering tables; namespaced kinds; `dialect_laws!`; compact, explicit and opaque dialects; contract spikes | 1; 11 (contract v0) | RQ-021, RQ-022 (opaque fallback) | RFC-0003 contract v0; RFC-0004 layout; AM-15.2; kind spelling (`@` in HIR identifiers or a per-document schema binding); whether presentation-only loss is destructive | 2–3 wk |
| S2 | **Parse everything.** `lim survey`, which hard-excludes `conformance/corpora/heldout/`, enforced by a test; CSV/TSV, JSON/JSONL, TOML, restricted YAML front matter; streaming units, declared decodings, inputs over 4 GiB | 1 (source layer) | RQ-022 | Survey dialect list; zstd ADR | 1–2 wk |
| S3 | **Chess.** PGN, SAN/LAN, FEN, EPD, UCI; Lichess CSV/JSONL lenses; `chess@1` schema; `ChessRules` interface; milestones CH0–CH8 | none (new domain) | RQ-023 | Rules-engine ADR (planned: cozy-chess 0.3.4, MIT; GPL shakmaty and pgn-reader excluded); `chess@1` schema; SAN default; canonical PGN where the standard is silent; players as nodes; corpus sizes; static HTML or a pinned script; Lichess API use | 2–4 wk |
| S4 | **CommonMark twice, in parallel.** Shared `dialects/commonmark`; native optimized parser; pulldown-cmark port through `SpanCover`; cmark as out-of-process oracle | 1 (grammar input); 5 (`prose@1`) | RQ-024 | pulldown-cmark 0.13.4 ADR; spec-example license (CC-BY-SA 4.0); whether `*.md` maps to CommonMark or compact | 3–6 wk |
| S5 | **Phase 1 product scope.** M18–M24 D-clauses as written: rope source, CST, HIR, source maps, explicit syntax, graph, debug JSON; atomic `lim fmt/check/expand`; Salsa over dialects; `backends/html` with incremental patches; fuzz and bench gates; M24 aggregate without HAQP-1b; all 31 deferred Phase 1 tests active | 1 | RQ-006–RQ-011; RQ-012 (aggregate) | Phase 1 amendment ledger; debug JSON kind migration | 4–8 wk |
| S6 | **OpenWarrant compiler, no release.** Document dialect, process protocol, canonical IR, adapter, parity harness | 1 (first distribution) | RQ-013 | Brian accepts restricted OpenWarrant document support, the versioned process protocol and the canonical IR before the adapter is built (RQ-013, GAP-007) | 2–4 wk |
| S7 | **Phase 4a, workspace core.** `Liminal.toml` and lockfile, multi-document graph, build graph, resources, indexes, `lim build`, `lim query` | 4 | RQ-018 | Manifest ADR; interim persisted format (§121); how 4a meets or defers Phase 4's Phase 3-transform input | 3–5 wk |
| S8 | **Phase 2, daemon.** `liminald`, LDP, Basis, file watching, `lim serve`, Neovim, SIGKILL matrix | 2 | RQ-018 | LDP wire ADR; concurrency ADR | 5–8 wk |
| S9 | **Phase 10a, AI projection.** AI MIR backend and context planner; no model calls | 10 | RQ-018 | §129 benchmark tasks; how 10a meets or defers Phase 10's Basis-recording input (Phase 7) | 1–3 wk |
| S10 | **Phase 3.** Rewrite IR, macros, Lua, semantic commands | 3 | RQ-018 | Macro ABI; Lua dependency ADR | 4–6 wk |
| S11 | **Phase 4b, adapters.** Cargo, LSP, Pandoc (Pandoc stays at Level 1) | 4 | RQ-018 | §128 initial | 3–5 wk |
| S12 | **Phase 5, domains.** Prose, org/agenda, academic, tables, notebooks, long-form; graph-native pilot | 5 | RQ-018 | Schema conventions; an ADR retiring `no_agenda_symbols`, the explicit gate amendment the agenda needs before it projects the queue | 8–12 wk |
| S13 | **Phase 6.** History, undo, snapshots, sync, merge engine | 6 | RQ-018 | §123; §121 final; §130 | 8–14 wk |
| S14 | **Phase 7.** Effect reactor, resolvers, relation policies, freshness; UCI engine resolver | 7 | RQ-018 | §126 | 4–8 wk |
| S15 | **Phase 10b.** Model adapters, approvals, stale-operation refusal | 10 | RQ-018 | — | 3–6 wk |
| S16 | **Phase 8.** Images, PDF, audio, transcripts, ink, canvas, lecture | 8 | RQ-018 | §128 revisit | 8–12 wk |
| S17 | **Phase 9.** Wasm core; web, phone and tablet clients | 9 | RQ-018 | §124 revisit | 10–16 wk |
| S18 | **Phase 11.** Stable §127 ABI v1, drawn from at least 10 dialects; Wasm components, Lua API, packages | 11 | RQ-018; RQ-021 (stable form) | §127; §131 | 6–10 wk |
| S19 | **Phase 12.** Tables, layout, diagrams; optional Cranelift | 12 | RQ-018 | §128 final; §125 | 8–16 wk |
| U | **Use period.** Real use, bug fixing, generalizing the qualification tooling | 1–12 as built | RQ-025 | — | 8–12 wk |
| Q | **One major pass.** Unified HAQP over the whole system | 0–12 | RQ-026; RQ-005 (HAQP-1a); RQ-012 (HAQP-1b, review, ratification); RQ-017 | Pass-entry ADR: packet v3, families, shards | 6–12 wk |

- **Total:** the stage sizes sum to 100–174 weeks, roughly 2–3.5 years, at
  agent pace; less if S3 and S4 overlap. T1 turnaround is extra. The estimate
  is redone from actuals at every exit.
- **Build exits of split phases** (SAS §98): Phase 1's build exit comes with
  S5's, since the M18–M24 deliverables close it (S6's distribution work falls
  under SAS §100); Phase 4's comes with S11's, Phase 5's with S12's, Phase 10's
  no earlier than S15's, and Phase 11's with S18's.
- **After S4:** with measurements in hand, Brian decides whether compact becomes
  CommonMark plus extensions (an AM-15.2 follow-up).
- **After Q:** Brian ratifies each phase, foundations first. Release decisions
  follow, OpenWarrant first: LIM-WAR-0010 pins (RQ-014), then LIM-WAR-0011
  parity (RQ-015), then the LIM-WAR-0012 release (RQ-016).

## Why this order

- **Brian's direction (2026-10-20):** a skeleton, then parse everything, then
  chess text formats. That is S1–S3.
- **Dormancy first.** `just ci` checks the frozen packet against HEAD, and the
  inventory anchors mutants in 16 production files, including the CST parser,
  formatter and CLI files S1 changes. Any new dependency or anchored-file edit
  would turn CI red, so S1 waits for S0's dormancy step. It also waited for the
  superseding Warrants, without which ADR-0023 would not be in effect (SAS
  §101); they were recorded on 2026-10-20.
- **§127 early, as contract v0.** The dialect contract is the first form of
  §127's schema/dialect interface, and every format plugs into it. The stable
  ABI v1 waits for S18, after at least 10 dialects have used it.
- **Chess before CommonMark.** The contract hardens on simpler grammars first;
  S1 already spikes CommonMark, its hardest test. S3 (`domains/chess`,
  `dialects/data`) and S4 (`dialects/commonmark`) touch disjoint crates, so
  they may overlap.
- **Phase 4a before Phase 2,** so the daemon (S8) hosts a real workspace.
  Phase 4's inputs include Phase 3 transforms, and Phase 3 is built in S10. The
  S7 entry packet records how 4a meets or defers that input. 4b's adapters
  (S11) follow S10.
- **Phase 10 splits.** The read-only projection (S9) calls no model and fixes
  §129's benchmark tasks before any tokenizer-optimized encoding. Phase 10's
  inputs include Basis recording (Phase 7), and Phase 7 is built in S14. The S9
  entry packet records how 10a meets or defers that input. Model operations
  (S15) follow S14.
- **ADR research starts early** for §121, §123 and §126 (S7, S13, S14).

**Reversal triggers** (ADR-0023): a foundation S1 finding forcing rework across
built phases (response: staged qualification); no 4-week window free of S1
findings within 6 months of the build's end; a necessary release (response: a
partial pass); a pass shard overrunning its ceiling twice; real data lost in use.

## S0 progress

S0 runs in this order so that `just ci` stays green. State as of this file's
latest change:

| Step | Work | State |
|---|---|---|
| 1 | ADR-0023 and SAS `0.2.0-proposed.1` with impact analysis; Brian accepts both, the SAS by digest | Done: proposed at `2df914bf`, accepted 2026-10-20 |
| 2 | Fix F-96's three S3 findings (A04, A09, A10), each with a regression test | Done at `4218d76b`. The dormant pin is `68b629c8`, whose instrument inputs are byte-identical to `4218d76b`'s and which the M17.7 merge receipt shows green |
| 3 | Dormancy: `inventory`, `canaries` and the two live-tree census tests verify the pinned baseline (commit, tree, packet digest), with wrong-pin, tampered-baseline and HEAD-drift controls; held-out checks keep reading HEAD; new workspace-wide censuses classify; the production APIs that `haq.rs` calls are frozen in behaviour, and new behaviour goes alongside them (AM-17.3) | Open; S1 waits for it. Commits 1–5 of the dormancy verdict's nine-step sequence have landed (`cb318c70`, `f8297609`, `3134f11b`, `00a5aba2`, `abdf9fd9`), each with a green `just ci` receipt; the record is `docs/execution/stages/S0-dormancy.md`. Brian's decisions, 2026-10-20: pin `68b629c8` ("68b629c8 (Recommended)"); the tests that read the pinned baseline run in the Linux host job ("Linux host job (Recommended)"); `CrashPoint::all()` stays the frozen eight and later crash points go in a separate registry ("Separate registry (Recommended)"); `scripts/haqp_*` freeze with packet v2, the new censuses report and never refuse, and the pin is tagged `haqp/dormant-baseline` ("Freeze scripts/haqp_* (Recommended), Census reports only (Recommended), Tag haqp/dormant-baseline") |
| 4 | ADR housekeeping: ADR-0021's status line only; index rows from ADR-0021 on | Done: rows for ADR-0021 to ADR-0023 at `2df914bf`; ADR-0021's status line, the 0021 and 0023 status updates and the 0024 row at `68b629c8` |
| 5 | M17 closeout, except M17.5 and M17.9, which move to Q: AM-17.21; ADR-0024; `phase0_go_no_go_adr_recorded` implemented and flipped; M17.8 meter; M17.7 `just ci` receipt; an ADR closing the Phase 0 ledger (planned as ADR-0025) | Done: four items at `68b629c8`, the M17.7 receipt at `a2b75386`, and [ADR-0025](../adr/0025-close-the-phase-0-amendment-ledger.md), accepted 2026-10-20 with Brian's ruling on every Table B row ("Accept all ten as recommended"), which closes the ledger |
| 6 | Superseding Warrants via `war`; warrant index and crosswalk updated | Done 2026-10-20: LIM-WAR-0001–0012 revised and LIM-WAR-0013–0016 created, all committed as unauthorized drafts on Brian's ruling ("Commit as drafts"); `docs/migration/warrant-index.json` lists all sixteen. The crosswalk stays the 0.1.0 record (see Warrants) |
| 7 | This index; an overlay in `docs/execution/phases.md`; status banners on M18–M24 outside their wording-bound clauses; a dormant banner on `docs/execution/phase1-suite-review.md`; a new `docs/execution/phase1-amendments.md` | Partly done: this index, the overlay and `phase1-amendments.md` have landed, with `docs/execution/build-amendments.md` accepted for stage-plan amendments. The M18–M24 and `phase1-suite-review.md` banners come after step 3 |
| 8 | README banner: "PRE-ALPHA — BUILD-FIRST (ADR-0023); nothing qualified, ratified or released" | Done |
| 9 | Held-out walk fixes (AM-S0.3): every code path the 2026-10-24 audit found walking `conformance/corpora/heldout/` without sanction is fixed, one commit each with a red test first (A1–A4, B1–B4, the D3 haq walker prune); the readers ADR names the closed list of sanctioned readers and a guard pins it; the review trace archives leave HEAD with a guard; an alias-scan guard refuses a non-canonical held-out directory; the pass-entry list grows | Done in code by 2026-11-12: every audited site fixed, ADR-0028 accepted and its guard green, the review trace archives gone from HEAD, and the alias scan refusing non-canonical copies. AM-S0.1, AM-S0.2 and AM-S0.4 are ruled. Record: [S0-heldout.md](../execution/stages/S0-heldout.md). Not yet run: `just ci` on the series. |

The local HAQP lane waiter (the `liminal-haqp-wait` user unit) was retired on
2026-10-20. It was machine-local, so no commit records it.

**S0 exit:** `just ci` is green on the dormant tooling; the GO gate passes;
`just gates` shows Phase 0 closed except for the named deferral
`Phase 0 M17: 1 deferred`; step 9's held-out walk fixes have landed (AM-S0.3); Brian has accepted the ADR closing the Phase 0
amendment ledger (done: ADR-0025) and settled its follow-ups; the superseding
Warrants are recorded (done 2026-10-20); and Brian acknowledges the exit.

## Actuals

| Stage | Entered | Exited | Estimate | Actual | Exit record |
|---|---|---|---|---|---|
| S0 | 2026-10-20 | — | 1–2 wk | — | — |

## Warrants

The twelve existing Warrants map onto stages as below. Their revisions follow
`docs/migration/sas-0.2.0-impact-analysis.md`. All sixteen Warrants are
unauthorized drafts. OpenWarrant §31 amendment records cover revisions after
authorization, so each draft was revised in place, and Brian ruled on
2026-10-20 that committing the drafts records them ("Commit as drafts"). No
agent signs or authorizes a Warrant.

| Warrant | Work | Stage | Revision |
|---|---|---|---|
| LIM-WAR-0001 | M17 closeout | S0; HAQP-1a in Q | M17 closes with the GO under ADR-0023; HAQP-1a moves to the pass |
| LIM-WAR-0002–0007 | M18 source/CST, M19 maps/HIR/graph, M20 formatter/CLI, M21 incremental, M22 HTML, M23 fuzz/benchmarks | S5 (S1 and S2 lay groundwork) | Authorized by the GO under ADR-0023 and delivered as S5 build exits; scope unchanged |
| LIM-WAR-0008 | M24 aggregate, HAQP-1b | S5; HAQP-1b in Q | The aggregate is a build exit; HAQP-1b runs in the pass |
| LIM-WAR-0009 | OpenWarrant integration/protocol | S6 | Placed in S6; RQ-013's acceptance order unchanged |
| LIM-WAR-0010–0012 | Profile/pins, whole-corpus parity, distribution | After Q; parity harness built in S6 | Dependency moves to the unified pass |

New Warrants: LIM-WAR-0013 (RQ-019, the build), LIM-WAR-0014 (RQ-020,
dormancy), LIM-WAR-0015 (RQ-025, the use period) and LIM-WAR-0016 (RQ-026, the
unified pass) in S0; RQ-021–RQ-024 at the S1–S4 entries. "Proposed Warrants
describe work; they do not authorize phase execution" (SAS §3). Under SAS §3,
the M17.6 GO under ADR-0023 authorizes building Phases 1–12. See
`docs/migration/warrant-index.json`. `docs/migration/source-crosswalk.json` is
the 0.1.0 migration's generated crosswalk for RQ-001–RQ-018, and
`scripts/sas_migration.py` cannot regenerate it for a revised SAS. RQ-019–RQ-026
trace through `docs/sas/revisions/0.2.0-proposed.1.toml` and each Warrant's
`[[implements]]`.

## Use period (U)

Liminal is used on real material before any qualification (RQ-025): daily notes
in Neovim; this repository's docs as a read-only site and traceability graph
(no `spec/v4` writes, no held-out reads); PGN collections, Lichess puzzles and
evals, and the UCI engine resolver; and the OpenWarrant corpus, run against the
existing compiler as a diagnostic. That run is not RQ-015 parity evidence, which
waits for the qualified base.

Bug ledger entries record input hash, Basis, dialect, class, regression test
and fix commit. A bug is S2 or S3 only if it permits no false pass (AM-17.20).

| Class | Meaning | Handling |
|---|---|---|
| S1 | Liminal says something untrue or harms data: loss, silent repair, undeclared loss, nondeterminism, an illegal move accepted, held-out access | Stop and fix, with a test written red first |
| S2 | A visible failure with no false success | Weekly batches |
| S3 | Cosmetic or bookkeeping | Fortnightly batches |

**Exit criteria.** All must hold; then Brian decides whether to start the pass.

1. At least 8 weeks of use across all the material, at least 4 of them after the
   last stage exit.
2. Zero open S1 findings, and no new S1 finding for 4 weeks.
3. No deferred tests except those an ADR names.
4. All laws green; differential oracles agree 100% on the development corpora.
5. Two weeks of clean fuzz smoke runs.
6. No provisional goldens and no unratified amendments.
7. Censuses fully classified; a traceability dry run, run at Brian's request
   (ADR-0023 §2), at 100% in both directions.
8. Packet v3 predeclared, with dry-run shards, run at Brian's request, within
   the time ceiling.
9. Feature freeze.

**Tooling work during U:** closed constants become digest-bound registries;
censuses cover the whole workspace; schedule exploration runs;
`scripts/haqp_qualify.sh` and the review tooling shard and aggregate; evidence
moves to a content-addressed store.

## The unified pass (Q)

One pass qualifies the whole system (ADR-0023 §9, RQ-026). It starts only when
the use period's exit criteria hold and Brian calls it.

- **Entry:** a pass-entry ADR fixes packet v3, its families, and shards that
  each fit the 8-hour ceiling, on a clean base with frozen tooling.
- **Rules:** HAQP-1a and HAQP-1b together; ADR-0020's thresholds as minimums for
  every family (SAS §3); ADR-0021's stage definitions; AM-17.20's severity bar;
  exact-coordinate rulings under AM-17.19.
- **Planned shape** (a planning sketch; SAS §3 governs): one base, one verdict,
  about 16 families (one or more per phase, one per dialect group). Each family:
  traceability, at least 8 mutants (aim for 13) all killed, canaries, at least
  100k generated cases, a 30-minute fuzz campaign, differential oracles, crash
  injection with recovery run twice, schedule exploration, two blind reviews
  from different model families. The pass-entry ADR reconciles each family's
  figures with every SAS §3 threshold, including how the 64-mutant floor
  applies per family, the 25% operator cap, the 1% discard cap, 16 predeclared
  seeds, 12 attempts per blind pass, two execution lanes and a fixed clean
  commit and tree.
- **Loop:** an S1 finding blocks until fixed or cleared by a signed
  exact-coordinate ruling (AM-17.19). Every shard reruns after the last fix, of
  any class, that lands before the verdict (SAS §3: a full rerun after the last
  verified defect). S2 and S3 findings are verified defects too (AM-17.20).
  Fixing them after the verdict, S2 before ratification and S3 in a batch
  afterwards, may change the qualified source, so RQ-017 applies: a change that
  invalidates eligibility requires requalifying the final baseline. The
  pass-entry ADR, which Brian accepts, settles this timing.
- **Close:** the packet gate flips (M17.5), and the suite is delivered for
  Brian's adversarial review (M17.9). Ratification and release decisions
  follow, as listed under the stage index.

## Blockers

| Blocker | Blocks | Owner | Evidence that removes it |
|---|---|---|---|
| Dormancy retarget (S0 step 3) | S1 entry | S0 performer; Brian at S0 exit | Inventory, canaries and both census tests verify the pinned baseline; wrong-pin and tampered-baseline controls refuse; HEAD drift leaves the verdict unchanged; the held-out aliasing and manifest checks still read HEAD (RQ-020); new workspace-wide durable-transition, concurrency and runtime-dependency censuses classify what the build adds; the production APIs that `haq.rs` calls stay frozen in behaviour; `just ci` green |
| ADR-0025's last follow-up | S0 exit | S0 performer | Status banners on M18–M24 outside their bound clauses, after step 3 |
| Held-out walk fixes (S0 step 9, AM-S0.3) | S0 exit | S0 performer; Brian on each assertion edit | Every unsanctioned site of the 2026-10-24 audit fixed with a recorded red run; the readers ADR accepted and its guard green; no review trace archive at HEAD; `just ci` green |
| OpenWarrant registration of the accepted SAS revisions | Tool ingestion; authoritative phase status | Brian, T1 | A human-authored authority register and signed acceptance responses, ingested as each receipt describes; generated views verified |
| Program-specific OpenWarrant phases | Authoritative status of all fourteen LIM phases (RQ-004) | OpenWarrant compatibility Warrant performer and independent reviewer | Signed references for all fourteen phases; OW compatibility; duplicate, malformed, undeclared and wrong-program refusals; missing, ambiguous or drifted authority returns unavailable. Adoption status: `docs/migration/VERIFICATION.md`. Known tool defect: `war` 1.0.0-alpha.4's generated `CORPUS_STATUS` omits the draft-inspection caveat and the `LIM-PHASE--1` objective, and lists completed LIM-WAR-0001 stages as next actionable |
| Integration interfaces absent | S6 adapter (RQ-013, GAP-007) | Integration T1 design owner; Brian accepts | Reviewed protocol, canonical IR and document semantics before implementation; profile before pins; observable list before parity |
| Pass entry | Q | Brian, T1 | Use-period exit criteria met; pass-entry ADR accepted; campaign and dormant-baseline evidence preserved (RQ-017) |
| Qualified base | Pins, parity, release (LIM-WAR-0010–0012) | Parity performer and independent verifier; Brian for release | Q passed; both adapters over the entire pinned corpus at zero byte and zero semantic differences; independent verification; an explicit release decision |

## Historical record

Facts kept from the roadmap this index replaces. They remain true.

- **Previous order:** a qualified OpenWarrant compiler first (LIM-WAR-0001–0012
  in order), then Phases 2–12. ADR-0023 replaced it; the old text is in git
  history, last revised at `dd3a110b`.
- **SAS adoption:** the procedure is review, validation, `war sas propose`, the
  digest-bound `war sas accept` request, then Brian's acceptance. He accepted
  `0.1.0-proposed.1` (`docs/migration/sas-acceptance-receipt.md`) and
  `0.2.0-proposed.1`; registry import is pending for both. Agents never submit
  the acceptance response or write authority-register entries.
- **OpenWarrant registration is pending:** with no `docs/authority/roles.toml`,
  the requests have no eligible acceptors, and the revision records keep
  `state = "proposed"`. No signature, acting role or response is manufactured.
- **OpenWarrant source base:** `8bc3978a26de0c13605c6d206fe820a8440be737`, with
  the local integration packet work. Its `OW-WAR-0040` amendment requires byte
  and semantic observables at zero differences. The citation infers no
  cross-repository authorization or federated resolution.
- **Baselines:** migration from `0d8c32a4ae1afda9808e55c3c291445aad4e3d60`
  (fetched `origin/main`); assurance maintenance from
  `54b6450c15f161978ad63cc0f999d5090bc577f4` (ADR-0022, AM-17.18).
- **History stays history:** Phase -1 keeps its M01–M12 evidence and decision
  (ADR-0013); old checkboxes and predicted totals are historical (SAS GAP-003,
  GAP-006). All fourteen phases, `roadmap://LIM-PHASE--1` to
  `roadmap://LIM-PHASE-12`, remain declared by the SAS (RQ-004, RQ-018).

## Changelog

Append-only. Add each entry at the bottom; never edit an earlier one.

### 2026-10-20

- Brian accepted ADR-0023 and SAS `0.2.0-proposed.1`, the SAS by its digest
  (`docs/migration/sas-0.2.0-acceptance-receipt.md`).
- Brian gave the M17.6 GO under ADR-0023 (ADR-0024): 17 Phase 0 gates PASS and
  the packet gate `DEFERRED (ADR-0023)`. AM-17.21 records the M17 dispositions.
- S0 entered. This file became the build-first stage index; the Phase 1-first
  order it replaces stays in git history.
- ADR-0025 proposed: it closes the Phase 0 amendment ledger once Brian rules on
  each row of its Table B. `docs/execution/build-amendments.md` proposed for
  stage-plan amendments; `docs/execution/phase1-amendments.md` opened.
- Brian ruled that committing the superseding Warrants as unauthorized drafts
  records them ("Commit as drafts"). LIM-WAR-0001–0012 were revised and
  LIM-WAR-0013–0016 created and committed; ADR-0023 is in effect.
- Brian decided S0 step 3's open points: pin `68b629c8`, baseline tests in the
  Linux host job, a separate registry for later crash points, `scripts/haqp_*`
  frozen, report-only censuses, and the `haqp/dormant-baseline` tag.
- Brian accepted ADR-0025 with one ruling on all ten Table B rows ("Accept all
  ten as recommended"). The Phase 0 amendment ledger is closed. AM-23.2's text
  is in M23.md; AM-20.2, which restates M20's exit criterion, is proposed.
- Brian ratified AM-20.2 ("Ratify (Recommended)"), accepted
  `docs/execution/build-amendments.md` ("Accept (Recommended)"), and routed
  later amendments to M17.5 and M17.9 to M17.md, ruled at stage Q ("M17.md,
  ruled at Q (Recommended)"). He chose admission ADRs for `same-file` and
  `vstd` ("Write admission ADRs (Recommended)"); ADR-0026 and ADR-0027 are
  proposed.
- Brian accepted ADR-0026 (`same-file`) and ADR-0027 (`vstd`) ("accepted").
  Brian pushed `main` through `e39b6b12`.

### 2026-10-23

- Brian pushed `main` through `84f7a40e` and the tag `haqp/dormant-baseline`.
- Brian decided the S1 entry packet in four grouped answers ("Accept all
  (Recommended)", "Accept all (Recommended)", "Approve all (Recommended)",
  "Fix in S0 after an audit (Recommended)"). He ruled against the decision memo
  with SHA-256 `5233675cbc3f21ed51a8e8bea93226860caff4a87b45b9fc66c9453f0c69f5b3`.
  Every row takes its recommended option except row 42. The packet lands at
  S1's entry, and each amendment lands in its own commit. Row 42 found that two
  active tests walk the held-out corpus, and Brian moved its fix into S0, after
  an audit.

### 2026-10-24

- A read-only audit found every code path that can list, read, copy or check
  out `conformance/corpora/heldout/`: 57 distinct sites. Four are unsanctioned
  access in active tests (A1–A4), and 25 are in tooling, scripts, recipes and
  CI (B1–B25). Eight are sanctioned readers (C1–C8). Five already have planned
  fixes, and 15 need none. The report is kept in
  `/mnt/4tb/artifacts/liminal/keep/heldout-walk-audit-2026-10-24/`. It quotes
  no held-out file name.
- Brian ruled on the audit's four questions:
  - A1–A4, B1–B4 and the haq walker prune (D3) all land in S0, one commit each,
    each with a red test first ("All of it in S0 (Recommended)").
  - A new ADR names the closed list of held-out readers, and a guard pins it
    ("New ADR + guard (Recommended)").
  - `liminal-5.3-spark/` moves out of the checkout, on the same disk ("Move it
    out, same disk (Recommended)"). It was renamed to
    `~/Projects/liminal/archive/liminal-5.3-spark` that day. The move was one
    rename on one filesystem, so nothing inside it was opened or copied.
  - The review trace archives are removed at HEAD with a guard, the pass-entry
    list grows, and copies are built from pruned trees ("Accept all
    (Recommended)").
- Disclosed to Brian with those questions:
  - During the audit, a verifier printed held-out file paths, with no
    contents, from the committed review trace archives.
  - A finder piped `git ls-files -- conformance/corpora` into counts.
  - On 2026-07-17 and 2026-07-19, two subagents listed `conformance/corpora`
    recursively, and one ran `wc -l` on `heldout/POLICY.md`.
- Dormancy commit 5 (`abdf9fd9`) landed. Its first `just ci` run failed only
  on timeouts under other projects' load, and the rerun on a quiet machine
  passed.

### 2026-10-29

- Recorded today: Brian approved AM-S0.1 ("Approve (Recommended)") and AM-S0.2
  ("Approve (Recommended)"), the two token-sweep edits. He accepted the
  held-out readers ADR as drafted ("Accept as drafted (Recommended)"). It takes
  ADR-0028, so the S1 packet's salsa and pulldown-cmark admissions take the
  next free numbers at S1's entry, as its memo provides.

### 2026-10-30

- Step 9's tooling fixes landed: B1–B4, D3, B20 (five review trace archives
  removed at HEAD), the C4 non-canonical guard and the ADR-0028 reader guard.
  So did C1's and C2's content-free errors, each followed by fixes from
  adversarial review.
- Brian ruled, each time choosing the recommended option:
  - C1's and C2's messages are fixed in the library (T2);
  - B3's boundary file is kept and noted for pass entry;
  - the guard pins Fixture and Text mentions too;
  - C4's sanction covers its callers;
  - war is held until its corpus walk is fixed (OpenWarrant #365);
  - a replay splice off a character boundary becomes an error for every
    corpus;
  - Claude Code's rust-analyzer is disabled for liminal.
- Four scratch directories left by C1 replays that panicked on 2026-10-22 and
  2026-10-24 held held-out trace setup files. They were deleted unread, and the
  C1 follow-up stops a locked replay's scratch from being retained.

### 2026-11-12

- Brian ruled "A" on AM-S0.4: the test that pinned redacted errors for a replay
  on an ancestor of the locked corpus now expects that replay to refuse. The
  C1 second follow-up and a content-free C4 alias refusal landed.
- OpenWarrant 1.0.0-alpha.6 carries the war fix, and alpha.7 made no corpus
  access, so war is in use again. The step 9 record is
  [S0-heldout.md](../execution/stages/S0-heldout.md). This is a checkpoint:
  `just ci` has not run on the series, at Brian's direction.
