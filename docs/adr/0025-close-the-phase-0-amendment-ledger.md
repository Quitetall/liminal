# 0025. Close the Phase 0 amendment ledger

- **Status:** accepted
- **Date:** 2026-10-20
- **Deciders:** Brian
- **Accepted:** 2026-10-20 by Brian, ruling on Table B: "Accept all ten as recommended".
  His acceptance is also his ruling on every Table A row.
- **Related:** `docs/execution/phase0-amendments.md`; `docs/execution/M17.md`
  Amendments (AM-17.1–AM-17.21); AM-20.1, AM-23.2, AM-24.1, AM-24.2; M02's
  `CrashPoint`; M17.5 finding F-26;
  [ADR-0012](0012-ratify-phase-minus-1-amendment-ledger.md) (precedent),
  ADR-0015, ADR-0020, ADR-0021, ADR-0022,
  [ADR-0023](0023-build-all-phases-first-and-qualify-once.md),
  [ADR-0024](0024-phase-0-go-no-go-build-all-phases.md); SAS §1, §2 GAP-003,
  GAP-004 and GAP-009, §98, LIM-SAS-RQ-005; LIM-WAR-0001 OBL-003

## Context

`docs/execution/phase0-amendments.md` says: "M17 ratifies or reverts every entry
in one immutable ADR; absence of entries is recorded explicitly there." SAS §2
GAP-004 keeps every row without an explicit user ratification pending that
disposition: "incorporation does not ratify them." SAS §98 leaves amendment
reconciliation in Phase 0's build exit after ADR-0023 moved M17.5 and M17.9 to
the unified pass, and ADR-0023 and ADR-0024 both list this ADR as a follow-up.
It is needed now. ADR-0023 §8 lets no amendment survive a stage exit
unratified. At commit `68b629c8`, LIM-WAR-0001 OBL-003
(`docs/warrants/LIM-WAR-0001/atoms/60-assurance.md`) says a "missing GO or
undisposed blocking amendment prevents Phase 1 dispatch".

The ledger is not the whole record. This ADR reads it against
`docs/execution/M17.md`, the M13–M24 work orders, the ADRs and their git
history at commit `68b629c8`. The ledger holds 16 entries. M17.md holds 24
records. Twelve of M17.md's amendment IDs are missing from the ledger, and the
ledger's AM-17.2 is a different text from M17.md's, so 13 M17.md records are
absent from it. Two M17 entries, AM-17.3 and AM-17.5, appear only in the
ledger. Four labeled amendments to M18–M24 were made during Phase 0, two of
them outside the ledger. Git history shows more changes made with no amendment
ID (note R7).

Ten rows below have no recorded approval of their text. ADR-0012 ratified every
M1–M11 entry in one table and left the user-ratified M12 entries in ADR-0008.
Ratifying every row here in one table would record approvals Brian has not
given.

## Decision

We will close the Phase 0 amendment ledger. Every Phase 0 amendment found in
the ledger, in `docs/execution/M17.md`, in M18–M24, in accepted ADRs or in git
history gets one disposition below. The exception is AM-15.1, which stays
user-ratified in accepted ADR-0015 (note R7).

- Table A ratifies the 25 rows that carry a recorded user approval.
- Table B holds the 10 rows whose recorded status does not show Brian
  approving their text. Each is disposed only by Brian's ruling on that row,
  entered in its last column as his words and the date. This ADR does not
  assume one.
- This ADR moves to accepted only when every Table B row has his ruling. His
  acceptance is his ruling on every Table A row.
- After acceptance, nothing is added to the Phase 0 ledger. **After closure**
  says where later amendments go.

Ratifying an amendment accepts that change to its work order or instrument. It
qualifies nothing, ratifies no suite, and releases nothing.

The repository complies when the ledger's status line names this ADR, no entry
follows that change, and every row below has a disposition Brian accepted.

| Disposition | Meaning |
|---|---|
| Ratify | The rule stands as written. The last column says where ADR-0023 changes when or where it applies. |
| Ratify as history | The rule governed the work done under it, and that work and its evidence stand. A named accepted decision has replaced the rule, so it binds no new work. |
| Ratify; *part* as history | The named part is ratified as history. The rest stands as written. |
| Revert | Undo the change. This ADR proposes no reversion. |

In the tables, "Both" means the record is in the ledger and in
`docs/execution/M17.md`. AM-17.2's ledger text is split across both tables
(note A4).

