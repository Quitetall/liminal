# Phases 0–12 — work breakdown structure

## Build-first overlay (ADR-0023)

This navigation note was added in stage S0. It changes no requirement. The SAS
incorporates this file's original text, from baseline `0d8c32a`, as
LIM-SAS-RQ-767 to RQ-780. That incorporated copy governs (SAS §1). Its
"Original lines" coordinates count the baseline file, which has no such
section. SAS §98 and ADR-0023 govern how the text is read.

On 2026-10-20 Brian accepted [ADR-0023](../adr/0023-build-all-phases-first-and-qualify-once.md)
and SAS revision `0.2.0-proposed.1` ([receipt](../migration/sas-0.2.0-acceptance-receipt.md)).
[ADR-0024](../adr/0024-phase-0-go-no-go-build-all-phases.md) records his M17.6 GO.
Under them the phases below are to be built in stage order (LIM-SAS-RQ-019):
S0–S19, then the use period U, then one unified qualification pass Q.
ADR-0023 (Decision 1) keeps that order in
[`docs/roadmap/PRODUCTION_ROADMAP.md`](../roadmap/PRODUCTION_ROADMAP.md), which
becomes the stage index. By its own terms, ADR-0023 takes effect only once the
superseding Warrants are also recorded (SAS §101). The Warrants table of the
[impact analysis](../migration/sas-0.2.0-impact-analysis.md) gives their
dispositions. A human completes and signs each amendment; no agent signs.

| Phase | Stage | Notes |
|---|---|---|
| 0 | S0 | Its build exit closes in S0. M17.5 and M17.9 move to pass Q (AM-17.21) |
| 1 | S1, S5, S6 | S1 starts it with the compact and explicit dialects. S5 builds M18–M24 under their frozen work orders, and S5's build exit closes Phase 1's (SAS §98). HAQP-1b, independent review and suite ratification wait for pass Q. S6 builds the OpenWarrant compiler for the first distribution (SAS §100), with no release. It specifies the restricted document support, versioned process protocol and canonical IR, and Brian accepts them before the adapter is built (LIM-SAS-RQ-013). S6 then builds the adapter and a parity harness. The pins, the qualified parity evidence and the release follow pass Q. The impact analysis places LIM-WAR-0009 in S6 and moves LIM-WAR-0010 to 0012 after pass Q |
| 2 | S8 | After 4a, so the daemon hosts a real workspace. Also builds `lim serve`, listed under Phase 4 |
| 3 | S10 | — |
| 4 | 4a: S7; 4b: S11 | 4a: `Liminal.toml` and lockfile, workspace and build graphs, resources, indexes, `lim build` and `lim query`. 4b: Cargo, LSP and Pandoc adapters; Pandoc stays at Level 1. Phase 4's build exit comes with S11's |
| 5 | S12 | — |
| 6 | S13 | — |
| 7 | S14 | — |
| 8 | S16 | — |
| 9 | S17 | — |
| 10 | 10a: S9; 10b: S15 | 10a: AI MIR backend and context planner, with no model calls. 10b: model adapters, approvals, stale-operation refusal. The S9 and S15 entry packets place the other tasks: model profiles, the Markdown, tagged, JSON and graph projections, multimodal bundles, semantic-operation output and the evaluation harness. Phase 10's build exit comes no earlier than S15's. If multimodal bundles need Phase 8 media (S16), the S15 entry packet says so |
| 11 | S18 | Stable §127 ABI v1. S1 brings §127 forward as dialect contract v0 |
| 12 | S19 | — |
| — | S1–S4 | Scope new in SAS `0.2.0-proposed.1`: S1 one dialect contract (LIM-SAS-RQ-021); S2 parse every input, with `lim survey` (RQ-022); S3 chess (RQ-023); S4 CommonMark built twice (RQ-024) |

- **Phase sections.** A stage that builds a phase takes that phase's
  obligations from its section below. S1–S4 take their scope from
  LIM-SAS-RQ-021 to RQ-024. Two sections name an input from a phase that is now
  built later: Phase 4's "Phase 3 transforms" (4a is S7, Phase 3 is S10) and
  Phase 10's "Basis recording (Phase 7)" (10a is S9, Phase 7 is S14). The S7
  and S9 entry packets record how each input is met or deferred. 4b (S11) and
  10b (S15) come after the phases that supply them.
