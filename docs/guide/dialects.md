# Dialects

```sh
lim dialects
```

```text
commonmark@0.31.2    -               CommonMark Markdown, as specified by CommonMark 0.31.2
gfm@0.29             .md .markdown   GitHub Flavored Markdown: CommonMark 0.31.2 with GFM tables, task lists, strikethrough, autolinks and tag filter, footnotes and YAML front matter
gfmx@1               -               The Markdown superset: GitHub Flavored Markdown with attributes, fenced divs, bracketed spans, definition lists, TeX math, alerts and citations
chess.pgn@1          .pgn            Chess games in Portable Game Notation, every move checked against the rules
chess.fen@1          .fen .epd       Chess positions, one FEN or EPD record per line
text@1               .txt .text      Plain text: paragraphs separated by blank lines
org@0.1              .org            A subset of Org mode: headings, lists, blocks, markup and links
json@rfc8259         .json           JSON, as specified by RFC 8259
csv@rfc4180          .csv            Comma-separated values with a header row, as specified by RFC 4180
tessel@1             .tessel         Tessel, a small language made for Liminal: integer functions that compile to native code
grammar@1            .grammar        Grammar files, which define a language: its tokens, its rules, and the IR its constructs mean
interface@1          .iface          Interface files: the functions another language defines, and their types
bibtex@1             .bib            BibTeX: the works a document cites, each entry a record by its key
fountain@1           .fountain       Fountain screenplays: scenes, action and dialogue, read as prose
```

Each format `lim` reads is a *dialect*. Its id is a name and a version,
such as `gfm@0.29`. A file's extension picks its dialect.

## The dialects

