# Third-party notices

Liminal's own source code and documentation are licensed under the Apache
License 2.0 ([`LICENSE`](LICENSE)).

Two kinds of material in Liminal are not its own, and both stay under their
own licences. This repository does not relicense them under Apache-2.0.

**The crates `lim` is built from.** Their licence texts are in
[`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md), which
`scripts/third_party_licenses.py` writes from `Cargo.lock`. One of them,
syntect, builds themes and syntax definitions by other authors into `lim`;
they are listed [below](#what-syntect-builds-into-lim).

**Files in this repository taken from other projects.** All of them are
listed below:

1. Six files in the CommonMark dialect, the CommonMark and GitHub Flavored
   Markdown specifications' examples, commonmark-extensions' examples and
   the HTML entity table, and the Unicode tables in `liminal-dialect`.
2. 761 fuzz seeds, which are copies of those examples.
3. Two blocks of the default site stylesheet, `crates/liminal-cli/src/site.css`.
4. Eight files of the held-out corpus.

The BLUT cookbook, `integrations/blut-cookbook`, is Liminal's own but is
licensed separately, under the AGPL.

## What syntect builds into `lim`

syntect 5.3.0 (MIT; its licence is in
[`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md)) carries a default
set of themes and syntax definitions, and `lim` loads them
(`crates/liminal-prose/src/highlight.rs`), so they are part of every
`lim`. syntect's tag `v5.3.0` pins the repositories they come from as
submodules, at the commits named below.

- **Themes.**
  - InspiredGitHub, from <https://github.com/sethlopezme/InspiredGitHub.tmtheme>
    (commit `18ddb271179e118cfc2dd83abf88b915b7328a25`). Copyright (c) 2015
    Seth Lopez, under the MIT License:
    [`LICENSES/MIT-InspiredGitHub.txt`](LICENSES/MIT-InspiredGitHub.txt).
  - base16-ocean.dark, base16-ocean.light, base16-eighties.dark and
    base16-mocha.dark, from Spacegray, <https://github.com/kkga/spacegray>
    (commit `2703e93f559e212ef3895edd10d861a4383ce93d`). Copyright (c) 2013
    Gadzhi Kharkharov, under the MIT License:
    [`LICENSES/MIT-spacegray.txt`](LICENSES/MIT-spacegray.txt). Each theme
    names Chris Kempson as its author: they are his Base16 colour schemes,
    Copyright (C) 2012 Chris Kempson, under the MIT License:
    [`LICENSES/MIT-base16-textmate.md`](LICENSES/MIT-base16-textmate.md),
    from <https://github.com/chriskempson/base16-textmate> (commit
    `0e51ddd568bdbe17189ac2a07eb1c5f55727513e`).
  - Solarized (dark) and Solarized (light), from
    <https://github.com/braver/Solarized> (commit
    `bcd6234b4f5f96d3fd27db079268b5757053072a`). Copyright (c) 2016 Koen
    Lageveen, under the MIT License:
    [`LICENSES/MIT-Solarized.txt`](LICENSES/MIT-Solarized.txt).
- **Syntax definitions**, from Sublime Text's default packages,
  <https://github.com/sublimehq/Packages> (commit
  `fa6b8629c95041bf262d4c1dab95c456a0530122`). The repository's licence,
  [`LICENSES/sublimehq-Packages-LICENSE.txt`](LICENSES/sublimehq-Packages-LICENSE.txt),
  lets anyone copy and distribute them, except the files that carry a
  licence of their own. Three do, all under the MIT License:
  - `Rust/`:
    [`LICENSES/MIT-sublimehq-Packages-Rust.txt`](LICENSES/MIT-sublimehq-Packages-Rust.txt),
    upstream's `Rust/LICENSE.txt`, which names no copyright holder.
  - `YAML/YAML.sublime-syntax`: Copyright (c) 2015 FichteFoll.
    [`LICENSES/MIT-sublimehq-Packages-YAML.txt`](LICENSES/MIT-sublimehq-Packages-YAML.txt)
    is the notice at the head of the file.
  - `C#/C#.sublime-syntax`: Copyright (c) 2016 Sublime Text HQ Pty,
    gwenzek, Matthew Winter and Adam Lickel. The file names the MIT
    License by its URL;
    [`LICENSES/MIT-sublimehq-Packages-CSharp.txt`](LICENSES/MIT-sublimehq-Packages-CSharp.txt)
    is the file's notice followed by the MIT License's text.

The other files in `LICENSES/` named after these projects are the
upstream licence files, byte for byte. They were read at the commits named
above on 2026-12-23.

## The CommonMark dialect (`dialects/commonmark`)

### `tests/data/spec-0.31.2.json`

- **Work:** the examples of the *CommonMark Spec*, version 0.31.2
  (2024-01-28), by John MacFarlane.
