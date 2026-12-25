# Liminal

Liminal is a compiler for your own writing. You keep notes as plain files,
in the editor you already use. Its command, `lim`, reads the folder into
one graph, checks it the way a compiler checks code, and builds it into a
static site that is quick to load, searchable and accessible.

It reads Markdown (GitHub Flavored, strict CommonMark, or a superset with
attributes, math, alerts and citations), Org, plain text, CSV and JSON, chess games
and positions (PGN and FEN), BibTeX, Fountain screenplays, and Tessel
programs. `lim dialects` lists them.

Under the writing is a compiler for languages. A language is one grammar
file, which `lim` reads when it starts: no build. Its files are checked
as you type, in your editor, and compiled through Liminal's own IR with
Cranelift or LLVM, into one program with C, Rust and Lean, for this
machine or another. The calls between the languages are checked before
anything is compiled.

**Status: pre-alpha.** Version 0.3.0 is the latest release. The JSON
outputs, the problem codes and the grammar file format may still change.
[`docs/roadmap.md`](docs/roadmap.md) says what comes next, up to 1.0.

## What it does today

- **`lim check`** reports broken links, `#fragments` that match nothing,
  ids given twice, illegal chess moves and files that do not read, each at
  its file, line and column, with what to do about it. It exits 4 on an
  error, so a CI job can stop on it.
- **`lim build`** writes a site: one page per file, with a sidebar, a
  contents list, the pages that link to it, and search that runs in the
  browser with no server. Code is highlighted, math is MathML, chess games
  are boards and CSV files are tables. Pages follow the reader's light or
  dark setting, work on phones and print without the frame. Each has a
  skip link, and chess boards are labelled for screen readers.
- **`lim serve`** builds the site, serves it on your machine, and reloads
  the page when you save a file.
- **`lim lsp`** is a language server: problems as you type, go to
  definition, backlinks, hover, completion, renaming headings and files,
  and quick fixes.
- **Languages of your own.** A grammar file named in `Liminal.toml`
  defines a language: its tokens, its rules, and what each construct means
  in Liminal's IR. Edit it and save, and its files are read again.
- **`lim make`** builds one program from a document's code blocks, or
  from a project's files, in C, Rust, Lean, Tessel and languages of your
  own, with Cranelift or `--backend llvm`, and `--target` for another
  machine. It first checks that the parts agree on the functions they
  share; interface files describe what C, Rust and Lean define, and
  `lim bindings` declares the other way.
- **And:** `lim fmt` formats Markdown, `lim convert` rewrites a file in
  another format and lists what would be lost, and `lim effects` runs the
  work a document asks for, such as chess analysis by an engine.

Markdown is tested byte for byte against the 652 examples of the
CommonMark 0.31.2 specification, and the 672 examples and 30 extension
tests of GitHub Flavored Markdown, where nine emphasis examples follow
CommonMark 0.31.2 instead. Where a page differs from GitHub's own
rendering is listed in
[Differences from GitHub](docs/guide/github-differences.md).

## Install

