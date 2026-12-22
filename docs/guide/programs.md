# Programs and effects

`lim` reads documents. It does not run them, unless you ask with one of
the commands below.

## Programs in documents

````markdown
---
program: hello
---

# Hello

```c
#include <stdio.h>

int main(void) {
    printf("hello\n");
    return 0;
}
```
````

```sh
lim make hello.md --out build
./build/hello
```

```text
built build/hello (16112 bytes; c)
hello
```

`lim make` builds the program a document asks for out of its code blocks,
and links them into one native executable. The program also carries the
document it was built from.

- A Markdown document asks for a program with `program: NAME` in its front
  matter. The name is letters, digits, `-` and `_`.
- Its parts are the fenced blocks whose language is `c`, `rust` (or `rs`),
  `lean` (or `lean4`) or `tessel`, in document order. A block whose info
  string says `ignore` or `nobuild` after the language is left out.
- The blocks of one language are one unit: one C file, one Rust crate, one
  Lean module, one Tessel program.
- They call each other through the C ABI: Rust's
  `#[unsafe(no_mangle)] extern "C"`, Lean's `@[export name]`, and Tessel's
  `export fn` and `extern fn`. One of them defines `main`.
- The document is in the program as `const char liminal_document[]`, with
  its length in `liminal_document_size`. C blocks have both declared, so
  your code can print it.
- A compiler's messages name the document's lines, such as
  `hello.md:9:5`.
- A Tessel file that defines `main` is a program too, named after the
  file.

`lim make` uses `cc`, `rustc`, and `lean` with its `leanc`. `$CC`, `$RUSTC`
and `$LEAN` choose others. Each step may take ten minutes. `lim make`
prints `built PATH (BYTES bytes; LANGUAGES)` and exits 0, or prints the
step that failed with the compiler's messages and exits 1. `--out`
names the directory to write the program to, the current one by default.

`examples/program/polyglot.md` in the repository is a program in C, Rust,
Lean and Tessel. Run with `--doc`, it prints its own document.

**Building runs compilers on the document's code, and Lean can run code
while it compiles.** Build only documents you trust, as you would run only
programs you trust.

## Effects

```sh
lim effects requests positions.fen > requests.json
lim effects run requests.json > receipts.json      # needs stockfish
lim compile positions.fen --receipts receipts.json
```

Some documents call for work that `lim` does not do itself, such as
evaluating a chess position with an engine. That work is an *effect*:

1. `lim effects requests FILE` writes a *requests* file: the work the
   document calls for.
2. Something else does the work and writes a *receipts* file.
3. `--receipts FILE`, on `lim compile`, `lim build`, `lim check` and
   `lim serve`, records the results. Under each board, the page then shows
   the engine's verdict, such as
   `Stockfish 19, depth 12: +0.32. Best move e4.`

`lim effects run` is a small runner for trying this out: one request at a
time, no cache. `--engine` names the UCI engine, `stockfish` by default.
An engine that does not answer within a minute is stopped, and the run
fails.

A receipt is used only while the document still asks for exactly that
work. If a position changes, its old result is ignored and reported as
out of date.

### Building programs as an effect

`lim effects requests` also writes a `program.build` request for a
document that names a program. `lim effects run --build-programs DIR`
builds it into `DIR`. Without that option such a request fails, so a
requests file never runs compilers by surprise.

### Running effects with BLUT

```sh
lim effects plan positions.fen > plan.json
blut-liminal run-liminal plan.json > receipts.json
```

For real use, [BLUT](https://github.com/Quitetall/blut) runs the same work
with scheduling, a cache and containment. `lim effects plan` writes the
work as a BLUT plan. `integrations/blut-cookbook` in the repository holds
the `blut-liminal` runner. A second run comes from BLUT's cache and gives
the same receipts.

## Running code blocks

`lim run` runs code blocks marked `run` and keeps their output as
receipts of kind `code.run`, which pages show under each block. See
[Running code](run.md).
