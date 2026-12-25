# Command reference

```text
lim <COMMAND> [OPTIONS]
```

| Command | What it does |
|---|---|
| [`lim init`](#lim-init) | Start a site in a directory |
| [`lim check`](#lim-check) | Report a directory's problems, and write nothing |
| [`lim query`](#lim-query) | Find headings, tasks, records and nodes with classes or attributes |
| [`lim build`](#lim-build) | Build a directory into a site |
| [`lim serve`](#lim-serve) | Build, serve and rebuild a site on this machine |
| [`lim fmt`](#lim-fmt) | Format Markdown files in place |
| [`lim compile`](#lim-compile) | Compile one file to HTML, or show its tree, IR or graph |
| [`lim convert`](#lim-convert) | Rewrite one file in another dialect |
| [`lim make`](#lim-make) | Build the program a document asks for, or a project's programs |
| [`lim bindings`](#lim-bindings) | Declare the functions code Liminal compiles defines, for C, Rust or Lean |
| [`lim run`](#lim-run) | Run a page's code blocks marked `run`, and keep their output |
| [`lim dialects`](#lim-dialects) | List the dialects |
| [`lim effects`](#lim-effects) | Write or run the work a document calls for |
| [`lim lsp`](#lim-lsp) | Run the language server, for editors |
| [`lim completions`](#lim-completions) | Print shell completions |
| [`lim man`](#manual-pages) | Write the manual pages |

`lim --help` lists the commands and the exit statuses, and `lim help
COMMAND` or `lim COMMAND --help` explains one, with examples. `-h` gives a
shorter summary. `lim --version` prints the version.

`lim build`, `lim serve`, `lim compile`, `lim convert`, `lim make`,
`lim bindings` and `lim man` take `-o PATH` (`--out PATH`): the file or
directory to write to.

## Output options

Every command takes these, before or after its name.

| Option | What it does |
|---|---|
| `--color WHEN` | Colour problems, and the table of `lim query`: `auto` (the default), `always` or `never`. `auto` colours them when standard error (for the table, standard output) is a terminal; `NO_COLOR` turns that off, and `CLICOLOR_FORCE` on. `--color` wins over both |
| `-q`, `--quiet` | Print only problems and errors: no notes, and no line that says what was done |
| `-v`, `--verbose` | Print more: how long each file took to read, resolve and render, slowest first, in `lim check`, `lim build` and `lim serve`; and a crash's full message |
| `--message-format FORMAT` | `human` (the default) or `json` (see [below](#problems-and-message-formats)) |

In colour, a problem's severity and code are red for an error, yellow for
a warning and cyan for a note, and `help:` is dim. In the table of
`lim query`, the headings are bold and the places dim. JSON is never
coloured.

A command that did its work ends with one line on standard error that
says what it did and how long it took:

```text
checked 214 files: no problems, in 0.12 s
built 214 pages, 3 files copied, in 0.41 s → site/
formatted 12 files: 3 changed, in 0.05 s
```

## Site commands

`lim init`, `lim check`, `lim query`, `lim build`, `lim serve` and
`lim fmt` work on a directory.

### `lim init`

```text
lim init [DIR]
```

Writes a commented `Liminal.toml`, which reads Markdown as `gfmx`,
`index.md`, `notes/first-note.md` and a `.gitignore` into `DIR`, or the
current directory, made if need be. If any
of them is there already, it writes nothing, names them and exits 1.

### Options of `check`, `query`, `build` and `serve`

| Option | What it does |
|---|---|
| `DIR` | The directory to read. Without it, the nearest directory at or above the current one that holds a `Liminal.toml`, below your home directory; else the current directory |
| `--config FILE` | Read the settings from `FILE` instead of looking for `Liminal.toml` |
| `--no-config` | Read no settings file |
| `--markdown FLAVOUR`, `--dialect FLAVOUR` | Read `.md` and `.markdown` files as `gfm` (the default), `commonmark` or `gfmx`, or by id, such as `gfmx@1` |
| `--exclude GLOB` | Leave out what the pattern matches. May be given more than once |
| `--style CSS` | Link this stylesheet from every page: a path from `DIR` to a `.css` file in it, or a URL. May be given more than once |
| `--no-default-style` | Leave the built-in stylesheet out |
| `--receipts FILE` | Show the results in this receipts file, which `lim effects run` or BLUT writes (see [Effects](programs.md#effects)) |
| `--drafts` | Build pages whose front matter says `draft: true` too, as `drafts` under `[build]` does |
| `--no-scripts` | Write pages without scripts: no search box, *Copy* buttons or live reload, as `enabled = false` under `[scripts]` does |

A flag wins over the same setting in [`Liminal.toml`](config.md).
`--exclude` and `--style` add to the file's lists. A problem with them,
such as a pattern that matches nothing (a warning) or a stylesheet that is
not there (an error), counts toward exit 4 as any other problem of its
severity does.

### `lim check`

```text
lim check [DIR] [OPTIONS] [--strict]
```

Reads and resolves the directory, reports its problems, and writes
nothing. Exits 4 if any problem is an error, and with `--strict` if any
is a warning too.

A directory git tracks files in, whose settings have no `[site]` table,
is checked as a repository, as GitHub shows it: only the files git
tracks are read, and a link to any path git tracks is good (see
[Repositories](linking.md#repositories)). Any other directory is checked
as the site `lim build` would write, for the problems a build would
find.

It does only the work a problem can come of. A page is rendered only if
it has TeX math, which may not render. A JSON or CSV file longer than
256 KiB is parsed for its mistakes, but its values are not read into the
graph: nothing but its own text can be wrong with it.

### `lim query`

```text
lim query QUERY [DIR] [OPTIONS] [--format FORMAT]
```

Reads the directory as `lim check` does, and writes what `QUERY` finds:
headings, GFM tasks, and nodes an author gave an id, class or attribute.
[Queries](query.md) describes the language. Pages the site leaves out as
drafts are left out unless `--drafts` is given; a repository, read as
`lim check` reads one, has no drafts. Problems in the files are not
reported (`lim check` does that), but those of `Liminal.toml` are.

| Option | What it does |
|---|---|
| `--format table` | A row for each element, under a line of headings: `path:line`, kind, text, classes and attributes, fitted to the terminal's width (`COLUMNS`, else the terminal's own), or 100 columns. Long cells are cut with `…` |
| `--format json` | A JSON array with an object for each element: `file`, `line` and `column` (from 1), `range` (from 0, as in problems), `kind`, `id`, `text`, `classes` and `attributes` |
| `--format paths` | The path of each file with a match, once, in the order of the matches |

Without `--format`, a table on a terminal and paths otherwise, so
`lim query 'class:task' | xargs $EDITOR` opens the files. Paths are given
from the current directory, as problems are. The line after the output
counts what was found, unless `-q` is given:

```text
3 matches in 2 files, in 0.01 s
```

`lim query` exits 0 when it found something, 1 when it found nothing (or
failed to read the directory), and 2 when the query does not parse. That
is reported as [L0804](problems.md#l0804-a-query-that-does-not-parse-error)
at the column of the query that is wrong:

```text
$ lim query 'class:task kind:nope'
<query>:1:17: error[L0804]: `nope` is not a kind
  help: the kinds are heading, task, list-item, paragraph, div, span, code, link, table
  class:task kind:nope
                  ^^^^
```

### `lim build`

```text
lim build [DIR] [OPTIONS] [-o SITE] [--graph] [--strict] [--watch]
```

| Option | What it does |
|---|---|
| `-o SITE`, `--out SITE` | The directory to write the site to. Without it, `out` under `[build]` in `Liminal.toml`. One of the two is needed |
| `--graph` | Also write the merged graph to `SITE/graph.json`, for tools. Its format will change |
| `--strict` | Exit 4 if any error or warning was reported, after writing the site. With `--watch`, mark each build that has one as failing |
| `--watch` | After building, build again whenever a file changes, until stopped. Each build's line starts with the time, as `[14:03:22]` |

See [Sites](sites.md) for what is read and written.

### `lim serve`

```text
lim serve [DIR] [OPTIONS] [-o SITE] [--port PORT] [--host HOST] [--strict] [--open]
```

| Option | What it does |
|---|---|
| `-o SITE`, `--out SITE` | The directory to write the site to. Without it, `out` under `[build]`, else a new temporary directory |
| `--port PORT` | The port, 8000 by default. If it is taken, the next free one of the 19 after it is used |
| `--host HOST` | The address to listen on, `127.0.0.1` by default. With another, such as `0.0.0.0`, other machines can read the site, and `lim serve` says so |
| `--open` | Open the site in the web browser once it is listening |
| `--strict` | Mark each build that has an error or warning as failing |

Builds as `lim build --watch` does, and serves the site over HTTP until
stopped. Pages reload after each build.

### `lim fmt`

```text
lim fmt [PATHS...] [--check] [--config FILE | --no-config] [--markdown FLAVOUR] [--exclude GLOB]
```

Rewrites Markdown files in place, as [`lim convert`](#lim-convert) writes
them in their own dialect. Without `PATHS`, it formats every Markdown page
of the site, found as `lim check` finds it: what `[build] exclude` and
`--exclude` leave out, what `[build] copy` copies as it is, and the output
directory are left alone. A path given is formatted with the settings of
the site it is in, wherever `lim fmt` runs: the nearest `Liminal.toml` in
its directory or a directory above it, looked for as `lim check` looks
from the current directory. A directory given is formatted as that
site's pages are, its patterns matched from the site's root, or from the
directory itself if no `Liminal.toml` is found; a file given is formatted
wherever it is. `--config` and `--no-config` set the settings for every
path. The settings' `[build] markdown`, or `--markdown`, says which
Markdown the files are in.

It writes Markdown one way: `#` headings, `*` and `**` for emphasis,
fenced code blocks, `>` on every line of a quote, tables with `| --- |`
delimiter rows, and `\` for a hard line break. Lists keep their markers,
and links and text are kept as written: punctuation is escaped only where
it would otherwise start syntax, such as a `*` or a `[` in text.

A file is rewritten only if nothing is lost: the emitter reports no loss,
the file was read exactly as written, and the new text renders the same
HTML. Otherwise `lim fmt` names the file and says why, leaves it as it is,
formats the others, and exits 3.

| Option | What it does |
|---|---|
| `--check` | Change nothing. List the files that would change on standard output, and exit 1 if there are any |

## File commands

`FILE` may be `-`, for standard input. Then `--dialect` must name its
dialect. Input must be UTF-8; one leading byte order mark is ignored.

### `lim compile`

```text
lim compile FILE [--to TARGET] [--dialect DIALECT] [-o FILE] [--receipts FILE] [--strict] [--readable]
```

| `--to` | What is written |
|---|---|
| `html` (the default) | An HTML fragment: the body of a page, without `<!DOCTYPE>` or `<meta charset>` |
| `tree` | The syntax tree, one line a node, with source byte ranges |
| `hir` | The Human IR, the form the graph is built from, as JSON |
| `graph` | The graph: nodes, relations and where each came from, as JSON |
| `canonical` | The file in its own dialect, through the graph. Refused with exit 3 if anything would be lost |

A dialect's name after `--to`, such as `gfm`, is a usage error (exit 2)
that says to run `lim convert` instead.

| Option | What it does |
|---|---|
| `--dialect DIALECT` | Read the file as this dialect: an id or an extension from `lim dialects` |
| `-o FILE`, `--out FILE` | Write to this file instead of standard output. Not the source file. `-o -` is standard output |
| `--receipts FILE` | Show the results in this receipts file, which `lim effects run` or BLUT writes (see [Effects](programs.md#effects)) |
| `--strict` | Exit 4 if an error or warning was reported, after writing the output |
| `--readable` | With `--to canonical`: write text that reads naturally. Org only |

### `lim convert`

```text
lim convert FILE --to DIALECT [--dialect DIALECT] [-o FILE] [--accept-loss] [--strict] [--readable]
```

| Option | What it does |
|---|---|
| `--to DIALECT` | The dialect to write: an id or an extension, such as `gfm`, `md` or `pgn`. A compile target such as `html` is refused with a pointer to `lim compile` |
| `--dialect DIALECT` | Read the file as this dialect |
| `-o FILE`, `--out FILE`, `--output FILE` | Write to this file instead of standard output. Not the source file. `-o -` is standard output; `-o ./-` is a file named `-` |
| `--accept-loss` | Write the output even if something is lost |
| `--strict` | Exit 4 if reading the file reported an error or warning, after writing the output. Accepted loss does not count |
| `--readable` | Write text that reads naturally rather than text that reads back exactly. Org only |

`-o` writes the whole text to a temporary file beside the one it names,
then renames it, so the file is never half written. An existing file
keeps its permissions, and a symbolic link is written through. See
[Converting](dialects.md#converting).

### `lim make`

```text
lim make [FILE] [-o DIR] [--dialect DIALECT] [--backend cranelift|llvm] [--target TRIPLE]
```

Builds the program the document `FILE` names into `DIR`, the current
directory by default. With no `FILE`, or a directory, it builds the
`[programs]` of the project there instead. See
[Programs](programs.md#programs-in-documents).

| Option | What it does |
|---|---|
| `--backend cranelift` | Compile code in Tessel and the languages grammars define with Cranelift, inside `lim`. The default |
| `--backend llvm` | Compile it with LLVM, through `clang` (or `$CLANG`): slower to compile, faster code |
| `--target TRIPLE` | Build for another machine, such as `aarch64-unknown-linux-gnu`. See [Programs](programs.md#building-for-another-machine) |

Before it compiles anything, it checks the calls the program's parts make
to one another ([L0143 to L0145](problems.md#l0143-a-call-across-languages-with-the-wrong-number-of-values-error)).

### `lim bindings`

```text
lim bindings FILE... [--for c|rust|lean] [-o FILE]
```

Writes declarations of the functions the files define, for a language
Liminal does not read: a C header (the default), a Rust `unsafe extern
"C"` block, or Lean `@[extern]` declarations. The files are in Tessel or
a language a grammar defines, whose `export` functions are declared, or
interface files (`.iface`), whose functions are. Exits 4 if a file has
problems. See [Calls between languages](programs.md#calls-between-languages).

### `lim run`

```text
lim run FILE [--block NAME]... [--root DIR] [--env NAME]...
```

Runs the code blocks of `FILE` marked `run`, prints what each printed,
and keeps it in `.liminal/receipts/` at the root, where pages show it.

| Option | What it does |
|---|---|
| `--block NAME` | Run only the block with this id, or at this place among the blocks marked `run`. May be repeated |
| `--root DIR` | Keep the output under `DIR`, not the nearest directory with a `Liminal.toml` |
| `--env NAME` | Pass this environment variable on to the blocks too. May be repeated |

Exits 1 if a block exited with a status other than 0, was stopped, or
could not start, and 2 for a name `--block` does not find or that two
blocks share. See [Running code](run.md).

### `lim dialects`

Lists each dialect's id, the extensions it claims and what it is. A name
or extension listed is what `--dialect` takes, and what `lim convert
--to` takes. A file no dialect claims is read as `text@1` by `lim
compile` and `lim convert`; `lim build` copies it as it is. See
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

## Editors and shells

### `lim lsp`

Runs the language server on standard input and output. Your editor starts
it; see [Editors](editors.md).

### `lim completions`

```text
lim completions SHELL
```

Prints a completion script for `bash`, `zsh`, `fish`, `elvish` or
`powershell` to standard output. [Install](install.md#shell-completions)
says where to put it.

### Manual pages

Each release archive has the manual pages in `man/`: `lim.1`, and
`lim-COMMAND.1` for each command. `lim man --out DIR` writes them from the
`lim` you have; without `--out`, it writes them to the current directory.

## Problems and message formats

Problems go to standard error, one a line, with help on an indented line
after it:

```text
ideas.md:4:12: error[L0301]: broken local link to garden.md
  help: fix the path, which is relative to this file (or, with a leading /, to the directory being built), or add the file
1 problem in 1 of 3 files
checked 3 files in 0.01 s
```

The count of files is of the pages and copied files read; `Liminal.toml`
is counted only when a problem is in it. Paths are shown with `/` between
their parts on every system, Windows too, in problems, JSON, query results,
the counts of what `lim convert` loses, and the lines that say what was
read, served or written. A message that passes on an error from the
system, such as a file that cannot be read, may show a path as the system
writes it.

With `--message-format json`, each line of standard error is one JSON
object instead, for editors and CI:

```json
{"type":"problem","file":"ideas.md","line":4,"column":12,"severity":"error","code":"L0301","message":"broken local link to garden.md","help":"fix the path, …","range":{"start":{"byte":72,"line":3,"column":11},"end":{"byte":91,"line":3,"column":30}}}
{"type":"note","message":"1 problem in 1 of 3 files"}
{"type":"note","message":"checked 3 files in 0.01 s"}
```

[Problems](problems.md) explains both formats and lists every code.

## Exit status

| Status | Meaning |
|---|---|
| 0 | Done. Problems on standard error do not change this, except in `lim check` and under `--strict` |
| 1 | Failed: a file could not be read or written, no dialect has that name, `lim init` would overwrite a file, `--readable` was asked of a dialect that has no readable form, or `lim fmt --check` found a file to format. The message says why. And `lim query` found nothing, or a block `lim run` ran failed |
| 2 | The command line is wrong: an unknown option, a missing argument, a value that is not allowed (such as a dialect after `lim compile --to`), `-` without `--dialect`, a query of `lim query` that does not parse, or a block name `lim run --block` does not find |
| 3 | Refused because something would be lost: `lim convert` without `--accept-loss`, `lim compile --to canonical`, or `lim fmt` for a file it left as it is. Nothing is written, except by a streamed PGN or FEN command whose output had passed 16 MiB, which then says the output is incomplete, and by `lim fmt`, which formats the other files |
| 4 | Done, with problems: an error found by `lim check`, or an error or warning under `--strict`, including those of `--exclude` and `--style`. The output is still written |
| 101 | `lim` itself failed. This is a bug: it prints a short message that points to the [issue tracker](https://github.com/Quitetall/liminal/issues). `-v`, or `RUST_BACKTRACE=1`, shows the full message |

A note never changes the exit status. `lim serve` and `lim build --watch`
have no exit status of their own: they run until stopped by a signal, such
as Ctrl-C, and the shell reports that signal (130 for Ctrl-C).