- **Source:** <https://spec.commonmark.org/0.31.2/spec.json>
- **Licence:** [Creative Commons Attribution-ShareAlike 4.0 International](https://creativecommons.org/licenses/by-sa/4.0/)
  (CC BY-SA 4.0), as stated in the specification's front matter.
- **Changes:** none. The file is the upstream file, byte for byte.

**This file is itself licensed under CC BY-SA 4.0.** It is test data read by
`tests/spec.rs` and is not compiled into the crate. Copies of its examples
are fuzz seeds (see [below](#the-fuzz-seeds-fuzzseeds)); nothing else in
the repository is affected.

### `tests/data/gfm-spec-0.29.json`, `tests/data/gfm-extensions-0.29.json` and `tests/data/gfm-on-commonmark-0.31.2.json`

- **Work:** the examples of the *GitHub Flavored Markdown Spec*, version
  0.29-gfm (2019-04-06), by John MacFarlane and GitHub, Inc.
  (`test/spec.txt`), and of cmark-gfm's *Extensions test* by Yuki Izumi
  (`test/extensions.txt`); and, for the third file, the CommonMark 0.31.2
  examples above.
- **Source:** <https://github.com/github/cmark-gfm>, tag `0.29.0.gfm.14`,
  commit `7fe8904ee31fa24b772ae565c4908b1394850de6`:
  - <https://raw.githubusercontent.com/github/cmark-gfm/0.29.0.gfm.14/test/spec.txt>
    (SHA-256 `7d8e5814befec287ac116786d81ff14e0adc9b13295b4494649e995408fd871c`)
  - <https://raw.githubusercontent.com/github/cmark-gfm/0.29.0.gfm.14/test/extensions.txt>
    (SHA-256 `a2a45e98be9fca95f564f927265a0f63beea6cae5369d1cf4bde44caa51b2a3a`)
- **Licence:** [Creative Commons Attribution-ShareAlike 4.0 International](https://creativecommons.org/licenses/by-sa/4.0/)
  (CC BY-SA 4.0), as stated in the front matter of both files and in
  cmark-gfm's `COPYING`.
- **Changes:** `dialects/commonmark/tools/gfm-spec.py` extracted the
  examples into JSON, the way upstream's `test/spec_tests.py` does (`→`
  becomes a tab), and added to each example the extensions it needs and,
  where it differs from the spec's text, the HTML that cmark-gfm
  0.29.0.gfm.14 writes for it. The third file holds, for the eleven
  CommonMark 0.31.2 examples that the GFM extensions change, cmark-gfm's
  HTML. No example's Markdown or HTML was edited.

**These files are themselves licensed under CC BY-SA 4.0.** They are test
data read by `tests/gfm_spec.rs` and are not compiled into the crate.

### `tests/data/gfmx-cmx-0.2.8.json`

- **Work:** the test examples of *commonmark-extensions* 0.2.8, the
  Markdown extension library pandoc 3.11 uses, by John MacFarlane.
  Copyright 2018-2021 John MacFarlane (the package's `copyright` field);
  the package's `LICENSE` file reads "Copyright Author name here (c)
  2018".
- **Source:** the Hackage package
  <https://hackage.haskell.org/package/commonmark-extensions-0.2.8>,
  `commonmark-extensions-0.2.8.tar.gz` (SHA-256
  `df949d0942dbc133724c38e4035ef77e29a4db679313ce08773e46a534a7d940`),
  files `test/attributes.md`, `test/fenced_divs.md`,
  `test/bracketed_spans.md`, `test/definition_lists.md`, `test/math.md`
  and `test/alerts.md`.
- **Licence:** the BSD 3-Clause License. See
  [`LICENSES/BSD-3-Clause-commonmark-extensions.txt`](LICENSES/BSD-3-Clause-commonmark-extensions.txt),
  upstream's `LICENSE`, byte for byte.
- **Changes:** `dialects/commonmark/tools/gfmx-reference.py` extracted the
  examples' Markdown into JSON, as upstream's tests read them (`→` becomes
  a tab), and added to each pandoc 3.11's reading of it in the normal form
  of `docs/design/superset-plan.md`. Upstream's expected HTML was not
  copied. No example's Markdown was edited.

It is test data read by `tests/gfmx_spec.rs` and `tests/gfmx_reference.rs`
and is not compiled into the crate.

### `src/entities.rs`

- **Work:** the list of HTML named character references, from the HTML
  Living Standard. Copyright © WHATWG (Apple, Google, Mozilla, Microsoft).
- **Source:** <https://html.spec.whatwg.org/entities.json>
- **Licence:** the standard is under CC BY 4.0; portions incorporated into
  source code are under the BSD 3-Clause License. This file is source code,
  so the BSD 3-Clause License applies. See
  [`LICENSES/whatwg-html-LICENSE.txt`](LICENSES/whatwg-html-LICENSE.txt).
- **Changes:** the names ending in a semicolon and their replacement text were
  converted to a sorted Rust array by a script. No entry was edited.

### `crates/liminal-dialect/src/unicode/tables.rs`

- **Work:** Unicode character categories, from the Unicode Character Database
  (Unicode 16.0.0). Copyright © 1991-2026 Unicode, Inc.
- **Source:** the Unicode Character Database, read through Python's
  `unicodedata` module.
- **Licence:** Unicode License v3. See
  [`LICENSES/Unicode-3.0.txt`](LICENSES/Unicode-3.0.txt).
- **Changes:** the code points in categories P, S, Cf and Pc were collected
  into ranges by `crates/liminal-dialect/tools/unicode-tables.py`. This file
  replaces `dialects/commonmark/src/punct.rs`, which held P and S together.

The CommonMark examples and the two tables were checked against upstream on
2026-12-03, the GFM files on 2026-12-10, and the commonmark-extensions
examples on 2026-12-11.

## The fuzz seeds (`fuzz/seeds`)

761 seeds are copies of the examples above: each holds one example's
Markdown, byte for byte. They stay under the licence of the file they come
from:

| Seeds | Examples | Licence |
|---|---|---|
| `markdown/cm-0001` to `markdown/cm-0652` | all 652 of `spec-0.31.2.json`, each under its own number | CC BY-SA 4.0 |
| `markdown/gfm-*` (41) | the examples of `gfm-spec-0.29.json` with the same numbers | CC BY-SA 4.0 |
| `markdown/gfmext-*` (29) | the examples of `gfm-extensions-0.29.json` with the same numbers | CC BY-SA 4.0 |
| `pipeline/commonmark-cm-*`, `pipeline/commonmark-gfm-*`, `pipeline/gfm-cm-*` and `pipeline/gfm-gfm-*` (8) | four of those examples, each after `\x01` and a byte that picks a dialect | CC BY-SA 4.0 |
| `markdown/cmx-*` (31) | 31 of the examples of `gfmx-cmx-0.2.8.json` | BSD 3-Clause; see [`LICENSES/BSD-3-Clause-commonmark-extensions.txt`](LICENSES/BSD-3-Clause-commonmark-extensions.txt) |

The work, source and changes of each are as given for its file above; the
`pipeline/` seeds add the two bytes in front. The seeds are input for
cargo-fuzz and are not compiled into any crate. The other seeds come from
Liminal's own examples, guide and tests, and from fuzz runs.

## The default site stylesheet (`crates/liminal-cli/src/site.css`)

- **MathML layout.** The rules after the comment "MathML layout" are adapted
  from `styles.css` of pulldown-latex 0.8.0 (<https://github.com/carloskiki/pulldown-latex>),
  Copyright 2024 Charles Edward Gagnon, under the MIT License
  ([`LICENSES/MIT-pulldown-latex.txt`](LICENSES/MIT-pulldown-latex.txt)).
  **Changes:** the font faces and the equation-number rules are left out,
  and the selectors drop the MathML namespace prefix.
- **Highlighted code.** The block at the end is written by
  `liminal_prose::theme_css()` from two of the themes that syntect builds
  into `lim` ([above](#what-syntect-builds-into-lim)): InspiredGitHub,
  Copyright (c) 2015 Seth Lopez, and base16-ocean.dark, Chris Kempson's
  Base16 Ocean as Spacegray packages it, Copyright (C) 2012 Chris Kempson
  and Copyright (c) 2013 Gadzhi Kharkharov. All are under the MIT License
  ([`LICENSES/MIT-InspiredGitHub.txt`](LICENSES/MIT-InspiredGitHub.txt),
  [`LICENSES/MIT-base16-textmate.md`](LICENSES/MIT-base16-textmate.md) and
  [`LICENSES/MIT-spacegray.txt`](LICENSES/MIT-spacegray.txt)).
  **Changes:** each text colour is darkened or lightened until it is
  readable on the page's code panel.

## The BLUT cookbook (`integrations/blut-cookbook`)

This crate links BLUT, which is AGPL-3.0, so the crate is AGPL-3.0-only.
[`integrations/blut-cookbook/LICENSE`](integrations/blut-cookbook/LICENSE)
is the licence's text. The crate is its own Cargo workspace; no
Apache-2.0 crate in this repository depends on it, and `lim` does not
link it.

## The held-out corpus

```
conformance/corpora/heldout/v1/import-*.external-file.trace.ndjson.zst
```

The held-out corpus is tracked data that nothing in the build or the tests
reads. None of its eight files is compiled into any Liminal crate. No crate
in this workspace is published (`publish = false`).

## What was changed

The Creative Commons licences below require a statement of changes. Every
file was produced the same way, by `tracegen import`, a trace importer
that this repository no longer has (it is kept at the `archive/governance`
tag):

- It walks the upstream repository's first-parent git history, oldest first,
  optionally restricted to selected file extensions.
- It records the base commit's files as the trace's starting files, and each
  later commit's changed files as events in Liminal's trace NDJSON format.
- It omits files that are not valid UTF-8 and records how many it omitted.
- It records deleted files by path only.
- The result is zstd-compressed.

Provenance for each file is recorded in the `source` field of its trace
header. The text content is otherwise unmodified.

## Files under Creative Commons licences

### `import-hott-book.external-file.trace.ndjson.zst`

- **Work:** *Homotopy Type Theory: Univalent Foundations of Mathematics*, by
  The Univalent Foundations Program, Institute for Advanced Study.
- **Source:** <https://github.com/HoTT/book>
- **Licence:** [Creative Commons Attribution-ShareAlike 3.0 Unported](https://creativecommons.org/licenses/by-sa/3.0/)
  (CC BY-SA 3.0).
- **Changes:** converted as described above.

**This file is itself licensed under CC BY-SA 3.0.** The ShareAlike term
requires it. The rest of the repository is unaffected.

### `import-tldr-pages.external-file.trace.ndjson.zst`

- **Work:** tldr-pages. Copyright © 2014–present the
  [tldr-pages team](https://github.com/orgs/tldr-pages/people) and
  [contributors](https://github.com/tldr-pages/tldr/graphs/contributors).
- **Source:** <https://github.com/tldr-pages/tldr>
- **Licence:** [Creative Commons Attribution 4.0 International](https://creativecommons.org/licenses/by/4.0/)
  (CC BY 4.0). Upstream's `scripts/` directory is under the MIT License.
  See [`LICENSES/tldr-pages-LICENSE.md`](LICENSES/tldr-pages-LICENSE.md).
- **Changes:** converted as described above.

**This file is licensed under CC BY 4.0.** Any upstream `scripts/` content it
contains stays under the MIT License.

## Files under permissive software licences

Each upstream offers a choice of licences. For each one, Liminal chooses the
licence named below and includes its notice, as that licence requires.

| File | Source | Licence chosen | Notice |
|---|---|---|---|
| `import-rust-book…` | <https://github.com/rust-lang/book> | MIT (upstream: MIT OR Apache-2.0) | [`LICENSES/MIT-rust-lang-book.txt`](LICENSES/MIT-rust-lang-book.txt) |
| `import-rust-rfcs…` | <https://github.com/rust-lang/rfcs> | MIT (upstream: MIT OR Apache-2.0) | [`LICENSES/MIT-rust-lang-rfcs.txt`](LICENSES/MIT-rust-lang-rfcs.txt) |
| `import-serde…` | <https://github.com/serde-rs/serde> | MIT (upstream: MIT OR Apache-2.0) | [`LICENSES/MIT-serde.txt`](LICENSES/MIT-serde.txt) |
| `import-ripgrep…` | <https://github.com/BurntSushi/ripgrep> | MIT (upstream: Unlicense OR MIT) | [`LICENSES/MIT-ripgrep.txt`](LICENSES/MIT-ripgrep.txt); Unlicense in [`LICENSES/UNLICENSE-ripgrep.txt`](LICENSES/UNLICENSE-ripgrep.txt) |

Copyright holders, as stated upstream:

- rust-lang/book: Copyright (c) 2010 The Rust Project Developers.
- ripgrep: Copyright (c) 2015 Andrew Gallant.
- rust-lang/rfcs and serde: the upstream MIT files carry no copyright line.
  The notices are included as published.

## Public-domain files

| File | Work | Source |
|---|---|---|
| `import-shakespeare-hamlet…` | *Hamlet*, William Shakespeare. Standard Ebooks edition | <https://github.com/standardebooks/william-shakespeare_hamlet> |
| `import-frankenstein…` | *Frankenstein*, Mary Shelley. Standard Ebooks edition | <https://github.com/standardebooks/mary-shelley_frankenstein> |

Standard Ebooks states that the source texts are believed to be in the United
States public domain. It dedicates its own contributions to the public domain
under [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/). It also
notes that the texts may still be copyrighted in other countries. Its statement
is reproduced in [`LICENSES/standard-ebooks-LICENSE.md`](LICENSES/standard-ebooks-LICENSE.md).
No notice is required.

## How the corpus licences were verified

Each licence for the held-out corpus was read from the upstream repository
on 2026-09-23. The corpus files themselves were not opened: the held-out
corpus is kept unread. The upstream of each file is named in the commit
that added it and in the file's own header.
