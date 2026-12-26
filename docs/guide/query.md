# Queries

A query finds things across your files: every heading, every task,
every node you gave an id, a class or an attribute, and every entry of a
bibliography. You can run one in a
terminal with `lim query`, in Neovim with `:LimQuery`, or write one in a
page as a `lim-query` block, which a built site shows as a table of
results.

```sh
lim query 'class:task attr.status!=done sort:attr.due'
```

## What a query finds

A query looks at *elements*. These are the elements of a page:

| Kind | What it is |
|---|---|
| `heading` | Every heading |
| `task` | A GFM task list item, `- [ ]` or `- [x]`, with the attribute `done=true` or `done=false` |
| `list-item` | Another list item given an id, class or attribute on its first line (`- {.idea}`) |
| `paragraph` | A paragraph given them on the line before it (`{.quote}`) |
| `div` | A fenced div (`::: {.note}`), an alert, or a block wrapped for its attributes |
| `span` | A span (`[text]{.term}`) |
| `code` | A code block or inline code given an id, class or attribute |
| `link` | A link or image given them |
| `table` | A table given them |
| `record` | An entry of a language's own with an id, a class or fields, such as a BibTeX entry: its key is its id, its type its class and its fields its attributes |

Each element has a kind, an id if it has one, its classes, its
attributes, and its text: the heading's text, or the first words of the
rest, up to 120 characters. Classes and attributes come from the Markdown
superset (`markdown = "gfmx"`, see [Writing](writing.md#attributes)), or
from a language's grammar, as a screenplay's scenes have the class
`scene`; headings and tasks are found in plain GFM too.

Attributes on a heading apply to its whole section, from the heading to
the next heading of its level or above:

```markdown
## Fix login {.task status=open due=2026-12-30}

What is wrong, and [the issue](issues.md#login).
```

This heading is an element of class `task`, and its section holds the
link to `issues.md`, so `links-to:issues.md` finds it.

For a task, a trailing `{#id .class key=value}` after its text is the
task's own: `- [ ] Write the tests {#tests owner=ann}`.

## The language

A query is terms separated by spaces. An element matches when every term
does.

| Term | Matches an element that… |
|---|---|
| `class:NAME` | has the class `NAME` |
| `kind:KIND` | is of that kind (see the table above) |
| `id:NAME` | has the id `NAME` |
| `path:GLOB` | is in a file the pattern matches, or under a directory it matches |
| `attr.KEY` | has the attribute `KEY` |
| `attr.KEY=VALUE` | has `KEY` with that value |
| `attr.KEY!=VALUE` | does not have `KEY` with that value, or does not have `KEY` |
| `attr.KEY<VALUE`, `<=`, `>`, `>=` | has `KEY` with a value before or after `VALUE` |
| `links-to:PATH`, `links-to:PATH#ID` | holds a link to the file `PATH`, or to its id `ID` |
| `linked-from:PATH` | is linked to from the file `PATH` |
| `cites:KEY` | holds a citation of the work `KEY`; `cites:@KEY` too |
| `text:WORD`, or `WORD` alone | has `WORD` in its text, in any case |

- A `-` before a term negates it: `-attr.status=done`, `-path:archive`.
- A comma means any of the values: `class:task,bug` matches either class,
  and `kind:heading,task` either kind.
- Double quotes hold a value with spaces or commas: `text:"fix login"`,
  `attr.owner="Ann Lee"`. Inside them, write `\"` for a quote and `\\` for
  a backslash.
- `<`, `<=`, `>` and `>=` compare as numbers when both sides are numbers,
  and as text otherwise. Dates written `YYYY-MM-DD` compare as text in
  date order, so `attr.due<2027-01-01` finds what is due before 2027.
  `=` treats `2` and `2.0` as the same number.
- `path:` patterns are those of `--exclude` (see
  [Sites](sites.md#what-is-read)): `notes` matches a directory or file
  named `notes` anywhere, `notes/**` everything under the top-level
  `notes`, and `*.md` any Markdown file.
- `links-to:` and `linked-from:` take paths from the root, and follow
  links as `lim check` resolves them. A heading holds the links of its
  section. `linked-from:` finds the elements a link names by its id, and
  every element of a page a link points at without a `#fragment`.
- `cites:` takes the key a [citation](writing.md#citations) names a work
  by, matched exactly, case and all. A heading holds the citations of its
  section, so `kind:heading cites:knuth84` finds the sections that cite
  it.

Two more terms shape the results:

| Term | What it does |
|---|---|
| `sort:FIELD` | Orders by `path`, `text` or `attr.KEY`; `sort:-FIELD` reverses. `sort:attr.due,text` sorts by due date, then text. Elements without the attribute come last |
| `limit:N` | Keeps the first `N` |

Without `sort:`, results come in order of path, then of place in the file.
An empty query finds every element.

### Examples

| Query | Finds |
|---|---|
| `class:task attr.status!=done` | Tasks not marked done |
| `kind:task attr.done=false` | Open GFM tasks |
| `kind:task,heading attr.due<2027-01-01 sort:attr.due` | What is due before 2027, soonest first |
| `class:decision path:adr` | Decisions under `adr/` |
| `links-to:design.md#api -path:design.md` | What links to one heading of `design.md`, from elsewhere |
| `kind:heading linked-from:index.md` | Headings the index links to |
| `"open question" -class:answered limit:10` | Ten things that mention an open question |
| `kind:heading cites:knuth84,sicp` | The sections that cite either work |
| `kind:record attr.year<1980 sort:attr.year` | The works a bibliography lists from before 1980, oldest first |
| `class:article "information theory"` | The articles a bibliography lists that mention information theory |
| `class:scene path:scripts` | The scene headings of the screenplays under `scripts/` |

### When a query does not parse

The error says where and what to write instead:

```text
$ lim query 'class:task kind:nope'
<query>:1:17: error[L0804]: `nope` is not a kind
  help: the kinds are heading, task, list-item, paragraph, div, span, code, link, table
  class:task kind:nope
                  ^^^^
```

A field that does not exist, a kind or sort field that is not one, an
unclosed quote, a term with no value, `limit:` given twice and a `-`
before `sort:` or `limit:` are all errors. A bare word that looks like a
comparison, such as `status=open`, is one too: write `attr.status=open`.

## `lim query`

```sh
lim query 'kind:task attr.done=false' notes
```

`lim query QUERY [DIR]` reads the directory as `lim check` does, honouring
`Liminal.toml` and the same flags, and writes what the query finds. On a
terminal it writes a table:

```text
WHERE          KIND     TEXT       CLASSES  ATTRIBUTES
notes.md:3     heading  Fix login  .task    due=2026-12-30 status=open
sub/plan.md:3  heading  Steps      .task    status=open
2 matches in 2 files, in 0.01 s
```

Piped, it writes the path of each file with a match, so its output can
feed other commands. `--format table`, `--format json` and
`--format paths` choose. Drafts are left out unless `--drafts` is given,
as the site leaves them out.

It exits 0 when it found something, 1 when it found nothing, and 2 when the
query does not parse. See the
[command reference](reference.md#lim-query) for every option.

## Query blocks

A fenced code block whose language is `lim-query` holds a query. In a
built site, the page shows a table of what it finds instead of the code:

````markdown
```lim-query title="Open tasks"
class:task attr.status=open sort:attr.due
```
````

The table has a row for each element: a link to it (to its id when it has
one, else to its page), a link to its page, and a column for each
attribute the results have, the first six in the order they appear.
`title=` in the info string gives the table a caption. An id, classes and
attributes on the block, as `{#open .wide}` after the info string in the
superset, go on the table's `<div>`. When nothing matches, the page shows
a paragraph that says *No matches*.

A block's query runs over the pages the site writes: drafts are left out
unless the site builds them. When a page changes what a query may find, a
rebuild (`lim build --watch` or `lim serve`) renders every page with a
query block again.

A query that does not parse is a problem,
[L0804](problems.md#l0804-a-query-that-does-not-parse-error), at the
place in the block that is wrong, and the page shows the block as code.
`lim compile` reads one file, with no site, so it shows every query block
as code.

Here is one, finding the tasks on this page:

- [x] Write the language
- [ ] Try a query of your own

```lim-query
kind:task path:query.md
```

## In an editor

The language server runs queries with its `liminal.query` command (see
[Editors](editors.md#what-it-does)), and in Neovim, `:LimQuery QUERY`
fills the quickfix list with what it finds. Problems in query blocks show
as you type.
