# Problems

`lim` reports what it finds wrong in a file as a *problem*: a place, a
severity, a code, a message and, mostly, help that says what to do. This
page explains the two formats problems are written in and lists every code.

## How problems are written

Problems go to **standard error**. Standard output carries the command's
own output (HTML, converted text, a graph), so `lim compile a.md > a.html`
writes the page and still shows the problems. Every other line for people
goes to standard error too: counts of what was lost, `built …` and
`watching …` from `lim build --watch`, and why a command stopped.

### The human format

This is the default, `--message-format human`:

```text
docs/a.md:3:1: error[L0301]: broken local link to gone.md
  help: fix the path, which is relative to this file (or, with a leading /, to the directory being built), or add the file
```

The first line is `path:line:column: severity[code]: message`:

- Lines and columns count from 1.
- A line ends at `\n`, `\r\n` or a lone `\r`, as in CommonMark.
- A column counts characters, not bytes.
- A leading byte order mark is not a column.
- A problem about a whole file has no line or column (`path: …`).
- A problem about no one file has no path (`error[L0402]: …`).

The `help:` line is there when the code has help, indented by two spaces.

### The JSON format

`--message-format json`, which every command takes, writes every line of
standard error as one JSON object instead. The format is meant for
editors and CI.

A problem looks like this (wrapped here; it is one line):

```json
{"type":"problem","file":"docs/a.md","line":3,"column":1,
 "range":{"start":{"byte":5,"line":2,"column":0},
          "end":{"byte":17,"line":2,"column":12}},
 "severity":"error","code":"L0301",
 "message":"broken local link to gone.md","help":"fix the path, …"}
```

- `line` and `column` are where the problem starts, counted from 1, as the
  human format prints them.
- `range` counts from 0. It gives each end's byte offset in the file and
  that end's line and column, with columns counted in characters. Byte
  offsets count a leading byte order mark; lines and columns do not.
- `file`, `line`, `column`, `range` and `help` are `null` when the problem
  has none.

Any other line is a note, such as a count of problems or what a command
did:

```json
{"type":"note","message":"3 problems in 2 of 193 files"}
{"type":"note","message":"checked 193 files in 0.12 s"}
```

A line that says why a command stopped is an error:

```json
{"type":"error","message":"read nothing.md: No such file or directory (os error 2)"}
```

Keys come in no set order.

An unknown option, a missing argument or a value an option does not take
is found while the command line is read, before any format is chosen, so
it is always plain text, with exit status 2. Other usage errors, such as
`-` without `--dialect` or a query that does not parse, also exit 2 but
are written in the format asked for.

### Severity and exit status

The severity, `error`, `warning` or `note`, says how much a problem matters
to a reader:

- An **error** is something the file gets wrong: a broken link, a missing
  fragment, a duplicate id, a file that does not parse, an illegal move, a
  wrong `Liminal.toml`.
- A **warning** is something read in a way that may not be what was meant,
  or something to check: an `--exclude` given that matches nothing, a file
  that is not UTF-8, receipts nothing asks for.
- A **note** is information, such as that more problems were not reported,
  or that a link was left as written.

The severity decides the exit status, the same way in either format:

- `lim check` exits 4 if it reported any error. With `--strict`, a warning
  counts too.
- `lim build`, `lim compile` and `lim convert` exit 0 with problems, having
  written what they could. With `--strict` they exit 4 if they reported any
  error or warning, except a loss accepted with `--accept-loss` and a change
  `--readable` lists.
- A note never changes the exit status.

