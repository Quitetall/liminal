# Sites

```sh
lim build notes --out public
```

`lim build` reads every file under a directory into one graph and writes
a site of linked HTML pages. Without `--out`, it writes to `out` under
`[build]` in [`Liminal.toml`](config.md). Without a directory, it builds
the nearest directory at or above the current one that holds a
`Liminal.toml`, or else the current directory.

## What is read

| File | What `lim build` does with it |
|---|---|
| `notes/opening.md` | A page, read as Markdown |
| `games/opera.pgn`, `notes.org`, `people.csv`, `readme.txt` | A page, read by the dialect that claims the extension |
| `diagram.svg`, `photo.jpg`, `theme.css`, `old.html`, `LICENSE` | Copied as it is |
| `.drafts/`, `.env`, `target/` | Left out |

- A file is a page when a dialect claims its extension. `lim dialects`
  lists them.
- Any other file is copied as it is. So are the files a web host reads,
  even when a dialect claims them: `robots.txt`, `humans.txt`,
  `security.txt`, `ads.txt`, `.nojekyll`, `_headers`, `_redirects`,
  `CNAME` and `favicon.ico`.
- A file that would be a page but is not UTF-8, or is larger than 8 MiB,
  is copied with a warning.
- Dot-files and dot-directories are left out, except `.nojekyll` and
  `.well-known`. So are directories named `target`, the output directory
  and the root's `Liminal.toml`. Symbolic links are not followed.
- Files are read in sorted path order, so the same input gives the same
  bytes.

To change what is read, use these keys of `[build]`:

```toml
[build]
exclude = ["drafts", "*.bak"]   # leave these out
pages = ["*.log"]               # make pages of these, as plain text
copy = ["downloads/*"]          # copy these, even if a dialect claims them
```

`--exclude GLOB` adds to `exclude`, and may be given more than once. A
pattern without `/` matches a name at any depth: `*.json`, `drafts`. One
with `/` matches the path from the directory: `docs/*/generated`,
`**/generated/*.json`. `*` and `?` match within a name, and `**` matches
any number of directories. An `--exclude` that matches nothing is a
warning, so you notice a typo.

## What is written

| Source | Output |
|---|---|
| `index.md` | `index.html` |
| `notes/opening.md` | `notes/opening.html` |
| `games/opera.pgn` | `games/opera.html` |
| `diagram.svg` | `diagram.svg` |
| `LICENSE` and `LICENSE.md` | `LICENSE` and `LICENSE.html` |
| `report.md` and `report.json` | `report.html` and `report.json.html` |

- A page goes to its path with the extension replaced by `.html`. A copied
  file keeps its path.
- When two files would write one page, a document (Markdown, Org or text)
  keeps the plain name and the others keep their extension. Links follow.
- A copied file and a page that would be written to one path, such as
  `a.html` and `a.md`, are an error (`L0402`). The page is written and
  the file is not copied.
- `.liminal-site` marks a directory `lim build` wrote. `lim build` refuses
  to write into a directory that is not empty and has no marker. Every
  build replaces what it wrote before.
- `--graph` also writes `graph.json`, the merged graph, for tools. Its
  format will change.

`out` in `Liminal.toml` must be inside the directory being built. `--out`
may name any directory.

## Every page

Each page has the same frame:

- **Title.** The page's title, then the site's: `Setup · My notes`. The
  page's title is the `title` of its front matter or an Org file's
  `#+TITLE:` line, else its first heading. A page of data says its own:
  a chess game's `Event` tag (or its players, `Ann – Bo`), or the
  `title` of a JSON object. Else it is the file's name as words:
  `reading-list.csv` is *Reading list*. The site's is `title` under
  `[site]`.
- **Bar at the top.** Breadcrumbs: a link to the index, named for the
  site, then each directory above the page. A directory links to its
  `index` page, else its `README` page, else the index page the site
  writes for it. The search box sits at the right.
