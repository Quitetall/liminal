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
  `lean` (or `lean4`), `tessel`, or a language the project's grammars
  define (see [Languages of your own](#languages-of-your-own)), in
  document order. A block whose info string says `ignore` or `nobuild`
  after the language is left out.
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
  file. So is a file in a defined language that has an entry.

`lim make` uses `cc`, `rustc`, and `lean` with its `leanc`. `$CC`, `$RUSTC`
and `$LEAN` choose others. Liminal compiles Tessel and the defined
languages itself, through its IR, with Cranelift. `--backend llvm`
compiles them with LLVM instead, through `clang` (or `$CLANG`). Each step may take ten minutes. `lim make`
prints `built PATH (BYTES bytes; LANGUAGES)` and exits 0, or prints the
step that failed with the compiler's messages and exits 1. `--out`
names the directory to write the program to, the current one by default.

On Windows, `cc` is MinGW's gcc (or `zig cc`, through `$CC`): `lim make`
builds Windows programs with a GNU toolchain, not with MSVC. Their Rust
parts are built for Rust's GNU target, which rustup adds with `rustup
target add x86_64-pc-windows-gnu`.

`examples/program/polyglot.md` in the repository is a program in C, Rust,
Lean and Tessel. Run with `--doc`, it prints its own document.

**Building runs compilers on the document's code, and Lean can run code
while it compiles.** Build only documents you trust, as you would run only
programs you trust.

## Programs of a project

A project can build programs from its files, in place of a document's
blocks. Declare each in `Liminal.toml`:

```toml
[programs.poly]
sources = ["main.c", "quad.tessel", "triple.scale", "twice.rs"]
```

```sh
lim make --out bin
```

```text
built bin/poly (16360 bytes; c, tessel, scale, rust)
```

With no file, `lim make` builds every program of the project at or above
the current directory; given a directory, that project's. A source's
extension says its language: `.c`, `.rs`, `.lean`, `.tessel`, or one a
grammar of `[languages]` claims.

- The files of one language are one unit, joined in the order given, as
  a document's blocks are. A Rust program is one crate, so list every
  Rust file; `mod` does not find others.
- A C file finds `#include "x.h"` beside it.
- Messages name each file and its lines, such as `quad.tessel:3:`.
- The program holds no document: `liminal_document` is empty.

## Building for another machine

`--target` builds a program for another processor or system, named by
its target triple:

```sh
lim make --target aarch64-unknown-linux-gnu -o bin/arm64
lim make --target x86_64-pc-windows-gnu -o bin/windows
```

Liminal compiles for x86-64, ARM64 and RISC-V 64 on Linux, and x86-64 and
ARM64 on macOS and Windows, with either backend, except ARM64 Windows,
which needs `--backend llvm`. The C, and the linking,
need a C compiler for the target. `lim make` uses `$CC` if it is set, or
else the GNU or MinGW compiler named for the target if it is on `PATH`
(`aarch64-linux-gnu-gcc`, `x86_64-w64-mingw32-gcc`), or else
[zig](https://ziglang.org/), as `zig cc -target aarch64-linux-gnu`. Rust
needs the target's standard library: `rustup target add
aarch64-unknown-linux-gnu`. A Windows target is a GNU one, such as
`x86_64-pc-windows-gnu`; `lim make` refuses an MSVC one. Lean is built
for this machine only.

## Languages of your own

A grammar file defines a language: its tokens, its rules, and what each
construct means in Liminal's IR. Name it in `[languages]` (see
[Configuration](config.md#languages)), and its files and code blocks are
read, checked and built as Tessel's are. `dialects/tessel/tessel.grammar`
in the repository is Tessel's own grammar.

A language calls others, and they call it, through the C ABI: an IR
function with `export` is a global symbol, and one with `import` is
defined elsewhere. `examples/languages` in the repository is a project
with a language of its own, Plumb, and a program in C, Tessel, Plumb and
Rust; [Make a language](make-a-language.md) builds one step by step.

## Calls between languages

Liminal reads the code it compiles, so it knows the functions each part
of a program defines and imports. Before `lim make` compiles anything,
and whenever `lim check` checks a project's `[programs]`, it compares
them:

- a call with the wrong number of values is
  [L0143](problems.md#l0143-a-call-across-languages-with-the-wrong-number-of-values-error);
- a call with values of the wrong types, or a function whose value has
  the wrong type, is
  [L0144](problems.md#l0144-a-call-across-languages-with-the-wrong-types-error);
- a function two parts define is
  [L0145](problems.md#l0145-a-function-two-parts-of-a-program-define-error).

```text
polyglot/mean.plumb:5:17: error[L0144]: `steps` is fn(i64) -> i64 at polyglot/steps.tessel:3, but this part imports it as fn(f64) -> f64
```

Liminal does not read C, Rust or Lean. An interface file says what such
a part defines, so that the calls to it are checked too. List it among
the program's sources; it adds no code.

```text
# bridge.iface: what bridge.rs defines.
fn longest(limit: i64) -> i64
fn steps_real(x: f64) -> f64
fn report(value: f64, count: u32)
fn stop(code: i32) -> never
```

Each line is one function: its name, its parameters and their types, and
after `->` the type of its value. A function with no `->` gives no value,
and `-> never` says it does not return. The types are the IR's: `i8` to
`i64`, `u8` to `u64`, `f32`, `f64`, `bool` and `ptr`.

The other way, `lim bindings` declares the functions code Liminal
compiles defines, for the languages that call them:

```sh
lim bindings steps.tessel mean.plumb -o parts.h     # a C header
lim bindings steps.tessel --for rust                # an unsafe extern "C" block
lim bindings steps.tessel --for lean                # @[extern] declarations
```

```c
/* steps.tessel */
int64_t steps(int64_t n);
```

It declares an interface file's functions too, so one interface file can
describe a C library for both Liminal and Rust. Lean cannot declare a
function that gives no value or takes none; `lim bindings` names those
in a comment, to be called through C.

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
   `lim serve`, reads that file. Under each board, the page then shows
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
