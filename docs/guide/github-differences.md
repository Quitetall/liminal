# Differences from GitHub

`lim` reads `.md` files as GitHub Flavored Markdown, so most pages look
the same as they do on GitHub. This page lists where they differ.

## What GitHub's pages add

GitHub's pages do more than the GFM specification. In the default `gfm`
flavour, `lim` does not:

| On GitHub | With `lim` |
|---|---|
| `:warning:` is an emoji | It stays text |
| `> [!NOTE]` is an alert | It is a block quote. The `gfmx` flavour renders it as GitHub does |
| `$x^2$` is math | It is text. The `gfmx` flavour reads it as math |
| A ```` ```math ```` block is math | On a built page it is math too. `lim compile` writes it as code |
| A ```` ```mermaid ```` block is a diagram | It is a code block |
| Front matter is shown as a table | It is not shown. Its `title` names the page |
| Raw HTML is sanitized | Raw HTML is passed through as written |

Raw HTML is passed through. GFM's tag filter writes the `<` of `<script>`,
`<style>`, `<iframe>`, `<textarea>`, `<title>`, `<xmp>`, `<noembed>`,
`<noframes>` and `<plaintext>` as `&lt;`, but it is not a sanitizer. Pass
the output through an HTML sanitizer before you publish Markdown that
someone else wrote.

## Heading ids

| Heading | GitHub | `lim build` |
|---|---|---|
| `## Setup` | `user-content-setup` | `setup` |
| `## fn-1`, on a page with footnote 1 | `user-content-fn-1` | `fn-1-1` |

GitHub puts `user-content-` before each id, and its links leave the
prefix out. `lim build` writes ids without it. Instead, a heading never
takes an id a footnote already has. Links such as `#setup` work in both
places. See [Linking](linking.md#how-heading-ids-are-made).

`lim compile` writes no heading ids.

## Links on a built site

A built site is a set of HTML pages, not a view of a repository, so some
links that work on GitHub are broken there. `lim check` reports each one.

| Link | GitHub | `lim build` |
|---|---|---|
| `[notes](notes/)` | Shows the directory | Its `index.md` or `README.md` page; broken (`L0301`) if it has neither |
| `[a](/docs/a.md)` | From the repository's root | From the directory being built |
| `[a](../../other/a.md)`, out of the directory | Shows the file | Reported (`L0303`): the site does not have the file |

A link that climbs out of the directory being built and back in through
its name, such as `../../docs/a.md` from `docs/gen/b.md`, finds its page,
as it does on GitHub.

## Where GFM follows CommonMark 0.31.2

`gfm@0.29` is CommonMark 0.31.2 with GFM's extensions. Where CommonMark
changed between 0.29 and 0.31.2, `lim` follows 0.31.2:

- nine emphasis examples of the GFM specification;
- `~` strikethrough uses 0.31.2's punctuation, so `~£~a` is not struck
  through;
- a raw HTML line may continue a paragraph lazily.

A vertical tab or form feed in text renders as U+FFFD, as it does in
CommonMark.

Two cases that no example of either specification covers render
differently on GitHub. In both, `lim` agrees with markdown-it, another
CommonMark 0.31.2 parser, and GitHub with cmark, the reference one:

| Markdown | GitHub | `lim` |
|---|---|---|
| A line of `----` right after a link reference definition | The text `----` | A thematic break (`<hr />`): the line cannot underline a heading, since the definition is not text |
| A fenced code block indented by a tab in a list item (`* a`, a blank line, then the fence and code each after a tab) | One space before each line of code | No space before the code |

## How this was checked

Each Markdown file in Liminal's own `docs/`, `examples/`, `README.md` and
`dialects/` renders as cmark-gfm renders it, but where it holds a `pgn` or
`fen` block, which `lim` draws as a chess board, a `tessel` block, which it
shows as a program, or a code block whose output `lim run` kept, which it
shows under the block. To check it again, run
this from the repository root, with cmark-gfm 0.29.0.gfm.14 and cmark
0.31.2 installed:

```sh
dialects/commonmark/tools/gfm-diff.sh ./target/debug/lim docs examples README.md dialects
```

It lists each file that renders otherwise, and counts them. On 23
December 2026, 43 of the 49 files rendered the same. Of the other six,
four hold chess blocks, one a `tessel` block, and one the output of a
block `lim run` ran.

On the same day, of 10,766 `.md` files in a local cargo registry, 10,762
rendered as cmark-gfm renders them. Three of the other four have a raw
HTML line that continues a paragraph lazily, as above. The fourth meets a
bug of `cmark` with an unclosed code span in a table cell.
