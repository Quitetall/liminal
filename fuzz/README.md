# Fuzzing

cargo-fuzz targets for the Liminal pipeline. `fuzz/` is a workspace of its
own, excluded from the main one, so `cargo test --workspace` and CI never
build it.

## Running

You need a nightly toolchain and cargo-fuzz:

```sh
rustup toolchain install nightly --profile minimal
cargo install cargo-fuzz --locked
```

Run a target for a while from its seeds:

```sh
fuzz/run.sh parse_commonmark 600          # ten minutes
fuzz/run.sh math 120 -jobs=2              # more libFuzzer flags after the time
```

`run.sh` picks the target's seeds and input size, and runs
`cargo +nightly fuzz run` with debug assertions on and no sanitizer (the
crates forbid `unsafe`), a 2 GB memory limit and a 20-second limit for one
input. A run grows `fuzz/corpus/TARGET/` and writes what fails to
`fuzz/artifacts/TARGET/`; neither is committed. The first run copies the
workspace's `Cargo.lock` into `fuzz/`, so the fuzzed code builds with the
versions the workspace tests.

To replay or shrink a failure:

```sh
cd fuzz
cargo +nightly fuzz run -a -s none TARGET artifacts/TARGET/crash-…
cargo +nightly fuzz tmin -a -s none TARGET artifacts/TARGET/crash-…
```

A bug found this way gets a regression test in the tests of the crate that
has it, with the shrunk input. A bug left for later is pinned by an ignored
test in `crates/liminal-cli/tests/fuzz_found.rs`, its shrunk input kept in
`fuzz/regressions/TARGET/`, and the target steps around it with a comment
that names the test; drop both with the fix.

## Targets

Every target takes arbitrary bytes; bytes that are not UTF-8 are read with
U+FFFD in their place. Each check is something the code claims in its own
documentation or tests.

| Target | What it runs | What it checks |
|---|---|---|
| `parse_commonmark` | CommonMark, GFM and `gfmx@1` | parse and lower to Human IR, whole and in parts; diagnostics in the text |
| `parse_chess` | PGN and FEN | as above; written the same from parts as whole; read as a stream, the diagnostics of the whole |
| `parse_data` | JSON and CSV | as `parse_commonmark` |
| `parse_org` | Org | as `parse_commonmark` |
| `parse_plaintext` | plain text | as `parse_commonmark` |
| `parse_tessel` | Tessel | as `parse_commonmark`; written the same from parts as whole; written back byte for byte unless `lim convert` would refuse |
| `parse_grammar_documents` | a prose grammar, a grammar of records, and the BibTeX and Fountain grammars (the first byte picks) | as `parse_commonmark`; the graph keeps to the grammar's schemas and renders; records and BibTeX with no diagnostic written back byte for byte |
| `bibliography` | a BibTeX file, a CSL-JSON file, or the text as every field of an entry (the first byte picks) | each entry a CSL item whose `id` is its key, its range the entry; each CSL-JSON item's range its object; every item summarized |
| `cite_format` | citations formatted in a CSL style: the text as a CSL-JSON bibliography whose works are all cited, as a style, or as the text around a cite and its key and language (the first byte picks) | no panic; a citation's HTML for each citation, a `citation` span; every tag one the formatter writes, so text stays text; no `javascript:` link |
| `pipeline` | any dialect to a site page with every `SiteOptions` on | every graph resolves; link places in the HTML in order; no live raw HTML tag GFM filters; the same HTML and diagnostics rendered in parts |
| `convert_roundtrip` | each Markdown dialect to itself and one other, and back | no panic; no live raw HTML read back; where `lim convert` reports no loss, the same HTML read back, and the same text written twice |
| `analyze` | `liminal_workspace::analyze` | every range a slice of the text; line and column round trips; body links in order; anchors are the ids of the rendered page |
| `workspace_ops` | a run of workspace operations (see `src/ops.rs`), Markdown read as GFM or `gfmx@1` | rename edits sorted and in the text; a move keeps the links to the file; the workspace answers as one made at once from the same files |
| `math` | TeX in a `gfmx@1` page, rendered with `SiteOptions::math` | no panic; no script, event handler or `javascript:` URL in the math |
| `query` | a query parsed, run over a few `gfmx@1` pages, and in a `lim-query` block of a page | no panic; the same parse twice; an error's place a slice of the query, with a message and hint; no more than `limit:` found; a block's problem a slice of the page, and its mark in the body at a code block |
| `lsp_session` | a session with `lim lsp` over the in-memory connection: documents opened, changed at any range, saved and closed, and requests at any place (see `src/session.rs`) | no panic; no request left unanswered or answered late; a clean shutdown. No command that starts a program is sent |
| `serve_resolve` | a request path for `lim serve`, against a site with symbolic links out of it | a file served is inside the site and is a file; a redirect is a plain path of printable ASCII, so it cannot leave the site or carry a header |

`pipeline` and `analyze` read `\x01` and a byte that picks a dialect (in
the order `liminal_workspace::dialects` registers them) before the text;
without it they read `gfmx@1` and GFM.

## Seeds

`fuzz/seeds/` holds inputs from the repository's own examples, guide,
spec examples and dialect tests, one a file, by family: `markdown`,
`chess`, `data`, `org`, `text`, `tessel`, `documents`, `bibliography`, `cite`, `tex`, `workspace`, `query`, `lsp`,
`serve`, and `pipeline` (the other dialects behind their selector). A
file named `found-…` is an input a fuzz run or a property test found a
bug with, minimized, kept so that every run tries it again. The held-out conformance corpus is
never used. Keep the directory under 2 MB.

The seeds copied from the spec examples keep those examples' licences:
`markdown/cm-*`, `markdown/gfm-*`, `markdown/gfmext-*` and the `pipeline/`
seeds made from them are CC BY-SA 4.0, and `markdown/cmx-*` are BSD
3-Clause. [`THIRD_PARTY_NOTICES.md`](../THIRD_PARTY_NOTICES.md) lists them
with their sources.

## Not yet fuzzed

`lim serve`'s reading of a request's head (`read_head`), which is not
public; its paths are fuzzed through `serve_resolve`.