### Table A: records with a recorded user approval

| Entry | In | Recorded status | Disposition | Forward effect after ADR-0023 |
|---|---|---|---|---|
| AM-17.1 | Both | M17.md: "user-ratified 2026-07-20". The ledger row has no status words. | Ratify | HAQP-1's profile becomes the floor for every family in the unified pass (ADR-0023 §9; SAS §3). |
| AM-17.2, work-order text | M17.md | "user-ratified 2026-07-20" | Ratify; as history: the quarantine, the reviewer pair, the canary count and "not production Phase 1 code" | ADR-0023 §4 lifts the quarantine test by test, each with fail-proof. ADR-0024's meter shows 31 Phase 1 tests deferred. Brian's F-26 rulings replaced the DeepSeek reviewer (Table B). Packet v2 as built, byte-frozen by ADR-0023 §3, replaced the other parts and binds the dormant baseline: 65 mutants in five families of 13, anchored in production files that include Phase 1 substrate in `liminal-cst`, `liminal-format` and `liminal-cli`; 33 canaries, some added by the user-ratified AM-17.6 and AM-17.7; and the reviewers `gpt-5.6-sol-blind-pass` and `mimo-v2.5-pro-context-free-blind-pass`. Its "five sanitizer fuzz targets" became seven under AM-23.2 (Table B). The migration gate keeps its persisted-format trigger (M24.2). The eight-hour rule applies per shard (SAS §3). A pass-entry ADR fixes the pass's profile (ADR-0023 §§9, 11). |
| AM-17.2, ledger text: quarantine, no-pre-greening and retention | Ledger | No status words in the ledger. ADR-0021 (accepted 2026-08-08, Deciders: Brian): "AM-17.2 exists because F-02 found Phase 1 gates pre-greened while Phase 1 was unauthorized" and "AM-17.2 stands." AM-17.4 (user-ratified 2026-08-08): "8 are `#[ignore]`d under AM-17.2". Brian's ruling of 2026-08-20, recorded only in commit `add13777` and `conformance/tests/milestones/m18.rs`: "AM-17.2 restored: re-quarantine every Phase 1 exit gate" (the commit's words, not his). | Ratify; quarantine as history | Its quarantine restored the deferral the ratified work-order text requires. The 2026-08-20 ruling reversed `ee3d3823`, which had lifted the quarantine with no amendment, and re-quarantined 31 tests. ADR-0023 §4 now lifts the quarantine test by test. It keeps the no-pre-greening rule: no test flips while it passes only against the existing substrate (F-02). ADR-0023 §3 keeps the substrate APIs `haq.rs` calls, such as `liminal_cst::coarse_parse`, as a compatibility surface frozen in behaviour. The ledger's meter prediction is history (SAS GAP-003). |
| AM-17.4 | Both | "user-ratified 2026-08-08, ADR-0021" | Ratify; M17.5 criterion as history | M17.5's criterion moves to the unified pass (ADR-0023 §5). The 1a and 1b definitions stand. The 356/43 meter correction is history; M17.8 and ADR-0024 hold the current meter. |
| AM-17.5 | Ledger | "user-approved 2026-08-14" | Ratify | Exact anchors and the closed M18–M24 registry bind packet v2 at the dormant baseline. ADR-0023's follow-ups turn closed constants into digest-bound registries. The Pandoc 3.10.2 pin stands. |
| AM-17.6 | Both | "user-ratified 2026-08-16" | Ratify | In force. The packet gate keeps its exact `#[ignore]` until the unified pass flips it (ADR-0023 §5; ADR-0024). |
| AM-17.7 | M17.md | "user-ratified 2026-08-26" | Ratify; M17.9 deferral as history | AM-17.8 replaced its deferral of the other durable transitions to M17.9. The eight `ilrp/*` boundaries stay packet v2's declared scope at the dormant baseline. The new durable-transition census classifies what the build adds (ADR-0023 §3). |
| AM-17.8 | M17.md | "user-ratified 2026-09-04" | Ratify | The criterion carries into the unified pass. SAS §3 keeps the claim to reconciliation boundaries and never broadens it to every durable write. |
| AM-17.9 | M17.md | "user-ratified 2026-09-07" | Ratify; blocking classes and termination rule as history | The four ranks stand. AM-17.11 replaced its termination rule, and AM-17.20's bar now decides what blocks (ADR-0023 §9). |
| AM-17.10 | M17.md | "user-ratified 2026-09-09" | Ratify | The derived killer column binds packet v2 at the dormant baseline. The kill measurement it defers runs in the unified pass (SAS §3). |
| AM-17.11 | M17.md | "user-ratified 2026-09-11" | Ratify as history | The freeze becomes dormancy at a pinned baseline (ADR-0023 §3; LIM-SAS-RQ-020). AM-17.20 replaced its termination rule. RISK-004 stays recorded. |
| AM-17.12 | Both | "user-approved 2026-09-13" | Ratify | The changed interfaces stand. `51361e19` implemented the owner/read-view closure, scoped writers, checked repair admission, retained-log recovery validation and head-bound finalization (`verification/checked-repair-progress-2026-09-14.md`). Full `just ci` then exited 0 on that candidate plus two refreshed evidence files: 605 passed, 47 skipped (`verification/checked-repair-verification-2026-09-14.md`). Still open there: no automatic legacy-readmission tool, and the proof core, same-body proofs, bounded models, qualified adapters and formal evidence aggregation that `verification/PLAN.md` tracks. |
| AM-17.12, ActorId clarification | M17.md | "Brian, conversation 2026-09-13": "Require caller-supplied ActorId" | Ratify | Stands. It replaces ADR-0012's ratified AM-4.2 no-extra-fields assumption for the scripted `accept_repair` route only. |
| AM-17.12 supplement, DG17.3 | Both | "user-approved 2026-09-13" | Ratify | The migrated probe is part of the dormant instrument. No further effect. |
| AM-17.12 supplement, DG17.4 | Both | Ledger: "user-approved 2026-09-14, conditional on source audit and before/after transaction evidence". M17.md quotes "approval granted, make sure it's recorded and continue." | Ratify | Both conditions are evidenced (note A2). The `same-file` entry and the relocated epoch site bind the dormant baseline. Ratifying does not admit `same-file` under ADR-0019 (note A3). New dependencies and durable transitions at HEAD go to the new censuses (ADR-0023 §3). |
| AM-17.12 supplement, DG17.5 | Both | "user-approved 2026-09-14, "Approve constrained admission."" | Ratify | The exact `vstd` pin, with default/std/alloc off, binds the dormant baseline. Ratifying does not admit `vstd` under ADR-0019 (note A3). After the retarget, the runtime-dependency census classifies changes at HEAD. Any other pin needs a new T1 decision. |
| AM-17.12 supplement, DG17.6 | Both | "user-approved 2026-09-14, "Approved. Your recommendation is approved in full."" | Ratify | Stands. Its own text rules out proof or SAS adoption, qualification and a GO. |
| AM-17.13 | Both | "user-approved 2026-09-13" | Ratify | Needed until the dormancy retarget lands. After it, the gates read the byte-frozen baseline, so no coordinate at HEAD needs maintenance. |
| AM-17.15 | M17.md | "user-approved 2026-09-20" | Ratify | The freeze it narrows becomes dormancy. Its line between suite and instrument defects is the line AM-17.20's bar uses. RISK-004, RISK-005 and RISK-007 stay recorded; RISK-006 stays mitigated. |
| AM-17.16 | M17.md | "user-approved 2026-09-20" | Ratify | ADR-0023 §8 carries it into the build: an amendment may proceed as proposed but may not survive a stage exit unratified. A proposed amendment is listed as awaiting Brian's decision in the record that holds it (**After closure**). Condition 3 still bars a packet flip while any amendment is unratified. |
| AM-17.17 | M17.md | "proposed 2026-09-23 under AM-17.16; RATIFIED by Brian 2026-09-24" ("Ratify am17-17") | Ratify | Packet v2's wording digests stand at the dormant baseline. A bound clause in M18–M24 changes only by amendment. |
| AM-17.18 | Both | Ledger: "user-approved 2026-09-16". M17.md: "approved 2026-09-16". | Ratify | Its CI parity and resource controls stay. Its coordinate maintenance has nothing to do once the gates read the baseline. Automatic apply still needs Brian's external trust enrollment (ADR-0022). |
| AM-17.19 | Both | "user-approved 2026-09-30" | Ratify | Exact-coordinate rulings govern the unified pass (ADR-0023 §9). R-007's deferral now points at the pass. R-001–R-006 are in force only with Brian's fresh signatures. R-008 stays withdrawn. |
| AM-17.20 | M17.md | "user-approved 2026-10-03" | Ratify; clauses 1–3 as history | The S1/S2/S3 bar and `finding_blocks` stay (ADR-0023 §6). Clauses 1–3 become one build rule: a false pass found in an active test is fixed before its stage exits. Clause 4 becomes the unified pass. |
| AM-17.21 | M17.md | "user-accepted 2026-10-20, ADR-0023 and ADR-0024" (note A1) | Ratify | This is the forward record. It applies ADR-0023 and ADR-0024 to M17's steps and to the amendments above. |

