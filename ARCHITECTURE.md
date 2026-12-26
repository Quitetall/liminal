# Architecture

Where things live and how a document moves through Liminal.

## The pipeline

```text
text ──parse──▶ syntax tree ──lower──▶ Human IR ──resolve──▶ graph ──▶ HTML, a site,
     (dialect)   (dialect)             (liminal-hir)  (liminal-cir)      text in another
                                                                         dialect, a program
```

1. **Parse.** A dialect (`dialects/*`) reads its text into a syntax tree that
   keeps every byte, behind the `Parsed` trait of `liminal-dialect`.
2. **Lower.** `liminal_dialect::pipeline::lower_parsed` turns the tree into
   Human IR (`liminal-hir`): kinds, attributes, and the byte range each item
   came from.
3. **Resolve.** `liminal_dialect::pipeline::resolve` builds a `DerivedGraph`
   (`liminal-cir`) of nodes and relations (`liminal-graph`) at a basis: the
   names and content hashes of the sources read (`liminal-revision`).
4. **Use the graph.** `GraphView` (`liminal-cir`) walks it. HTML backends
   (`liminal_dialect::html`, `liminal_prose::html`, each dialect's own) render
   it; emitters write it back as text in a dialect, and report what would be
   lost. `lim build`, `lim check`, `lim serve` and `lim lsp` read every
   file of a directory into a `Workspace` (`liminal-workspace`), which
   follows the links between them; `lim build --graph` also merges the
   graphs into one (`liminal_cir::workspace::Merger`).

## Code

```text
grammar file ──load──▶ Grammar ──read──▶ tree ──templates──▶ IR ──check──▶ checked IR ──▶ Cranelift or LLVM ──▶ object
(liminal-grammar)                                         (liminal-ir)                   (liminal-codegen)
```

1. **A language is a grammar file.** `liminal-grammar` loads it at run
   time into a `Grammar`: tokens, rules, and a template for each
   construct. `GrammarDialect` makes it a dialect like any other, so its
   files are parsed, lowered and resolved as above. Tessel's grammar is
   `dialects/tessel/tessel.grammar`; interface files (`interface@1`),
   BibTeX (`bibtex@1`) and Fountain screenplays (`fountain@1`) are
   grammars `lim` carries (`crates/liminal-grammar/languages`).
2. **Read.** A recursion-free parsing machine reads a file into a tree,
   with error recovery; the templates turn the tree into IR (`liminal-ir`),
   an s-expression form whose spans are places in the file.
3. **Check.** `liminal_ir::check` resolves names and types: problems at
   their places in the file, the checked module a backend compiles, and
   every definition and use of a name, which the workspace keeps
   (`liminal_workspace::Code`) for the language server's definition,
   references, hover and outline.
4. **Compile.** `liminal-codegen` compiles the checked module with
   Cranelift, inside `lim`, or writes LLVM IR as text for `clang`. `lim
   make` (`program.rs`) builds each language's parts, checks the functions
   they share (`liminal_workspace::interop`), compiles C, Rust and Lean
   with their own compilers, and links one program.

## Crates

| Crate | Role |
|---|---|
| `liminal-cli` | `lim`: init, check, query, build, serve, fmt, compile, convert, make, bindings, run, dialects, effects, lsp, completions, man. `site/` is the site builder, `serve.rs` and `watch.rs` the preview loop, `program.rs` `lim make`, `native.rs` its backends, `bindings.rs` `lim bindings`, `run.rs` `lim run` |
| `liminal-workspace` | A directory of documents in memory, for the site builder and the language server: which files are pages, `Liminal.toml`, `dialects()` (every dialect `lim` knows), links and problems across files, queries, rename edits, the output `lim run` kept, the names in files of code, and the check of the functions a program's files share |
| `liminal-lsp` | `lim lsp`, the language server, built on `liminal-workspace` |
| `liminal-grammar` | Grammar files: loading, the parsing machine, templates to IR, `GrammarDialect`, the interface-file grammar |
| `liminal-ir` | The semantic IR: its text form, the checker, the checked module backends compile |
| `liminal-codegen` | Backends: Cranelift, and LLVM IR text for `clang`; targets |
| `liminal-dialect` | The `Dialect` trait, the registry, the pipeline, the HTML backend, emitters, streaming, limits |
| `liminal-prose` | `prose@1`, the schema Markdown, Org and plain text share, and its HTML |
| `liminal-cite` | Bibliographies: a BibTeX entry as a CSL item, as Pandoc converts one; CSL-JSON items with where each is written; a work in a few words |
| `liminal-hir` | Human IR and the reserved kind and attribute names |
| `liminal-cir` | Resolving to a graph, node ids, provenance, `GraphView`, workspace merge, debug JSON |
| `liminal-effect` | Requests for outside work and the receipts that come back |
| `liminal-graph` | `Node` and `Relation` |
| `liminal-id` | Ids and content hashes |
| `liminal-revision` | The basis a graph is resolved at |
| `liminal-source` | Source ranges and the source basis |
| `liminal-cst` | The syntax tree of the explicit debug form Human IR reads |
| `liminal-scratch` | Self-deleting temporary directories |
| `dialects/commonmark` | `commonmark@0.31.2`, `gfm@0.29`, `gfmx@1` |
| `dialects/org`, `plaintext`, `data`, `chess`, `tessel` | `org@0.1`; `text@1`; JSON and CSV; PGN and FEN; Tessel, by its grammar file |

## Rules the code keeps

- **Nothing is lost silently.** A conversion that cannot keep something says
  so and refuses without `--accept-loss`.
- **Deterministic output.** The same input gives the same bytes: no time
  stamps, no hash-map order in output.
- **Hostile input is bounded.** Nesting and sizes have limits
  (`liminal_dialect::limits`); every dialect has hostile-input tests that run
  on a 1 MiB stack.
- **Outside work is explicit.** Compilers, engines and code blocks run only
  through `lim make`, `lim effects run`, `lim run` and the language
  server's `liminal.run` command, never while checking, compiling,
  building, serving, querying or formatting.
