# Liminal

Liminal is a compiler for documents. It reads a file in some format, builds a
graph of what the file says, and writes that graph out as HTML, as JSON, or as
text in the same format or another one. A directory of files becomes one graph
and a site of linked pages.

Each format is a *dialect*. Eight exist today: CommonMark Markdown, GitHub
Flavored Markdown, chess games (PGN), chess positions (FEN/EPD), plain text, a
subset of Org mode, JSON and CSV. A dialect can sit inside another one: a `pgn` block in a Markdown or Org
file is read as a chess game, not as a code block.

**Status: pre-alpha.** It works on the examples below and on the test files
listed under [How it is checked](#how-it-is-checked). Nothing is released, and
the formats of the JSON outputs will change.

## Installing

Download a build for Linux, macOS (Apple silicon) or Windows from the
[GitHub Releases](../../releases) page. Each archive has a SHA-256 sum.

Or build it from a checkout:

```sh
cargo install --path crates/liminal-cli --locked
```

## Try it

You need Rust (the version is pinned in `rust-toolchain.toml`).

```sh
cargo build --release -p liminal-cli
alias lim="$PWD/target/release/lim"
mkdir -p /tmp/lim-try                                # outputs go here, not in the checkout

lim dialects                                         # what it can read
lim compile examples/commonmark/hello.md             # Markdown (GitHub-style) to HTML
lim compile examples/chess/opera.pgn --to tree       # a game, move by move
lim compile examples/chess/opera.pgn --to canonical  # the game, tidied
lim compile examples/mixed/chess-note.md             # Markdown with chess in it
lim compile examples/mixed/chess-note.md --to graph  # the graph, as JSON
lim convert examples/data/people.csv --to json       # CSV as JSON
lim convert examples/org/notes.org --to commonmark --accept-loss
lim build examples/site --out /tmp/lim-try/site      # a directory as a site
lim compile README.md --dialect commonmark           # strict CommonMark instead
lim make examples/program/polyglot.md --out /tmp/lim-try  # C, Rust, Lean and Tessel blocks, one program
```

`lim compile` writes an HTML *fragment*: the body of a page, with no
doctype and no `<meta charset>`. Saved as a file and opened in a browser, it
may be read in the wrong encoding. `lim build` writes whole pages, with a
charset; use it for anything you want to open.

`lim compile FILE` picks the dialect from the file extension. `--dialect NAME`
overrides it: `.md` and `.markdown` files are read as GitHub Flavored
Markdown, and `--dialect commonmark` reads them as strict CommonMark. `--to`
chooses the output:

| `--to` | What you get |
|---|---|
| `html` (default) | An HTML fragment rendered from the graph. Chess games and positions get a board diagram, CSV a table |
| `tree` | The syntax tree, one line per node, with source byte ranges |
| `hir` | The intermediate form the graph is built from, as JSON |
| `graph` | The graph: nodes, relations and where each came from, as JSON |
| `canonical` | The file converted to its own dialect through the graph: its standard form. Refused if anything would be lost |

`--dialect` and `lim convert --to` take a dialect's name, with or without its
version (`commonmark`, `chess.pgn@1`), or a file extension it claims (`md`,
`pgn`, `fen`, `txt`).

`FILE` may be `-`, for standard input. It has no extension, so `--dialect`
must name its dialect, and messages call it `-`. A PGN or FEN dump of any
size can be piped through (see [Limits](#limits)):

```sh
zstdcat lichess_db.pgn.zst | lim compile - --dialect pgn --to canonical > games.pgn
```

Input must be UTF-8. One leading byte order mark is ignored, by `compile`,
`convert`, `effects` and `build` alike; source byte ranges still count it,
so they are offsets into the file. Output that would start with U+FEFF as
text gets a byte order mark before it, so it reads back the same. A file in
UTF-16, or with a byte that is not UTF-8, is refused with a message that
says which, or where (`path:line:column`).

Problems in a UTF-8 file are printed on standard error as
`path:line:column: severity[code]: message`, such as
`a.md:3:1: error[L0301]: broken local link to gone.md`, with what to do
about it on an indented `help:` line after it. Lines and columns count from
1; a line ends at `\n`, `\r\n` or a lone `\r`, as in CommonMark, and a
column is a character. Each code, such as `L0301`, is explained in
[docs/guide/problems.md](docs/guide/problems.md). `--message-format json`,
on `compile`, `convert`, `build` and `serve`, writes each line of standard
error as one JSON object instead, for editors and CI. Such a file is never
rejected: an illegal chess move is reported and the rest of the game is
still read. A file whose extension no dialect claims is read as plain
text: `lim compile` and `lim convert` say so in a diagnostic, and `lim build`
reads it quietly, since a folder of documents holds many such files.

## The pipeline

Every command goes through the same steps, in
`crates/liminal-dialect/src/pipeline.rs`:

1. **Parse.** The dialect turns the text into a syntax tree whose nodes carry
   their source byte ranges. Parsing never fails; problems are diagnostics.
2. **Lower.** Shared code turns the tree into Human IR, using what the dialect
   says about each node (`form`, `links`, `embedded`). A region in another
   dialect, such as a `pgn` block, is lowered by that dialect and grafted in.
3. **Resolve.** The Human IR becomes the graph: nodes, `contains` relations
   and the dialect's own relations, each with its source range. The document
   node records its dialect (`liminal.dialect`) and path (`liminal.path`).
4. **Write.** HTML is rendered from the graph by the HTML backend of the schema
   that declares each node's kind. Text in a dialect is written from the graph
   by that dialect's emitter. `--to tree`, `hir` and `graph` show the
   intermediate steps.

For HTML, and for a canonical PGN or FEN file, steps 2 to 4 run on one part of
the file at a time, about 32 KiB of it, so that a long file does not need a
graph of all of it in memory. The output is the same.

HTML comes from the graph only; no dialect renders its syntax tree. A code
block whose region was not lowered by another dialect renders as code.

## Converting between dialects

```sh
lim convert FILE --to DIALECT [--dialect FROM] [--accept-loss] [--readable] [--strict] [-o PATH]
```

`lim convert` reads the file into the graph and writes the graph with the
target dialect's emitter. Anything in the graph the target cannot carry is a
*loss*, listed on standard error as
`path:line:col: warning[L0501]: <kind>[.<attribute>] is not carried by <dialect>`,
or `path:line:col: warning[L0501]: <kind>: <note>` when the emitter explains,
followed by a count
of each kind of loss. If anything is lost, the conversion is refused with exit
status 3 and nothing is written, unless `--accept-loss` is given. So is the
conversion of a file that was not read exactly as written, because something
may be lost already: JSON Lines, where everything after the first value is
ignored, an illegal chess move, a ragged CSV row, or nesting past the limit
below. Those problems are the diagnostics on standard error; problems inside
an embedded block, whose text is carried as written, do not count. The output
goes to standard output, or to `-o PATH` through a temporary file that is then
renamed. `-o -` is standard output, as `-` for `FILE` is standard input; write
`-o ./-` for a file named `-`. `-o` may not name the source file, however it is spelled or linked;
`lim` refuses before writing anything. If `PATH` is a symbolic link, the file
it names is replaced and the link kept. An existing file keeps its
permissions, and one that may not be written is refused, not replaced.

Loss is measured against the graph, so spellings that never reach the graph are
not reported. From CommonMark these are: reference definitions (links are
stored with their destination), ATX versus setext headings, the fence
character, `*` versus `_`, entities and backslash escapes, autolinks versus
inline links, and the form of a hard break. In every dialect: line endings
(CRLF and CR become LF) and a leading byte order mark. From plain text
(`text@1`): trailing spaces and runs of blank lines (one blank line separates
paragraphs). From Org: `=verbatim=` and `~code~` (both are written
`~code~`), and the indentation of text under a heading. The emitters write
one standard spelling for each.

`lim compile --to canonical` is a conversion to the file's own dialect that is
refused, with exit status 3, if anything would be lost: if the emitter cannot
carry something, or if reading the file reported any problem (such as nesting
past the limit below, or an Org heading deeper than level 6), since then the
graph is not exactly what the file says.

By default the text is written to read back exactly: read again, it gives
the same graph. `--readable`, on `lim convert` and `lim compile --to
canonical`, writes text that reads naturally instead, where the dialect has
such a form; today only Org does (see [Org escapes](#org-escapes)). For any
other target it is an error that names the dialect. What is written to read
naturally is listed on standard error like a loss, as `path:line:col:
note[L0502]: <kind>: <note>`, and counted as `path: <count> changed: <kind>: <note>`, so
you know that text no longer reads back exactly; but these changes do not
refuse the conversion. A loss still does.

Some round trips are tested as laws (`crates/liminal-cli/tests/laws.rs` and
each dialect's tests): CommonMark → graph → CommonMark renders the same HTML
on all 652 specification examples; PGN and FEN are written back as their
canonical text; CommonMark → Org → CommonMark keeps the HTML on the 463
examples that lose nothing; CSV → JSON → CSV gives the canonical CSV; any
plain text written as CommonMark renders the same.

## Building a directory

```sh
lim init [DIR]
lim build [DIR] [--out SITE] [--markdown gfm|commonmark|gfmx] [--exclude GLOB]... [--style CSS]... [--no-default-style] [--receipts FILE] [--graph] [--strict]
lim check [DIR] [--markdown ...] [--exclude GLOB]... [--style CSS]... [--no-default-style] [--receipts FILE] [--strict]
```

`lim init` starts a site in `DIR`, or the current directory: a commented
`Liminal.toml`, an `index.md` that links to a second page,
`notes/first-note.md`, and a `.gitignore` for the output directory, `site`.
If any of these files is there already it writes nothing, names them and
exits 1. It prints what it wrote and the command to run next.

Settings come from a `Liminal.toml`: the one in `DIR` if `DIR` is given,
and never one above it; without `DIR`, the nearest one in the current
directory or above it, below the home directory, whose directory is then
the one read (`lim` says so). Without one, nothing changes. The settings
name the site, its output directory, its Markdown, what to leave out and
more; a flag given on the command line wins over them. `--config FILE`
names the file and `--no-config` reads none. On Unix a `Liminal.toml` that
others may write to is not read. [docs/guide/config.md](docs/guide/config.md)
lists the settings and these rules. `lim build` needs `--out SITE` or `out`
under `[build]`, which must be inside the root and not in a dot directory
such as `.git`. Copied files are written with default permissions, never
executable.

`lim check` reads, resolves and renders the site as `lim build` does, so it
finds the same problems, but writes nothing. It exits 4 if it found an
error, such as a broken link, a missing fragment, a duplicate id or a file
that does not parse, and with `--strict` if it found a warning too.

`lim build` reads every file under `DIR` into one graph and writes a site:

- Files are visited in sorted path order. Dot-files and dot-directories
  (but `.nojekyll` and `.well-known`), directories named `target`, `SITE`
  itself and the root's `Liminal.toml` are skipped, and symbolic links are
  not followed. A file a dialect claims (see `lim dialects`) is a page. Any
  other file, such as an image, a stylesheet, an `.html`, `.yaml` or `.S`
  file, `CNAME` or `LICENSE`, is copied as it is, so
  `![diagram](diagram.svg)` shows the image; it is not read. The files a
  web host reads are always copied: `robots.txt`, `humans.txt`,
  `security.txt`, `ads.txt`, `.nojekyll`, `_headers`, `_redirects`,
  `CNAME` and `favicon.ico`. A file that would be a page but is not UTF-8
  (`L0002`) or is larger than 8 MiB (`L0004`) is copied with a warning.
  `[build] pages` and `[build] copy` in the settings make pages of other
  files, read as plain text, or copy claimed ones.
  Markdown files are read as GitHub Flavored Markdown, with
  `--markdown commonmark` as strict CommonMark, or with `--markdown gfmx`
  as the Markdown superset.
- `--exclude GLOB` leaves out the files and directories it matches, and may
  be given more than once. A pattern without `/` matches a name at any
  depth: `*.json`, `drafts`. One with `/` matches the path from `DIR`:
  `docs/*/generated`, `**/generated/*.json`. `*` and `?` match within a
  name, and `**` matches any number of directories. A pattern given with
  `--exclude` that matches nothing is a warning, so a mistyped one is
  noticed; one in `[build] exclude` is not, since the settings serve every
  tree they are copied to.
- Each page is written to `SITE/<path>.html` (the extension replaced), and
  each copied file to `SITE/<path>`, so `LICENSE` and `LICENSE.md` give
  `LICENSE` and `LICENSE.html`. A copied file and a page that would be
  written to one path, such as `a.html` and `a.md`, stop the build.
  Files that would write the same page, such as `report.md` beside
  `report.json`, each get one: a document (Markdown, Org or text a dialect
  claims) keeps `report.html`, the first by name if there are several, and
  the others keep their extension: `report.json.html`. Links follow them.
  Two files that would still write one file, such as `report.json` and
  `report.json.md`, stop the build with exit 1, naming them. A page's
  title is the `title` of its YAML front matter (GFM and the superset, not
  strict CommonMark), else the text of its first heading, else its path.
- Headings get ids as GitHub gives them, in pages of every dialect: the
  heading's text as the page shows it, in lower case, with everything but
  letters, digits, marks, `_`, the zero-width joiner and non-joiner, `-`
  and spaces dropped and each space made `-`, so `## Hello, World!` gets
  `id="hello-world"`. A second heading with the same text gets
  `hello-world-1`, then `hello-world-2`, as github-slugger counts them. A
  heading whose text leaves nothing, such as `## !!!`, gets no id, but
  counts: the next such heading gets `-1`. No heading takes a footnote's
  id: `# fn 1` on a page with footnote 1 gets `fn-1-1`. `lim compile`
  writes no heading ids.
- An id an author writes in the Markdown superset (`# X {#b}`, `[s]{#b}`)
  is written on every page as it is, and no heading's id takes it: `# B`
  then `# X {#b}` gives `b-1` and `b`. A link such as `other.md#b` finds it.
  An id given to two elements of a page, or one a footnote also has, is a
  diagnostic at each element that has it.
- Links
  between pages, such as `[notes](notes/opening.md)` or, in Org,
  `[[file:notes/opening.org][notes]]`, become `liminal.links-to` relations
  and point at the target's `.html`. A link that climbs out of `DIR` and
  back in through its name, such as `../../docs/a.md` in `docs/gen/b.md`,
  finds its page, as on GitHub. A link that stays outside `DIR` is a
  diagnostic of its own, `local link leaves the directory being built`,
  since the site does not have the file even if GitHub shows it. A link to
  a missing local file is a
  diagnostic, and so is a `#fragment` that matches no `id` of the page it
  names: a heading's, a footnote's, an author's, or one written in raw HTML. Org heading
  links (`[[*Heading]]`, `file:PATH::search`) are not resolved yet: they are
  left as written, with a diagnostic that says so. See
  `dialects/org/README.md`.
- A node shared across files, such as a chess position reached by a game in
  one file and a FEN record in another, is one node in the graph. Each page
  lists the other pages it shares nodes with, at most 20 for each node (the
  index lists them all), and its backlinks.
- `index.html` lists every page and every node shared by two or more files.
- A page's title is followed by the site's, `Setup · My notes`, when the
  settings give one (`[site] title`).
- Every page has a bar of links at the top: the index, named for the site
  if the settings give it a title, then each directory
  above the page, linked to that directory's `index.html` page or else its
  README's page. A sidebar lists the pages in the page's own directory (at
  most 100; the index has the rest) and its subdirectories.
- Pages carry a built-in stylesheet, with a light and a dark scheme, and
  work on phones. `--style theme.css` also links a stylesheet of your own
  from every page, after the built-in one, so its rules win; give a path
  from DIR to a `.css` file in it, or a URL. It may be given more than
  once. `--no-default-style` leaves the built-in stylesheet out. Code blocks
  are styled but not highlighted.
- With `--graph`, `graph.json` holds the merged graph as debug JSON, written
  compactly on one line. It is for tools: no page links to it or needs it,
  and its format will change. Without `--graph` it is not written.
- `lim build` refuses to write into a directory that is not empty unless an
  earlier build left its `.liminal-site` marker there.

Problems go to standard error, one line each with its help on an indented
line after it, and do not stop the build. They are in order of file, then
of place in the file, so each file's read from top to bottom. When
there were any, one more line counts them: `3 problems in 2 of 193 files`,
where 193 is every file read, pages and assets. A problem that is in no one
file, such as receipts for work no page asks for, is counted apart:
`3 problems: 2 in 1 of 193 files, 1 not in any one file`. A build without
problems prints nothing. With `--strict` the build exits 4 when there were
errors or warnings, after writing the site; notes, such as that an Org
heading link was left as written, do not count (see
[Exit status](#exit-status)).

`examples/site` is a small example: a Markdown note, a PGN game and a FEN
position that all reach the same mating position.

### Watching and serving

```sh
lim build [DIR] [--out SITE] --watch
lim serve [DIR] [--out SITE] [--port 8000] [--host 127.0.0.1] [--markdown ...] [--exclude GLOB]... [--receipts FILE]
```

With `--watch`, `lim build` builds once and then keeps watching `DIR`.
When a file it reads is added, removed or changed, it builds again and
prints that build's problems, then a line saying it was built. Files the
build skips (dot-files, `target`, `SITE`, excluded files) are not watched.
The tree is polled about three times a second, by file name, size and
modification time, and a burst of saves builds once. A build that fails
prints its error and the watch goes on. It runs until interrupted (Ctrl-C).
`--watch` cannot be combined with `--strict`.

`lim serve` does the same and serves the site over HTTP at the address it
prints, `http://127.0.0.1:8000/` unless that port is taken, in which case
the next free one of the 19 after it is used. Without `--out`, or `out`
under `[build]` in the settings, the site is written to a new directory in the system's temporary directory, readable
only by you, which is not removed when the server is interrupted. Pages
reload themselves after each build: the server adds a small script to each
HTML page it sends, which asks `/__lim/version` once a second for the build
count. The files in `SITE` are not changed. Until a build has written
`SITE` and its `.liminal-site` marker, the server answers 503. An `out`
from the settings is checked before the server listens; if it leads out of
the root, the site is served from a temporary directory instead.

The server is for looking at a site on your own machine, not for
publishing one. It listens on 127.0.0.1 unless `--host` says otherwise,
answers only `GET` and `HEAD`, and serves files under `SITE` and nothing
else: a path with `..`, a dot-name, a backslash or a colon, plain or
percent-encoded, is refused, and so is a symbolic link that leads out of
`SITE`. A directory is served as its `index.html`, never listed. On
127.0.0.1 a request whose `Host` is not this machine is refused. Responses
carry `X-Content-Type-Options: nosniff` and are not cached; a request's
headers may take 8 KiB, and a connection idle for 10 seconds is closed.

## Determinism

The same input gives the same bytes. A file's identity in the graph is its
path relative to the workspace root (`--workspace`, default `.`), normalized
without touching the file system, so `a.md`, `./a.md` and the absolute path
give the same graph. Graph ids are derived from that name and the content; the
transaction of a build is derived from the sorted names and content hashes of
its files. No clock time and no hash-map ordering reaches any output. The one exception in `lim build` is a link that climbs out of
`DIR` and back in through its name (`../../docs/a.md`): whether it finds
its page depends on the names of `DIR` and its parents.

## Exit status

| Status | Meaning |
|---|---|
| 0 | Done. Problems printed on standard error do not change this, except in `lim check` and under `--strict` |
| 1 | Failed: a file could not be read or written, is not UTF-8, no dialect has that name, or `--readable` was asked of a dialect that has no readable form, for example. The message says why, including when the reader of standard output closed it before all of the output was written, as `head` does: `cannot write the output: standard output was closed before all of it was written` |
| 2 | The command line is wrong: an unknown option, a missing argument or a value that is not allowed, or `-` (standard input) as `FILE` without `--dialect` |
| 3 | Refused because something would be lost: `lim convert` without `--accept-loss`, or `lim compile --to canonical` (see [Converting between dialects](#converting-between-dialects)). Nothing is written, except by a streamed PGN or FEN command whose output had already passed 16 MiB (see [Limits](#limits)), which then says on standard error that the output is incomplete; `-o` still writes nothing |
| 4 | Done, with problems: an error found by `lim check`, or an error or warning under `--strict`. The output is written, the same as without `--strict` |
| 101 | `lim` itself failed. This is a bug |

`lim check` exits 4 when it printed an error. `--strict` is an option of
`lim compile`, `lim convert`, `lim build` and `lim check`, for scripts and
CI. It makes the command exit 4 when it printed an error or a warning
(`path:line:column: severity[code]: message`); a note never counts. Errors
and warnings include an illegal chess move, a ragged CSV row or
anything else that was not read exactly as written, a problem in an embedded
block, a file that no dialect claims (in `lim compile` and `lim convert`,
which were given that file; `lim build` copies such a file as it is
without a problem), receipts that could not be used, or, in
`lim build`, a broken link or a `#fragment` that matches nothing. Lines that
`lim convert` prints for loss it was told to accept with `--accept-loss` are
not problems, and neither are the changes `--readable` lists. A refusal
(3) or failure (1) keeps its own status. A streamed command (see
[Limits](#limits)) exits the same way.

## Limits

Every parser caps syntactic nesting at 128 levels
(`liminal_dialect::limits::MAX_NESTING`): block quotes, list items, emphasis
and brackets in CommonMark, variations in PGN, lists and quotes in Org, arrays
and objects in JSON. Deeper openers are read as text, with one diagnostic:
"nesting deeper than 128 levels is read as text". A region in another dialect
may nest 4 deep, and the graph may be at most 768 `contains` levels deep.
`lim` runs its commands on a thread with an 8 MiB stack; the hostile-input
tests run on 1 MiB.

PGN and FEN are read a few games or lines at a time, from a file or from
standard input, by `lim compile` to HTML or `--to canonical` and by `lim
convert` to PGN or FEN. Memory then depends on the longest game or line, not
on the input. Piping 4.6 GB of generated Lichess-style games (9.8 million)
through `lim compile - --dialect pgn --to canonical` peaked at 31 MiB, as
200 MB did (28 MiB); a 20 MB PGN file read whole took 472 MiB.

The output is the same as when the file is read whole. So are the messages,
as long as the output and messages come to less than 16 MiB, which are held
back until the end. Past that they are written as they are made: a
conversion refused for loss, or an input found not to be UTF-8, then stops
partway, after part of the output has been written (the exit status says so,
and a last line on standard error says that the output on standard output is
incomplete; `-o` still writes nothing), and diagnostics and losses are printed together
as they are found, not all diagnostics first.

Every other input is read whole, and its syntax tree, about 30 times the size
of a PGN or CSV file, stays in memory while it is compiled. So `lim compile`
to HTML takes about 840 MB for a 24 MB CSV file. The other outputs of a long
file need more, some 200 to 400 times its size: `--to graph` and `--to hir`
(of PGN and FEN too), `lim build`, HTML with `--receipts`, and text in any
dialect but PGN and FEN. `--to tree` reads a PGN or FEN file whole too. So does
one very long list or block, or a JSON document whose values are nearly all
under one key, since only top-level blocks, the children of a top-level JSON
value or CSV table, and the rows of a top-level GFM table and the definitions
of GFM footnotes are taken apart. `lim build` of 1,000 generated GFM files,
3.7 MB in all, peaks at about 223 MiB (60 times the input), and of one 3.7 MB
GFM file at about 309 MiB (85 times).

Raw HTML in Markdown is passed through to the output. GFM's tag filter, which
writes the `<` of `<script>`, `<style>`, `<iframe>`, `<textarea>`, `<title>`,
`<xmp>`, `<noembed>`, `<noframes>` and `<plaintext>` as `&lt;`, is not a
sanitizer. It works as cmark-gfm's does: in inline HTML it checks only the
start of each tag, so a `<script>` inside an inline processing instruction
(`<?…?>`), a CDATA section or a comment closed with `--!>` stays live. Pass the
output through an HTML sanitizer before you publish Markdown that someone else
wrote.

## Dialects

| Dialect | Files | What it does |
|---|---|---|
| `gfm@0.29` | `.md`, `.markdown` | GitHub Flavored Markdown: CommonMark 0.31.2 with tables, task list items, strikethrough, extended autolinks and the tag filter of GFM 0.29, footnotes as cmark-gfm 0.29.0.gfm.14 renders them, and YAML front matter, which renders as nothing. `docs/design/gfm-plan.md` is the plan |
| `commonmark@0.31.2` | none: `--dialect commonmark`, or `lim build --markdown commonmark` | CommonMark as specified. Passes all 652 examples in the specification |
| `gfmx@1` | none: `--dialect gfmx`, or `lim build --markdown gfmx` | The Markdown superset: GFM plus pandoc's attributes (`{#id .class key=value}`), fenced divs, bracketed spans, definition lists and TeX math, and GitHub's alerts, read as pandoc 3.11 reads them. A file without the new syntax reads and renders exactly as GFM, on all 1,354 GFM and CommonMark examples. See [The Markdown superset](#the-markdown-superset); `docs/design/superset-plan.md` is the plan |
| `chess.pgn@1` | `.pgn` | Games with tags, comments, annotations and variations. Every move is checked against the rules. An illegal or ambiguous move is reported, never guessed. Chess960 is supported; other variants are read but not checked |
| `chess.fen@1` | `.fen`, `.epd` | One position per line |
| `text@1` | `.txt`, `.text`, and any file no other dialect claims | Paragraphs separated by blank lines. Nothing else is interpreted |
| `org@0.1` | `.org` | A subset of Org mode: headings with TODO keywords and tags, lists, quote, source and example blocks, markup, links. `dialects/org/src/lib.rs` lists exactly what it reads |
| `json@rfc8259` | `.json` | JSON, read strictly, with duplicate keys kept in order |
| `csv@rfc4180` | `.csv` | CSV with a header row. Renders as a table |
| `tessel@1` | `.tessel`, and ```` ```tessel ```` blocks in Markdown | Tessel, a small language made for Liminal: functions over 64-bit integers that compile to C. The syntax is in `dialects/tessel/src/lib.rs`. Problems (an unknown name, a wrong number of arguments) are diagnostics. Renders as highlighted code, and converts back byte for byte |

In the graph, a chess position is one node however many times it is reached.
Two games in a file that pass through the same position meet at that node, and
so do a game and a FEN block in the same Markdown file, and, under
`lim build`, files that reach the same position.

Each dialect writes kinds declared by a *schema*. CommonMark, GFM, plain text
and Org share the `prose@1` schema (`crates/liminal-prose`), which is why they
convert into each other; Org adds `org.todo` and `org.tags` on headings, and
uses `strike` and `underline`, which CommonMark cannot write. The chess
dialects share `chess@1`, and JSON and CSV share `data@1`.

### The Markdown superset

`gfmx@1` is GFM with these additions, written as pandoc's
`commonmark_x` writes them. A class never changes what a node is:
`## Choice {.decision status=accepted}` is a heading with the class
`decision` and the pair `attr.status`.

| Written | HTML |
|---|---|
| `{#id .class key=value}` after a heading, code block info, inline code, link, image or span, or on a line of its own before a block | ` id="id" class="class" data-key="value"` on the element; a block that takes no attributes, such as a paragraph, gets a `<div>` around it |
| `::: {.note}` … `:::` | `<div class="note">`, on lines of its own |
| `[text]{.c}` | `<span class="c">text</span>`; a first class `kbd`, `mark` or `dfn` names the element instead, and exactly `[text]{.underline}` is `<u>` |
| `> [!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]`, `[!CAUTION]` | GitHub's markup: `<div class="markdown-alert markdown-alert-note">` with `<p class="markdown-alert-title">Note</p>` |
| `Term` then `: Definition` | `<dl>`, `<dt>`, `<dd>`; the definition's paragraphs have no `<p>` when no blank line comes before it |
| `$x^2$`, `$$\sum x$$` | `<span class="math inline">\(x^2\)</span>`, `<span class="math display">\[\sum x\]</span>`, which MathJax and KaTeX's auto-render read; pages load no script, so without one the TeX shows as text |

A key-value pair is written as `data-KEY`, except `lang`, `dir`, `title`,
`width`, `height`, `role`, `aria-*` and `data-*`, which keep their names. So
`onclick`, `style`, `href` and `src` are never written as themselves, and no
key becomes an event handler. An id is the node's durable identity in the
graph; in `lim build` it is the element's id on its page (see below).

Superscript, subscript, smart punctuation, emoji, fancy list markers,
```` ```math ````, `` $`…`$ ``, raw attributes and pandoc's heading ids are left
out, as are text pandoc drops: a stray `{#x}` stays text. The plan lists every
difference from pandoc.

### Org escapes

Org has no backslash escape. When the Org emitter writes text that Org would
read as markup, it uses these Org entities, each checked against Emacs's
`org-entities.el`, and the Org reader reads them back:

| Entity | Character |
|---|---|
| `\star{}` | `*` |
| `\slash{}` | `/` |
| `\equal{}` | `=` |
| `\tilde{}` | `~` |
| `\plus{}` | `+` |
| `\under{}` | `_` |
| `\vbar{}` | `\|` |
| `\colon{}` | `:` |

Any other ASCII character that needs escaping, such as `[`, `]`, `#`, `-`, `\`,
or a space at the start or end of a line, is written `\x{HH}` with two
hexadecimal digits. This is an extension of Liminal's subset, not Org syntax:
Emacs reads `\x{5B}` as a LaTeX fragment and shows it as written. See
`dialects/org/README.md`.

These escapes make the text read back exactly, but they do not read well
in Emacs. With `--readable`, the Org writer uses the escape the Org manual
recommends instead, a zero-width space (U+200B): `* not a heading` is
written with one before the `*`, and `[[1,2]]` as `[`, U+200B, `[1,2]]`. It
also puts one where markup needs a boundary that the text lacks: Markdown
`` `a`/`b` `` becomes `~a~`, U+200B, `/`, U+200B, `~b~`, which the exact
writer cannot write at all. Emacs gives U+200B whitespace syntax in an Org
buffer, so it ends or blocks markup as a space does, and Liminal's Org
reader does the same. A marker gets one only where it could pair, so
`/usr/bin` and `snake_case` are written as they are. A paragraph or
heading whose readable form does not read back as the graph, but for its
zero-width spaces, is written exactly instead. The zero-width spaces stay
in the text when it is read back, by Emacs or by `lim`; that is the
change each paragraph or heading reports. On this repository's 192
`docs/` Markdown files, readable Org has no `\x{HH}` escape and no entity
from the table above, except in code spans that quote them; refusals
fall from 124 to 102 when the files are read as CommonMark, and from 160
to 156 as GFM, whose tables and task items Org cannot carry yet.

Org reads some text as syntax that this subset reads as text, and neither
writer changes it: `a_b` and `a^b`, which Emacs exports as a subscript and
a superscript unless the `^:{}` export option is set, `$…$` (a LaTeX
fragment), timestamps, statistics cookies such as `[1/3]`, plain URLs,
which Emacs exports as links, and the special strings `--`, `---` and
`...`, which Emacs exports as an en dash, an em dash and an ellipsis
unless the `-:nil` export option is set (so `--strict` in prose exports
as `–strict`).

## Running things

Liminal reads documents. It does not run programs. When a document calls for
work, such as evaluating a chess position with an engine, Liminal writes a
*requests* file, something else does the work and writes a *receipts* file, and
Liminal records the results in the graph.

```sh
lim effects requests examples/chess/positions.fen > /tmp/lim-try/requests.json
lim effects run /tmp/lim-try/requests.json > /tmp/lim-try/receipts.json  # needs `stockfish`
lim compile examples/chess/positions.fen --receipts /tmp/lim-try/receipts.json
lim compile examples/chess/positions.fen --to graph --receipts /tmp/lim-try/receipts.json
```

In the HTML, each board gets the engine's verdict under it, from White's
side: `Stockfish 19, depth 12: +0.32. Best move e4. Line: 1. e4 c5 2. Nf3 …`.
In the graph, each result is a `chess.evaluation` node linked to its position.

`lim effects run` is a small built-in runner for trying this out: one request at
a time, no cache. An engine that does not answer within a minute is stopped and
the run fails. On Unix, the processes the engine started are stopped with it, and
all of them are stopped when `lim` itself is interrupted or killed. For real use,
run the same work with [BLUT](https://github.com/Quitetall/blut), a separate
project that schedules, caches and contains it, through the cookbook in
[`integrations/blut-cookbook`](integrations/blut-cookbook):

```sh
lim effects plan examples/chess/positions.fen > /tmp/lim-try/plan.json
blut-liminal run-liminal /tmp/lim-try/plan.json > /tmp/lim-try/receipts.json
```

Running it again comes from BLUT's cache and gives the same receipts. The two
projects only exchange these files; Liminal never links BLUT.

A receipt is used only while the document still asks for exactly that work. If
the position changes, the old result is ignored and reported as out of date.
Of several receipts for one request, the first is used; a later one that says
something else is reported and not used.

## Programs in documents

`lim make` builds the program a document asks for out of its code blocks: C,
Rust, Lean 4 and Tessel, linked into one native executable that also carries
the document.

```sh
lim make examples/program/polyglot.md --out /tmp/lim-try
/tmp/lim-try/polyglot          # Lean, Tessel, Rust and C, in one program
/tmp/lim-try/polyglot --doc    # prints the document it was built from
```

A Markdown document asks for a program by naming it in its front matter,
`program: NAME` (letters, digits, `-` and `_`). Its parts are the fenced
blocks whose language is `c`, `rust` (or `rs`), `lean` (or `lean4`) or
`tessel`, in document order; a block whose info string says `ignore` or
`nobuild` after the language is left out. A Tessel file that defines `main`
is a program named after the file.

- The blocks of one language are one unit: one C file, one Rust crate (a
  static library), one Lean module, one Tessel program. Lean's `import` lines
  and Rust's `#![…]` lines are moved to the top.
- They meet through the C ABI: Rust's `#[unsafe(no_mangle)] extern "C"`,
  Lean's `@[export name]`, and Tessel's `export fn` and `extern fn`. One of
  them defines `main`.
- The document is in the program as `const char liminal_document[]`, with
  its length in `liminal_document_size` (an `unsigned long long`); the C
  blocks have both declared.
- A compiler's messages name the document's lines (`polyglot.md:42:5`), and
  so do Tessel's runtime errors.
- The tools are `cc`, `rustc`, and `lean` with its `leanc`: `$CC`,
  `$RUSTC` and `$LEAN` choose others, and `lean` is also looked for in
  `~/.elan/bin`. With Lean the program is linked by `leanc`, which brings
  the Lean runtime, so it still depends only on the C library. Each step may
  take ten minutes.
- `lim make` prints `built PATH (BYTES bytes; LANGUAGES)` and exits 0, or
  prints the failing step and the compiler's messages and exits 1.

Building is an effect like any other: `lim effects requests` writes a
`program.build` request, and `lim effects run --build-programs DIR` builds it
(without that option such a request fails, so a requests file never runs
compilers by surprise) and writes a
receipt with the program's path, size, BLAKE3 hash and the versions of the
tools. **Building runs compilers on the document's code, and Lean can run
code while it compiles (`#eval`, macros).** Build only documents you trust,
as you would run only programs you trust. The program is not shown in the
document's HTML yet, and there is no BLUT stage for it yet.

## Adding a dialect

A dialect is a Rust crate under `dialects/` that implements the traits in
`crates/liminal-dialect`. The checklist:

1. **Parser.** Turn text into a tree of nodes, each with its byte range in the
   source. Accept any input; report problems as diagnostics instead of
   failing. Cap nesting at `MAX_NESTING` and read deeper openers as text.
2. **`form`, `links`, `embedded`.** `SyntaxNode::form` says how each node
   appears in the graph: its kind (`heading`, `chess.move`), its attributes
   and its text. `links` points a node at a shared node, such as a chess
   position. `embedded` marks a part written in another dialect. Shared code
   builds the Human IR and the graph from these. Name dialect-only kinds and
   attributes with a prefix and a dot (`chess.move`, `org.todo`); names
   starting `liminal.` are reserved.
3. **`schemas`.** Declare the kinds and attributes the dialect writes, in a
   `Schema` with an HTML backend, or reuse an existing schema such as
   `prose@1`. The first schema renders the dialect's documents.
   `schema::check` tests a graph against it.
4. **Emitter (optional, but every dialect `lim` ships has one).** An `Emitter`
   with a `Coverage` that lists the kinds and attributes it writes. What it
   does not cover is reported as loss.
5. **Register it** in `crates/liminal-cli/src/compile.rs`.

A dialect can also say that a document calls for outside work (`requests`).
`dialects/chess` uses `links`, `embedded` and `requests`;
`dialects/plaintext` is the shortest complete dialect.

## How it is checked

- **CommonMark:** the 652 examples of the 0.31.2 specification, byte for byte.
  `dialects/commonmark/tools/cmark-diff.sh` compares the HTML with `cmark`'s
  over a directory of Markdown files. On 8,838 files (this repository's docs,
  another project's, and every `.md` in a local cargo registry) one file
  differed, because of a `cmark` bug with unclosed code spans.
- **GitHub Flavored Markdown:** the 672 examples of cmark-gfm 0.29.0.gfm.14's
  specification and the 30 of its extension tests, byte for byte, through
  the syntax tree and through the graph (`dialects/commonmark/tests/gfm_spec.rs`).
  The expected HTML is cmark-gfm's with all six extensions, except for nine
  emphasis examples where CommonMark 0.31.2 changed the core; those follow
  0.31.2. Text the GFM emitter writes reads back to the same HTML for every
  example and every CommonMark example (`tests/gfm_roundtrip.rs`), and no
  conversion makes a tag that the tag filter disables live again
  (`tests/gfm_safety.rs`). `dialects/commonmark/tools/gfm-diff.sh` compares
  `lim` with cmark-gfm (front matter stripped) and with `cmark` over a
  directory, and reads the GFM emitter's text back. Of the 198 Markdown files
  in this repository's `docs/`, `examples/`, `README.md` and `dialects/` (72
  of them with front matter), 196 render as cmark-gfm renders them and all
  198 read back; the other two hold `pgn` and `fen` code blocks, which `lim`
  draws as chess boards. Of the 10,766 `.md` files in a local cargo registry, 10,762
  render as cmark-gfm renders them and all read back. The other four are
  where `lim` follows CommonMark 0.31.2 or the specification: three have a
  raw HTML line that continues a paragraph lazily, which 0.29 does not
  allow, and one meets `cmark`'s unclosed code span bug in a table cell.
- **Chess:** `dialects/chess/tools/python-chess-diff.py` compares every
  main-line move with python-chess: the notation, the UCI move and the position
  after it. On 167,005 Lichess games (11.1 million moves), including 19,625
  Chess960 games, there were no differences.
- **Hostile input:** each dialect's `tests/hostile.rs`, and
  `crates/liminal-cli/tests/hostile.rs` for `lim` itself, run nesting 4,000
  to 100,000 levels deep, megabyte lines, NUL and mixed line endings and every
  truncation of the examples through every output, on a 1 MiB stack, twice,
  and check that the two runs agree.
- **Golden output:** `crates/liminal-cli/tests/golden` holds the HTML of every
  example, written before HTML moved to the graph; `lim compile` still writes
  those bytes.
- **Tests:** `cargo test --workspace`, or `just ci` for everything CI runs:
  formatting, clippy, the tests, the docs and `cargo deny`.

## What is not done

- Windows is tested only in CI. Source names are normalized with `/`, and the
  hostile-input tests use a 1 MiB stack, the size of a Windows main thread.
- GFM differs from cmark-gfm where it follows CommonMark 0.31.2 instead of
  0.29: nine emphasis examples, and `~` flanking, which uses 0.31.2's
  punctuation, so `~£~a` is not struck through. A vertical tab or form feed
  in text renders as U+FFFD, as it does in CommonMark. In a `lim build` page,
  heading ids have no `user-content-` prefix, which GitHub adds. Instead, a
  heading never takes a footnote's id, so `# fn-1` beside footnote `1` gets
  `fn-1-1`.
- GitHub's pages do more than GFM, and `gfm@0.29` does not do it: emoji
  shortcodes (`:warning:`) stay as text, `> [!NOTE]` alerts are block
  quotes (`--markdown gfmx` renders them as GitHub does), `$…$` and
  `` ```math `` are text and code, `` ```mermaid `` is a code block, front
  matter is not shown (GitHub shows it as a table), and raw HTML is not
  sanitized. In a `lim build` site, a
  link to a directory is a broken link (GitHub shows the directory), a
  leading `/` means `DIR`, not the repository root, and a link out of `DIR`
  is reported, since the site does not have the file.
- Org is a subset (`org@0.1`). Tables, drawers, footnotes and timestamps are
  read as text.
- A shared node in a site keeps the provenance of the first file that reaches
  it; the other files appear as its other `contains` parents.

## The repository

| Path | What it is |
|---|---|
| `crates/liminal-cli` | The `lim` command |
| `crates/liminal-dialect` | What a dialect implements, the pipeline and the HTML backend |
| `crates/liminal-hir`, `liminal-cir` | The intermediate form and the graph builder |
| `crates/liminal-prose` | The `prose@1` schema and its HTML, shared by CommonMark, text and Org |
| `crates/liminal-effect` | The request and receipt files |
| `crates/` (the others) | Ids, graph primitives, sources and revisions the above are built on |
| `dialects/` | `commonmark`, `chess`, `plaintext`, `org`, `data` (JSON and CSV), `tessel` |
| `examples/` | Small files to try |
| `integrations/blut-cookbook` | The BLUT cookbook that runs effect requests (AGPL-3.0, its own workspace) |
| `docs/design/` | Design notes for the dialects |
| `docs/decisions.md` | Decisions, one dated line each |
| `spec/` | The original design documents, kept as a reference |

Liminal began as a larger design with its own process: stages, qualification
passes and decision records. That process was retired on 2026-12-22; its
tooling and records are kept at the `archive/governance` tag.

## License

Apache-2.0; see [`LICENSE`](LICENSE). A few files keep their own licenses,
listed in [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md):

- `dialects/commonmark/tests/data/spec-0.31.2.json`: the CommonMark
  specification's examples, by John MacFarlane, CC BY-SA 4.0.
- `dialects/commonmark/tests/data/gfm-*.json`: the GitHub Flavored Markdown
  specification's examples and cmark-gfm's extension examples, CC BY-SA 4.0.
- `dialects/commonmark/tests/data/gfmx-cmx-0.2.8.json`: commonmark-extensions'
  test examples, by John MacFarlane, BSD 3-Clause.
- `dialects/commonmark/src/entities.rs`: the WHATWG list of HTML entities,
  BSD 3-Clause.
- `crates/liminal-dialect/src/unicode/tables.rs`: Unicode character data,
  Unicode License v3.
- `integrations/blut-cookbook/`: AGPL-3.0-only, because it links BLUT.
- Eight corpus files under `conformance/corpora/heldout/v1/`.

Unless you say otherwise, anything you contribute is licensed as Apache-2.0.