Notes on Table A:

- **A1.** AM-17.21 was written after Brian's message of 2026-10-20. It
  transcribes ADR-0023 §§2–6 and that ADR's list of replaced amendments,
  ADR-0024, LIM-SAS-RQ-020, and the meter line in
  `docs/migration/sas-0.2.0-impact-analysis.md` (`Phase 0 M17: 1 deferred`).
  Accepting this ADR confirms the transcription.
- **A2.** DG17.4's conditions: the dependency source audit and the
  epoch-transaction comparison are in
  `docs/execution/reference-maintenance/2026-09-14-dg17-4.md`. The CI
  verification is `verification/dg17-4-verification-2026-09-14.md`.
- **A3.** ADR-0023 §10 reads ADR-0019 as requiring one ADR per new dependency.
  No ADR admits `same-file` (DG17.4) or `vstd` (DG17.5), and ratifying those
  rows does not stand in for one. Whether they need one is Brian's decision. A
  follow-up asks him before S0 exits.
- **A4.** AM-17.2's ledger text has two parts. Its quarantine, no-pre-greening
  and retention clauses carry recorded user decisions, so they are in Table A.
  Its declaration that the crates built during M17 are "HAQP qualification
  substrate, not executed Phase 1 work" has none, so it is in Table B.

### Table B: records that need Brian's ruling

