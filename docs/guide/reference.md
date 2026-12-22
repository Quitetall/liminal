# Command reference

```text
lim <COMMAND> [OPTIONS]
```

| Command | What it does |
|---|---|
| [`lim init`](#lim-init) | Start a site in a directory |
| [`lim check`](#lim-check) | Report a directory's problems, and write nothing |
| [`lim build`](#lim-build) | Build a directory into a site |
| [`lim serve`](#lim-serve) | Build, serve and rebuild a site on this machine |
| [`lim compile`](#lim-compile) | Compile one file to HTML, or show its tree, IR or graph |
| [`lim convert`](#lim-convert) | Rewrite one file in another dialect |
| [`lim make`](#lim-make) | Build the program a document asks for |
| [`lim dialects`](#lim-dialects) | List the dialects |
| [`lim effects`](#lim-effects) | Write or run the work a document calls for |

`lim --help` lists the commands, and `lim help COMMAND` or
`lim COMMAND --help` explains one. `lim --version` prints the version.
`lim lsp` arrives in 0.2.0; `lim query`, `lim run` and shell completions
are planned.

## Site commands

`lim init`, `lim check`, `lim build` and `lim serve` work on a directory.

### `lim init`

```text
lim init [DIR] [--message-format FORMAT]
```

Writes a commented `Liminal.toml`, `index.md`, `notes/first-note.md` and a
`.gitignore` into `DIR`, or the current directory, made if need be. If any
of them is there already, it writes nothing, names them and exits 1.

### Options of `check`, `build` and `serve`

| Option | What it does |
|---|---|
| `DIR` | The directory to read. Without it, the nearest directory at or above the current one that holds a `Liminal.toml`, below your home directory; else the current directory |
| `--config FILE` | Read the settings from `FILE` instead of looking for `Liminal.toml` |
| `--no-config` | Read no settings file |
| `--markdown FLAVOUR` | Read `.md` and `.markdown` files as `gfm` (the default), `commonmark` or `gfmx` |
| `--exclude GLOB` | Leave out what the pattern matches. May be given more than once |
| `--style CSS` | Link this stylesheet from every page: a path from `DIR` to a `.css` file in it, or a URL. May be given more than once |
| `--no-default-style` | Leave the built-in stylesheet out |
| `--receipts FILE` | Record the results in this receipts file (see [Effects](programs.md#effects)) |
| `--message-format FORMAT` | `human` (the default) or `json` (see [below](#problems-and-message-formats)) |

A flag wins over the same setting in [`Liminal.toml`](config.md).
`--exclude` and `--style` add to the file's lists.

### `lim check`

```text
lim check [DIR] [OPTIONS] [--strict]
```

Reads, resolves and renders the directory as `lim build` does, reports its
problems, and writes nothing. Exits 4 if any problem is an error, and with
`--strict` if any is a warning too.

### `lim build`

```text
lim build [DIR] [OPTIONS] [--out SITE] [--graph] [--strict | --watch]
```

| Option | What it does |
|---|---|
| `--out SITE` | The directory to write the site to. Without it, `out` under `[build]` in `Liminal.toml`. One of the two is needed |
| `--graph` | Also write the merged graph to `SITE/graph.json`, for tools. Its format will change |
| `--strict` | Exit 4 if any error or warning was reported, after writing the site |
| `--watch` | After building, build again whenever a file changes, until interrupted. Not with `--strict` |

See [Sites](sites.md) for what is read and written.

### `lim serve`

```text
lim serve [DIR] [OPTIONS] [--out SITE] [--port PORT] [--host HOST]
```

| Option | What it does |
|---|---|
| `--out SITE` | The directory to write the site to. Without it, `out` under `[build]`, else a new temporary directory |
| `--port PORT` | The port, 8000 by default. If it is taken, the next free one of the 19 after it is used |
| `--host HOST` | The address to listen on, `127.0.0.1` by default |

Builds as `lim build --watch` does, and serves the site over HTTP until
interrupted. Pages reload after each build.

## File commands

`FILE` may be `-`, for standard input. Then `--dialect` must name its
dialect. Input must be UTF-8; one leading byte order mark is ignored.

### `lim compile`

```text
lim compile FILE [--to TARGET] [--dialect DIALECT] [--receipts FILE] [--strict] [--readable] [--message-format FORMAT]
```

| `--to` | What is written to standard output |
|---|---|
| `html` (the default) | An HTML fragment: the body of a page, without `<!DOCTYPE>` or `<meta charset>` |
| `tree` | The syntax tree, one line a node, with source byte ranges |
| `hir` | The Human IR, the form the graph is built from, as JSON |
| `graph` | The graph: nodes, relations and where each came from, as JSON |
| `canonical` | The file in its own dialect, through the graph. Refused with exit 3 if anything would be lost |

| Option | What it does |
|---|---|
| `--dialect DIALECT` | Read the file as this dialect: an id or an extension from `lim dialects` |
| `--receipts FILE` | Record the results in this receipts file |
| `--strict` | Exit 4 if an error or warning was reported, after writing the output |
| `--readable` | With `--to canonical`: write text that reads naturally. Org only |

### `lim convert`

```text
lim convert FILE --to DIALECT [--dialect DIALECT] [--accept-loss] [--strict] [--readable] [-o PATH] [--message-format FORMAT]
```

| Option | What it does |
|---|---|
| `--to DIALECT` | The dialect to write: an id or an extension, such as `commonmark`, `md` or `pgn` |
| `--dialect DIALECT` | Read the file as this dialect |
| `--accept-loss` | Write the output even if something is lost |
| `--strict` | Exit 4 if reading the file reported an error or warning, after writing the output. Accepted loss does not count |
| `--readable` | Write text that reads naturally rather than text that reads back exactly. Org only |
| `-o PATH`, `--output PATH` | Write to this file instead of standard output. Not the source file. `-o -` is standard output; `-o ./-` is a file named `-` |

See [Converting](dialects.md#converting).

### `lim make`

```text
lim make FILE [--out DIR] [--dialect DIALECT]
```

Builds the program the document names into `DIR`, the current directory
by default. See [Programs](programs.md#programs-in-documents).

### `lim dialects`

Lists each dialect's id, the extensions it claims and what it is. See
[Dialects](dialects.md).

### `lim effects`

```text
lim effects requests FILE [--dialect DIALECT]
lim effects plan FILE [--dialect DIALECT]
lim effects run REQUESTS [--engine PROGRAM] [--build-programs DIR]
```

| Command | What it does |
|---|---|
| `requests` | Write the requests file: the work the document calls for |
| `plan` | Write the same work as a BLUT plan |
| `run` | Do the work in a requests file and write the receipts file. `--engine` names the UCI chess engine, `stockfish` by default. `--build-programs DIR` builds `program.build` requests into `DIR`; without it they fail |

Each writes JSON to standard output. See [Effects](programs.md#effects).

## Problems and message formats

Problems go to standard error, one a line, with help on an indented line
after it:

```text
ideas.md:4:12: error[L0301]: broken local link to garden.md
  help: fix the path, which is relative to this file (or, with a leading /, to the directory being built), or add the file
```

With `--message-format json`, each line of standard error is one JSON
object instead, for editors and CI:

```json
{"type":"problem","file":"ideas.md","line":4,"column":12,"severity":"error","code":"L0301","message":"broken local link to garden.md","help":"fix the path, …","range":{"start":{"byte":72,"line":3,"column":11},"end":{"byte":91,"line":3,"column":30}}}
{"type":"note","message":"1 problem in 1 of 4 files"}
```

`--message-format` is an option of `init`, `check`, `build`, `serve`,
`compile` and `convert`. [Problems](problems.md) explains both formats and
lists every code.

## Exit status

| Status | Meaning |
|---|---|
| 0 | Done. Problems on standard error do not change this, except in `lim check` and under `--strict` |
| 1 | Failed: a file could not be read or written, no dialect has that name, `lim init` would overwrite a file, or `--readable` was asked of a dialect that has no readable form. The message says why |
| 2 | The command line is wrong: an unknown option, a missing argument, a value that is not allowed, or `-` without `--dialect` |
| 3 | Refused because something would be lost: `lim convert` without `--accept-loss`, or `lim compile --to canonical`. Nothing is written, except by a streamed PGN or FEN command whose output had passed 16 MiB, which then says the output is incomplete |
| 4 | Done, with problems: an error found by `lim check`, or an error or warning under `--strict`. The output is still written |
| 101 | `lim` itself failed. This is a bug: please report it |

A note never changes the exit status. `lim serve` and `lim build --watch`
run until interrupted.
