# HAQP-1 run-1 archive (first run under AM-17.20)

This is the durable archive of the failed HAQP-1 run launched on 2026-10-07 from
base `503caee898d9002b5b42fd08dfb0c24c70a15818` (tree
`7134d46ce52cf9a8c9ba572dca41207a6fbdd2a2`). The receipt records 592 seconds,
`clean=1`, and `result=fail`. This is not qualification evidence.

The reviews stage completed. The ci stage then failed in 2 seconds, because
`taplo` was missing from the host (deleted on 2026-10-03 by a LamQuant
self-hosted CI job's `Swatinem/rust-cache` post step; see F-96).

Pass 1 verified five findings, classed under AM-17.20: A02 (S1), A08 (S1), A04
(S3), A09 (S3), A10 (S3). Pass 2 reported none. The run would have failed on
the two S1 findings regardless of the ci stage.

The receipt, both structured and raw reviewer outputs, the pass-1 session,
scope traces, scope rows, and lane parts are preserved here. The two trace
archives were removed at HEAD by S0 held-out fix B20; see the last section.
`SHA256SUMS` records each archived file's digest. This evidence stays bound to
the failed base and must not be presented as a later run's evidence.

## Trace archives removed (S0 held-out fix B20)

`ci.trace.zst` (sha256
`1bb51781f001f5766b35064f590980d3774aaee0bd8af20f7d846ba62fe8ceeb`) and
`reviews.trace.zst` (sha256
`63d1fef49d0712fd0cae7d21806789e1743c39fd392615a157dc397207727f0f`) were
removed from this directory at HEAD in S0, as the held-out fix B20. Their
strace lines record the names and sizes of entries in the locked corpus
`conformance/corpora/heldout/`, and ADR-0023 item 10 and ADR-0028 bar any copy
of those outside the closed list of readers. Brian accepted the removal on
2026-10-24 (held-out walk audit, section 7: "Accept all (Recommended)").

`SHA256SUMS` is unchanged. Its line for each removed file stays as the record
of what was archived, though no file now sits beside it. The bytes remain in
git history before the removing commit. History is not rewritten, because the
dormant pin must stay reachable and force-pushes are not allowed. Do not
restore, decompress or read them.
