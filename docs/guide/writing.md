# Writing

You write pages as plain files. This page covers Markdown, which most
pages use, and what `lim` adds to it on a built site: highlighted code,
captions, math and chess boards. For the other formats, see
[Dialects](dialects.md).

## Choose a Markdown flavour

```toml
# Liminal.toml
[build]
markdown = "gfmx"
```

`lim` reads `.md` and `.markdown` files in one of three flavours:

| Value | Dialect | Choose it when |
|---|---|---|
| `"gfm"` (the default) | `gfm@0.29` | Your files are also read on GitHub. Tables, task lists, strikethrough, autolinks, footnotes and front matter |
| `"gfmx"` | `gfmx@1` | You want attributes, divs, spans, definition lists, math, alerts and citations. A file without the new syntax reads exactly as GFM |
| `"commonmark"` | `commonmark@0.31.2` | You want strict CommonMark and nothing else |

Set it with `markdown` under `[build]` in [`Liminal.toml`](config.md), or
with `--markdown` on `lim build`, `lim check` and `lim serve`. The flag
wins. `lim init` writes `markdown = "gfmx"`; without the key, files are
read as `gfm`, which reads `{.task}` and the rest of the superset as
text. One flavour applies to every Markdown file of the site. To read a
single file with `lim compile`, use `--dialect gfmx`.

## The Markdown superset

`gfmx` is GFM with the syntax below, written as pandoc writes it. Each
example shows the Markdown, then the HTML it becomes.

### Attributes

```markdown
## Choice {#choice .decision status=accepted}
```

```html
<h2 id="choice" class="decision" data-status="accepted">Choice</h2>
```

Put `{#id .class key=value}` after a heading, a code block's info string,
inline code, a link, an image or a span. On a line of its own before a
block, it applies to that block. A block that takes no attributes, such
as a paragraph, gets a `<div>` around it.

A `key=value` pair becomes `data-key`, except `lang`, `dir`, `title`,
`width`, `height`, `role`, `aria-*` and `data-*`, which keep their names.
So no key can become `onclick`, `style`, `href` or `src`.

### Divs

```markdown
::: {.note}
A fenced div.
:::
```

```html
<div class="note">
<p>A fenced div.</p>
</div>
```

### Spans

```markdown
Press [Ctrl]{.kbd}, [this]{.mark}, [this]{.underline} and [this]{#s .c}.
```

```html
<p>Press <kbd>Ctrl</kbd>, <mark>this</mark>, <u>this</u> and <span id="s" class="c">this</span>.</p>
```

A first class of `kbd`, `mark` or `dfn` names the element. Exactly
`{.underline}` gives `<u>`.

### Definition lists

```markdown
Term
: Its definition.
```

```html
<dl>
<dt>Term</dt>
<dd>
Its definition.
</dd>
</dl>
```

### Alerts

```markdown
> [!WARNING]
> Mind the gap.
```

```html
<div class="markdown-alert markdown-alert-warning">
<p class="markdown-alert-title">Warning</p>
<p>Mind the gap.</p>
</div>
```

The five types are `NOTE`, `TIP`, `IMPORTANT`, `WARNING` and `CAUTION`,
as on GitHub. In plain `gfm` an alert stays a block quote.

### TeX math

```markdown
Inline $x^2$, and on a line of its own:

$$\sum_{i=1}^n i$$
```

