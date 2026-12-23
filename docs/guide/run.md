# Running code

A code block marked `run` keeps its output. `lim run` runs the block and
keeps what it printed. A built site, `lim compile` and your editor then
show that output under the block. Nothing else in `lim` runs a block.

````markdown
```python run {#tally}
print(sum(range(10)))
```
````

```sh
lim run notes/stats.md
```

## Marking a block

Write `run` after the block's language, in the info string:

````markdown
```sh run
date +%Y
```
````

An id names the block, as in `{#tally}` above. A block with no id is
named by its place among the page's blocks marked `run`: `1`, `2` and so
on. In Org, write `run` after the language too: `#+begin_src sh run`.

`lim run` runs these languages:

| Language | Info string | How it runs |
|---|---|---|
| sh | `sh`, `shell` | `sh FILE` |
| bash | `bash` | `bash FILE` |
| Python | `python`, `python3`, `py` | `python3 FILE` |
| C | `c` | compiled with `cc -O2 -std=gnu11`, or `$CC`, then run |
| Rust | `rust`, `rs` | compiled with `rustc --edition 2024 -O`, or `$RUSTC`, then run |
| Lean | `lean`, `lean4` | `lean --run FILE`, or `$LEAN` |
| Tessel | `tessel` | compiled by Liminal (Cranelift), then linked by `cc` |

A block marked `run` in another language is shown as code, with a warning
([L0606](problems.md#l0606-a-code-block-lim-run-cannot-run-warning)).

## Running blocks

```text
lim run FILE [--block NAME]... [--root DIR] [--env NAME]...
```

`lim run FILE` runs every block of the page marked `run`, one after
another, and prints what each printed. `--block NAME` runs only the block
with that name; give it again to run more. A name two blocks share is
refused, with the lines of both
([L0607](problems.md#l0607-two-code-blocks-marked-run-with-one-name-warning)).

`lim run` exits 1 if a block exited with a status other than 0, was
stopped, or could not start. The output is kept in each case.

In an editor, the Run lens over a block, or `:LimRun` in Neovim, does
the same. See [Editors](editors.md).

## Where output is kept

Output is kept in `.liminal/receipts/` at the root of the workspace: the
directory of the nearest `Liminal.toml` above the page, or else the
current directory if the page is in it, or else the page's directory.
`--root DIR` names another.

Each run writes two small JSON files:

- `.liminal/receipts/ID.json` holds what the block printed, its exit
  status, and the language and `lim` it ran with. `ID` is a hash of the
  block's code, its language and how it runs, so the same code always has
  the same file.
- `.liminal/receipts/blocks/HASH.json` says which of those files the
  block last ran as.

The files are plain text, so you can commit them. A site built by CI then
shows the output without running anything. Running a block again replaces
its old file, unless another block still uses it.

`lim build` leaves `.liminal` out of the site, as it does every
directory whose name starts with a dot.

## What a page shows

Under each block that has run, a page shows:

- what it printed on standard output;
- what it printed on standard error, set apart;
- its exit status, if not 0, or that it was stopped, ended by a signal,
  or did not compile;
- that the output was cut, if it was longer than the limit.

A block whose code changed since it ran still shows its old output,
marked out of date, with a warning
([L0605](problems.md#l0605-a-code-block-that-changed-since-it-was-run-warning)).
Run it again to bring it up to date.

A block that has not run shows nothing under it. Once a workspace has
a `.liminal/receipts` directory, such a block is a warning
([L0601](problems.md#l0601-requests-with-no-receipt-warning)). A
workspace that never ran a block gets no warnings for it.

Kept output is shown as text, never as HTML. A page shows at most 4 MiB
of output in all, and says so if there is more.

## Limits

Each block runs:

- in the directory of its page;
- with standard input empty;
- for at most `[run] timeout` seconds, 30 by default, compiling
  included. A block still running then is stopped. On Linux and macOS,
  so is every process it started;
- keeping at most `[run] max_output` bytes of standard output, and as
  many of standard error, 64 KiB by default. Longer output is cut, and
  ends with a line that says so.

Both are keys of [`[run]`](config.md#run) in `Liminal.toml`.

## The environment

A block, and the compiler that builds it, see only these environment
variables of yours: `PATH`, `HOME`, `USER`, `LOGNAME`, `LANG`,
`LANGUAGE`, `TZ`, `TMPDIR`, every `LC_` variable, and `RUSTUP_HOME`,
`RUSTUP_TOOLCHAIN`, `CARGO_HOME`, `ELAN_HOME` and `SDKROOT`, which the
toolchains need. On Windows they also see the variables programs need to
start, such as `SYSTEMROOT` and `TEMP`, and `INCLUDE`, `LIB` and
`LIBPATH`. Every other variable, such as a token for a cloud service, is
left out.

`--env NAME` passes one more, and `lim run` says which it passes:

```sh
lim run notes/stats.md --env PYTHONPATH
```

Only the command line can do this. `Liminal.toml` cannot, so a page you
did not write cannot read your secrets by asking for them in its
settings.

## Safety

**Running a block runs its code as you, with your files.** There is no
sandbox. Run only pages you trust, as you would run only programs you
trust. A Lean block runs in its page's folder too, so elan uses, and may
download, the toolchain a `lean-toolchain` file there names.

What `lim` does make sure of:

- A block runs only when you run `lim run`, or the Run command of your
  editor. `lim build`, `lim serve`, `lim check`, `lim compile`, `lim
  query`, `lim fmt` and the language server only read kept output.
- Nothing runs before a block to find its tools: `lim` looks for `lean`
  in the folders of `PATH`, and then in `~/.elan/bin`. When `lim make`
  asks a compiler its version, the compiler runs in an empty scratch
  directory with the clean environment, so it reads no `lean-toolchain`
  or `rust-toolchain.toml` of the folder you are in.
- A block's code is written, and compiled, in a private scratch
  directory: in `TMPDIR` if you set it, else in `XDG_RUNTIME_DIR` or
  `~/.cache/liminal/scratch`. The block itself then runs in its page's
  directory, as above.
  A place that sits in a directory other users can write to, such as
  `/tmp`, where a toolchain file could choose the compiler, is passed over
  for the next; `lim run` and `lim make` refuse to run when none of them
  is private.
- The page's text never reaches a shell, except as the code of a `sh` or
  `bash` block. The code goes to a file in a private scratch directory,
  and the file's name goes on the command line.
- Kept output is written whole or not at all, and never through a
  symbolic link.
- Kept output is read as untrusted, since anyone who can write to the
  repository can write it. Files that are too large, or are symbolic
  links, are not read, and each field is cut to the limits above.

## Kept output and effects

The files in `.liminal/receipts` are receipts, in the format
[`lim effects`](programs.md#effects) uses. Each answers a request of kind
`code.run`, and the same problem codes cover them: L0601 for a block not
run, L0602 for one that could not start. The difference is who runs the
work: `lim run` runs it and keeps the receipt where pages find it, so
`--receipts` is not needed.