These ten rows stay pending until Brian rules on each one. The four ledger rows
and AM-17.14 are pending under SAS §2 GAP-004. The other five lie outside
GAP-004's coordinates, so each is an explicit gap under SAS §1. Their affected
requirements are LIM-SAS-RQ-008 (AM-20.1), LIM-SAS-RQ-011 (AM-23.2),
LIM-SAS-RQ-469 (ADR-0020's amendment), LIM-SAS-RQ-699 (M17's Amendments, for
F-26) and LIM-SAS-RQ-502 (M02's frozen surfaces). For every row the owner is
Brian, the evidence needed is his ruling, and the blocked milestone is S0's
exit, because ADR-0023 §8 lets no amendment survive a stage exit unratified.

A recommendation below is not an approval. The last column takes only Brian's
quoted words and the date.

| Entry | In | Recorded status | Recommended | Why, and forward effect | Brian's ruling |
|---|---|---|---|---|---|
| AM-17.2, ledger text: substrate declaration | Ledger | No status words. Recorded 2026-07-24 with F-02 (`6dd40515`). No record approves this clause. ADR-0021's alternatives use the phrase "the Phase 1 substrate". | Ratify as history | It declares `liminal-cst`, `liminal-cir`, `liminal-hir`, `liminal-format` and the `liminal-query` `ParagraphCompiler`, built during M17, to be "HAQP qualification substrate, not executed Phase 1 work". It sits against D17.1 ("No `liminal-cst` production API is created here") and DG17.2's "production-parser prohibition". Brian's 2026-08-20 ruling restored the quarantine and says nothing on this clause. ADR-0023 §§3–4 build on the substrate and bar flipping a test that passes only against it (F-02). | Ratify as history. Brian, 2026-10-20: "Accept all ten as recommended" |
| AM-17.3 | Ledger | No status words. The text ends "Addition over mutation, per Brian's direction 2026-07-20". Recorded 2026-07-24 in `e97fa802`, the commit that added the seam. | Ratify | The `emit_in_dialect` seam is additive; its default delegates to `emit`. M19 D19.0 and M20 D20.0 cite it, and packet v2 binds both clauses. ADR-0023 §3 names it as the model for new behaviour beside frozen APIs. | Ratify. Brian, 2026-10-20: "Accept all ten as recommended" |
| AM-17.14 | M17.md | "user-directed 2026-09-18". Brian's words, on F-74's A01: "F01 is a proven hole, and it should not be qualified. Actual errors should be fixed." The rest of the text was written for him: the boundary rule, RISK-007's scoping to HAQP-1b at M24, and the supersession of campaign `d8006c16`. | Ratify, as narrowed by AM-17.20 | The user-approved AM-17.15 rests on it: it restates the principle for findings from any source and keeps RISK-007 recorded. The user-approved AM-17.20 narrows it, so only S1 findings block. No §6 review runs before the unified pass (ADR-0023 §2). There, AM-17.20's bar decides which findings block. The `d8006c16` supersession is history. | Ratify, as narrowed by AM-17.20. Brian, 2026-10-20: "Accept all ten as recommended" |
| AM-24.1 | Ledger | "migration approved 2026-09-07". M24.md says "The approved SAS migration reconciles…". | Ratify as history | Its rule matches SAS GAP-002 and ADR-0021, both accepted, but no approval of this edit is recorded. ADR-0023 and SAS GAP-009 supersede its order: the GO came first, and HAQP-1b's clauses run in the unified pass. Its unchanged items stand in M24. M24's opening paragraph needs a banner that points to ADR-0023. | Ratify as history. Brian, 2026-10-20: "Accept all ten as recommended" |
| AM-24.2 | Ledger | "migration reconciliation 2026-09-07" | Ratify as history | It applies AM-24.1 to M18–M23 and says it "records the already accepted staging rule". Its order is superseded the same way. The opening paragraphs of M18–M23 still describe the old order and need banners outside their bound clauses. | Ratify as history. Brian, 2026-10-20: "Accept all ten as recommended" |
| AM-20.1 | M20.md | "proposed; ratified only with the Phase 1 suite" | Ratify | `lim fmt` and `lim expand` already exist: `ee3d3823` (2026-08-11) added them while this amendment was still proposed. The same commit lifted the AM-17.2 quarantine with no amendment, and Brian reversed that part on 2026-08-20 (`add13777`). AM-20.1's own text waits for the suite, which is ratified only after the unified pass (SAS §98). So M20's exit criterion "AM-20.1 is ratified with the suite before implementation begins" cannot be met. It is ruled on here because ADR-0023 §8 lets no amendment survive a stage exit unratified. A follow-up restates that exit criterion. | Ratify. Brian, 2026-10-20: "Accept all ten as recommended" |
| AM-23.2 | M23.md | A label only: "D23.1 (AM-23.2)". No amendment text, no status, and no AM-23.1. | Ratify, and record the proposed text at right in M23.md's **Amendments** section | Proposed text: "AM-23.2 (M23): the production fuzz targets grow from five to seven, adding `graph_interchange_codec` and `ilrp_recovery`. The frozen surface, D23.1, the `fuzz/targets.toml` schema, steps M23.1, M23.6a and M23.6b, the 217 target-minute total and the exit criteria change with them. Made in `ee3d3823` (2026-08-11) without an amendment entry." That commit also lifted the AM-17.2 quarantine with no amendment, which Brian reversed on 2026-08-20 (`add13777`). Packet v2 binds D23.1 and fuzzes all seven targets, and LIM-WAR-0007 cites the seven-target inventory. Reverting would drop `graph_interchange_codec` and `ilrp_recovery`. | Ratify, and record the proposed text at right in M23.md's **Amendments** section. Brian, 2026-10-20: "Accept all ten as recommended" |
| ADR-0020, "Qualification provenance amendment (2026-08-12)" | ADR-0020 | None. Added in place to ADR-0020, accepted 2026-07-20, by `53fc5dcc` (2026-08-12), a commit with no message body. | Ratify | It adds a normative MUST: the qualification commit's first parent is the campaign commit, checked by parent and tree hashes. The user-ratified AM-17.6 relies on it (`provenance.evidence_parent == HEAD^`). The SAS incorporates it as LIM-SAS-RQ-469, which does not approve it (SAS §1). It binds packet v2's provenance check at the dormant baseline. If ratified, it applies to the unified pass with the rest of ADR-0020 (ADR-0023 §9). `crates/liminal-xtask/src/formal.rs` hash-pins ADR-0020 lines 23–40 and 52–64, either side of this text, so the ruling is recorded here and ADR-0020 is not edited. | Ratify. Brian, 2026-10-20: "Accept all ten as recommended" |
| F-26 reviewer change (no AM ID) | F-26 | Brian's rulings, recorded in F-26 of `docs/execution/m17-5-adversarial-findings.md` (2026-08-01): "use the MiMo plan already paid for; spend nothing on DeepSeek or OpenRouter; and review in the cloud, not locally". Never entered as an amendment. | Ratify as history | It replaced AM-17.2's "DeepSeek V4 Pro plus a context-free Codex agent" with `gpt-5.6-sol` through the Codex CLI and MiMo v2.5 Pro (`f71972b9`, `41e6d466`). Packet v2's reviewers, `gpt-5.6-sol-blind-pass` and `mimo-v2.5-pro-context-free-blind-pass`, bind the dormant baseline. A pass-entry ADR fixes the pass's profile (ADR-0023 §9), and ADR-0023 §11 keeps two blind reviews from distinct model families. | Ratify as history. Brian, 2026-10-20: "Accept all ten as recommended" |
| M02 crash points (no AM ID) | M02.md | None. No AM label in M02.md, ADR-0008 or the Phase 0 ledger. | Ratify | `63cd5c5f` (2026-07-21), the commit that recorded AM-17.2's work-order text, added `BeforeIntentCommit`, `BeforeExternalApply` and `BeforeAcknowledge` to `CrashPoint`, one of M02's frozen surfaces. It grew `CrashPoint::all()` from five points to eight and edited M02's Algorithms to match. Phase -1's ledger had closed with ADR-0012. The new points supply the "before" side of ADR-0020 §5, which injects each boundary "immediately before and after the transition". The user-ratified AM-17.7 and AM-17.8 scope the crash claim to these eight `ilrp/*` boundaries, and packet v2 registers them. | Ratify. Brian, 2026-10-20: "Accept all ten as recommended" |

### After closure

Brian accepts this ADR after he has ruled on every Table B row. In the commit
that records his acceptance, the ledger's status paragraph (lines 3–4 of
`docs/execution/phase0-amendments.md`) becomes this one line:

