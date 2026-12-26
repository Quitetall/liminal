# Decisions

One dated line each, newest first. The decision records before 2026-12-22 are
at the `archive/governance` tag (`docs/adr/`).

- 2026-12-25: A site formats each page's citations and bibliography in a
  CSL style with weavon-citeproc 0.3.2 (MIT or Apache-2.0), a port of
  Pandoc's citeproc, pinned exactly with weavon-ast and weavon-core. Its
  private formatting functions are not reachable, so each page runs its
  whole citeproc filter over a document of the page's citations alone, in
  memory, with a deadline of 10 seconds; the HTML is written from the
  result by `liminal-cite` itself, after Pandoc's HTML, with only safe
  link schemes kept. The style is `[cite] style`, read like the partials
  and checked when read (`L0307`), or else weavon's own author-date
  style; the language is `[site] lang`. A note style's notes are a list of
  their own after the footnotes, which keep cmark-gfm's numbers. The
  bibliography goes in the page's `#refs` div, nested so that its list
  role holds only entries, or else at the end. The processor's warnings
  are `L0308`. `lim compile` keeps a citation as written.

- 2026-12-25: A work a citation cites is a CSL item, wherever it is
  written. A new internal crate, `liminal-cite`, converts a BibTeX entry
  to one as Pandoc does (TeX read, names split with their particles, an
  English title in sentence case), written from the biblatex manual and
  Pandoc's output on a fixture, never its code, which is GPL; the fixture
  and Pandoc's CSL-JSON of it are a test, with the few deviations
  listed. A CSL-JSON file is a bibliography when `[cite] bibliography`
  lists it, since JSON alone does not say it is one; one that is not, or
  an item with no `id`, is `L0306`. Each file's items are made when it
  is read, so an edit converts only its own. The CSL processor that will
  format them is weavon-citeproc, chosen over hayagriva, whose
  citationberg fails `cargo deny` on quick-xml 0.38.

- 2026-12-24: Citations are pandoc Markdown's bracketed form,
  `[see @knuth84, p. 3; -@sicp]`, in `gfmx@1` only; `@name` alone stays
  text, as a GitHub mention does. A `citation` holds its text as written,
  on one line, and a `cite` for each work (`key`, `prefix`, `suffix`,
  `suppress-author`), in prose@1. Prefixes and suffixes are text as
  written, not inlines, as footnote labels are. The keys are the ids of
  the workspace's BibTeX entries, gathered again when a `.bib` file
  changes; a key none has is `L0305`, its help the closest key by edit
  distance, now shared with the editor's fixes. Until a CSL processor is
  chosen, a citation renders as pandoc renders it without one: a
  `citation` span of its keys holding its text.

- 2026-12-24: BibTeX (`bibtex@1`) and Fountain (`fountain@1`) are grammar
  files `lim` carries, as interface files are: languages added with no Rust
  of their own. A BibTeX entry is a record whose id is its key, whose
  class is its type (a class says what a node is, and BibTeX has a `type`
  field of its own) and whose pairs are its fields, so a page links to
  `refs.bib#key` and `lim query` finds entries as the `record` kind; a
  screenplay is prose, its title its heading. To read them well the
  parser remembers, for each item, the rules that failed where they
  failed, so emphasis that may hold emphasis is not tried again for each
  way the text around it was read (twenty marks that never closed once
  took a line past its budget); templates gained `(@trim V "chars")`, for
  Fountain's scene numbers, and `(@words V)`, for BibTeX's white space;
  and the white space between a language's own items renders as nothing.

- 2026-12-24: A grammar file can make documents: after `->`, a template
  says what a construct is in the graph. With `schema prose` it makes
  `prose@1` kinds, so its files render, convert and are queried as
  Markdown's are; any other kind is the language's own, holds the text it
  was read from, and writes it back unchanged. A grammar does not make raw
  HTML, front matter or footnotes, whose meaning only their own dialects
  know. Writing a document language back from a graph of prose is not
  done: its files are written as Markdown or Org instead.

- 2026-12-24: `lim check` does only the work a problem can come of. It
  renders a page only if a backend says the page may warn (today, TeX
  math), and reads a JSON or CSV file over 256 KiB only for its
  diagnostics, with the document as its one node. Its problems are a
  build's: a fuzz target checks that on every input. The large files are
  parsed by their dialect's own parser, not a second streaming one, so the
  diagnostics are the same by construction; a page is at most 8 MiB.
