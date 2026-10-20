---
schema: oh.war/atom/v1
warrant_uuid: 01a15896-b2ec-74dd-a9c2-13a5d07299be
role: work_order
jurisdiction: authored
order: 40
classification: internal
---

# Work Order

## Scope

This Warrant governs the program's order, not its features. It touches:

- the stage index in `docs/roadmap/PRODUCTION_ROADMAP.md`;
- the entry packet and the build-exit record of each stage, S1 to S19;
- the order in which stage Warrants are dispatched.

It leaves alone:

- every stage's implementation, which that stage's Warrants govern;
- the HAQP instrument (LIM-SAS-RQ-020; LIM-WAR-0014), the use period (LIM-SAS-RQ-025; LIM-WAR-0015) and the unified pass (LIM-SAS-RQ-026; LIM-WAR-0016);
- releases (SAS §100; LIM-WAR-0012).

## Deliverables

1. **The stage index (stage S0).** `docs/roadmap/PRODUCTION_ROADMAP.md` became the stage index at `dcfe08e8`, in stage S0 and outside this unauthorized Warrant, in the way LIM-WAR-0001 records the S0 work done under AM-17.21. It lists S0–S19, then the use period U, then the pass Q (ADR-0023 §1), with each stage's scope, SAS phase, requirements, entry decisions and size, the Warrants' placement, the actuals and an append-only changelog. The roadmap it replaced stays in git history. This Warrant keeps the index current: each stage's actuals at its exit, its stage Warrants as they are created, and every change to the order in the changelog.
2. **An entry packet for each stage, S1 to S19,** committed before the stage's first build commit (ADR-0023 §1 and §8). It holds:
   - a stage plan;
   - born-ignored gating tests;
   - the ADRs and RFCs the stage needs;
   - its dependency admissions, one ADR per new dependency (ADR-0019);
   - its stage Warrants (SAS §98). At S1–S4 these are the new Warrants for LIM-SAS-RQ-021 to RQ-024. At S5 and S6 they are LIM-WAR-0002 to LIM-WAR-0009, amended for the build-first order. Each later stage authors its phase's mechanical Warrants here.
3. **Tests switched on as features land.** Each gating test, including the Phase 1 tests AM-17.2 quarantined, is un-ignored in the commit that implements its feature. That commit records proof that the test fails when the feature is broken. A test is never flipped while it passes only against the existing substrate (ADR-0023 §4; F-02). Where a frozen work order flips a gate in a later step than the one that implements its feature, as M21.4 and M22.4 do, the stage Warrant records the difference as an explicit gap for Brian (LIM-WAR-0005, LIM-WAR-0006). The packet gate is not one of these: it keeps its exact `#[ignore]` attribute until the pass flips it (AM-17.6).
4. **The build rule.** A false pass found in an active test is fixed before that stage exits (ADR-0023 §6, replacing AM-17.20 clauses 1–3). AM-17.20's S1/S2/S3 bar and `finding_blocks` are unchanged.
5. **A build-exit record for each stage, S1 to S19** (ADR-0023 §7 and §8). It holds:
   - a demo transcript on real data;
   - the gating tests flipped, each with its fail-proof;
   - a `just ci` receipt with retries off, and the predicted `just gates` delta reconciled with the measured one;
   - the stage's goldens and ADRs, accepted. Goldens from an external suite (the CommonMark spec, perft tables) are accepted once per suite version. Liminal-authored goldens may land as provisional in a golden ledger and must be accepted by the exit. No amendment survives the exit unratified;
   - the roadmap actuals, recorded in the stage index;
   - Brian's acknowledgement.

   The record states that it claims no qualification, ratification or release.
6. **Hand-off.** When Brian acknowledges the S19 exit, the stage index records the build as complete, and the use period U follows (LIM-SAS-RQ-025; LIM-WAR-0015). Material that earlier stages support may be used before that exit; whether that use counts is for the exit criteria Brian accepts to say. The proposed duration criterion counts it, with at least four weeks of use after the last stage exit (stage index).

## Frozen Surfaces

- Everything ADR-0023 §10 keeps binding:
  - `just ci` green on every commit, with retries off;
  - no test weakened, and assertion edits never batched (§8);
  - `spec/v4` never edited;
  - the SAS changed only by accepted revision;
  - the held-out corpus never read, hashed or tuned;
  - ADR-0018's interpretive oracles;
  - one ADR per new dependency (ADR-0019);
  - nothing released before the pass.
- Each stage Warrant's frozen work order, for example M18–M24's frozen text in stage S5.
- AM-17.20's S1/S2/S3 bar and `finding_blocks`.
- The dormant HAQP instrument and packet v2 (LIM-SAS-RQ-020; LIM-WAR-0014), and the packet gate's exact `#[ignore]` attribute (AM-17.6).
- The accepted text of ADR-0015 to ADR-0019, pinned by `conformance/tests/phase0.rs`, and the lines of ADR-0020 and ADR-0021 pinned by `crates/liminal-xtask/src/formal.rs`.
- HAQP thresholds. The build does not change them.

The complete source obligation is retained even when this summary does not repeat it. A missing implementation, test or accepted amendment is a recorded gap, not permission to narrow scope.

## Stage Responsibilities

STAGE-001 to STAGE-020 are this Warrant's stages. From STAGE-002 on, each is one program stage's full cycle: entry packet, build under its stage Warrants, build exit. The order and scopes below are the plan at stage S0 (2026-10-20). The stage index governs; where the two differ, this table is amended to match it.

