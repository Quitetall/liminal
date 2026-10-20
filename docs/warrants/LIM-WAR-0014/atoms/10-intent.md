---
schema: oh.war/atom/v1
warrant_uuid: 01a15899-d281-758d-94e7-b4c260dd2eed
role: intent
jurisdiction: authored
order: 10
classification: internal
---

# Intent

## Problem

`just ci` ties the frozen HAQP packet to the live tree. Four of its checks read HEAD:

- the `inventory` and `canaries` merge gates;
- the durable-surface census, `the_committed_packet_surveys_every_durable_surface_in_tracked_source` in `crates/liminal-xtask/src/haq.rs`;
- the concurrency census, `concurrency_evidence_is_read_from_disk_not_assumed` in the same file.

The packet, `conformance/haqp/packet.json` (`phase1-haqp1-proposed-v2-seven-fuzz`), anchors its 65 mutants at source coordinates in 16 production files, `crates/liminal-cst/src/parser.rs` among them. ADR-0023 rejected keeping packet v2 live: maintaining it on every edit is the per-edit qualification tax ADR-0020 §7 forbids, and it would turn CI red on the first dependency or parser edit.

So the build cannot start while these checks read HEAD. ADR-0024 lets stage S1 begin only once ADR-0023's dormancy step lands. Deleting the instrument is not an option either: ADR-0023 keeps it, dormant, for the unified pass, and its lane, review and campaign evidence is history to keep.

## Desired Outcome

From the dormancy step until the pass-entry ADR fixes the pass's profile, the HAQP instrument is dormant:

- packet v2 is byte-frozen at a pinned baseline, still `proposed`, `unratified`, `not-run`, stage `1a`;
- the `inventory` and `canaries` merge gates, the durable-surface census and the concurrency census verify the pin (commit, tree and packet digest), not HEAD;
- each retargeted check refuses a wrong pin and a tampered baseline, and drift at HEAD does not change its verdict;
- the held-out corpus checks still read HEAD;
- new workspace-wide censuses of durable transitions, concurrency sites and runtime dependencies classify what the build adds, rather than freezing it;
- the production APIs that `haq.rs` calls keep their behaviour, and new behaviour goes alongside them;
- no HAQP lane, standing lane, blind review or packet flip runs, and `just ci` stays green.

A reader can check this without the author: run `just ci` and each negative control; compare packet v2's digest with the pin at any stage exit; and look for qualification runs dated in the dormant period. The only ones allowed are diagnostic dry runs Brian asked for.

## Non-goals

- It qualifies nothing. No verdict of a dormant check is qualification evidence.
- It does not delete, mute or weaken a check, edit packet v2 or its evidence, or flip the packet gate.
- It does not generalize the instrument for the pass. That happens during the use period under LIM-WAR-0016 (LIM-SAS-RQ-026).
- It never reads, lists, hashes or tunes the held-out corpus.

## SAS and Roadmap Traceability

`sas://LIM-SAS-RQ-020`; `roadmap://LIM-PHASE-0/haqp-dormancy`. Contribution is partial: this proposal never claims to fulfill the complete SAS.

The instrument is Phase 0's: the packet is M17.5's, and the dormancy step is stage S0 work. OpenWarrant's roadmap grammar has no stage keyword, so the reference names Phase 0 with a topic slug, as the other program Warrants recorded in S0 do.
