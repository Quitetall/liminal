# Changelog

All notable changes are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

## [0.3.0] - 2026-12-23

Liminal becomes a compiler for languages as well as for writing: a
language is a grammar file, code compiles through Liminal's own IR, and
one program is built from files in several languages. Pre-alpha: the JSON
outputs, the problem codes and the grammar file format may still change.

### Languages

- Grammar files define languages: tokens, rules read by a parsing machine
  with error recovery, and a template for each construct that says what it
  means in Liminal's IR. `lim` reads them when it starts; nothing is built.
  [Make a language](https://quitetall.github.io/liminal/make-a-language.html)
  makes one step by step.
- `[languages] grammars` in `Liminal.toml` names a project's grammars.
  Their files are read, checked, compiled and shown in the editor as
  Tessel's are, and the language server reads a grammar again when it is
  saved. A grammar with a mistake is L0142.
- Tessel is now a grammar file (`dialects/tessel/tessel.grammar`), with
  the same programs, output and messages.
- In code of these languages the editor offers go to definition (across
  files, for a function another part exports), references, hover and an
  outline, from the names the IR's checker resolves. liminal.nvim starts
  the server for Tessel, interface and grammar files, and for the
  extensions of a project's languages given in its `languages` option.
- `examples/languages`: Plumb, a second language, of real numbers written
  in words, and a program in C, Tessel, Plumb and Rust.

### Compiling

- Liminal's semantic IR (`liminal-ir`): typed, with a checker whose
  problems are placed in the source the IR came from.
- Code is compiled with Cranelift, inside `lim`, or with
  `lim make --backend llvm`, through `clang`.
- `lim make` builds a project's `[programs]`, each from its source files,
  as well as a document's code blocks.
- `lim make --target TRIPLE` builds for another machine: x86-64, ARM64 and
  RISC-V 64 on Linux, and x86-64 and ARM64 on macOS and Windows (ARM64
  Windows with `--backend llvm`), with the C compiler you have for it.
  Windows programs, here or there, are built with a GNU toolchain (MinGW's
  gcc or `zig cc`), and their Rust parts for Rust's GNU target.
- Release archives for Linux ARM64 (`aarch64-unknown-linux-gnu`) and
  Intel macOS (`x86_64-apple-darwin`).

### Calls between languages

- Interface files (`.iface`) describe the functions C, Rust or Lean
  define, with their types.
- Before compiling, and in `lim check` and the editor, the parts of a
  program are checked against one another: a call with the wrong number of
  values is L0143, with the wrong types L0144, and a function two parts
  define L0145.
- `lim bindings` writes a C header, a Rust `extern` block or Lean
  `@[extern]` declarations of the functions code Liminal compiles exports.

### Fixed

- The install guide, README and 0.2.0 notes said the Arch packages were on
  the AUR. They are not yet; the guide says how to build `liminal-bin` from
  `packaging/aur`.

## [0.2.0] - 2026-12-23

The first published release. Version 0.1.0 was prepared and never
published; everything in it is here too. Pre-alpha: the JSON outputs and
the problem codes may still change.

### Writing and checking

- `lim init` starts a site: a `Liminal.toml` that reads Markdown as
  `gfmx`, two linked pages and a `.gitignore`.
- `lim check` reports a directory's problems and writes nothing. Each
  problem has a code (`L0301`), its place (file, line and column, where it
  has one) and, for most codes, a `help:` line that says what to do;
  `docs/guide/problems.md` explains each code.
  `--message-format json` prints the same for scripts and editors. It
  exits 4 when it finds an error.
- `Liminal.toml` (optional) holds the site's title, base URL, language,
  Markdown dialect, exclusions, output directory, styles, scripts,
  navigation order and declared classes. Command-line flags override it,
  and a misspelt section or key gets a "did you mean".
- Links are checked across the whole directory: files, `#fragments` to
  headings and `{#id}`s, footnotes, and links in tables. A fragment that
  misses only by case or by a `.` gets a "did you mean" fix, one that
  misses otherwise is told the ids the page has, and
  `[links] ignore` leaves the links you name unchecked.
- `lim fmt [--check]` formats Markdown in place, with the settings of the
  site each file is in, escaping punctuation only where it would
  otherwise start syntax, and refuses a file it cannot
  format without losing something, such as a footnote definition no
  reference uses yet (L0150, a warning).

### Editors

- `lim lsp`, a language server: problems as you type, go to definition on
  links and footnotes, backlinks as references, hover, completion of paths,
  `#fragments`, footnotes and declared attributes, heading and file rename
  that updates every link, code actions for broken links and missing
  footnotes, outlines, folding, and workspace symbols. Edits are
  re-checked incrementally: under 100 ms on 1,000 files.
- A Zed extension (`integrations/zed`, id `liminal-lsp`) and a Neovim plugin
  (`integrations/nvim`, with a LazyVim spec) with `:LimCheck`,
  `:LimPreview`, `:LimQuery` and `:LimRun`.

### Sites

- `lim build` writes the site. `lim build --watch` and `lim serve`
  rebuild only the pages an edit changes; `lim serve` previews the site
  and reloads pages after each build, and `--open` opens it. `--drafts`
  includes pages marked `draft: true`.
- Pages are accessible (skip link, labelled navigation, breadcrumbs,
  underlined links, scrollable tables), work on phones, and have light and
  dark themes, a sidebar, a table of contents, previous and next links, and
  heading anchors.
- Code is highlighted at build time, in colours that keep a contrast of
  4.5 or more in both themes; TeX math becomes MathML at build time; code
  blocks can have a title. The example sites pass axe-core with no
  violations and score 100 for accessibility in Lighthouse.
- Pages of data and Org are titled from what they hold (an Org
  `#+TITLE:`, a game's event, a JSON `title`) or from the file's name; a
  `404.md` becomes the site's `404.html`; links in raw HTML are checked
  and pointed at pages, as Markdown links are.
- Two files that would write one page (L0402) are reported, and the rest
  of the site is still built.
- A search box over a `search-index.json`, a `404.html`, a `sitemap.xml`
  and `robots.txt` with a base URL, an opt-in Atom feed of dated pages,
  meta descriptions and Open Graph tags, head and footer partials, and a
  cacheable stylesheet. Page JavaScript is optional (`--no-scripts`) and
  never loaded from another site.

### Queries

- `lim query 'class:task attr.status!=done sort:attr.due'` finds headings,
  tasks, and anything given an id, class or attribute, across the
  directory. Output as a table, JSON or paths.
- A ` ```lim-query ` block in a page shows its results as a table in the
  built site, and is rebuilt when they change.
- `[classes.NAME]` in `Liminal.toml` declares a class's attributes, their
  types and allowed values; `lim check` and the editor report the rest
  (L0801 to L0803).

### Running code

- `lim run FILE` runs the code blocks marked `run` (` ```python run `):
  shell, Python, C, Rust, Lean and Tessel. Each block's output is kept in
  `.liminal/receipts/`, shown under the block in the built page, and
  marked stale (L0605) once the block changes.
- Nothing runs during `build`, `serve`, `check` or in the editor; only
  `lim run`, or the editor's run command (`:LimRun` in Neovim, the Run
  lens in Zed with `code_lens` on).