```markdown
**Status:** closed by [ADR-0025](../adr/0025-close-the-phase-0-amendment-ledger.md). Created at the M12 gate. Add nothing here; ADR-0025's "After closure" section says where later amendments go.
```

Later amendments are recorded as follows. Each follows ADR-0023 §8: it may
proceed as proposed under AM-17.16, and none survives a stage exit unratified.

| Change | Recorded in |
|---|---|
| A stage plan of the build: S0–S19, the use period U and the unified pass Q | `docs/execution/build-amendments.md`, once Brian accepts it |
| A Phase 1 work order, M18–M24 | The order's **Amendments** section and `docs/execution/phase1-amendments.md`, as `docs/execution/00-protocol.md` §2 step 3 and §8 already require. S0 creates that ledger, and the stage index in `docs/roadmap/PRODUCTION_ROADMAP.md` lists it among S5's entry decisions |
| M17's open steps, M17.5 and M17.9 | Not decided. Once this ledger closes, protocol §2 names no ledger for them. Brian decides (T1) |
| ADR-0015 | Its **Amendments** section, where AM-15.1 is. AM-15.2, the dialect-contract amendment that `docs/migration/sas-0.2.0-impact-analysis.md` plans, is to be decided at S1's entry and recorded there, because `conformance/tests/phase0.rs` requires ADR-0015's decision text unchanged |
| Any other accepted ADR | A new ADR (`docs/adr/README.md`). `crates/liminal-xtask/src/formal.rs` hash-pins line ranges in ADR-0020 and ADR-0021, so only their status lines may change |

