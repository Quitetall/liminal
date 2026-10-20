# Phase 1 execution amendments

**Status:** open ledger. Created in stage S0, after the M17.6 GO
([ADR-0024](../adr/0024-phase-0-go-no-go-build-all-phases.md)) under
[ADR-0023](../adr/0023-build-all-phases-first-and-qualify-once.md). It closes the
way `00-protocol.md` §2 closes every phase ledger: one immutable ADR at the
phase's final gate ratifies or reverts every row.

Each entry is `AM-<milestone>.<number> (M<nn>): <one sentence>`, recorded after
the amendment is written into its work order's **Amendments** section
(`00-protocol.md` §2 steps 2–3). Entries are append-only. Under ADR-0023 item 8
an amendment may proceed as proposed under AM-17.16, and none survives a stage
exit unratified: Brian ratifies or reverts each one before the exit of the stage
that records it.

AM-20.1 (M20) and AM-23.2 (M23) were made during Phase 0 and sat in no ledger.
Brian ratified both in [ADR-0025](../adr/0025-close-the-phase-0-amendment-ledger.md),
Table B, on 2026-10-20. Follow-up amendments that his rulings need are recorded
here.

AM-20.2 (M20): read M20's exit criterion "AM-20.1 is ratified with the suite
before implementation begins" as "AM-20.1 is ratified", which ADR-0025 records.
Proposed 2026-10-20 under AM-17.16; awaiting Brian's ratification before stage
S0 exits.
Ratified 2026-10-20 by Brian: "Ratify (Recommended)".
