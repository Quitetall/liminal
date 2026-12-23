# Contributing

Bug reports, fixes and new dialects are welcome.

## Setup

```sh
rustup show            # installs the toolchain rust-toolchain.toml names
just setup             # cargo-nextest, cargo-deny, taplo, typos
just ci                # everything CI runs
```

## Rules

- `just ci` passes: formatting, clippy with `-D warnings` (pedantic), the
  tests on every platform, the docs, and `cargo deny`.
- Every public item has a doc comment. No `unsafe`.
- A new external crate needs a reason, written as one dated line in
  [`docs/decisions.md`](docs/decisions.md), and must pass `cargo deny`.
  When a change to `Cargo.lock` adds or removes a crate, or changes a
  crate's licence, run `just third-party` and commit the
  `THIRD_PARTY_LICENSES.md` it writes; CI fails until you do.
- Output is deterministic: the same input gives the same bytes. Tests check it.
- A change in behaviour comes with a test that fails without it.
- Never read, list, search or tune against `conformance/corpora/heldout/`. It
  is a held-out test corpus; a tool or test that touches it makes it useless.
- Keep the docs in the plain, short register the README uses.

## The pipeline

Every command goes through the same steps, in
`crates/liminal-dialect/src/pipeline.rs`:

1. **Parse.** The dialect turns the text into a syntax tree whose nodes carry
   their source byte ranges. Parsing never fails; problems are diagnostics.
2. **Lower.** Shared code turns the tree into Human IR, using what the dialect
   says about each node (`form`, `links`, `embedded`). A region in another
   dialect, such as a `pgn` block, is lowered by that dialect and grafted in.
3. **Resolve.** The Human IR becomes the graph: nodes, `contains` relations
   and the dialect's own relations, each with its source range. The document
   node records its dialect (`liminal.dialect`) and path (`liminal.path`).
4. **Write.** HTML is rendered from the graph by the HTML backend of the schema
   that declares each node's kind. Text in a dialect is written from the graph
   by that dialect's emitter. `--to tree`, `hir` and `graph` show the
   intermediate steps.

For HTML, and for a canonical PGN or FEN file, steps 2 to 4 run on one part of
the file at a time, about 32 KiB of it, so that a long file does not need a
graph of all of it in memory. The output is the same.

HTML comes from the graph only; no dialect renders its syntax tree. A code
block whose region was not lowered by another dialect renders as code.

## Adding a dialect

A dialect is a Rust crate under `dialects/` that implements the traits in
`crates/liminal-dialect`. The checklist:

1. **Parser.** Turn text into a tree of nodes, each with its byte range in the
   source. Accept any input; report problems as diagnostics instead of
   failing. Cap nesting at `MAX_NESTING` and read deeper openers as text.
2. **`form`, `links`, `embedded`.** `SyntaxNode::form` says how each node
   appears in the graph: its kind (`heading`, `chess.move`), its attributes
   and its text. `links` points a node at a shared node, such as a chess
   position. `embedded` marks a part written in another dialect. Shared code
   builds the Human IR and the graph from these. Name dialect-only kinds and
   attributes with a prefix and a dot (`chess.move`, `org.todo`); names
   starting `liminal.` are reserved.
3. **`schemas`.** Declare the kinds and attributes the dialect writes, in a
   `Schema` with an HTML backend, or reuse an existing schema such as
   `prose@1`. The first schema renders the dialect's documents.
   `schema::check` tests a graph against it.
4. **Emitter (optional, but every dialect `lim` ships has one).** An `Emitter`
   with a `Coverage` that lists the kinds and attributes it writes. What it
   does not cover is reported as loss.
5. **Register it** in `dialects()`, in
   `crates/liminal-workspace/src/load.rs`, the list of every dialect `lim`
   and the language server read. Add the crate to `[workspace.dependencies]`
   in the root `Cargo.toml` and to `crates/liminal-workspace/Cargo.toml`.

A dialect can also say that a document calls for outside work (`requests`).
`dialects/chess` uses `links`, `embedded` and `requests`;
`dialects/plaintext` is the shortest complete dialect.

## How it is checked

- **CommonMark:** the 652 examples of the 0.31.2 specification, byte for byte.
  `dialects/commonmark/tools/cmark-diff.sh` compares the HTML with `cmark`'s
  over a directory of Markdown files. On 8,838 files (this repository's docs,
  another project's, and every `.md` in a local cargo registry) one file
  differed, because of a `cmark` bug with unclosed code spans.
- **GitHub Flavored Markdown:** the 672 examples of cmark-gfm 0.29.0.gfm.14's
  specification and the 30 of its extension tests, byte for byte, through
  the syntax tree and through the graph (`dialects/commonmark/tests/gfm_spec.rs`).
  The expected HTML is cmark-gfm's with all six extensions, except for nine
  emphasis examples where CommonMark 0.31.2 changed the core; those follow
  0.31.2. Text the GFM emitter writes reads back to the same HTML for every
  example and every CommonMark example (`tests/gfm_roundtrip.rs`), and no
  conversion makes a tag that the tag filter disables live again
  (`tests/gfm_safety.rs`). `dialects/commonmark/tools/gfm-diff.sh` compares
  `lim` with cmark-gfm (front matter stripped) and with `cmark` over a
  directory, and reads the GFM emitter's text back. On 23 December 2026,
  of the 49 Markdown files in this repository's `docs/`, `examples/`,
  `README.md` and `dialects/`, 43 rendered as cmark-gfm renders them and
  48 read back. The other six hold blocks `lim` renders its own way: four
  hold `pgn` or `fen` blocks, drawn as chess boards; one a `tessel` block,
  which the Tessel dialect renders; and one,
  `examples/notes/snippets/scripts.md`, a block marked `run`, shown with
  the output `lim run` kept for it. That output is why this file alone
  does not read back the same: the copy read back has none. On 22
  December 2026, of the 10,766 `.md` files in a local cargo registry,
  10,762 rendered as cmark-gfm renders them and all read back. The other
  four are where `lim` follows CommonMark 0.31.2 or the specification:
  three have a raw HTML line that continues a paragraph lazily, which 0.29
  does not allow, and one meets `cmark`'s unclosed code span bug in a
  table cell.
- **Chess:** `dialects/chess/tools/python-chess-diff.py` compares every
  main-line move with python-chess: the notation, the UCI move and the position
  after it. On 167,005 Lichess games (11.1 million moves), including 19,625
  Chess960 games, there were no differences.
- **Hostile input:** the dialects' `tests/hostile.rs`, and
  `crates/liminal-cli/tests/hostile.rs` for `lim` itself, run nesting 4,000
  to 100,000 levels deep, megabyte lines, NUL and mixed line endings and every
  truncation of the examples through every output, on a 1 MiB stack, twice,
  and check that the two runs agree.
- **Golden output:** `crates/liminal-cli/tests/golden` holds the HTML of
  every per-dialect example, written before HTML moved to the graph;
  `lim compile` still writes those bytes. The two site examples,
  `examples/notes` and `examples/docs-site`, are checked by
  `lim check --strict` in CI instead.
- **Tests:** `cargo test --workspace`, or `just ci` for everything CI runs:
  formatting, clippy, the tests, the docs and `cargo deny`.

## License

Anything you contribute is licensed as Apache-2.0, like the rest of the
project, unless you say otherwise.