Each [GitHub release](https://github.com/Quitetall/liminal/releases) has
`lim` built for Linux (x86-64 and ARM64), macOS (Apple silicon and
Intel) and Windows (x86-64). On Arch Linux, `packaging/aur/liminal-bin`
builds a package of the release binary with makepkg.

To build it from source, you need Rust 1.100 or later, which
[rustup](https://rustup.rs) installs.

```sh
cargo install --git https://github.com/Quitetall/liminal liminal-cli --locked
lim --version
```

From a clone, run `cargo install --path crates/liminal-cli --locked`.
[Install](docs/guide/install.md) covers each way, with shell completions
and manual pages.

## Five minutes with `lim`

Start a site. `lim init` writes a `Liminal.toml`, an `index.md`, a second
page it links to, and a `.gitignore` for the output, `site/`:

```sh
lim init notes
cd notes
```

Write a note beside `index.md`, as `ideas.md`:

```markdown
# Ideas

- Start from the [first note](notes/first-note.md).
- Plan the [garden](garden.md).
```

Check it:

```sh
lim check
```

```text
ideas.md:4:12: error[L0301]: broken local link to garden.md
  help: fix the path, which is relative to this file (or, with a leading /, to the directory being built), or add the file
1 problem in 1 of 3 files
checked 3 files in 0.01 s
```

Add the missing page and check again:

```sh
printf '# Garden\n\nBeds, paths and a pond.\n' > garden.md
lim check
```

```text
checked 4 files: no problems, in 0.01 s
```

Preview it, then build it:

```sh
lim serve   # open the address it prints; pages reload when you save
lim build   # after Ctrl-C: writes the site to site/
```

To publish it on GitHub Pages, see
[Sites](docs/guide/sites.md#publishing-to-github-pages).

## Examples

- [`examples/notes`](examples/notes): a personal notebook. Daily notes, a
  project with tasks, a decisions log, reading notes with footnotes, a CSV
  reading list, a chess game, some maths, two scripts and an Org file.
  Try `lim serve examples/notes`.
- [`examples/docs-site`](examples/docs-site): documentation for a made-up
  command-line tool, with a base URL, a feed of release notes, its own
  head and footer, and a page for missing addresses.
- [`examples/languages`](examples/languages): a project with a language
  of its own, Plumb, and a program in C, Tessel, Plumb and Rust. Try
  `lim make` there.
- The other directories of `examples/` hold small files in each format,
  for `lim compile` and the tests.

## Editors

- **Zed:** install `integrations/zed` as a dev extension. It runs
  `lim lsp` on Markdown files.
- **Neovim 0.11 or later:** `liminal.nvim`, in `integrations/nvim`, starts
  `lim lsp` for Markdown and Org, and adds `:LimPreview`, `:LimCheck`,
  `:LimQuery` and `:LimRun`.

Any editor with a language server client can run `lim lsp`.
[Editors](docs/guide/editors.md) has the setup for each.

## The guide

The user guide is at <https://quitetall.github.io/liminal/>, built by
`lim` from [`docs/guide`](docs/guide) and checked in CI.

| Page | What it covers |
|---|---|
| [Install](docs/guide/install.md) | Release binaries, Arch Linux, from source, completions |
| [Writing](docs/guide/writing.md) | Markdown flavours, the superset, code, math, chess |
| [Linking](docs/guide/linking.md) | Links, heading ids, footnotes, what `lim check` reports |
| [Sites](docs/guide/sites.md) | `lim build`, front matter, search, styles, `lim serve`, publishing |
| [Editors](docs/guide/editors.md) | Zed, Neovim and other editors |
| [Dialects](docs/guide/dialects.md) | Every format, and converting between them |
| [Queries](docs/guide/query.md) | `lim query`, classes, and query blocks in pages |
| [Running code](docs/guide/run.md) | `lim run`, and code blocks that keep their output |
| [Programs and effects](docs/guide/programs.md) | `lim make`, calls between languages, `lim bindings`, `lim effects` |
| [Make a language](docs/guide/make-a-language.md) | A language of your own, in one grammar file |
| [Settings](docs/guide/config.md) | Every key of `Liminal.toml` |
| [Problems](docs/guide/problems.md) | Every problem code |
| [Differences from GitHub](docs/guide/github-differences.md) | Where a page differs from GitHub's rendering |
| [Command reference](docs/guide/reference.md) | Every command, flag and exit status |

## Working on Liminal

`cargo test --workspace` runs the tests, and `just ci` runs everything CI
runs. [`CONTRIBUTING.md`](CONTRIBUTING.md) has the rules, how a file goes
through `lim`, how to add a dialect, and how each one is tested. Decisions
are recorded one line each in [`docs/decisions.md`](docs/decisions.md).

## License

Apache-2.0; see [`LICENSE`](LICENSE). A few files keep their own
licences, such as the specification examples the tests use, and
`integrations/blut-cookbook` is AGPL-3.0-only because it links BLUT. They
are listed in [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md). The
licences of the crates `lim` is built from are in
[`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md).

Unless you say otherwise, anything you contribute is licensed as
Apache-2.0.