| Id | Files | What it is |
|---|---|---|
| `gfm@0.29` | `.md`, `.markdown` | GitHub Flavored Markdown: CommonMark 0.31.2 with tables, task lists, strikethrough, extended autolinks, the tag filter, footnotes and YAML front matter |
| `commonmark@0.31.2` | none | CommonMark as specified. Passes all 652 examples of the specification |
| `gfmx@1` | none | The Markdown superset: GFM with attributes, fenced divs, spans, definition lists, TeX math, alerts and citations. See [Writing](writing.md#the-markdown-superset) |
| `org@0.1` | `.org` | A subset of Org mode: headings with TODO keywords and tags, lists, quote, source and example blocks, markup and links |
| `text@1` | `.txt`, `.text` | Paragraphs separated by blank lines. Nothing else is interpreted |
| `json@rfc8259` | `.json` | JSON, read strictly, with duplicate keys kept in order |
| `csv@rfc4180` | `.csv` | CSV with a header row. Renders as a table |
| `chess.pgn@1` | `.pgn` | Chess games with tags, comments, annotations and variations. Every move is checked; Chess960 too |
| `chess.fen@1` | `.fen`, `.epd` | Chess positions, one a line. Each renders as a board |
| `tessel@1` | `.tessel` | Tessel, a small language of functions over 64-bit integers, compiled to native code. Defined by a grammar file, `dialects/tessel/tessel.grammar`. Renders as highlighted code |
| `grammar@1` | `.grammar` | A grammar file, which defines a language Liminal reads at run time. Its problems are L0142. Renders as code |
| `interface@1` | `.iface` | What a part of a program in another language defines: see [Programs](programs.md) |
| `bibtex@1` | `.bib` | BibTeX, each entry a record whose id is its key: see [BibTeX](#bibtex) |
| `fountain@1` | `.fountain` | Fountain screenplays, read as prose: see [Fountain](#fountain) |

Interface files, BibTeX and Fountain are grammar files `lim` carries, as
a language of your own is one: see [Make a language](make-a-language.md).

To read a file as another dialect, name it with `--dialect`. It takes an
id, with or without its version (`commonmark`, `chess.pgn@1`), or an
extension the dialect claims (`md`, `pgn`):

```sh
lim compile README.md --dialect commonmark
```

`lim build` reads Markdown as `gfm` unless you choose another flavour:
see [Writing](writing.md#choose-a-markdown-flavour).

`lim compile` and `lim convert` read a file whose extension no dialect
claims as plain text, with a warning (`L0001`). `lim build` copies such a
file as it is instead: see [Sites](sites.md#what-is-read).

### What Org leaves out

Org is a subset. Tables, drawers, footnotes and timestamps are read as
text. So are `#+` lines other than `#+TITLE:` and the begin lines of
source, example and quote blocks, with a warning (`L0130`). A `#+TITLE:`
line outside lists and quotes names the page and is not shown; Markdown
has no place for it, so converting to Markdown drops it, as a loss. Org
heading links, such as `[[*Heading]]`, are left as written, with a note.

A heading's `TODO` or `DONE` keyword and its `:tags:` are shown on the
page, as small labels before and after its text; its id is made from the
text alone.

### BibTeX

```text
@string{mit = "MIT Press"}

@book{sicp,
  author    = {Harold Abelson and Gerald Jay Sussman},
  title     = {Structure and Interpretation of Computer Programs},
  publisher = mit,
  year      = 1996,
}
```

A `.bib` file is read as BibTeX reads it. Each entry is a record: its key
is its id, its type (`book`) is its class, and its fields are its pairs,
named in lower case. A value is text in braces or quotes, a number, the
name of a `@string` or a month (`jan` to `dec`), or such pieces joined
by `#`; each run of white space in it is one space. Text outside an entry
is a comment.

- `lim check` reports a name no `@string` defines (`L0141`) and an entry
  it cannot read (`L0140`), and reads on from the next `@`.
- A page links to an entry by its key, `[SICP](refs.bib#sicp)`, and
  `lim check` reports a key the file does not have (`L0302`).
- `lim query 'class:article attr.year<1980'` finds entries by their type
  and fields (see [Queries](query.md)).
- An entry renders as its text, with its key as its id and its type as
  its class.
- `lim compile refs.bib --to canonical` writes the file back as it was.

### Fountain

```text
Title: The Last Lamp

EXT. LIGHTHOUSE - NIGHT #1#

MARA
(to herself)
One more night.
```

A `.fountain` file is a screenplay in [Fountain](https://fountain.io),
read as prose:

- Its title is its heading, of level 1. Sections (`#` to `###`) are
  headings of levels 2 to 4, and scene headings of level 2, so the page
  has an outline in order with sections or without.
- A scene heading has the class `scene`, and its number, `#1#`, as the
  pair `number`. Action, dialogue, transitions, centred text, lyrics and
  synopses are blocks of those classes; in dialogue, the character,
  parentheticals and speech are blocks of their own, and the second of
  two speakers marked `^` has the class `dual` too.
- Notes, `[[…]]`, and the boneyard, `/* … */`, are no part of it.

So a screenplay renders, is queried and links as Markdown does:
`lim query 'class:scene'` lists its scenes, and a page links to a scene by
its heading, `play.fountain#ext-lighthouse---night`. A built site sets it out
as a script. `lim convert play.fountain --to gfmx` writes it as Markdown
with its classes kept. It cannot be written back as Fountain.

## Embedding one dialect in another

````markdown
The Scholar's Mate, as a game:

```pgn
1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6?? 4. Qxf7# 1-0
```
````

A fenced code block whose language a dialect claims is read by that
dialect, not shown as code. The game above is checked move by move, and
renders as its moves and a board.

| Block language | Read as |
|---|---|
| `pgn` | `chess.pgn@1` |
| `fen`, `epd` | `chess.fen@1` |
| `tessel` | `tessel@1` |

In Org, a source block does the same:

```text
#+BEGIN_SRC pgn
1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6?? 4. Qxf7# 1-0
#+END_SRC
```

Problems inside the block are reported at their place in the host file.
Blocks may nest four deep. Any other language, such as `rust` or `json`,
is a code block.

## Converting

```sh
lim convert notes.org --to md
```

```text
notes.org:1:1: warning[L0501]: heading.org.tags is not carried by gfm@0.29
notes.org:6:1: warning[L0501]: heading.org.todo is not carried by gfm@0.29
notes.org: 1 lost: heading.org.tags
notes.org: 1 lost: heading.org.todo
notes.org: error[L0503]: not converted: gfm@0.29 cannot carry everything in it
  help: pass --accept-loss to convert anyway
```

`lim convert` reads a file into the graph and writes the graph in another
dialect. `--to` takes an id or an extension, as `--dialect` does.

- Anything the target dialect cannot carry is a *loss*. Each one is
  listed (`L0501`), then counted by kind.
- If anything is lost, nothing is written, and `lim convert` exits 3.
- `--accept-loss` writes the output anyway.
- A file that was not read exactly as written, such as a PGN game with an
  illegal move or a ragged CSV row, is refused the same way, since
  something may be lost already.

```sh
lim convert notes.org --to md --accept-loss -o notes.md
lim convert people.csv --to json
```

The output goes to standard output, or with `-o PATH` to a file. `-o`
writes through a temporary file, so a refused conversion leaves the file
as it was. It may not name the source file.

Dialects that share a schema convert into each other: Markdown, Org and
plain text share `prose@1`; JSON and CSV share `data@1`; PGN and FEN share
`chess@1`. Converting from one schema to another, such as PGN to
Markdown, loses most of the file.

Some spellings never reach the graph, so they are not reported as lost:
reference definitions, ATX versus setext headings, `*` versus `_`, the
fence character, entities and backslash escapes, line endings and a
leading byte order mark. Each emitter writes one standard spelling.

### Text that reads well

```sh
lim convert notes.md --to org --readable
```

By default the output reads back exactly: read again, it gives the same
graph. For Org, that takes escapes such as `\star{}` and `\x{5B}`, which
read badly in Emacs. `--readable` writes what the Org manual recommends
instead, a zero-width space where Org would read text as markup. Each
paragraph or heading changed this way is listed (`L0502`), but the
conversion is not refused. `--readable` works only for Org.

### A file's own form

```sh
lim compile game.pgn --to canonical
```

`--to canonical` writes a file in its own dialect, through the graph: its
standard form. It is refused, with exit status 3, if anything would be
lost.

## Next

- [Command reference](reference.md#lim-convert): every flag of
  `lim convert`.
- [Problems](problems.md#l05xx-converting): the conversion codes.