- **Entry packets.** Each stage begins with a T1 entry packet: its stage plan,
  born-ignored gating tests, the ADRs and RFCs it needs, and its dependency
  admissions (ADR-0023, Decisions 1 and 8). Stage plans are written under
  `docs/execution/stages/`.
- **Gates.** In each section for Phases 2–12, "the preceding gate" and "the
  Phase N gate" name the gate before that section's phase. Read that gate as
  the entry of the stage that builds that section's phase, not of a stage that
  builds Phase N (SAS §98; ADR-0023, Decision 1). For a split phase, read it as
  the entry of each stage that builds a part. The preamble's "preceding gate"
  reads the same way. For example, Phase 2's gating tests "authored at the
  Phase 1 gate" are authored at the S8 entry, and Phase 11's third-party-dialect
  test "authored at the Phase 10 gate" at the S18 entry. Mechanical work orders
  and Warrants for those phases are authored at those entries (SAS §98).
  Phase 1's work orders, M18–M24, were authored at the M17 gate (M17.4) and
  stay frozen. A phase's pre-known ADRs are decided in the entry packet of the
  stage that needs them.
- **Tests.** A gating test is un-ignored in the commit that implements its
  feature, with recorded proof that it fails when the feature is broken. It is
  never flipped while it passes only against the existing substrate (F-02). No
  test is weakened, and assertion edits are never batched (ADR-0023, Decisions
  4, 7, 8 and 10; [`00-protocol.md`](00-protocol.md) §6). `just gates` still
  groups the deferred tests by phase tag.
- **Exits.** Each stage ends in a build exit: a demo transcript on real data;
  gating tests flipped, each with fail-proof; a `just ci` receipt and the
  predicted `just gates` delta; goldens and ADRs accepted; roadmap actuals
  recorded; and Brian's acknowledgement (ADR-0023, Decision 7;
  LIM-SAS-RQ-019). A false pass found in an active test is fixed before the
  exit, and no provisional golden or unratified amendment survives it
  (Decisions 6 and 8). A build exit never claims qualification, ratification or
  release. Pass Q runs once, only when the use period's exit criteria hold and
  Brian calls it (Decision 9; LIM-SAS-RQ-025).

The original text follows unchanged.

---

Tiered-fidelity rule: Phase -1 has full mechanical work orders (`M01.md`–`M12.md`).
The phases below are decomposed to task level — enough to size and sequence the
work — and each phase's **mechanical work orders are authored at the preceding
gate, using [`template.md`](template.md)**. Writing them earlier would be fiction:
the falsification law (Law 14) means earlier phases reshape later ones.

Every phase's gating tests either already exist as phase-tagged `#[ignore]`d
tests in `conformance/` (named below) or are authored born-ignored at the
preceding gate. `just gates` tracks both.

Work orders authored at each gate carry executor-tier tags (`[T1]`–`[T4]`,
defined in [`00-protocol.md`](00-protocol.md) §7) on every step, so the
responsibility split — what demands extreme rigor vs what is delegable
mechanics — is decided at authoring time, not rediscovered per session.
Authoring the work orders themselves is always T1.

Pre-known ADR points come from spec v4 Part XXIII (§119–§131), pinned here to the
phase that must decide them.

---

## Phase 0 — Constitution, profiles, corpus, conformance laws

**Inputs:** the go/no-go ADR + full ADR trail; frozen Contract types
(`liminal-jurisdiction`); the M07 identity matrix + grade ADR; M09/M10 capability
reports + level ADR; the M11 corpus, denominators, and scorecard pipeline;
`template.md`.

**Tasks:**
1. Write the kernel spec (Node/Relation) from the live types into `spec/kernel.md`.
2. Freeze the interpretive Contract interpreter + Workspace Basis spec as
   normative text.
3. Author the tiered-vocabulary doc (domain-native UI ceiling, R4 §3).
4. Extend held-out coverage per stable profile (heldout/v2 if new trace
   categories — v1 scores retained).
