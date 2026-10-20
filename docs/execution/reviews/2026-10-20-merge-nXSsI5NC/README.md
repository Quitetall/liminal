# M17.7 merge-profile receipt

This directory preserves the exact receipt for the `just ci` merge profile
captured by assurance run `nXSsI5NC`. It completes M17.7 under AM-17.21.

- Source commit: `68b629c82ddd54988d24187c7174f7beee3610f8`, the tree that records
  ADR-0024's GO.
- Source tree state: clean (`source_dirty: false`)
- Profile result: passed. All 18 merge gates passed with retries disabled.
- Qualification established: no
- Original receipt: `/home/brianklam/.local/state/liminal/assurance/run.nXSsI5NC/merge/receipt.json`
- SHA-256: `4c5f8f7b4ac46f82dfc6f6f53f41b394df1e9c1fdf21e68030aa3c907a49b536`
- Environment: pandoc 3.10.2 (M10's pin) on `PATH`. The host's system pandoc
  is 3.11.

This receipt records a passing merge profile at the source commit above. It
does not establish HAQP qualification or ratify anything. Under ADR-0023 that
is the unified pass's job.