A refusal exits 3, a failure 1 and a usage error 2, whatever the format. See
[Exit status](reference.md#exit-status).

## Codes

A code is an `L` and four digits. Codes are grouped by what found the
problem:

| Group | What finds it |
|---|---|
| `L00xx` | Reading files |
| `L01xx` | A dialect parsing a file |
| `L02xx` | Resolving the graph |
| `L03xx` | Checking a site's links |
| `L04xx` | Building a site |
| `L05xx` | Converting |
| `L06xx` | Effects and receipts |
| `L07xx` | `Liminal.toml` and `lim init` |
| `L08xx` | Declared classes and `lim-query` blocks |

A code keeps its meaning. One that is no longer reported stays listed here,
marked retired, and is never given to another problem.

## L00xx: reading files

### L0001: no dialect claims the file (warning)

The file's extension is one no dialect claims, so it was read as plain text.

```text
$ lim compile notes.unclaimed
notes.unclaimed: warning[L0001]: no dialect claims this file; read as text@1
  help: name a dialect with --dialect, or give the file an extension a dialect claims (see `lim dialects`)
```

To fix it, pass `--dialect NAME`, or rename the file to an extension a
dialect claims. `lim build` copies such files into the site as they are,
without this problem, since a folder of documents holds many of them.

### L0002: a file that is not UTF-8 (warning)

`lim build` found a file that a dialect claims, or that `[build] pages`
names, but that is not UTF-8. It was copied into the site as it is, not
rendered as a page.

```text
$ lim build docs --out site
docs/latin.md: warning[L0002]: not UTF-8; copied as an asset, not rendered
  help: save it as UTF-8 to have it rendered as a page
```

To fix it, save the file as UTF-8.

### L0003: a file name that is not UTF-8 (warning)

`lim build` skipped a file whose name is not UTF-8.

```text
docs: warning[L0003]: skipped a file whose name is not UTF-8: caf�.md
  help: rename it to a UTF-8 name to have it read
```

To fix it, rename the file.

### L0004: a file too large to be a page (warning)

`lim build` found a file that would be a page but is larger than 8 MiB. It
was copied into the site as it is, not read, so that a tree of large
generated files does not have to fit in memory.

```text
docs/dump.json: warning[L0004]: 12 MiB is more than the 8 MiB a page may be; copied as an asset, not rendered
  help: split it into smaller files, or list it under [build] copy in Liminal.toml to copy it without this warning
```

To fix it, split the file, or name it in `[build] copy` to copy it without
the warning.

## L01xx: parsing

These come from the dialect that read the file. A file is never rejected
for them: the rest of the file is still read. But a file with any of them
was not read exactly as written. So `lim convert` refuses it without
`--accept-loss` ([L0503](#l0503-not-converted-error)), and
`lim compile --to canonical` refuses it outright
([L0504](#l0504-no-canonical-form-error)).

### L0100: nesting too deep (warning)

Nesting deeper than the dialect reads (128 levels in Markdown and JSON) is
read as text from that point.

```text
deep.json:1:129: warning[L0100]: nesting deeper than 128 levels is read as text
  help: nest fewer levels; what is deeper is shown as text
```

To fix it, nest fewer levels.

### L0101: more problems follow (note)

PGN, FEN, JSON and CSV report at most 100 problems in a file. This note
marks where they stopped.

```text
ragged.csv:102:1: note[L0101]: more problems follow; they are not reported
  help: fix the problems above, then run again to see the rest
```

To fix it, fix the problems listed, then run the command again to see the
rest.

### L0102: a problem a dialect found (error)

This is for dialects with no code of their own for a problem. No dialect in
this repository uses it; it is for dialects added from outside.

```text
a.x:1:1: error[L0102]: <what the dialect says>
```

To fix it, do what the message says, or see the dialect's documentation.

### L0110: a problem in PGN (error)

A tag, move or result in a PGN game is not right. The most common case is a
move that is not legal in its position. The moves after it in the same line
are kept as text, not checked.

```text
g.pgn:1:13: error[L0110]: `Ke3` is not legal in this position; the moves after it in this line are not checked
```

To fix it, correct the move. The message says what was expected.

### L0111: a problem in FEN or EPD (error)

A FEN or EPD record is not one, or describes an impossible position.

```text
p.fen:1:1: error[L0111]: this is not a FEN record
```

To fix it, correct the record: six fields, separated by spaces, starting
with the piece placement.

### L0120: a problem in JSON (error)

The JSON is not well formed, or there is text after its value. JSON Lines,
for example, has everything after the first value ignored.

```text
lines.json:2:1: error[L0120]: text after the top-level value is ignored
  help: fix the JSON at this place; a file that is not plain JSON, such as JSON with comments, can be left out with --exclude or [build] exclude
```

To fix it, correct the JSON. To read JSON Lines, split the file into one
file a value. A file that is not meant to be plain JSON can be left out.

### L0121: a problem in CSV (error)

A row of a CSV file does not fit, such as a row with more cells than the
header.

```text
ragged.csv:2:1: error[L0121]: this row has 3 cells and the header has 2; the extra cell is keyed "column 3"
  help: give each row as many cells as the header has, and close each quoted field; a file that is not plain CSV, such as one with comment lines, can be left out with --exclude or [build] exclude
```

To fix it, give every row as many cells as the header has. A file that is
not plain CSV, such as one that starts with `#` comment lines, can be left
out.

### L0130: Org read in another way (warning)

Org text was read in a way other than it may have been meant, such as a
heading deeper than Org's six levels.

```text
deep.org:1:1: warning[L0130]: a heading deeper than level 6 is read as level 6
```

To fix it, rewrite the text as the message suggests.

### L0140: code that does not parse (error)

A program in Tessel, or a file in a language a grammar file defines, a
language of code or of documents, does not read. A document the grammar
makes that nests too deep is said here too.

```text
s.tessel:1:10: error[L0140]: expected a parameter name, found `{`
```

To fix it, correct the syntax at the place given.

### L0141: code that does not check (error)

The program parses, but it uses a name that is not defined there, defines
one twice, calls a function with the wrong number of values, or gives a
value of the wrong type. In a document language, a name the file uses,
such as an abbreviation, is defined nowhere: the grammar's `@use` says
what the problem is called.

```text
c.tessel:1:13: error[L0141]: `y` is not a variable here
```

To fix it, define the name, or use one that is defined.

### L0142: a grammar file that does not read (error)

A `.grammar` file, which defines a language, has a mistake: a rule or
token it names does not exist, a pattern does not read, a template names
a field its rule does not have.

```text
bad.grammar:3:8: error[L0142]: no rule or token `value`
```

To fix it, correct the grammar at the place given; files of the language
are read again when it is saved.

### L0143: a call across languages with the wrong number of values (error)

One part of a program imports a function that another part defines, or
that an interface file describes, and they disagree on how many values
it takes. `lim make` says so before it compiles anything, and `lim check`
says so for a project's `[programs]`.

```text
quad.tessel:1:11: error[L0143]: `twice` takes 2 values at twice.iface:2, but this part imports it as taking 1 value
```

To fix it, make the two agree: the part that defines the function, its
interface file, and every part that uses it.

### L0144: a call across languages with the wrong types (error)

As L0143, but the parts agree on how many values the function takes and
disagree on their types, or on the type of its value.

```text
quad.tessel:1:11: error[L0144]: `twice` is fn(f64) -> f64 at twice.iface:1, but this part imports it as fn(i64) -> i64
```

To fix it, make the types agree. An interface file's types are the IR's:
`i8` to `i64`, `u8` to `u64`, `f32`, `f64`, `bool` and `ptr`.

### L0145: a function two parts of a program define (error)

Two parts of a program export a function of the same name, so the linker
could not tell which one a call means.

```text
quad.scale:1:7: error[L0145]: `quad` is defined here and at quad.tessel:2: a program has one function of a name
```

To fix it, rename one of them, or keep one of them to its own part.

### L0150: a footnote the page leaves out (warning)

In GFM and the superset, a page shows only the footnotes its references
use, and of two definitions with one label, only the first. The others
are text in the file that the page never shows.

```text
notes.md:3:1: warning[L0150]: footnote [^later] is never referenced, so the page leaves it out
  help: refer to it where the note belongs, or delete it; a page shows only the footnotes its references use, and of two with one label only the first
```

To fix it, refer to the footnote where the note belongs, with `[^later]`,
or delete the definition. `lim fmt` leaves a file with this warning as it
is, since writing it out again would drop the definition.

## L02xx: resolving

These are found while the parsed file becomes a graph. They are placed at
the item they are about.

### L0201: an unresolved reference (error)

A reference names an id that nothing in the document has. No dialect in
this repository writes references by name yet.

```text
a.x:4:1: error[L0201]: nothing has the id "intro" this refers to
  help: give the node it means that id, or fix the name in the reference
```

To fix it, give the node it means that id, or fix the name in the
reference.

### L0202: an id given to more than one node (error)

Two nodes of the graph claim one id. Neither keeps it. This shows with
`--to graph`, or under `--to canonical`. In HTML, the same ids are
reported as [L0401](#l0401-a-duplicate-id-in-a-page-error).

```text
$ lim compile ids.md --dialect gfmx --to graph
ids.md:1:1: error[L0202]: the id "b" is given to more than one node
  help: give each node an id of its own
ids.md:3:1: error[L0202]: the id "b" is given to more than one node
  help: give each node an id of its own
```

To fix it, give each node an id of its own.

## L03xx: links

`lim build` checks every local link in a site.

### L0301: a broken local link (error)

A link names a file that is not in the directory being built. A URL in raw
HTML, such as `<img src="gone.png">`, is checked too, and reported at its
value.

```text
docs/a.md:3:1: error[L0301]: broken local link to gone.md
  help: fix the path, which is relative to this file (or, with a leading /, to the directory being built), or add the file
```

To fix it, correct the path or add the file. A path is relative to the
linking file; one starting with `/` is relative to the directory being
built.

A link to a file that is there but that the site leaves out is a warning
under the same code, with its own help: a file `--exclude` or
`[build] exclude` leaves out, one whose name, or a directory's on its
path, starts with `.`, or a page the site leaves out as a draft. These
make `lim check` exit 4 only under `--strict`.

```text
docs/a.md:3:1: warning[L0301]: link to a file left out of the build: drafts/d.md
  help: files and directories whose names start with a dot, and those excluded, are not built; link to a file that is, or stop leaving it out
docs/a.md:3:18: warning[L0301]: link to a draft, which the site leaves out: post.md
  help: build drafts too with [build] drafts = true in Liminal.toml, or say draft: false in the page's front matter
```

To fix it, link to a file the site builds, or have the site build this
one: take it out of the exclude patterns, rename it or its directory
without the leading `.`, or, for a draft, pass `--drafts`, set
`drafts = true` under `[build]`, or say `draft: false` in its front
matter.

### L0302: a fragment that matches nothing (error)

A link's `#fragment` matches no id in the page it names.

```text
docs/a.md:3:14: error[L0302]: link fragment #nope matches nothing in b.md
  help: link to an id b.md has: #b and #version-01
```

To fix it, link to an id the page has. The help lists the page's ids, or
the first five and how many more there are. A heading's id is made as
GitHub makes it: lower case, with spaces as `-`, and without most
punctuation, `.` included. When the page has an id that differs only in
case or in `.`s, the help names it instead:

```text
docs/a.md:3:14: error[L0302]: link fragment #Version-0.1 matches nothing in b.md
  help: did you mean #version-01? A fragment must match an id exactly, case and all
```

When the page writes `{#id}` after a heading but is read as GFM, which
does not read it, the help says to read Markdown as the superset
(`markdown = "gfmx"` under `[build]`).

### L0303: a link out of the directory being built (error)

A link climbs out of the directory being built, so the site would not hold
what it names.

```text
docs/a.md:3:29: error[L0303]: local link leaves the directory being built: ../../up.md
  help: build a directory that holds both files, or link with a full URL
```

To fix it, build a directory that holds both files, or link with a full URL.

### L0304: an Org heading or search link (note)

Org links to a heading (`[[*Heading]]`) or a search (`file:a.org::text`) are
not resolved yet. They are left as written. The message shows the link as
written, with no `%20` for its spaces.

```text
docs/o.org:2:1: note[L0304]: Org heading and search links are not resolved; left as written: *Home Page
  help: link to the file itself; Org heading and search links are not resolved yet
```

To fix it, link to the file itself, or to a heading's id with `#id`.

### L0305: a citation of a work no bibliography has (error)

A citation in the Markdown superset (`[see @knuth84, p. 3]`) names a work
by its key, and no bibliography of the workspace gives that key: no BibTeX
file (`.bib`) has an entry with it, and no CSL-JSON file
[`[cite] bibliography`](config.md#cite) lists has an item with it as its
`id`. Keys match exactly, case and all. The problem is at the key.

```text
docs/paper.md:3:17: error[L0305]: no bibliography of the workspace gives @shanon48
  help: did you mean @shannon48? A key must match exactly, case and all
```

The help names the closest key, or, with none close, the bibliographies
to add the work to. With no bibliography at all, it says to add one; and
if the brackets were not meant as a citation, write `\[` for the `[`:
`\[@name]` is text.

### L0306: a bibliography that is not one (error)

[`[cite] bibliography`](config.md#cite) in `Liminal.toml` lists a file
that is not a CSL-JSON bibliography: one read as something other than
JSON, or copied as it is. Or a listed file is JSON but not CSL-JSON: it
is not an array of objects, or an item has no `id`, the key a citation
names it by. The problem is at the key in `Liminal.toml`, or at the
value in the file.

```text
refs.json:4:3: error[L0306]: this item has no `id`, the key a citation names it by
  help: list a CSL-JSON file, an array of items each with an "id"; a BibTeX file (.bib) is a bibliography without being listed
```

To fix it, give the item an `id`, or list the CSL-JSON file your
reference manager exports (in Zotero, *Export* as *CSL JSON*). A BibTeX
file need not be listed.

### L0307: a citation style that is not one (error)

[`[cite] style`](config.md#cite) in `Liminal.toml` names a file that is
not a CSL style: its root is not `<style>` in the CSL namespace, or the
style does not parse. The problem is at the key, with the citation
processor's reason. Until it is fixed, citations are formatted in the
default author-date style.

```text
Liminal.toml:6:9: error[L0307]: `[cite] style` names chicago.csl, which is not a CSL style: …
  help: name a CSL style (.csl), such as one of the Zotero Style Repository's: XML whose root is <style> in the CSL namespace
```

To fix it, name a `.csl` file such as one downloaded from the
[Zotero Style Repository](https://www.zotero.org/styles). A style that is
missing is [L0409](#l0409-a-file-the-settings-name-that-the-site-does-not-have-error).

### L0308: citations not formatted as their style says (warning)

The citation processor formatted a page's citations but warned of
something it could not show, or could not format them at all, in which
case they are shown as written. A warning comes from a work whose
variable is not of the kind the style shows it as: a date that is not a
CSL date, or a name variable that is not a list of names. The problem is
at the page's first citation.

```text
paper.md:3:6: warning[L0308]: a citation of this page is not formatted as its style says: date element for variable with non-date value title
  help: give each variable the style shows a value of its kind in the works the page cites: a date such as `issued` a CSL date, {"date-parts": [[2020]]}, and a name such as `author` a list of names
```

To fix it, correct the work in its bibliography, or the style if it
shows a variable as what it is not.

## L04xx: building a site

### L0401: a duplicate id in a page (error)

Two elements of one page have the same `id`, so a link to it finds only the
first. Ids made for headings are kept apart (`b`, `b-1`); this is about ids
an author gives, with `{#id}` or in raw HTML (`<div id="d">`).

```text
docs/a.md:5:1: error[L0401]: id #d is given to more than one element of a.html
  help: give each element an id of its own
docs/a.md:7:1: error[L0401]: id #d is given to more than one element of a.html
  help: give each element an id of its own
```

To fix it, give each element an id of its own. `lim compile` reports the
same for one file, for ids given with `{#id}`.

### L0402: two files would write one page (error)

Two sources would write the same file of the site. Every such file is
listed, and each is written from one of its sources, which the problem
names; the others are left out of the site. The rest of the site is built,
as it is with a broken link, and `--strict` makes the build fail. For
example, `r.json` beside `r.md` is written to `r.json.html`, which
`r.json.md` writes too. Pages come before copied files, so a page `a.md`
beside a file `a.html` writes `a.html`, and the file is not copied.

```text
error[L0402]: r.json and r.json.md would both be written to r.json.html; the build writes the one from r.json
  help: rename one of the files, move it to another directory, or leave it out with --exclude, so that each writes a page of its own
```

To fix it, rename or move one of the files, or leave it out with
`--exclude`. When `--graph` is one cause, the help says that `--graph`
writes `graph.json`.

### L0403: a style that names no file (error)

`--style`, or `[style] css` in `Liminal.toml`, names no file the site
copies, and is not a URL.

```text
docs: error[L0403]: --style missing.css names no file the site copies
  help: give a path from the directory being built to a .css file in it, or a URL
Liminal.toml: error[L0403]: `[style] css` names missing.css, which is no file the site copies
  help: give a path from the directory being built to a .css file in it, or a URL
```

To fix it, give a path from the directory being built to a `.css` file in
it, or a URL.

### L0404: an exclude that matches nothing (warning)

An `--exclude` pattern matched no file or directory, which is usually a
mistyped pattern.

```text
docs: warning[L0404]: --exclude nothing/* matched no file or directory
  help: check the pattern: one without / matches a name at any depth, one with / the path from the directory being built
```

To fix it, check the pattern, or remove it.

### L0405: a shared node that differs between pages (warning)

A node that pages share, such as a chess position, has different contents
in two pages. The one from the page named is kept. No dialect in this
repository gives a shared node different contents today.

```text
docs: warning[L0405]: shared node <node id> differs between pages; the one from a.md is kept
  help: make the node the same in every page that has it
```

To fix it, make the node the same in every page.

### L0406: an output directory lim build may not use (error)

`lim build` clears its output directory before writing. It refuses one that
it did not write: a directory that is not empty and has no `.liminal-site`
marker, a symbolic link, or a path that is not a directory. The build stops.

```text
site: error[L0406]: refusing to write into the output directory: it is not empty and has no .liminal-site file from an earlier lim build
  help: give --out a new or empty directory; lim build clears only a directory it wrote
```

To fix it, do what the help says for the case: give a new or empty
directory, the real directory behind a link, or a path that is a directory.

### L0407: an output directory that holds the sources (error)

`--out` names a directory that holds the directory being built. Clearing it
would delete the sources, so the build stops.

```text
.: error[L0407]: the output directory holds docs, the directory being built
  help: give --out a directory outside the one being built, or one inside it
```

To fix it, give `--out` a directory outside the one being built, or one
inside it, which the build skips.

### L0408: math that is not rendered (warning)

TeX in `$…$`, `$$…$$` or a `math` code block that does not parse, or that
defines a macro, is too long or nests too deeply, is shown on the page as
it is written, in a `code` element, instead of as math. `lim build` and
`lim check` report it, and so does `lim compile`, though it writes all TeX
as it is written.

```text
notes/a.md:4:1: warning[L0408]: TeX not rendered as math: parsing error: unbalanced group found, expected it to be closed with `}`
  help: fix the TeX; if it is not meant as math, write it in a code span or escape its `$`
```

To fix it, fix the TeX. If the dollar signs were not meant as math, as in a
price, escape them (`\$5`) or put the text in a code span.

### L0409: a file the settings name that the site does not have (error)

`[site] head`, `[site] footer`, `[site] favicon`, `[cite] bibliography`
or `[cite] style` in `Liminal.toml` names a path that is no file in the
directory being built. The text of `head` and `footer` goes into every
page, and the style is read to format citations, so for those a symbolic
link that leads out of the directory, or to a file or directory whose name
starts with `.`, such as `.env`, is refused too, as is anything but a
regular file.

```text
Liminal.toml:2:1: error[L0409]: `[site] head` names parts/head.html, which is no file in the directory being built
  help: give a path from the directory being built to a file in it
```

To fix it, fix the path, which is relative to the directory being built,
or add the file. A favicon may also be a URL.

### L0410: a front matter value the site cannot read (warning)

A page's front matter gives `draft`, `toc`, `order` or `date` a value the
site does not understand. The key is ignored, as if it were not there.

```text
notes/a.md:2:8: warning[L0410]: front matter `draft` must be true or false, not "maybe"
  help: write draft: true or draft: false
```

To fix it, give the value the form the message names: `true` or `false`
for `draft` and `toc`, a whole number for `order`, and a date such as
`2026-12-22` for `date`.

## L05xx: converting

### L0501: something the target cannot carry (warning)

`lim convert` lists, in source order, each thing in the graph that the
target dialect cannot write, then counts each kind:

```text
$ lim convert clean.pgn --to commonmark
clean.pgn:1:1: warning[L0501]: chess.game is not carried by commonmark@0.31.2
clean.pgn:1:4: warning[L0501]: chess.line is not carried by commonmark@0.31.2
clean.pgn:1:4: warning[L0501]: chess.move is not carried by commonmark@0.31.2
clean.pgn:1:7: warning[L0501]: chess.move is not carried by commonmark@0.31.2
clean.pgn:1:10: warning[L0501]: chess.result is not carried by commonmark@0.31.2
clean.pgn: 1 lost: chess.game
clean.pgn: 1 lost: chess.line
clean.pgn: 2 lost: chess.move
clean.pgn: 1 lost: chess.result
clean.pgn: error[L0503]: not converted: commonmark@0.31.2 cannot carry everything in it
  help: pass --accept-loss to convert anyway
```

If anything is lost, the conversion is refused
([L0503](#l0503-not-converted-error)) unless `--accept-loss` is given. To
fix it, convert to a dialect that carries it, or accept the loss.

### L0502: something written to read naturally (note)

With `--readable`, the emitter wrote something to read naturally, so the
text no longer reads back exactly. Changes do not refuse a conversion.

```text
code.md:1:1: note[L0502]: paragraph: written with zero-width spaces (U+200B) that keep Org from reading syntax here; they read back as part of the text
code.md: 1 changed: paragraph: written with zero-width spaces (U+200B) that keep Org from reading syntax here; they read back as part of the text
```

Leave out `--readable` for text that reads back exactly.

### L0503: not converted (error)

The conversion was refused, with exit status 3, and nothing was written.
Either the target cannot carry something ([L0501](#l0501-something-the-target-cannot-carry-warning)),
or the file was not read exactly as written (an `L01xx` problem above it).

```text
clean.pgn: error[L0503]: not converted: commonmark@0.31.2 cannot carry everything in it
  help: pass --accept-loss to convert anyway
```

A file that was not read exactly as written says so:
`not converted: it was not read exactly as written`.

`lim fmt` reports a file it leaves as it is under this code too, as
`not formatted: …; the file is left as it is`. Its reasons are the same
two, or that the formatted text would render differently. It formats the
other files, then exits 3.

```text
$ lim fmt notes.md
notes.md:3:1: warning[L0150]: footnote [^later] is never referenced, so the page leaves it out
  help: refer to it where the note belongs, or delete it; a page shows only the footnotes its references use, and of two with one label only the first
notes.md: error[L0503]: not formatted: it was not read exactly as written; the file is left as it is
  help: lim fmt rewrites a file only when nothing is lost; `lim convert notes.md --to gfm@0.29 --accept-loss` shows what it would write
```

To fix it, pass `--accept-loss` to write what can be written, or fix the
problems listed. `lim fmt` takes no `--accept-loss`: fix the problems
listed, or leave the file as it is.

### L0504: no canonical form (error)

`lim compile --to canonical` was refused, with exit status 3, and nothing
was written. Either the file was not read exactly as written, or its own
dialect's emitter cannot carry everything read. The problems that are its
reason follow it.

```text
deep.json: error[L0504]: no canonical form: it was not read exactly as written, so its canonical form would not be faithful
  help: fix the problems listed below, then compile it again
deep.json:1:129: warning[L0100]: nesting deeper than 128 levels is read as text
  help: nest fewer levels; what is deeper is shown as text
```

To fix it, fix the problems listed. When the emitter is the reason, the help
gives the `lim convert` command that writes the file without what it cannot
carry.

## L06xx: effects

These are reported when a receipts file is given with `--receipts`. Each is
counted for the file, or for the site.

Code blocks marked `run` (see [Running code blocks](run.md)) have problems
here too, each at the block's first line. L0601 and L0602 cover them as
well, and L0605, L0606 and L0607 are theirs alone.

### L0601: requests with no receipt (warning)

The file asks for work that the receipts file has no receipt for, so its
results are not shown.

```text
start.fen: warning[L0601]: requests with no receipt yet: 1
  help: run the work (`lim effects run`) and pass its receipts file with --receipts
```

To fix it, run the work and pass the new receipts file.

A code block marked `run` has this problem when it has not been run yet.
It is reported only when the workspace has a `.liminal/receipts`
directory, so a page whose blocks were never run checks clean.

```text
notes.md:3:1: warning[L0601]: this block has not been run yet
  help: run it with `lim run`; `--block tally` runs this one alone
```

To fix it, run the block with `lim run`.

### L0602: receipts that report a failure (warning)

The receipts for some of the file's requests say the work failed.

```text
start.fen: warning[L0602]: receipts that report a failure: 1
  help: the receipts file says why each failed; fix that and run the work again
```

To fix it, see why in the receipts file, fix that, and run the work again.

A code block marked `run` has this problem when `lim run` could not start
it, for example because its interpreter is not installed. A block that ran
and failed is not a problem: the page shows its output and exit status.

```text
notes.md:3:1: warning[L0602]: this block could not be run: `python3` was not found; is it installed and on PATH?
  help: fix that, then run it again with `lim run`; `--block 1` runs this one alone
```

To fix it, fix what the message says, and run the block again.

### L0603: receipts nothing asks for (warning)

The receipts file has receipts for work that the file, or no page of the
site, asks for: the file changed since the work was run.

```text
start.fen: warning[L0603]: receipts for work this file no longer asks for: 1
  help: make the receipts file again from the requests as they are now (`lim effects requests`)
```

To fix it, write the requests again with `lim effects requests` and run
them.

### L0604: receipts that disagree (warning)

Two receipts answer the same request differently. The first is used. A
repeat of the same receipt is not a problem.

```text
start.fen: warning[L0604]: receipts not used, because an earlier one answers the same request differently: 1
  help: keep one receipt for each request in the receipts file
```

To fix it, keep one receipt for each request.

### L0605: a code block that changed since it was run (warning)

The code of a block marked `run` is not the code its output came from.
The page still shows the old output, marked as out of date.

```text
notes.md:3:1: warning[L0605]: this block changed since it was run; the output shown is from before
  help: run it again with `lim run`; `--block tally` runs this one alone
```

To fix it, run the block again with `lim run`. A block is matched to its
old output by its name, so give it an id, such as `{#tally}`, to keep the
match when blocks move.

### L0606: a code block `lim run` cannot run (warning)

A block is marked `run`, but `lim run` does not run its language. It is
shown as code, with no output.

```text
notes.md:3:1: warning[L0606]: `ruby` blocks cannot be run, so this one is shown as code
  help: lim run runs sh, bash, python, c, rust, lean and tessel blocks; take `run` out of the info string to show the block as code alone
```

To fix it, take `run` out of the info string, or write the block in a
language `lim run` runs.

### L0607: two code blocks marked `run` with one name (warning)

Two blocks marked `run` on one page have the same name: the same id, or
an id of digits alone that is also another block's place. `lim run
--block` refuses the name, and neither block's old output is shown when
its code changes.

```text
notes.md:9:1: warning[L0607]: another block marked run, at line 3, is named `tally` too
  help: give each block marked run an id of its own, such as {#tally}; an id of digits alone may be another block's place
```

To fix it, give each block an id of its own.

## L07xx: settings

These are found in a site's `Liminal.toml` (see
[the settings](config.md)), or by `lim init`. A key with a problem is left
out, and the rest of the file is used.

### L0701: a `Liminal.toml` that is not TOML (error)

The file is not TOML, so nothing in it is used, and the command stops with
exit status 1.

```text
$ lim check
Liminal.toml:1:6: error[L0701]: unclosed table, expected `]`
  help: fix the TOML at this place; docs/guide/config.md shows every key
```

To fix it, fix the TOML where the problem points.

### L0702: a section or key `Liminal.toml` does not have (error)

A key that does not exist, such as a misspelled one, or one in the wrong
section.

```text
Liminal.toml:1:1: error[L0702]: `title` is not a section of Liminal.toml
  help: put it under [site]
Liminal.toml:3:1: error[L0702]: `name` is not a key of [site]
  help: the keys of [site] are title, base_url, lang, description, favicon, head, footer, index, feed
```

To fix it, spell the key as the help lists it, or move it under the section
the help names.

### L0703: a value of the wrong type (error)

```text
Liminal.toml:5:1: error[L0703]: `[build] exclude` must be a list of strings, not a string
  help: write it like exclude = ["drafts"]
```

To fix it, write the value as the help shows.

### L0704: a value that is not allowed (error)

The value has the right type, but not one of the values the key takes.

```text
Liminal.toml:6:1: error[L0704]: `[build] markdown` must be "gfm", "commonmark" or "gfmx", not "rst"
  help: gfm is GitHub Flavored Markdown, commonmark is strict CommonMark, and gfmx is the Markdown superset
```

To fix it, pick one of the values the message lists.

### L0705: a file `lim init` would overwrite (error)

`lim init` writes nothing if any file it would write is there already. It
reports each one and exits 1.

```text
$ lim init
index.md: error[L0705]: lim init would overwrite this file, so it wrote nothing
  help: run lim init in a new or empty directory, or move the file away first
```

To fix it, run `lim init` in a new or empty directory, or move the files it
names away first.

### L0706: a `[build] out` that leads out of the root (error)

A `Liminal.toml` comes with the directory it is in, so a cloned repository
may carry one. Its `[build] out` must name a directory inside the root: not
an absolute path, a drive, `..`, the root itself, or a path through a
directory whose name starts with `.`, such as `.git` in any case, which a
build would clear. Such a key is left out, and `lim build` then needs
`--out`.

```text
Liminal.toml:5:1: error[L0706]: `[build] out` climbs out of the root with `..`: ../public
  help: name a directory inside the root, such as out = "site"; to write the site elsewhere, pass --out
```

Before anything is cleared or written, the output directory is checked
again with symbolic links resolved. If a link leads it out of the root, or
into a directory inside it whose name starts with `.`, `lim build` stops
with exit status 1, and `lim serve` serves from a temporary directory
instead.

```text
Liminal.toml: error[L0706]: `[build] out` is public/html, which leads to /home/me/other/html, not inside the root /home/me/notes
  help: name a directory inside the root, such as out = "site"; to write the site elsewhere, pass --out
```

To fix it, name a directory inside the root, or pass `--out` to write the
site elsewhere: only a directory given on the command line may be outside.

### L0707: a `Liminal.toml` another user could have written (error)

On Unix, a `Liminal.toml` found in the directory given or by looking up
from the current one is not read, and the command stops with exit status
1, if:

- it, or the file it links to, belongs to another user, or is not a
  regular file;
- everyone, or a group other than your own, may write to it;
- its directory belongs to someone other than you or root, or everyone or
  a group other than your own may write to the directory;
- `lim` cannot tell which user it runs as (it asks `/proc/self` on Linux).

The file is opened once, checked through that handle and read from it, so
it cannot be swapped between the check and the read.

```text
Liminal.toml: error[L0707]: not read, because every user may write to it (mode 666)
  help: check what it says, then pass --config Liminal.toml to read it anyway, or --no-config to read none; chmod o-w Liminal.toml makes it safe to find
```

To fix it, make the file and its directory yours and writable by you alone
(`chmod o-w Liminal.toml .`), or name it with `--config PATH` to read it
without these checks, or pass `--no-config`.

## L08xx: classes and queries

These are about the classes `[classes]` in `Liminal.toml` declares (see
[the settings](config.md#classes)), and about queries in `lim-query`
blocks (see [queries](query.md)). `lim check`, `lim build` and the language
server report them; `lim compile` reads no `Liminal.toml` and shows a
query block as code, so it reports none.

### L0801: an attribute value of the wrong type (warning)

A node has a declared class, and one of its attributes is declared
`"date"`, `"number"` or `"bool"`, but its value is not one.

```text
notes.md:3:29: warning[L0801]: `due` of .task must be a date, not "tomorrow"
  help: write the date as YYYY-MM-DD, such as due=2026-12-31
```

A date is a real day written `YYYY-MM-DD`; a number is digits with an
optional sign, fraction and exponent, such as `3`, `-0.5` or `1e3`; a bool
is `true` or `false`. To fix it, write the value in that form, or change
the type the class declares.

### L0802: an attribute value the class does not allow (warning)

A node has a declared class, and one of its attributes is declared as a
list of values, but its value is not in the list.

```text
notes.md:3:15: warning[L0802]: `status` of .task must be "open" or "done", not "closed"
  help: write one of the values the class allows, or add this one to its list in Liminal.toml
```

To fix it, write one of the values the message lists, or add the value to
the class's list.

### L0803: a required attribute that is missing (warning)

A node has a declared class whose `required` list names an attribute the
node does not have. On a heading, the attribute is looked for on the
heading itself.

```text
notes.md:7:1: warning[L0803]: this heading has the class .task, which needs the attribute `status`
  help: add status=… to its attributes, or take `status` out of `required` under [classes.task] in Liminal.toml
```

To fix it, add the attribute, or take it out of the class's `required`
list.

### L0804: a query that does not parse (error)

The query of a `lim-query` block is not a query. The problem points at the
part of the query that is wrong, and the block is shown in the page as a
plain code block instead of a table of results.

```text
notes.md:12:12: error[L0804]: the query of this lim-query block does not parse: `nope` is not a kind; the block is shown as code
  help: the kinds are heading, task, list-item, paragraph, div, span, code, link, table
```

To fix it, write the query as [queries](query.md) describes. `lim query`
reports the same errors for a query given on the command line, and exits
with status 2.