- 2026-12-24: Node and relation ids stay UUIDv5, computed with RustCrypto's
  `sha1` (MIT OR Apache-2.0), which uses the CPU's SHA instructions where
  it has them: `uuid`'s portable SHA-1 was 13 to 17% of compiling a large
  page. The ids are the same; `uuid`'s own v5 is used only by the test that
  compares the two.
- 2026-12-24: The road to 1.0 ([`roadmap.md`](roadmap.md)) brings in all
  of the v4 specification, breadth first and integration second. The
  breadth bands come in this order: writing domains (0.4), media (0.5),
  history and sync (0.6), AI and plugins (0.7), and clients (0.8).
- 2026-12-24: Liminal's own clients are one web app with the core
  compiled to Wasm, for desktop, phone and tablet. A native wrapper comes
  only if one is needed.
- 2026-12-24: Ownership (v4 Jurisdiction) grows as it is needed: in the
  breadth releases each domain declares a simple owner and how it merges.
  The crash-safe repair protocol returns in integration, when sync and
  the clients write across owners.
- 2026-12-24: Work on languages of your own continues in every release,
  beside the breadth bands.
- 2026-12-24: `lim check` and `lim query` read a directory git tracks files
  in, with no `[site]` table, by a repository's rules, as GitHub shows it:
  only tracked files, tracked dot-files included; a link to any tracked path
  is good; tracked symbolic links name what they lead to inside the root.
  `lim build` and `lim serve` read a site. The list comes from
  `git ls-files`, run with no file system monitor and no repository but the
  root's.
- 2026-12-23: `THIRD_PARTY_LICENSES.md` holds the licence files of every
  crate `lim` links, written by `scripts/third_party_licenses.py` from
  `cargo metadata`, committed, checked in CI and shipped in every archive
  and AUR package.
- 2026-12-23: The Zed extension's id is `liminal-lsp`, as Zed asks of an
  extension that only provides a language server.
- 2026-12-23: The guide is published to GitHub Pages by `pages.yml`, with
  GitHub Actions as the Pages source.
- 2026-12-23: Liminal compiles code through its own semantic IR
  (`liminal-ir`): typed, expression-oriented, 64-bit targets only, with an
  s-expression text form (`.lir`). Its checker's output is the one contract
  every backend reads.
- 2026-12-23: Languages can be defined in grammar files (`liminal-grammar`),
  read at run time by a recursion-free parsing machine, so a new language
  needs no rebuild of `lim`. Token patterns use `regex-automata` (already in
  the build through syntect), with size limits on each pattern.
- 2026-12-23: A grammar's templates write names as atoms and the names its
  users wrote as `|name|`; only atoms reach the private names of the
  language's runtime, so a program may name its own things freely.
- 2026-12-23: Grammar nesting counts rules that make nodes, operator tables
  and operators applied, up to 512 levels; hidden rules (`_name`) are parts
  of the rule they are in.
- 2026-12-23: Interface files are a language written as a grammar file
  (`interface@1`, `.iface`), carried by `lim`: each line gives a function
  another language defines and its IR types, as the IR's `provide`. Liminal
  reads no C, Rust or Lean to learn their functions.
- 2026-12-23: The functions a program's parts share are checked before
  anything is compiled, by one check generic over parts
  (`liminal_workspace::interop`): `lim make` gives it the parts it reads,
  one for each language; the workspace gives it each file of a
  `[programs]` entry, so `lim check` and the editor report the same
  problems (L0143 to L0145), at the name.
- 2026-12-23: A grammar needs no marks for definitions, references or
  scopes: the IR's checker resolves every name its templates make, at its
  place in the file, and the workspace keeps those for the language
  server.
- 2026-12-23: `lim bindings` writes C, Rust and Lean declarations of what
  code Liminal compiles exports. Lean declarations stop at what
  `@[extern]` can say: a function that gives no value or takes none is
  named in a comment instead of declared wrongly.
- 2026-12-23: `lim make --target` links with the C compiler the user has
  for the target (`$CC`, a GNU or MinGW cross compiler named for it, or
  `zig cc`) rather than carrying a linker or C library; Lean parts are
  refused when cross-building.
- 2026-12-23: The second toy language, Plumb (real numbers, in words), is
  an example (`examples/languages`), not a dialect `lim` carries: a
  language of a project's own is the case it shows.
