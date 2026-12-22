# Changelog

All notable changes are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.1.0] - unreleased

First release. Pre-alpha.

### Dialects

- CommonMark 0.31.2. All 652 spec examples pass.
- GFM 0.29, the default for `.md` files.
- `gfmx@1`, a superset of GFM.
- Org mode (a subset), plain text, JSON and CSV.
- Chess: PGN games and FEN positions.
- Tessel.
- A dialect can sit inside another one, for example a `pgn` block in a
  Markdown or Org file.

### Commands

- `lim compile` reads a file and writes its compiled form.
- `lim convert` converts between dialects. It reports what would be lost and
  refuses to write unless given `--accept-loss`.
- `lim build` builds a directory into a site. It checks links, backlinks and
  `#fragment` targets, and takes `--exclude`.
- `lim make` runs programs embedded in documents.
- `lim effects` lists the effects a document would have.
- `lim build --watch` rebuilds when a file changes. `lim serve` also
  serves the site on this machine, and its pages reload after each build.
- Pages have a built-in stylesheet (light and dark), breadcrumbs and a
  sidebar of the pages in their directory. `--style` adds your own CSS;
  `--no-default-style` drops the built-in one.

### Options and exit status

- `--strict` on `lim compile`, `lim convert` and `lim build` makes the command
  exit 4 when it printed any problem.
- Exit codes: 0 done, 1 failed, 2 bad command line, 3 refused because
  something would be lost, 4 done with problems under `--strict`, 101 a bug in
  `lim`.

### Known limits

- Pre-alpha. The formats of the JSON outputs are not stable and will change.
- Large inputs use a lot of memory. Streamed PGN and FEN commands are the
  exception; see the Limits section of the README.
- GFM differs from cmark-gfm where it follows CommonMark 0.31.2 instead of
  0.29.
- The full repository CI gate has not been run on the compiler work.
