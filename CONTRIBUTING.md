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
- Output is deterministic: the same input gives the same bytes. Tests check it.
- A change in behaviour comes with a test that fails without it.
- Never read, list, search or tune against `conformance/corpora/heldout/`. It
  is a held-out test corpus; a tool or test that touches it makes it useless.
- Keep the docs in the plain, short register the README uses.

## Adding a dialect

See "Adding a dialect" in the [README](README.md#adding-a-dialect).

## License

Anything you contribute is licensed as Apache-2.0, like the rest of the
project, unless you say otherwise.
