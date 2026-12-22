# Liminal.toml

A site's settings live in a file named `Liminal.toml` in the directory it is
built from. Every key is optional, and a directory without the file builds
as it always has. `lim init` writes one, with comments, to start from.

## Where it is found

`lim build`, `lim check` and `lim serve` look for `Liminal.toml` in the
directory they are given, or the current one, and then in each directory
above it. The nearest directory that holds one is the root of the site: it
is the directory read, paths in the file are relative to it, and `lim` says
so when it is not the directory given:

```text
$ cd notes/chess && lim build
reading ../.., the directory of ../../Liminal.toml
```

Without a `Liminal.toml` anywhere above, the directory given is read, as
before. The file itself is not part of the site: it is not copied or made a
page.

## The command line wins

A flag given on the command line wins over the file:

- A flag with one value replaces the file's: `--out`, `--markdown`, and
  `--no-default-style` over `[style] default`.
- A flag that may be given more than once adds to the file's list:
  `--exclude` to `[build] exclude`, and `--style` to `[style] css`, after
  it.

The file is read once when a command starts. `lim build --watch` and
`lim serve` do not read it again when it changes; restart them.

## Problems in the file

A key the file should not have, or a value of the wrong type, is a problem
at that key, with its line and column (codes `L0702` to `L0704`; see
[problems](problems.md#l07xx-settings)). The key is left out and the rest of
the file is used. A file that is not TOML stops the command with `L0701`.
These are errors: `lim check` exits 4 on them.

## `[site]`

What the site says about itself.

| Key | Type | Meaning |
|---|---|---|
| `title` | string | The site's name. Each page's `<title>` is its own title, then this one (`Setup · My notes`), and the first link of the bar at the top of each page is named with it instead of "Index". |
| `base_url` | string | The URL the site is served from, such as `"https://example.com/notes/"`. Read and kept for a later version (feeds and sitemaps); nothing uses it yet. |
| `lang` | string | The language of the pages, as a BCP 47 tag such as `"en"`. Read and kept for a later version. |
| `description` | string | A sentence about the site. Read and kept for a later version. |
| `favicon` | string | The site's icon: a path from the root, or a URL. Read and kept for a later version. |

## `[build]`

What is read, and how.

| Key | Type | Meaning |
|---|---|---|
| `out` | string | The directory the site is written to, relative to the root. `lim build` needs this or `--out`. `lim serve` writes to a temporary directory without either. |
| `markdown` | `"gfm"`, `"commonmark"` or `"gfmx"` | How `.md` and `.markdown` files are read: GitHub Flavored Markdown (the default), strict CommonMark, or the Markdown superset. `--markdown` wins. |
| `exclude` | list of strings | Files and directories to leave out, as patterns (see *Building a directory* in the README). A pattern here that matches nothing is not a problem, since the file may be copied to trees that do not have what it names; one given with `--exclude` is a warning. |
| `pages` | list of strings | Patterns of files to make pages of even though no dialect reads them; they are read as plain text. |
| `copy` | list of strings | Patterns of files to copy as they are, even if a dialect reads them. |

## `[style]`

The stylesheets of every page.

| Key | Type | Meaning |
|---|---|---|
| `css` | list of strings | Stylesheets every page links after the built-in one: a path from the root to a `.css` file in it, or a URL. One that names no file the site copies is a problem (`L0403`) in this file. `--style` adds more after these. |
| `default` | boolean | `false` leaves the built-in stylesheet out, as `--no-default-style` does. |

## `[scripts]`

| Key | Type | Meaning |
|---|---|---|
| `enabled` | boolean | Whether pages may load the small scripts `lim` ships. Read and kept for a later version; pages carry no scripts yet. |

## `[nav]`

| Key | Type | Meaning |
|---|---|---|
| `order` | list of strings | Paths of pages, from the root, in the order navigation lists them. Read and kept for a later version. |

## `[classes]`

A table of any shape, read and kept for a later version, which will give
classes of pages fields and checks. Nothing in it is a problem yet.

## An example

```toml
[site]
title = "Chess notes"
lang = "en"

[build]
out = "site"
exclude = ["drafts", "*.bak"]

[style]
css = ["theme.css"]
```
