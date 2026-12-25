# Liminal

Liminal is a compiler for your own writing. You keep plain files in the
editor you already use: Markdown, Org, plain text, JSON, CSV, chess
games, BibTeX and Fountain screenplays. Its command, `lim`, reads a directory of them into one graph,
checks every link between them, and builds them into a static site.

This guide is a directory of Markdown files too. `lim check` checks it,
and `lim build` builds it into the pages you are reading.

Liminal is pre-alpha. Version 0.2.0 is the first release. The JSON
outputs and the problem codes may still change.

## Quickstart

You need `lim` on your PATH first: see [Install](install.md). Then follow
these five steps.

### 1. Start a site

```sh
lim init notes
cd notes
```

```text
wrote notes/Liminal.toml
wrote notes/index.md
wrote notes/notes/first-note.md
wrote notes/.gitignore
next: `cd notes`, run `lim serve`, then open the address it prints
```

`lim init` writes a settings file, a welcome page, a second page it links
to, and a `.gitignore` for the output directory, `site`. It writes nothing
if any of these files is there already.

### 2. Write a page

Save this as `ideas.md`, beside `index.md`:

```markdown
# Ideas

- Start from the [first note](notes/first-note.md).
- Plan the [garden](garden.md).
```

### 3. Check it

```sh
lim check
```

```text
ideas.md:4:12: error[L0301]: broken local link to garden.md
  help: fix the path, which is relative to this file (or, with a leading /, to the directory being built), or add the file
1 problem in 1 of 3 files
checked 3 files in 0.01 s
```

Each problem names the file, line and column, then says what to do. The
code, `L0301`, is explained in [Problems](problems.md#l0301-a-broken-local-link-error).
`lim check` exits with status 4 when it finds an error, so a script or CI
job can stop on it.

Add the missing page, and check again:

```sh
printf '# Garden\n\nBeds, paths and a pond.\n' > garden.md
lim check
```

```text
checked 4 files: no problems, in 0.01 s
```

### 4. Preview

```sh
lim serve
```

```text
serving site at http://127.0.0.1:8000/ (Ctrl-C to stop)
[14:03:22] built 4 pages in 0.02 s
watching . for changes
```

Open the address. Edit a file and save it: `lim serve` builds again, and
the page in your browser reloads.

### 5. Build

Stop the server with Ctrl-C, then:

```sh
lim build
```

```text
built 4 pages in 0.02 s → site/
```

The site is in `site/`, one `.html` page for each source file. To publish
it, see
[Publishing to GitHub Pages](sites.md#publishing-to-github-pages).

### A fuller example

[`examples/notes`](https://github.com/Quitetall/liminal/tree/main/examples/notes),
in Liminal's repository, is a notebook made the same way: daily notes, a
project with tasks, a decisions log, reading notes with footnotes, a CSV
reading list, a chess game, some maths and an Org file. From a clone of
the repository:

```sh
lim serve examples/notes
```

[`examples/docs-site`](https://github.com/Quitetall/liminal/tree/main/examples/docs-site)
is a small documentation site, with a feed of release notes, its own head
and footer, and a page for missing addresses.

## A map of this guide

| Page | What it covers |
|---|---|
| [Install](install.md) | Building `lim` from source, release binaries |
| [Writing](writing.md) | Markdown flavours, the superset, code, math, chess, front matter |
| [Linking](linking.md) | Links between files, heading ids, footnotes, what `lim check` reports |
| [Sites](sites.md) | `lim build`, the output, styles, `lim serve`, GitHub Pages |
| [Editors](editors.md) | Zed, Neovim and any editor with a language server client |
| [Dialects](dialects.md) | Every format `lim` reads, and converting between them |
| [Queries](query.md) | `lim query`, classes, and query blocks in pages |
| [Running code](run.md) | `lim run`, and code blocks that keep their output |
| [Programs and effects](programs.md) | `lim make` and `lim effects` |
| [Make a language](make-a-language.md) | A language of your own, in one grammar file |
| [Settings](config.md) | Every key of `Liminal.toml` |
| [Problems](problems.md) | Every problem code, and the JSON format |
| [Differences from GitHub](github-differences.md) | Where a page differs from GitHub's rendering |
| [Command reference](reference.md) | Every command, flag and exit status |
