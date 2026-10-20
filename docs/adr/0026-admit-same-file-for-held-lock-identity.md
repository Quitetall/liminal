# 0026. Admit same-file for held store-lock identity

- **Status:** accepted
- **Date:** 2026-10-20
- **Deciders:** Brian
- **Accepted:** 2026-10-20 by Brian ("accepted", in reply to the request to
  accept ADR-0026 and ADR-0027).
- **Related:** ADR-0019; AM-17.12 and its DG17.4 supplement
  (`docs/execution/M17.md`); [ADR-0025](0025-close-the-phase-0-amendment-ledger.md)
  note A3; `docs/execution/reference-maintenance/2026-09-14-dg17-4.md`;
  `verification/dg17-4-verification-2026-09-14.md`

## Context

ADR-0019 says: "Direct dependency use still requires its own reversible ADR
where it affects implementation." AM-17.12's StoreOwner migration made
`same-file` a direct dependency of `liminal-graph`. It is pinned in the
workspace as `same-file = "=1.0.6"` and used in
`crates/liminal-graph/src/store/mod.rs` to compare the identity of the held
store-lock file with the named file, not only the spelling of its path. The
package was already a transitive dependency. Brian approved the DG17.4
supplement on 2026-09-14 ("approval granted, make sure it's recorded and
continue"), conditional on a dependency source audit and before/after
epoch-transaction evidence. The audit and the verification records listed
above meet both conditions.

No ADR admits the dependency. ADR-0025 (note A3) left that question to Brian,
and on 2026-10-20 he chose to record admission ADRs for `same-file` and `vstd`
("Write admission ADRs (Recommended)").

## Decision

We admit `same-file` `=1.0.6` as a direct dependency of `liminal-graph`,
declared once in `[workspace.dependencies]`, for one purpose: comparing the
identity of a held store-lock file with a named file.

The repository complies when:

- `same-file` appears as a direct dependency only of `liminal-graph`, through
  the workspace entry, with the exact requirement `=1.0.6`;
- every use is lock-file identity in `liminal-graph`'s store;
- any other use, or any version change, comes with a new or amending ADR and a
  renewed source audit, as DG17.4 requires ("Future dependency upgrades require
  renewed review").

This admission records Brian's DG17.4 approval and its conditions. It does not
qualify the store, prove lock soundness, extend crash coverage or authorize any
phase.

**What would falsify or reverse this:** a security advisory against the pinned
version; a source audit that finds spawning, unsafe platform behaviour or
undeclared features the DG17.4 audit missed; or a portable standard-library
file-identity API that makes the dependency unnecessary. Any of these leads to
a superseding ADR that removes or replaces it.

## Consequences

- **Positive:** the dependency has the admission record ADR-0019 requires, with
  its pin, purpose and evidence in one place.
- **Negative:** the store's lock identity relies on a third-party crate. On
  Windows it delegates to `winapi-util`, which the DG17.4 audit did not cover;
  Windows lock identity is not qualified.
- **Follow-ups:** the workspace census added in S0 step 3 reports any new
  direct use; the unified pass reviews the dependency with the rest of the
  workspace.

## Alternatives considered

- **Treat the DG17.4 approval as the admission record** — rejected because
  Brian chose admission ADRs on 2026-10-20, and an amendment supplement is not
  the reversible ADR that ADR-0019 names.
- **Compare lock files by path** — rejected by AM-17.12's migration, whose pin
  carries the reason: "compare held store-lock identity, not only path
  spelling".