| Stage | Program stage | Builds | Planned scope | Stage Warrants |
|---|---|---|---|---|
| STAGE-001 | S0 | Governance reset | The stage index, landed at `dcfe08e8` outside this Warrant, and its upkeep | This Warrant and the program Warrants for RQ-020, RQ-025 and RQ-026 (LIM-WAR-0014 to LIM-WAR-0016) |
| STAGE-002 | S1 | Dialect contract (RQ-021) | Universal compiler skeleton: the dialect contract, sinks, `SpanCover`, dialect registry, lowering tables, namespaced kinds and laws harness; compact, explicit and opaque dialects | RQ-021's Warrant, created at S1's entry |
| STAGE-003 | S2 | Parse everything (RQ-022) | `lim survey`, data dialects, streaming and byte sources | RQ-022's Warrant, created at S2's entry |
| STAGE-004 | S3 | Chess domain (RQ-023) | PGN, FEN, EPD, UCI and Lichess lenses behind a Liminal-owned rules interface | RQ-023's Warrant, created at S3's entry |
| STAGE-005 | S4 | CommonMark (RQ-024) | CommonMark 0.31.2, native and ported, built in parallel | RQ-024's Warrant, created at S4's entry |
| STAGE-006 | S5 | Phase 1 | M18–M24 as written; the M24 aggregate, without HAQP-1b | LIM-WAR-0002 to LIM-WAR-0008 |
| STAGE-007 | S6 | Phase 1 | The OpenWarrant adapter work: document dialect, process protocol, canonical IR, adapter; no release | LIM-WAR-0009. LIM-WAR-0010's pins and LIM-WAR-0011's parity evidence wait for the qualified base |
| STAGE-008 | S7 | Phase 4, part a | Workspace core: manifest and lockfile, multi-document and build graphs, resources, indexes | Authored at S7's entry |
| STAGE-009 | S8 | Phase 2 | Persistent daemon, LDP, Basis, Neovim workflow, real-daemon crash matrix | Authored at S8's entry |
| STAGE-010 | S9 | Phase 10, part a | AI projection and context planner, with no model calls | Authored at S9's entry |
| STAGE-011 | S10 | Phase 3 | Transforms, graph rewrites, macros, Lua, semantic commands | Authored at S10's entry |
| STAGE-012 | S11 | Phase 4, part b | Cargo, LSP and Pandoc adapters | Authored at S11's entry |
| STAGE-013 | S12 | Phase 5 | Core document domains and the graph-native pilot | Authored at S12's entry |
| STAGE-014 | S13 | Phase 6 | History, revisions, backup and local-first synchronization | Authored at S13's entry |
| STAGE-015 | S14 | Phase 7 | Effect reactor, resolvers, relation policies, freshness | Authored at S14's entry |
| STAGE-016 | S15 | Phase 10, part b | Model adapters, approvals, stale-operation refusal | Authored at S15's entry |
| STAGE-017 | S16 | Phase 8 | Multimodal resources and the lecture stack | Authored at S16's entry |
| STAGE-018 | S17 | Phase 9 | Wasm core; web, phone and tablet clients | Authored at S17's entry |
| STAGE-019 | S18 | Phase 11 | Stable plugin ecosystem | Authored at S18's entry |
| STAGE-020 | S19 | Phase 12 | Advanced spatial, table, presentation and visualization runtimes | Authored at S19's entry |

Every stage is T1. STAGE-001 keeps the program's order, which protocol §7 counts with phase-gate work-order authoring. In every other stage the entry decisions, golden and ADR acceptance, amendment ratification and exit acknowledgement are Brian's. An agent executor prepares them and does not supply them.

## Autonomy and Escalation

Executor kind and responsibility tier are orthogonal (execution protocol §7). An agent may:

- prepare entry packets, exit records and decision requests;
- build under authorized stage Warrants, flip tests with fail-proof and record what it observes;
- record a decision Brian actually gives.

An agent may not supply, infer or batch a T1 decision. These are Brian's:

- any change to the stage order, or a phase moved between stages;
- each stage's entry decisions: its ADRs and RFCs and its dependency admissions;
- golden acceptance (a T1 act under protocol §7) and amendment ratification;
- each build-exit acknowledgement.

T2 implementation stays centrally reviewed; T3 and T4 checks are delegated within frozen scope. Under SAS §101 per-commit model review is suspended by owner decision. Model review runs on Brian's request and as the pass's two blind reviews, and human review and T1 decisions are unchanged (ADR-0023 §11).

Stop and escalate to Brian when:

- one of ADR-0023's reversal triggers fires. Three can fire during the build: an S1 in a foundation that forces rework across phases already built on it (the response is to qualify the foundations in stages); a release becoming necessary (the response is a partial pass for that subset, which only Brian can decide); and real data lost while Liminal is in use;
- a frozen API must change, a source conflict is unresolved, or the work would need locked-corpus access;
- anything reads, lists, hashes or tunes the held-out corpus, or writes `spec/v4`. Stop and report to Brian at once. A held-out access is an ADR-level event (protocol §5), and held-out drift is answered by a new corpus version, never an edit; a `spec/v4` write breaks ADR-0023 §10. Neither is handled as a defect fixed before the stage exits (OBL-004);
- scope appears that no stage Warrant declares;
- a new dependency has no ADR.

This draft authorizes no dispatch.

## Rollback

Each stage works on isolated branches, and its implementation changes can be reverted without touching other stages. History, receipts, demo transcripts, fail-proof records and adverse findings are never reverted or rewritten. If an exit record proves wrong, the stage index gets a dated correction, the record itself is kept, and the stage reopens. If ADR-0023 is reversed, a later ADR re-sequences the work, and this Warrant is amended or superseded rather than edited after authorization.