**What would falsify or reverse this:**

- An amendment turns up in code, a work order, an ADR or a commit that neither
  table lists, the way AM-23.2 turned up only as a label and the M02 crash
  points with none. It gets a ruling, and a superseding ADR if the ruling
  changes a disposition here.
- A quoted approval proves not to match what Brian said. That row goes back to
  him.
- A ratified amendment proves not implemented as recorded, or the unified pass
  shows it weakened a check. That entry is reverted, or superseded by its own
  ADR, before the pass continues.
- ADR-0023 is reversed under one of its triggers. The superseding ADR restates
  the forward effects; the dispositions here stand as history.

## Reconciliation notes

Read at commit `68b629c8`. Commit `a2b75386`, which completes M17.7, changes no
amendment record.

- **R1. Two records, neither complete.** The ledger holds 16 entries.
  `docs/execution/M17.md` holds 24 records: 19 under `## Amendments`, AM-17.18
  under `## Discovered gaps`, and the DG17.3–DG17.6 resolutions. Twelve of
  their IDs are missing from the ledger: AM-17.7 to AM-17.11, the AM-17.12
  ActorId clarification, AM-17.14 to AM-17.17, AM-17.20 and AM-17.21. The
  ledger's AM-17.2 is a different text from M17.md's (R2), so 13 M17.md
  records are absent from the ledger. AM-17.3 and AM-17.5 are missing from
  M17.md. The tables cover every record in either.
