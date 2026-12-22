# Linking

```markdown
See [the setup](setup.md), its [first step](setup.md#first-step), the
[glossary](/reference/glossary.md) and [the note below](#fn-note).[^note]

[^note]: A footnote.
```

Link to the source file, as you would on GitHub. `lim` checks that the
file exists and that the `#fragment` names an id on its page, then points
the link at the page it builds: `setup.html#first-step`.

## Links between files

- Write the path from the file you are in: `notes/opening.md`,
  `../index.md`. In Org, write `[[file:notes/opening.org][notes]]`.
- A link to any file of the site works: a page in another dialect, such as
  `games/opera.pgn`, or a file the site copies, such as an image.
  `![diagram](diagram.svg)` shows the image.
- A link with a scheme, such as `https:` or `mailto:`, or one that starts
  with `//`, goes elsewhere and is not checked.
- `%20` and other percent escapes are decoded, so `my%20note.md` names
  `my note.md`. A `?query` is ignored.
- A link that climbs out of the directory being built and back in through
  its name, such as `../../docs/a.md` from `docs/gen/b.md`, finds its
  page, as it does on GitHub.

Links written in raw HTML are checked and point at pages as these do: the
`href`, `src` or `poster` of any tag (but `base`), so
`<a href="setup.md">` becomes `<a href="setup.html">` and
`<img src="missing.png">` is a broken link. A tag in an HTML comment, and
the text of a `<script>` or `<style>`, is not read, and `srcset` is not
checked. Renaming a file or a heading in your editor
([Rename](editors.md)) changes the links to it written in Markdown, not
those in raw HTML.

## Root-relative links

```markdown
[glossary](/reference/glossary.md)
```

A leading `/` means the directory being built, not the root of the
repository or of the web server. On the page the link is written relative
to the page, `../reference/glossary.html`, so the site works under any
path, such as a GitHub Pages project site.

## Fragments

```markdown
[first step](setup.md#first-step)
[back up](#top)
[this page](#install)
```

A fragment must match an id on the page it names. `#install` alone names
the page you are on. `#top`, and a `#` with nothing after it, need no
match: a browser takes them as the top of the page.

These ids can match:

- a heading's id, made as described below;
- a footnote's id, `fn-note` for `[^note]`;
- an id you wrote with `{#id}`, in the Markdown superset;
- an `id` written in raw HTML, such as `<h2 id="raw">`, or the `name` of
  an `a`, such as `<a name="old">`.

A fragment in a link to a copied file, such as `report.pdf#page=2`, is not
checked.

## How heading ids are made

| Heading | Its id |
|---|---|
| `## Hello, World!` | `hello-world` |
| a second `## Hello, World!` | `hello-world-1` |
| `## !!!` | none |
| `## Setup {#custom}`, in `gfm` | `setup-custom` |
| `## Setup {#custom}`, in `gfmx` | `custom` |

Headings get ids as GitHub gives them, in pages of every dialect:

1. Take the heading's text as the page shows it, in lower case.
2. Drop everything but letters, digits, marks, `_`, `-`, spaces, and the
   zero-width joiner and non-joiner.
3. Make each space a `-`.

A second heading with the same id gets `-1`, then `-2`, counted as
github-slugger counts them. A heading whose text leaves nothing, such as
`## !!!`, gets no id, but still counts: the next such heading gets `-1`.

GitHub puts `user-content-` before each id; `lim` does not. Instead, a
heading never takes an id that a footnote or an author already has, with
`{#id}` or in raw HTML: on a page with footnote 1, `## fn 1` gets `fn-1-1`,
and `## Setup` on a page with `<a id="setup"></a>` gets `setup-1`. An id an
author gives two elements is reported as
[L0401](problems.md#l0401-a-duplicate-id-in-a-page-error).

On a built page, each heading with an id has a `#` link beside it. Click
it to get the address of that heading. `lim compile` writes no heading
ids.

## Footnotes

```markdown
Text with a note.[^note]

[^note]: The note.
```

The reference gets the id `fnref-note` and the note `fn-note`, so
`#fn-note` links to the note. Footnotes are part of `gfm` and `gfmx`, not
of strict CommonMark.

## Ids you write

```markdown
# Decisions {#log}

The [current one]{#current} is below.
```

In the Markdown superset, `{#id}` gives a heading, span or block an id of
your own. It is written as it is, and no heading's id takes it: `# B` then
`# X {#b}` gives `b-1` and `b`. A link such as `decisions.md#log` finds
it.

An id given to two elements of one page is an error at each of them:

```text
a.md:3:1: error[L0401]: id #b is given to more than one element of a.html
  help: give each element an id of its own
```

## What `lim check` reports

| Code | Severity | When |
|---|---|---|
| [`L0301`](problems.md#l0301-a-broken-local-link-error) | error | The file a link names does not exist |
| [`L0302`](problems.md#l0302-a-fragment-that-matches-nothing-error) | error | The `#fragment` matches no id on its page |
| [`L0303`](problems.md#l0303-a-link-out-of-the-directory-being-built-error) | error | The link leads out of the directory being built |
| [`L0304`](problems.md#l0304-an-org-heading-or-search-link-note) | note | An Org heading or search link, left as written |
| [`L0401`](problems.md#l0401-a-duplicate-id-in-a-page-error) | error | One id is given to two elements of a page |

`lim check` exits 4 on any error. Run it in CI to keep links from
breaking. `lim build` reports the same problems, and still writes the
site.

### Links to directories

```markdown
[notes](notes/)
```

```text
index.md:1:1: error[L0301]: broken local link to notes/
```

GitHub shows a listing of a directory. A static site has none, so a link
to a directory is broken. Link to a page in it instead, such as
`notes/index.md` or `notes/README.md`.

### Links to `.html`

```markdown
[setup](setup.html)
```

If `setup.html` is not a file in the directory, this link is broken, even
when `setup.md` builds a page of that name. Link to `setup.md`, and `lim`
writes `setup.html` for you. A link to an `.html` file that is in the
directory works: the file is copied as it is.

### Org heading links

`[[*Heading]]` and `[[file:notes.org::Heading]]` are not resolved yet. They
are left as written, with a note (`L0304`). Link to the file instead.

## Next

- [Sites](sites.md): what `lim build` writes.
- [Problems](problems.md): every code, with what to do about it.