5. Publish the mutation-local repair law + unified RepairPlan/Promotion semantics.
6. Publish the ILRP spec + recovery fixtures from `fixtures/ilrp-crash-matrix/`.
7. Publish Overlay-aging + queue rules; identity grades + dual entity/version
   model; projection levels + lens laws.
8. Encode the §14 transform-contract model as data.
9. Publish fixture-format + torture-corpus documentation.
10. Write the threat model (supersedes SECURITY.md's placeholder).
11. Record prior-art adoption decisions (v4 §118A).
12. Re-measure annotated-source anchor recovery over the real CST (Phase 1
    input); merge-class ≥95% is the L3 bar; new time-box, new report — the M09
    L2 demotion stands until then (AM-9.2, M09.7 verdict).

**Gating tests:** all of `phase_minus_1.rs`, both
`slo::*_graduates_on_heldout_corpus`, and `heldout_manifest_locked` stay green.
At the M12 gate, `conformance/tests/phase0.rs` adds 18 born-ignored tests: the
roadmap's no-new-primitive, every-example-resolves, and sound-session conjunction,
plus strict negative-fixture, live-shape, crash-inventory, ADR, transform-schema,
threat-model, real-CST measurement, adversarial-review-packet, and Phase 0
go/no-go checks assigned exactly across M13–M17.

**Pre-known ADRs:** §119 source grammar (decide BEFORE the Phase 1 CST); §122
Salsa-vs-custom (before the Phase 1 query engine); §125 optimization boundary
reaffirmed; §121 interim: stable debug JSON only.

**Mechanical work orders:** [M13](M13.md) constitutional kernel and governed
examples; [M14](M14.md) repair/recovery/Overlay/Basis laws; [M15](M15.md)
identity/projection/transform contracts and boundary ADRs; [M16](M16.md)
conformance/corpus/security/prior art; [M17](M17.md) real-CST measurement and the
Phase 0 gate. Authored at the M12 gate from `template.md`.

## Phase 1 — External-file source→HTML vertical slice

**Inputs:** Phase 0 kernel + grammar ADR (§119); the toy-grammar semantics as the
conformance floor; the interpreters as reference oracles (§125).

**Tasks:** rope-backed Holder source; error-tolerant CST (`liminal-cst`);
annotation/source-map layer (AtJSON-inspired); Human IR (`liminal-hir`); derived
resolved graph snapshot with source basis; compact Markdown-compatible + explicit
syntaxes; `lim fmt` / `lim check` extension / `lim expand` (pre-known amendment:
`lim` subcommand additions); native HTML backend; full-vs-incremental
equivalence harness; activate `fuzz/` targets + benchmark regression gating (the
defer-list triggers fire here).

**Gating tests:** `laws::formatter_idempotence_law_holds`,
`laws::canonical_round_trip_law_holds`,
`laws::incremental_equals_full_compile_law_holds`,
`classes::malformed_source::{malformed_source_never_panics_and_round_trips,
fuzz_regressions_stay_fixed}`,
`classes::golden_render::{full_document_html_matches_golden,
incremental_patch_equals_full_render}`; plus
`classes::migration::old_snapshots_open_after_format_evolution` once the first
persisted-format ADR lands.

**Pre-known ADRs:** §121 (first persisted format — triggers migration fixtures);
§125 (compiled plans still deferred).

*Mechanical work orders for this phase are authored at the preceding gate, using
template.md.*

## Phase 2 — Persistent daemon + Neovim

**Inputs:** the Phase 1 slice; the crash-matrix boundary names (transferring to
the real-daemon SIGKILL handshake per implementation-plan §3); the LDP sketch
(v4 §58).

**Tasks:** persistent `liminald`; Liminal Document Protocol;
buffer-version/file-hash/Git-basis tracking; file watching; revisioned pure
query engine (per the §122 ADR); diagnostics channel; incremental HTML preview;
Neovim Lua client; node inspection + identity-grade reporting;
references/backlinks; the real-daemon SIGKILL crash handshake reusing the
Phase -1 boundary names.

**Gating tests:** authored at the Phase 1 gate; must include: Neovim edit with
preview/indexes synchronized to the exact buffer/file basis; save, external
modification, and Git checkout producing explicit Promotions or Holder changes;
the SIGKILL matrix over daemon boundaries.

**Pre-known ADRs:** LDP wire-format ADR expected.

*Mechanical work orders for this phase are authored at the preceding gate, using
template.md.*

## Phase 3 — Transform + macro infrastructure

**Inputs:** the Phase 2 daemon + semantic command channel; the §14
transform-contract data model (Phase 0).

**Tasks:** graph rewrite IR; declarative macros; Lua host (`liminal-lua`);
semantic command API; pseudo-stenographic packs (Rust + prose); expansion
tracing; structural edit operations; pass-fusion prototype.

**Gating tests:** authored at the Phase 2 gate; must include: the same semantic
macro invocable from Neovim, CLI, and the test harness without keymap
dependence; accepted semantic edits round-tripping through source and reparsing
to the intended result.

**Pre-known ADRs:** none pre-assigned; the macro-ABI draft feeds §127.

*Mechanical work orders for this phase are authored at the preceding gate, using
template.md.*

## Phase 4 — Workspace + build graph

**Inputs:** the M10 spike + its Level-1 loss contract (promoted to the real
Pandoc AST adapter); Phase 3 transforms.

**Tasks:** `Liminal.toml` + lockfile; multi-document workspace graph; build
dependency graph; Cargo adapter; LSP virtual-document adapter; Pandoc AST
adapter honoring the M10 declared-loss contract; content-addressed resources
(`liminal-resource`); search/relation indexes; `lim build`/`lim serve`/
`lim query` (pre-known amendment: `lim` subcommands).

**Gating tests:**
`classes::conversion_loss::{unknown_constructs_are_preserved_opaquely,
destructive_conversion_warns_first}`,
`classes::large_workspace::opening_one_doc_elaborates_only_demanded_regions`,
`classes::object_corruption::corrupt_object_bytes_fail_hash_verification`.

**Pre-known ADRs:** §128 (initial layout delegation per target).

*Mechanical work orders for this phase are authored at the preceding gate, using
template.md.*

## Phase 5 — Core domains + graph-native pilot

**Inputs:** the Reconciliation Queue (R4 §9) as the agenda's projection source;
the M09/M10 declared-vs-measured pattern.

**Tasks:** prose/outline domain; org/task + agenda domain (**agenda PROJECTS the
queue — retire `no_agenda_symbols` by ADR here, never silently**); academic
citations/equations; table/formula; notebook execution metadata; book/long-form;
one graph-native document profile; conversion-loss diagnostics.

**Gating tests:** authored at the Phase 4 gate; must include: a
no-undeclared-competing-Holders workspace test; the graph-native pilot meeting
its declared projection level (declared-vs-measured pattern).

**Pre-known ADRs:** domain schema conventions; feeds §127.

*Mechanical work orders for this phase are authored at the preceding gate, using
template.md.*

## Phase 6 — History + local-first sync

**Inputs:** the M07 matrix (merge-semantics evidence); the Phase -1 transaction
log; the §121 interim format.

**Tasks:** immutable graph revisions + as-of/history queries; semantic
transaction log; snapshots/compaction; undo/redo + revision browsing; Git
snapshot integration; replica identity; Automerge/Peritext evaluation + adapter
where appropriate; encrypted resource sync; conflict diagnostics;
backup/recovery tooling.

**Gating tests:** `laws::semantic_diff_matches_transaction_law_holds`,
`laws::replicas_converge_law_holds`,
`classes::sync_partition::{partitioned_replicas_converge_with_auditable_history,
unsupported_cross_profile_merge_fails_visibly}`,
`classes::migration::old_snapshots_open_after_format_evolution`.

**Pre-known ADRs:** §123 collaboration (Automerge/Peritext vs custom — BEFORE any
CRDT code); §121 final graph serialization; §130 history
retention/compaction/privacy.

*Mechanical work orders for this phase are authored at the preceding gate, using
template.md.*

## Phase 7 — Intelligent external Relations

**Inputs:** the M08 effect-reactor prototype; the frozen-basis replay machinery.

**Tasks:** effect reactor + resolver runtime; capability model; the relation
policies (pointer/snapshot/cache/mirror/live/materialized/replicated/derived);
freshness + availability state; Basis recording; the freeze/reproducibility
command; DB + HTTP example resolvers; stock-price + reading-progress demo
Relations.

**Gating tests:** `laws::resolver_replay_deterministic_law_holds`,
`classes::plugin_capability::relation_traversal_performs_no_effects`.

**Pre-known ADRs:** §126 relation policy language.

*Mechanical work orders for this phase are authored at the preceding gate, using
template.md.*

## Phase 8 — Multimodal + lecture stack

**Inputs:** content-addressed resources (Phase 4); the timeline requirements of
v4 §§74–77.

**Tasks:** image/region model; PDF annotation Relations; audio
recording/chunking; transcript Nodes + timeline Relations; lecture mode; raw ink
store; SVG preview; page/canvas models; voice/dictation adapter.

**Gating tests:** authored at the Phase 7 gate; must include: one lecture session
reconstructable offline; raw-media vs derived-recognition Jurisdictions distinct.

**Pre-known ADRs:** none pre-assigned (§128 revisit for page/canvas allowed).

*Mechanical work orders for this phase are authored at the preceding gate, using
template.md.*

## Phase 9 — Rich web, phone, tablet

**Inputs:** **the M09 anchor-recovery report + M10 loss report — clients expose
ONLY the proven projection level** (spec gate); the wasm32 CI defer-trigger
fires.

**Tasks:** core to Wasm where practical; worker-based compiler; rich graph
transaction adapter; incremental DOM patches; capture-first phone client;
pen-first tablet client; partial graph/resource sync.

**Gating tests:** authored at the Phase 8 gate; must include: no semantic
divergence across clients for graph-native docs; external-file docs surfacing
exactly the Phase -1-proven capability level.

**Pre-known ADRs:** §124 revisited with conformance evidence (no
universal-bidirectionality promise without it).

*Mechanical work orders for this phase are authored at the preceding gate, using
template.md.*

## Phase 10 — AI compiler + semantic operation loop

**Inputs:** Basis recording (Phase 7); the provenance model (Law 15); the M08
AI-context-build consumer.

**Tasks:** AI MIR; model profiles; context planner; Markdown/tagged/JSON/graph
projections; multimodal bundles; semantic-operation output; provenance +
approval workflow; evaluation harness; local + remote model adapters.

**Gating tests:** `classes::ai_operations::{stale_ai_operations_are_refused,
ai_content_stays_derived_until_approved}`.

**Pre-known ADRs:** §129 AI projection metrics (benchmarks BEFORE
tokenizer-optimized encodings).

*Mechanical work orders for this phase are authored at the preceding gate, using
template.md.*

## Phase 11 — Stable plugin ecosystem

**Inputs:** every internal ABI candidate from Phases 3–10; the conformance suite
as the certification instrument.

**Tasks:** versioned Wasm component API; stable Lua semantic API; trusted-native
guide; process plugin protocol; package resolution + lockfile; conformance
certification; migration framework; docs + examples.

**Gating tests:**
`classes::plugin_capability::plugin_without_capability_is_denied_and_logged`;
a third-party-dialect end-to-end test authored at the Phase 10 gate.

**Pre-known ADRs:** §127 schema/dialect ABI; §131 licensing + governance
(certification rules).

*Mechanical work orders for this phase are authored at the preceding gate, using
template.md.*

## Phase 12 — Advanced spatial/spreadsheet/presentation runtimes

**Inputs:** all declared Jurisdiction profiles; benchmark baselines (recorded
since M1, gating since Phase 1).

**Tasks:** large-scale table engine; constraint layout; slide animation
timeline; diagram routing; advanced handwriting recognition; data
visualizations; optional Cranelift acceleration.

**Gating tests:** authored at the Phase 11 gate; performance benchmarks may gate
here; must include: specialized execution preserving semantic uniformity +
explicit Jurisdiction.

**Pre-known ADRs:** §128 final layout delegation; §125 differential-equivalence
proof if compiled Jurisdiction plans are pursued (including injected-crash +
concurrent-buffer cases).

*Mechanical work orders for this phase are authored at the preceding gate, using
template.md.*