- **R2. AM-17.2 names two texts.** M17.md's text ("user-ratified 2026-07-20",
  committed in `63cd5c5f`) adopts a Phase-0-only reference harness with
  synthetic subjects and keeps the Phase 1 gates deferred. The ledger's text
  (2026-07-24, `6dd40515`) declares the Phase 1 crates built during M17 to be
  substrate and returns seven gates to `#[ignore]`. This ADR labels them
  "work-order text" and "ledger text", and splits the ledger text across both
  tables (note A4). It does not renumber either, because ADR-0021, ADR-0023,
  SAS GAP-009 and many commits cite "AM-17.2".
- **R3. AM-17.6 was first AM-17.5.** `0cac666c` recorded it as AM-17.5 on
  2026-08-16. `2b7fc3f4` renumbered it on 2026-08-17, because the ledger had
  used AM-17.5 on 2026-08-14. Its commit message keeps the old number.
- **R4. AM-17.18 was first AM-17.14,** on branch `assurance-maintenance`, as
  M17.md records.
- **R5. DG17.5 and DG17.6** have resolutions under M17.md's `## Exit criteria`
  heading but no gap entries under `## Discovered gaps`. Neither file records
  their gap statements. M17.md's resolutions hold the fuller text, and the
  ledger rows summarize them. For DG17.5 the difference is largest: only
  M17.md checks the Cargo-resolved source, exact requirement and unified
  features, requires wrong-pin and wrong-feature controls, and keeps the
  baseline campaign at `29f9f159` unchanged.
- **R6. M18–M24.** These work orders were written at the M17 gate. AM-24.1 and
  AM-24.2 sit in the Phase 0 ledger, and AM-24.1 says why: "because M24 remains
  a proposed gate work order; final amendment disposition remains part of Phase
  0 closeout." AM-20.1 and AM-23.2 sit in no ledger. They are ruled on here
  because ADR-0023 §8 lets no amendment survive a stage exit unratified, and
  S0's exit is the next one. AM-20.1's own text waits for the Phase 1 suite,
  which is now ratified only after the unified pass.
- **R7. No other labeled amendments.** M13, M14, M15 and M16 record "None."
  under `## Amendments`. AM-15.1 is part of accepted ADR-0015 ("user-ratified
  2026-07-20") and stays there. No AM-17.22 or later exists. A search of the
  git history of the work orders, the ADRs and the packet found these changes
  made with no amendment ID:

  | Change | Where | Disposition |
  |---|---|---|
  | Three crash points added to M02's frozen `CrashPoint` | `63cd5c5f` (2026-07-21) | Table B |
  | ADR-0020's qualification provenance amendment | `53fc5dcc` (2026-08-12) | Table B |
  | The blind-review roster | F-26 (2026-08-01); `f71972b9`, `41e6d466` | Table B |
  | AM-17.2's quarantine lifted | `ee3d3823` (2026-08-11) | Reversed by Brian's ruling of 2026-08-20 (`add13777`); Table A's AM-17.2 ledger-text row |
  | M24's frozen meter counts changed from 244 active and 14 deferred (245 and 13 with the migration trigger) to 422 and 16 (423 and 15) | `ee3d3823` (2026-08-11); M23's DG-23.2: "M24 uses measured counts" | SAS §2 GAP-003: absolute totals are historical projections, and the actual baseline is recorded at dispatch. No ruling proposed |
  | Two entries in ADR-0021's Consequences, edited after acceptance | `39e096b5`, `1ff374e5`, `80f81e59`, `146d8d4b` | R8 |

- **R8. ADR-0021's Consequences.** SAS §2 GAP-004 names "ADR-0021
  Consequences" as a source coordinate. Two of its entries were edited in after
  ADR-0021's acceptance on 2026-08-08. "RESOLVED (M17.5 F-33, closed
  2026-09-03)" was added in `39e096b5` and rewritten in `80f81e59`. "RESOLVED
  by definition (M17.5 A05, AM-17.7 → AM-17.8, closed 2026-09-04)" was added in
  `1ff374e5` and rewritten in `146d8d4b`. Neither changes ADR-0021's Decision.
  The first records that the mutation plan was re-anchored, and `80f81e59`
  quotes Brian's ruling: "always the real fix, no bandaids, no accepted tech
  debt." The second restates AM-17.7 and AM-17.8, which Table A ratifies. This
  ADR proposes no separate ruling on them. If Brian wants one, it is recorded
  here and not inserted into ADR-0021, because `formal.rs` hash-pins ADR-0021
  lines 44–62.