- **Sidebar.** The pages of the page's own directory, in navigation order
  (at most 100; the directory's index has the rest), then its
  subdirectories. On a phone it folds into a *Pages* button above the
  text.
- **Contents.** A page with four headings or more lists them under *On
  this page*: beside the text on a wide screen, folded above it on a
  narrow one. The first heading is left out when it is the page's title.
- **After the text.** The pages that link here, under *Linked from*; the
  pages that share a node with this one, such as a chess position; and
  links to the previous and next pages in navigation order.

On the page itself, each heading has a `#` link, links in the text are
underlined, wide tables scroll, and images load lazily. A page of data,
such as a CSV table or a chess game, or of plain text, is headed with its
title. Code is
highlighted, with a *Copy* button, and math is MathML, as
[Writing](writing.md#code-blocks) describes. Short code with a hyphen or
slash, such as `--shelf`, and a short table cell such as a date, are kept
on one line on a narrow screen. A task's box reads as open or done in
either colour scheme, and an Org heading's `TODO` or `DONE` and its tags
are shown as small labels. Each page starts with a *Skip to content*
link for keyboard readers, and prints without its frame.

The head of each page holds what search engines and link previews read:
`lang` from `[site] lang` (else `en`), a description, Open Graph tags, the
site's icon, and `<meta name="generator">`. With `base_url` set, it also
holds the page's canonical URL.

## Front matter

A Markdown page's YAML front matter may say how the site shows it:

```markdown
---
title: Setting up
description: How to install the tools and check that they work.
date: 2026-12-22
order: 2
toc: true
draft: false
---
```

| Key | What it does |
|---|---|
| `title` | The page's title, in its `<title>`, the sidebar, breadcrumbs and links to it. |
| `description` | The page's meta description and Open Graph description. Without one, the start of the page's first paragraph is used, cut at about 160 characters. |
| `date` | When the page was written, as `2026-12-22` or `2026-12-22T09:30:00Z`. Dated pages go in the feed. |
| `order` | A whole number: pages with one come first in navigation, lowest first, before pages without one. |
| `toc` | `true` shows the contents list even with fewer than four headings, `false` hides it. |
| `draft` | `true` leaves the page out of the site, unless `[build] drafts = true`: out of every file it writes, the search index, the feed and `graph.json` too. A link to a draft is a warning. |

A value the site cannot read, such as `draft: maybe`, is a warning
(`L0410`) at that line, and is ignored.

## Navigation order

The sidebar, and the previous and next links, list each directory's pages
in this order:

1. Pages named in `order` under [`[nav]`](config.md#nav), in that order.
2. The directory's `index` or `README` page.
3. Pages whose front matter gives an `order`, lowest first.
4. The rest, by path.

Subdirectories follow their directory's pages, those named in `[nav]
order` first, then by name. The previous and next links walk the whole
site in this order, a directory's pages before its subdirectories'.

```toml
[nav]
order = ["install.md", "writing.md", "reference"]
```

Each entry is a path from the root: a source file such as `install.md`,
or a directory such as `reference`.

## Index pages

If you write an `index.md` at the root, it is the site's index page, as
you wrote it. If not, `lim build` writes `index.html`: it lists every page
by title, folder by folder, then every node that two or more files share.

A directory with no `index` or `README` page gets an `index.html` too,
listing its pages and subdirectories, so every breadcrumb has somewhere to
go. `[site] index = "off"` writes none of these.

## Search

Every page has a search box. It searches the titles, headings and text of
every page, on the reader's machine, with no server and nothing fetched
from elsewhere: the site writes its words to `search-index.json`, which
the box loads the first time it is used. Results link to the section that
matched. Press `/` to jump to the box. A `lim-query` block is not
searched: the items it finds are found on their own pages.

The index is compact: one entry per section, with the start of its text
and the other words in it once each. For this guide, 140 KB of Markdown,
it is about 86 KB, and 32 KB compressed with gzip.

## Scripts

Pages load one small script that `lim` ships, for the search box, the
*Copy* buttons on code, and to keep the sidebar open on older browsers.
Everything on the page works without it, apart from search and copying.

`[scripts] enabled = false` leaves the script out of every page, and
`search-index.json` with it. `lim serve` then does not reload pages after
a build either.

## Files the site writes

Besides the pages and copied files, `lim build` writes:

| File | What it is |
|---|---|
| `_liminal/site-HASH.css` | The built-in stylesheet. |
| `_liminal/site-HASH.js` | The script, unless scripts are off. |
| `search-index.json` | The search index, unless scripts are off. |
| `404.html` | The page a host shows for an address with no page, unless you have one. |
| `sitemap.xml` | Every page's URL, for search engines, when `base_url` is set. |
| `robots.txt` | Points to the sitemap, when `base_url` is set, unless you have one. |
| `feed.xml` | An Atom feed of the dated pages, newest first, with `[site] feed = true`. |

The names of the stylesheet and script hold a hash of their bytes, so a
browser never keeps an old copy after an upgrade. GitHub Pages and most
hosts show `404.html` for a missing page on their own. It links from the
root of the site, so set `base_url` for it to work at any depth. A
`404.md` of your own is written to `404.html` and nowhere else: it is not
in the sidebar, the previous and next links, the sitemap, the feed or the
search index.

## Your own head and footer

```toml
[site]
head = "_partials/head.html"
footer = "_partials/footer.html"
favicon = "icon.svg"
```

`head` names a file whose text goes at the end of every page's `<head>`,
as it is: analytics, fonts, a web manifest. `footer` names one whose text
goes in a `<footer>` after the text of every page. Both are paths from the
root to regular files in it; the files are not copied. Since their text
goes into every page, a path through a file or directory whose name
starts with `.`, such as `.env` or `.git/config`, is refused (`L0704`),
and so is a symbolic link that leads out of the root or to such a file,
or a path that names no file (`L0409`).

Write the links in a head or footer from the root of the site, as they
would be on the index page: `<link rel="stylesheet" href="theme.css">`,
`<a href="changelog/index.md">`. Each page writes them relative to itself,
so they work on pages in subdirectories too, and a link to a source, such
as `changelog/index.md`, points at its page. The `href`, `src` and
`poster` of each tag are rewritten so; a URL with a scheme, or one that
starts with `//`, `#` or `?`, is kept as written. These links are not
checked.

`favicon` is a file the site copies, or a URL. Without it, a
`favicon.ico` at the root is used if there is one.

## Links from the root

A link written from the root of the site, such as `/notes/a.md` or
`/diagram.svg`, is made relative on each page, so the site still works
when it is published at a path such as `https://you.github.io/notes/`.

## Styles

```toml
[style]
css = ["theme.css"]
```

```css
/* theme.css */
:root { --link: #8250df; }
.liminal-pages { flex-basis: 12rem; }
```

- Every page carries a built-in stylesheet, with a light and a dark
  scheme that follow the reader's system setting. Pages work on phones,
  and print without the frame.
- `css` under `[style]`, or `--style CSS`, links a stylesheet of your own
  from every page, after the built-in one, so your rules win. Give a path
  from the directory being built to a `.css` file in it, or a URL. A path
  that names no file the site copies is an error (`L0403`).
- `default = false` under `[style]`, or `--no-default-style`, leaves the
  built-in stylesheet out.

The built-in stylesheet sets its colours as variables on `:root`, such as
`--text`, `--back`, `--panel`, `--line` and `--link`. Code is shown on
`--panel`, and the colours of highlighted code are chosen to read on the
default one, at a contrast of 4.5 or more even on a panel a little darker
(light theme) or lighter (dark theme). If you change `--panel` more than
that, check its code, or set the `hl-` classes' colours too. The frame's parts
have the classes `liminal-header`, `liminal-nav`, `liminal-search`,
`liminal-pages`, `liminal-toc`, `liminal-content`, `liminal-backlinks`,
`liminal-pager`, `liminal-footer` and `liminal-index`.

## Preview while you write

```sh
lim serve
```

```text
serving site at http://127.0.0.1:8000/ (Ctrl-C to stop)
[14:03:22] built 4 pages in 0.02 s
watching . for changes
```

`lim serve` builds the site, serves it, and builds again when a file
changes, with the time at the start of each build's line. Pages in the
browser reload after each build. `lim build --watch` builds again the
same way, without serving.

- It listens on `127.0.0.1:8000`. If that port is taken, it tries the next
  19. `--port` and `--host` change this.
- It writes the site to `-o` (`--out`), else to `out` under `[build]`,
  else to a new directory in the system's temporary directory.
- It is for your own machine, not for publishing: it answers only `GET`
  and `HEAD`, and serves only files under the site directory.
- It reads `Liminal.toml` once. Restart it after you change the settings.
- An address with no page is answered with the site's `404.html`.

`lim build --watch` does the same without serving: it builds, then builds
again after each change and prints that build's problems. With
`--strict`, the line of each build that has an error or a warning ends
with `(failing --strict)`. Both run until you press Ctrl-C.

## Publishing to GitHub Pages

Every link on a page is relative, so a site works at any path, such as
`https://you.github.io/notes/`. This workflow checks the site, builds it
and publishes it on each push to `main`. Save it as
`.github/workflows/pages.yml`:

```yaml
name: Pages

on:
  push:
    branches: [main]

permissions:
  contents: read

concurrency:
  group: pages
  cancel-in-progress: false

jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - run: cargo install --git https://github.com/Quitetall/liminal liminal-cli --locked
      - run: lim check --strict notes
      - run: lim build notes --out _site
      - uses: actions/upload-pages-artifact@v5
        with:
          path: _site

  deploy:
    needs: build
    runs-on: ubuntu-latest
    permissions:
      pages: write
      id-token: write
    environment:
      name: github-pages
      url: ${{ steps.deployment.outputs.page_url }}
    steps:
      - id: deployment
        uses: actions/deploy-pages@v5
```

Then, in the repository's settings, under **Pages**, set the source to
**GitHub Actions**.

- `lim check --strict` stops the workflow on any error or warning, before
  anything is published.
- The `concurrency` group lets one deployment finish before the next
  starts.
- Only the `deploy` job may write to Pages.

This guide is published by the same steps, in Liminal's own
`.github/workflows/pages.yml`.

## Next

- [Settings](config.md): every key of `Liminal.toml`.
- [Command reference](reference.md): every flag of `build`, `check` and
  `serve`.
