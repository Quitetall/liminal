# Security

Report a suspected vulnerability privately to <briankhanglam@gmail.com>, not
in a public issue. Liminal is pre-release software with no bug bounty, but
every report is read and answered.

What matters most:

- `lim serve` serves files over HTTP, on 127.0.0.1 by default. A request that
  reaches a file outside the site, or a page that runs script it should not,
  is a vulnerability.
- `lim make` and `lim effects run` run the compilers and engines a document
  asks for. `lim run`, and the language server's Run command
  (`liminal.run`), run the code blocks a page marks `run`, as you, with no
  sandbox. `lim build`, `lim serve`, `lim check`, `lim compile`,
  `lim convert`, `lim query`, `lim fmt` and the rest of the language
  server run none of these; at most they read the output `lim run` kept.
  A way to make them do so is a vulnerability.
- Raw HTML in Markdown is passed through, as the CommonMark and GFM
  specifications say. GitHub sanitizes it and `lim` does not: GFM's tag
  filter is not a sanitizer (see
  [Differences from GitHub](docs/guide/github-differences.md)). Do not build
  sites from Markdown you do not trust without reviewing it.
