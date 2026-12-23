# blut-cookbook-liminal

The [BLUT](https://github.com/Quitetall/blut) cookbook that does the work Liminal
asks for. Liminal reads documents and does not run programs; when a document
calls for work, Liminal writes a plan file, this binary runs it with BLUT, and
Liminal records the results.

```sh
lim effects plan game.pgn > plan.json
blut-liminal run-liminal plan.json > receipts.json
lim compile game.pgn --to graph --receipts receipts.json
```

The two programs share only `plan.json` (a BLUT plan, one node per request)
and `receipts.json` (Liminal's receipts format, version 1). Neither links the
other.

## Stages

| Stage | Args | Does |
|---|---|---|
| `uci_eval` | `fen`, `depth`, `request` | Evaluates a chess position with a UCI engine: one thread, 16 MB hash cleared first, fixed depth. Returns the score, best move and principal variation |

The engine is `stockfish` on `PATH`, or the program in `BLUT_LIMINAL_UCI_ENGINE`.

## Running

Each request runs as its own one-node BLUT plan in one job directory, so each
is cached on its own: running the same plan again recomputes nothing and gives
byte-identical receipts. A request that fails gets a `failed` receipt; the
others still run.

The job directory defaults to `blut-liminal` in your cache directory
(`$XDG_CACHE_HOME` or `~/.cache` on Linux, `~/Library/Caches` on macOS,
`%LOCALAPPDATA%` on Windows); pass `--job-dir DIR` to change it. Every other command (`blut-liminal --help`)
is the ordinary BLUT command line with this cookbook registered.

## Building

This crate is not part of Liminal's Cargo workspace. Its own
`rust-toolchain.toml` follows stable Rust, as the workspace does; BLUT
0.2.0-alpha.2 needs 1.99 or later.

```sh
cd integrations/blut-cookbook
cargo build --release      # the binary lands in the repository's target/
cargo test                 # the engine tests skip when stockfish is missing
```

## License

AGPL-3.0-only (see [`LICENSE`](LICENSE)), because it links BLUT. The rest of the Liminal repository is
Apache-2.0 and does not link this crate.