- Blocks run as you, in their page's directory, with a timeout, a cap on
  their output and a clean environment (`--env NAME` passes more); their
  code is written and compiled in a private scratch directory. There is
  no sandbox: run only pages you trust.

### Dialects and other commands

- CommonMark 0.31.2 (all 652 spec examples pass), GFM 0.29 (the default
  for `.md`), and `gfmx`, a superset with attributes, math, alerts and
  definition lists.
- Org mode (a subset), plain text, JSON, CSV, chess games and positions
  (PGN and FEN), and Tessel. A dialect can sit inside another, such as a
  `pgn` block in a Markdown file.
- `lim compile` and `lim convert` (which reports what would be lost and
  refuses unless given `--accept-loss`), `lim make` for programs built
  from code blocks, and `lim effects`.
- Colour (honouring `NO_COLOR`), `--quiet`, shell completions
  (`lim completions`) and manual pages (`lim man`).
- Paths are shown with `/` on every system, Windows included.
- A crash says which file `lim` was reading, and where to report it.
- Every parser, the language server's message handling, `lim fmt`'s
  writer and the paths `lim serve` is asked for are fuzzed on a schedule;
  inputs that once failed are kept as seeds in `fuzz/seeds`.

### Install

- Release archives for Linux (x86-64, glibc 2.34 or later), macOS (Apple
  silicon) and Windows (x86-64), each with the manual pages, the
  completions and the licences, among them `THIRD_PARTY_LICENSES.md` for
  the crates `lim` is built from, and a `SHA256SUMS`.
- `cargo binstall --git https://github.com/Quitetall/liminal liminal-cli`,
  and the Arch Linux packages `liminal` and `liminal-bin` in
  `packaging/aur` (not yet on the AUR).

### Removed

- The governance and qualification machinery of the early prototype
  (tagged `archive/governance`), with its commands: the old `check`,
  `fmt`, `overlays`, `repairs`, `expand` and `jurisdiction`, and the
  global `--workspace` flag.

### Known limits

- Pre-alpha. The formats of the JSON outputs are not stable.
- A 5 MB Markdown file takes about 2.5 s to check or build and about 110
  times its size in memory; in an editor, each edit to it takes about
  1.5 s to show its problems, while hover, completion and other files
  still answer at once.
- A page with code in dozens of languages takes most of a second to
  highlight.
- The language server reads at most 50,000 files, nearest the root
  first.
- GFM differs from cmark-gfm where it follows CommonMark 0.31.2 instead of
  0.29; see `docs/guide/github-differences.md`.
