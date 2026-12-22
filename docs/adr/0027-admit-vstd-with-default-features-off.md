# 0027. Admit vstd with its default features off

- **Status:** accepted
- **Date:** 2026-10-20
- **Deciders:** Brian
- **Accepted:** 2026-10-20 by Brian ("accepted", in reply to the request to
  accept ADR-0026 and ADR-0027).
- **Related:** ADR-0019; AM-17.12 and its DG17.5 and DG17.6 supplements
  (`docs/execution/M17.md`); [ADR-0025](0025-close-the-phase-0-amendment-ledger.md)
  note A3; `crates/liminal-xtask/src/vstd_admission.rs`;
  `verification/tool-pins.json`; `verification/bootstrap/README.md`

## Context

ADR-0019 says: "Direct dependency use still requires its own reversible ADR
where it affects implementation." AM-17.12's leaf core made `vstd` a direct
dependency of `liminal-safety`. That crate is `#![no_std]` and declares
`vstd = { version = "=0.0.0-2026-08-30-0159", default-features = false }`.
Brian approved the DG17.5 supplement on 2026-09-14 ("Approve constrained
admission."): default, std and alloc features off; pin or feature drift
rejected; Cargo's resolved source, exact requirement and unified features
checked, and missing or malformed evidence refused; positive and wrong-pin or
wrong-feature controls recorded. The DG17.6 supplement, approved the same day,
keeps those features off. `crates/liminal-xtask/src/vstd_admission.rs`
implements the check.

The formal bootstrap fixture `verification/bootstrap/admission` pins the same
version in its own Cargo workspace, with default features, through
`verification/tool-pins.json` (commit `b08b8ea0`). It is verification tooling
and is not built into any product crate. No ADR admits either use. ADR-0025
(note A3) left the question to Brian, and on 2026-10-20 he chose to record
admission ADRs for `same-file` and `vstd` ("Write admission ADRs
(Recommended)").

## Decision

We admit `vstd` `=0.0.0-2026-08-30-0159` in two places, on DG17.5's terms:

- as a direct dependency of `liminal-safety`, with default features off, so that
  neither `std` nor `alloc` is enabled;
- as a dependency of the formal bootstrap fixture only, pinned through
  `verification/tool-pins.json`.

The repository complies when:

- no other workspace crate depends on `vstd` directly;
- `liminal-safety` keeps `default-features = false` and stays `#![no_std]`;
- the `vstd_admission` check passes on Cargo's resolved metadata, and its
  wrong-pin and wrong-feature controls refuse;
- a change of version, features or using crate comes with a new or amending
  ADR.

This admission records Brian's DG17.5 approval. It establishes no proof, does
not adopt the formal companion, qualifies nothing and authorizes no phase.

**What would falsify or reverse this:** the pinned version cannot be fetched or
built any more; enabling a default, `std` or `alloc` feature becomes necessary;
or the formal companion is retired. Any of these leads to a superseding ADR.

## Consequences

- **Positive:** both uses have the admission record ADR-0019 requires, tied to
  the existing fail-closed check.
- **Negative:** the pin is a dated pre-release version. Its long-term
  availability from crates.io is a standing risk, recorded with the dormant
  baseline's toolchain risks.
- **Follow-ups:** the workspace census added in S0 step 3 reports any new
  direct use; the unified pass reviews the dependency with the rest of the
  workspace.

## Alternatives considered

- **Treat the DG17.5 approval as the admission record** — rejected because
  Brian chose admission ADRs on 2026-10-20, and an amendment supplement is not
  the reversible ADR that ADR-0019 names.
- **Admit only `liminal-safety`'s use** — rejected because the bootstrap fixture
  pins the same crate, and leaving it unrecorded would repeat the gap ADR-0025
  found.

## Notes

- **2026-12-22:** Brian asked to move everything to the latest Rust toolchain.
  The formal bootstrap fixture now pins `vstd` `=0.0.0-2026-12-20-0236`, the
  crates.io release that matches Verus `0.2026.12.20.7c69201` on Rust 1.100.1,
  through `verification/tool-pins.json`. `liminal-safety` still pins
  `=0.0.0-2026-08-30-0159` and `vstd_admission` still checks that version, so
  the two uses no longer share one version. Moving `liminal-safety` needs its
  own amending ADR under this ADR's compliance terms.
