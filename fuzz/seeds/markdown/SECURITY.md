# Security

Report a suspected vulnerability privately to <briankhanglam@gmail.com>, not
in a public issue. Liminal is pre-release software with no bug bounty, but
every report is read and answered.

What matters most:

- `lim serve` serves files over HTTP, on 127.0.0.1 by default. A request that
  reaches a file outside the site, or a page that runs script it should not,
  is a vulnerability.
- `lim make` and `lim effects run` run compilers and engines a document asks
  for. They never run during `lim build`, `lim serve` or `lim compile`; a way
  to make them do so is a vulnerability.
- Raw HTML in Markdown is passed through, as GitHub and CommonMark do. Do not
  build sites from Markdown you do not trust without reviewing it.