## Consequences

- **Positive:**
  - Once Brian rules on Table B, every Phase 0 amendment found has one written
    disposition: here, or for AM-15.1 in accepted ADR-0015.
  - Phase 0's build exit gets the amendment reconciliation that SAS §98 and
    LIM-SAS-RQ-005 require.
  - Later amendments have named records instead of two partial ones.
  - Brian's ruling of 2026-08-20, so far kept only in commit `add13777` and a
    test-module comment, is recorded in the docs.
- **Negative:**
  - Ratified seams become compatibility constraints until superseded
    deliberately, as under ADR-0012.
  - Every Table B row describes a change already in the tree, and none had its
    text approved before it landed. If Brian follows the recommendations, each
    is ratified after it was made. Among them are the Phase 1 crates built
    during M17, the `emit_in_dialect` seam (AM-17.3), `lim fmt` and `lim expand`
    (AM-20.1), the seven-target fuzz inventory (AM-23.2), ADR-0020's provenance
    rule and the three M02 crash points. This ADR records that order instead of
    hiding it.
  - AM-17.2 keeps two texts under one ID. Readers need this ADR's labels.
  - S0 cannot exit until Brian has ruled on every Table B row (ADR-0023 §8).
  - Where amendments to M17.5 and M17.9 are recorded stays open until Brian
    decides.
- **Follow-ups:**
  - Add this ADR to `docs/adr/README.md` as proposed, and mark it accepted
    after Brian's decision.
  - In the commit that records Brian's acceptance, replace the ledger's status
    paragraph as above.
  - Point M17.md's "Amendments awaiting ratification" list at this ADR.
  - After Brian's ruling on AM-23.2, record its text in M23.md's
    **Amendments** section (`docs/execution/00-protocol.md` §2 step 2).
  - After Brian's ruling on AM-20.1, record an M20 amendment, in M20's
    **Amendments** section and `docs/execution/phase1-amendments.md`, that
    restates the exit criterion "AM-20.1 is ratified with the suite before
    implementation begins" to match the ruling.
  - The superseding LIM-WAR-0004 being drafted leaves AM-20.1's disposition to
    the Phase 1 amendment ledger at S5's entry. Align it with Brian's ruling
    here.
  - Add status banners to M18–M24 outside their bound clauses (AM-24.1,
    AM-24.2).
  - Before S0 exits, ask Brian whether `same-file` (DG17.4) and `vstd`
    (DG17.5) need ADR-0019 admission ADRs (note A3).
  - Ask Brian (T1) where amendments to M17.5 and M17.9 are recorded once this
    ledger closes.
  - When the superseding LIM-WAR-0001 is recorded, cite this ADR in OBL-003's
    evidence in place of "its closing ADR (still due)".

## Alternatives considered

- **Ratify every record in one table, as ADR-0012 did for M1–M11** — rejected
  because ten rows carry no recorded approval of their text. Ratifying them by
  default would record approvals Brian has not given.
- **Keep the ledger open until the unified pass** — rejected because ADR-0023
  §8 lets no amendment survive a stage exit unratified, and LIM-WAR-0001
  OBL-003 treats an undisposed blocking amendment as a blocker.
- **Carry undecided Table B rows into a later ledger** — rejected because S0's
  exit is the next stage exit, so ADR-0023 §8 needs every ruling before it
  anyway, and the Phase 0 ledger must dispose of every entry in one immutable
  ADR.
- **Revert the amendments ADR-0023 replaces** (AM-17.2's quarantine, AM-17.11's
  freeze, AM-17.20 clauses 1–3) — rejected because real lanes ran under them
  and their evidence stays. ADR-0023 replaces them going forward, which is what
  "ratify as history" records.
- **Back-fill the ledger with the 13 missing M17.md records before closing
  it**, as seven entries were restored to ADR-0008 before ADR-0012 — rejected
  because M17.md already holds their full text, and a second copy can drift,
  as the two AM-17.2 texts show. The tables name where each record lives.
- **Renumber the second AM-17.2** — rejected because accepted ADRs, the SAS and
  commit history cite the number. Labels are enough.
