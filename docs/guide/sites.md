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
  `a.html` and `a.md`, stop the build.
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
  page's title is the `title` of its front matter, else its first
  heading, else its path. The site's is `title` under `[site]`.
- **Bar at the top.** A link to the index, named for the site, then each
  directory above the page. A directory links to its `index` page, else
  its `README` page.
- **Sidebar.** The pages of the page's own directory, sorted by path (at
  most 100; the index has the rest), then its subdirectories. A
  subdirectory with no `index` or `README` page is shown without a link.
- **After the text.** The pages that link here, under *Linked from*, and
  the pages that share a node with this one, such as a chess position.

On the page itself, each heading has a `#` link, wide tables scroll, and
images load lazily. Code is highlighted and math is MathML, as
[Writing](writing.md#code-blocks) describes.

## The index page

`index.html` lists every page, with its path, dialect and title, and every
node that two or more files share. If you write an `index.md`, it is the
index page, and the list follows your text. If not, `lim build` writes one.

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
  scheme that follow the reader's system setting. Pages work on phones.
- `css` under `[style]`, or `--style CSS`, links a stylesheet of your own
  from every page, after the built-in one, so your rules win. Give a path
  from the directory being built to a `.css` file in it, or a URL. A path
  that names no file the site copies is an error (`L0403`).
- `default = false` under `[style]`, or `--no-default-style`, leaves the
  built-in stylesheet out.

The built-in stylesheet sets its colours as variables on `:root`, such as
`--text`, `--back`, `--panel`, `--line` and `--link`. The frame's parts
have the classes `liminal-nav`, `liminal-pages`, `liminal-content`,
`liminal-backlinks` and `liminal-index`.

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

`lim build --watch` does the same without serving: it builds, then builds
again after each change and prints that build's problems. It cannot be
combined with `--strict`. Both run until you press Ctrl-C.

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
