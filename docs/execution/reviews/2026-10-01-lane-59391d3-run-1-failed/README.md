# HAQP-1 run-1 archive

This is the durable archive of the failed HAQP-1 run launched from signed base
`59391d335ce8e78d276c7ed788f0b7538c89320a` (tree
`8cafa433f3d529126edefbd22e2d8ba3a02d46ef`). The receipt records 594 seconds,
`clean=1`, and `result=fail`. This is not qualification evidence.

Pass 1 reported three verified findings: hostile seed coverage was name-only;
the commute generator selected a blank paragraph separator; and its oracle did
not compare forward and swapped merged results. Pass 2 reported no unresolved
verified findings. The disagreement does not clear the independently verified
pass-1 findings.

The original receipt, both structured/raw reviewer outputs, the pass-1 session,
scope traces, scope rows, and lane parts are preserved here. The two trace
archives were removed at HEAD by S0 held-out fix B20; see the last section.
`SHA256SUMS` records each archived file's digest. Evidence remains bound to the
failed base; it must not be presented as a later run's evidence.

## Trace archives removed (S0 held-out fix B20)

`ci.trace.zst` (sha256
`557c3a5bb396462252c2153d2afc630fb93671c4031bbc11ec90337e3339d1d5`) and
`reviews.trace.zst` (sha256
`cdedcd080889b2096123a558116701591083a76448abc124b4dfe8a356cec2e6`) were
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