- 2026-12-23: Cranelift 0.139 compiles Liminal's IR to object files inside
  `lim` (cranelift-codegen, -frontend, -module, -object; Apache-2.0 WITH
  LLVM-exception), for x86-64, ARM64 and RISC-V 64: ELF, Mach-O, and COFF
  for x86-64 only, since cranelift-object cannot write ARM64 COFF. The
  remainder of the smallest integer by -1 traps, as its quotient does. A
  float remainder calls C's `fmod`, so programs link with `-lm` on Linux.
- 2026-12-22: Fuzzing uses cargo-fuzz on nightly, with libfuzzer-sys only
  in `fuzz/`, a workspace of its own outside the main one; CI runs each
  target two minutes a week, optionally. Seeds come from the repository's
  own examples, docs and spec tests, never the held-out corpus.
- 2026-12-22: `lim completions` and the manual pages (`lim man`, which the
  release workflow runs) are written by clap_complete 4.6 and clap_mangen
  0.3 (which brings roff 1; all MIT or Apache-2.0), each checked by `cargo
  deny`. `lim fmt` is `lim convert` to the file's own dialect, written in
  place only when nothing is lost.
- 2026-12-22: `lim lsp` is built on lsp-server 0.10 and lsp-types 0.97 (which
  bring crossbeam-channel, fluent-uri and log), each checked by `cargo deny`.
- 2026-12-22: `lim build` copies what no dialect claims as it is, and reads
  only claimed files (or `[build] pages`) as pages, at most 8 MiB each. This
  reverses PR #23, which made unclaimed UTF-8 files text pages: a tree of
  large generated files ran out of memory.
- 2026-12-22: A site's settings live in `Liminal.toml`; the command line wins
  over them. A `Liminal.toml` is untrusted input, since a cloned repository
  carries its own: with `DIR` given only `DIR/Liminal.toml` is read; without
  it the search goes up from the current directory, stopping below home and
  at a file system boundary; on Unix a file others may write is refused; and
  `[build] out` must stay inside the root. It is read with `toml` 1 (parsing
  only, no serde), whose spans place each problem at its key; the unused
  `toml` 0.8 entry is gone. Keys for later work (`base_url`, `lang`, `nav`,
  `scripts`, `classes`) are read and kept now.
- 2026-12-22: syntect 5.3 (MIT, `default-fancy`: pure Rust, no Oniguruma)
  highlights code in built sites, with classes and generated light and dark
  themes; it is the maintained Rust highlighter with Sublime syntaxes, and
  passes `cargo deny`.
- 2026-12-22: pulldown-latex 0.8 (MIT, no dependencies) writes site math as
  MathML at build time. Over 40 expressions it rendered 33 of 33 well-formed
  ones right and refused 7 of 7 malformed; latex2mathml 0.2.3 (MIT, last
  release 2020) rendered 22 right and accepted 4 malformed, 3 of them with
  "[PARSE ERROR]" in its MathML. Both pass `cargo deny`.
- 2026-12-22: Liminal is "a compiler for your own writing": plain files in the
  editor you use, checked as you type, built into sites, programs and other
  formats. Next: diagnostics with positions, an incremental workspace, `lim
  lsp` with Zed and Neovim support, site and CLI polish, `lim query`, `lim
  run`, then 0.2.0.
- 2026-12-22: The governance and qualification process (stages, HAQ
  qualification, assurance catalog, formal bootstrap, Phase -1 toy gates) is
  retired and archived at `archive/governance`. CI runs formatting, clippy,
  tests on three platforms, docs and `cargo deny`.
- 2026-12-22: Built pages may load small scripts that `lim` ships (search,
  copy buttons); nothing loads from the network, and `--no-scripts` turns
  them off.
- 2026-12-22: Crates allowed for the next work, each checked by `cargo deny`
  before it lands: lsp-server and lsp-types (the language server), syntect
  with `default-fancy` (highlighting), a TeX to MathML crate (math),
  clap_complete and clap_mangen (completions and man page).
- 2026-12-22: The workspace tracks stable Rust; `rust-version` follows it.
- 2026-12-22: Version 0.1.0 prepared; the first published release will be
  0.2.0.
- 2026-12-20: syn 3 replaces syn 2 (it was pinned for a tool now archived).
- 2026-11-13: CommonMark first; a dialect is a schema translated into the
  graph. GFM is the default for `.md`; `gfmx@1` is the superset.
- 2026-11-13: BLUT (AGPL-3.0, a separate project) runs effects. Liminal and
  BLUT share only files: requests, plans and receipts.
- Apache-2.0, single license.