See [Math](#math) below for how it renders.

### Citations

```markdown
Knuth set his books in TeX [-@knuth84], and programs are for people to
read [see @sicp, preface; @knuth84, p. 3].
```

```html
<p>Knuth set his books in TeX <span class="citation" data-cites="knuth84">(<a href="#ref-knuth84" role="doc-biblioref">1984</a>)</span>, …</p>
```

A citation is Pandoc's: in brackets, works separated by `;`, each an `@`
and a key with text before and after it, such as `see` and `, p. 3`.
`-@key` leaves the author's name out. A key is letters, digits and `_`,
with punctuation such as `:` or `.` inside it; any other key is written
in braces, `@{https://example.com/a?b}`. The keys name works of the
bibliographies of the workspace: the entries of its BibTeX files (`.bib`),
and the items of the CSL-JSON files `Liminal.toml` lists, as Zotero and
Pandoc export them:

```toml
[cite]
bibliography = ["references.json"]
```

[`L0305`](problems.md#l0305-a-citation-of-a-work-no-bibliography-has-error)
reports a key none of them has. In an editor, [`lim lsp`](editors.md)
completes keys after `@`, goes from a key to its entry, and shows the
work's title, author and year over it.

A BibTeX entry is read as Pandoc reads one: its TeX is read (`{\"o}` is
ö, `\emph{x}` is italic), its names are split into given and family
names and particles, and an English title is kept in sentence case, but
for words in braces or with capitals inside, such as `{GPU}` or `iPhone`.

Only the bracketed form is a citation: `@name` alone is text, as a mention
on GitHub is. A link, a reference link or a bracketed span comes first,
so `[@a](u)` is a link, and `[x@a]` or a bracket with a part that has no
key is text. The text before and after a key is read as text: a
backslash escape or a character reference in it is read, but not
emphasis or a link.

#### Bibliographies

A site formats each page's citations in a CSL style, as Pandoc does with
`--citeproc`, and lists the works the page cites in a bibliography at the
end of the page. Each citation links to its work's entry (`#ref-knuth84`).
The style is the one [`[cite] style`](config.md#cite) names, any of the
thousands of the [Zotero Style Repository](https://www.zotero.org/styles),
or else an author-date style much like Chicago's:

```html
<div id="refs" class="references csl-bib-body hanging-indent" role="list">
<div id="ref-knuth84" class="csl-entry" role="listitem">Knuth, Donald E. 1984. <em>The TeXbook</em>. Addison-Wesley.</div>
</div>
```

To put the bibliography somewhere else, such as under a heading of its
own, write a div with the id `refs` there; the entries go at its end,
after anything written in it:

```markdown
## References

::: {#refs}
:::
```

A note style, such as Chicago's notes and bibliography, writes each
citation in the text as a note, numbered from 1 in a list of its own at
the end of the page, after the footnotes, which keep their own numbers.
As Pandoc does, the space before the note's number goes and the
punctuation after it comes before it: `as Knuth says [@knuth84].` is
`as Knuth says.¹`. A citation inside a footnote stays in the footnote,
written as the style writes a note's text.

`lim check` reports what the citation processor warns of as
[`L0308`](problems.md#l0308-citations-not-formatted-as-their-style-says-warning),
such as a work whose date is not a date. `lim compile` and `lim convert`
write a citation as written, as above, since a single file has no
bibliography.

Superscript, subscript, smart punctuation, emoji and pandoc's own heading
ids are not part of the superset. A stray `{#x}` that attaches to nothing
stays text.

## Tasks and classes

A GFM task list item is a task, open or done:

```markdown
- [ ] Write the tests
- [x] Read the spec {#spec}
```

In the superset (`markdown = "gfmx"`), a class and attributes make a
heading, a span, a div or any block a thing you can find, and attributes on a heading apply to its
whole section:

```markdown
## Fix login {.task status=open due=2026-12-30}

What is wrong, and [the issue](issues.md#login).
```

This section is a task: its heading carries the class and attributes, and
its text and links run to the next heading of its level.

[Queries](query.md) find them across files: `lim query 'class:task
attr.status=open'` in a terminal, `:LimQuery` in Neovim, or a `lim-query`
block in a page, which a built site shows as a table of what it finds.
[`[classes]`](config.md#classes) in `Liminal.toml` declares the
attributes a class takes, and `lim check` warns about a value of the wrong
type or a required attribute that is missing.

## Code blocks

````markdown
```rust title=main.rs
fn main() {
    println!("hello");
}
```
````

On a built page this becomes:

```rust title=main.rs
fn main() {
    println!("hello");
}
```

- The first word of the info string names the language. On a built page,
  code in a language that syntect's default syntaxes know is highlighted,
  with one colour scheme for light mode and one for dark.
- `title=` gives the block a caption: `title=main.rs`, or
  `title="my file.rs"` for a name with spaces.
- `lim compile` writes neither the highlighting nor the caption. It writes
  `<pre><code class="language-rust">`, as GitHub's HTML does.
- Code longer than 256 KiB, or with a line longer than 4 KiB, is not
  highlighted.

## Math

On a built page, math is written as MathML, which browsers show without a
script:

- in any Markdown flavour, a fenced block whose language is `math` is
  display math;
- in `gfmx`, `$…$` is inline math and `$$…$$` is display math.

````markdown
```math
e^{i\pi} + 1 = 0
```
````

```math
e^{i\pi} + 1 = 0
```

TeX that does not parse, that defines a macro, or that is too long or
nested too deeply, is shown as its source in a `<code class="math-error">`,
with the reason as its tooltip. `lim check` and `lim build` report it as
a warning,
[`L0408`](problems.md#l0408-math-that-is-not-rendered-warning); with
`--strict`, they exit 4.

`lim compile` does not make MathML. It writes `gfmx` math as
`<span class="math inline">\(x^2\)</span>`, which MathJax and KaTeX's
auto-render read.

## Chess

A fenced block whose language is `pgn` holds a game, and one whose
language is `fen` or `epd` holds positions, one a line:

````markdown
```fen
r1bqkb1r/pppp1Qpp/2n2n2/4p3/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 0 4
```
````

```fen
r1bqkb1r/pppp1Qpp/2n2n2/4p3/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 0 4
```

Every move of a game is checked against the rules. An illegal move is an
error, such as ``error[L0110]: `Ke3` is not legal in this position``, and
the rest of the game is still read. A board is a table with an
`aria-label` that lists the pieces, for screen readers.

A position reached in two places, in one file or in two, is one node of
the graph. Each page lists the other pages that reach the same position.

A `tessel` block is read as [Tessel](dialects.md#the-dialects) and checked
the same way. See [Embedding one dialect in another](dialects.md#embedding-one-dialect-in-another).

## Front matter

```markdown
---
title: Setting up
---

# Setup
```

YAML front matter goes between two `---` lines at the very top of the
file. It renders as nothing.

- `title` is the page's title: in the browser tab, the sidebar and the
  index. Without it, the title is the text of the first heading, else the
  file's path.
- `program` names a program for [`lim make`](programs.md).
- `description`, `date`, `order`, `toc` and `draft` set the page's
  description, its date in the feed, its place in navigation, its contents
  list, and whether it is a draft left out of the site: see
  [Front matter](sites.md#front-matter) in Sites.

Front matter is read in `gfm` and `gfmx`. Strict CommonMark has none: it
reads the lines as a rule and a heading.

## Next

- [Linking](linking.md): links, heading ids and footnotes.
- [Sites](sites.md): how pages are built and styled.
