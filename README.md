# Liminal

Liminal is a compiler for documents. It reads a file in some format, builds a
graph of what the file says, and writes that out as HTML, as JSON, or back in
the original format.

Each format is a *dialect*. Three exist today: CommonMark Markdown, chess games
(PGN) and chess positions (FEN/EPD). A dialect can sit inside another one: a
`pgn` block in a Markdown file is read as a chess game, not as a code block.

**Status: pre-alpha.** It works on the examples below and on the test files
listed under [How it is checked](#how-it-is-checked). Nothing is released, and
the formats of the JSON outputs will change.

## Try it

You need Rust (the version is pinned in `rust-toolchain.toml`).

```sh
cargo build --release -p liminal-cli
alias lim=target/release/lim

lim dialects                                         # what it can read
lim compile examples/commonmark/hello.md             # Markdown to HTML
lim compile examples/chess/opera.pgn --to tree       # a game, move by move
lim compile examples/chess/opera.pgn --to canonical  # the game, tidied
lim compile examples/mixed/chess-note.md > note.html # Markdown with chess in it
lim compile examples/mixed/chess-note.md --to graph  # the graph, as JSON
```

`lim compile FILE` picks the dialect from the file extension. `--dialect NAME`
overrides it. `--to` chooses the output:

| `--to` | What you get |
|---|---|
| `html` (default) | HTML. Chess games and positions get a board diagram |
| `tree` | The syntax tree, one line per node, with source byte ranges |
| `hir` | The intermediate form the graph is built from, as JSON |
| `graph` | The graph: nodes, relations and where each came from, as JSON |
| `canonical` | The file rewritten in its own format's standard form (PGN and FEN only) |

Problems in a file are printed as `path:line:column: message`. A file is never
rejected: an illegal chess move is reported and the rest of the game is still
read.

## Dialects

| Dialect | Files | What it does |
|---|---|---|
| `commonmark@0.31.2` | `.md`, `.markdown` | CommonMark as specified. Passes all 652 examples in the specification |
| `chess.pgn@1` | `.pgn` | Games with tags, comments, annotations and variations. Every move is checked against the rules. An illegal or ambiguous move is reported, never guessed. Chess960 is supported; other variants are read but not checked |
| `chess.fen@1` | `.fen`, `.epd` | One position per line |

In the graph, a chess position is one node however many times it is reached.
Two games in a file that pass through the same position meet at that node, and
so do a game and a FEN block in the same Markdown file.

## Running things

Liminal reads documents. It does not run programs. When a document calls for
work, such as evaluating a chess position with an engine, Liminal writes a
*requests* file, something else does the work and writes a *receipts* file, and
Liminal records the results in the graph.

```sh
lim effects requests examples/chess/positions.fen > requests.json
lim effects run requests.json > receipts.json        # needs `stockfish`
lim compile examples/chess/positions.fen --receipts receipts.json > positions.html
lim compile examples/chess/positions.fen --to graph --receipts receipts.json
```

In the HTML, each board gets the engine's verdict under it, from White's
side: `Stockfish 19, depth 12: +0.32. Best move e4. Line: 1. e4 c5 2. Nf3 …`.
In the graph, each result is a `chess.evaluation` node linked to its position.

`lim effects run` is a small built-in runner for trying this out: one request at
a time, no cache. For real use, run the same work with
[BLUT](https://github.com/Quitetall/blut), a separate project that schedules,
caches and contains it, through the cookbook in
[`integrations/blut-cookbook`](integrations/blut-cookbook):

```sh
lim effects plan examples/chess/positions.fen > plan.json
blut-liminal run-liminal plan.json > receipts.json
```

Running it again comes from BLUT's cache and gives the same receipts. The two
projects only exchange these files; Liminal never links BLUT.

A receipt is used only while the document still asks for exactly that work. If
the position changes, the old result is ignored and reported as out of date.

## Adding a dialect

A dialect is a Rust crate under `dialects/` that implements the traits in
`crates/liminal-dialect`:

1. **Parse.** Turn text into a tree of nodes, each with its byte range in the
   source. Accept any input; report problems instead of failing.
2. **Describe the nodes.** One function, `SyntaxNode::form`, says how each node
   appears in the graph: its kind (`heading`, `chess.move`), its attributes and
   its text. Shared code builds the graph from that.
3. **Render.** Write HTML, and the canonical form if the format has one.
4. **Register it** in `crates/liminal-cli/src/compile.rs`.

Optionally, a node can declare that part of it is written in another dialect
(`embedded`), that it points at a shared node (`links`), or that the document
calls for outside work (`requests`). `dialects/chess` uses all three and is the
shortest complete example.

## How it is checked

- **CommonMark:** the 652 examples of the 0.31.2 specification, byte for byte.
  `dialects/commonmark/tools/cmark-diff.sh` compares the HTML with `cmark`'s
  over a directory of Markdown files. On 8,838 files (this repository's docs,
  another project's, and every `.md` in a local cargo registry) one file
  differed, because of a `cmark` bug with unclosed code spans.
- **Chess:** `dialects/chess/tools/python-chess-diff.py` compares every
  main-line move with python-chess: the notation, the UCI move and the position
  after it. On 167,005 Lichess games (11.1 million moves), including 19,625
  Chess960 games, there were no differences.
- **Tests:** `cargo test -p liminal-commonmark -p liminal-chess -p liminal-dialect -p liminal-effect -p liminal-cli`.

## What is not done

- HTML is written from the syntax tree, not from the graph.
- There is no conversion between formats yet (PGN to Markdown, say).
- Shared nodes are shared within one file, not across files.
- Very deeply nested input can overflow the stack.
- Other formats: plain text, org files, CSV, JSON and the rest are not started.

## The rest of the repository

Liminal began as a larger design: a local-first graph store for notes, documents
and media, with rules for who owns each piece of data and how edits are merged.
That design and the early experiments for it are still here, and they are the
long-term plan. The compiler described above is the part being built now.

| Path | What it is |
|---|---|
| `crates/liminal-dialect` | What a dialect implements |
| `crates/liminal-effect` | The request and receipt files |
| `crates/liminal-cli` | The `lim` command |
| `integrations/blut-cookbook` | The BLUT cookbook that runs effect requests (AGPL-3.0, its own workspace) |
| `crates/liminal-hir`, `liminal-cir` | The intermediate form and the graph builder |
| `dialects/` | `commonmark`, `chess` |
| `examples/` | Small files to try |
| `crates/` (the others) | The graph store, ownership rules ("Jurisdiction") and related experiments |
| `spec/` | The original design documents. `spec/v4/` is kept unedited |
| `docs/` | Decision records, the roadmap and the project's governance records |
| `conformance/`, `verification/`, `benches/`, `fuzz/` | Test suites and tooling for the larger design |
| `domains/`, `backends/`, `integrations/`, `apps/` | Empty; reserved by the original layout |

[`ARCHITECTURE.md`](ARCHITECTURE.md) describes the crates of the larger design.
The [roadmap](docs/roadmap/PRODUCTION_ROADMAP.md) lists its planned stages. The
project's process documents (the specification under `docs/sas/`, the decision
records under `docs/adr/`) are on hold while the compiler is built.

The repository's full check, `just ci`, covers the larger design's test suites
and has not been run on the compiler work.

## License

Apache-2.0; see [`LICENSE`](LICENSE). A few files keep their own licenses,
listed in [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md):

- `dialects/commonmark/tests/data/spec-0.31.2.json`: the CommonMark
  specification's examples, by John MacFarlane, CC BY-SA 4.0.
- `dialects/commonmark/src/entities.rs`: the WHATWG list of HTML entities,
  BSD 3-Clause.
- `dialects/commonmark/src/punct.rs`: Unicode character data, Unicode License v3.
- `integrations/blut-cookbook/`: AGPL-3.0-only, because it links BLUT.
- Eight corpus files under `conformance/corpora/heldout/v1/`.

Unless you say otherwise, anything you contribute is licensed as Apache-2.0.
