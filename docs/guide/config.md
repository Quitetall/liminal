# Liminal.toml

A site's settings live in a file named `Liminal.toml` in the directory it is
built from. Every key is optional, and a directory without the file builds
as it always has. `lim init` writes one, with comments, to start from.

## Where it is found

- With a directory given, as in `lim build DIR`, `lim check DIR` or
  `lim serve DIR`, the root of the site is `DIR`, and only `DIR/Liminal.toml`
  is read, if there is one. A `Liminal.toml` in a directory above `DIR` is
  never read, so it can never widen the site to a parent directory.
- With no directory given, `lim` looks in the current directory, then in
  each directory above it, as cargo looks for `Cargo.toml`. The nearest
  directory that holds a `Liminal.toml` is the root, and `lim` says so:

  ```text
  $ cd notes/chess && lim build
  reading ../.., the directory of ../../Liminal.toml
  ```

  The search stops below your home directory, whose own `Liminal.toml` it
  does not read (unless you run `lim` there), and where the file system
  changes, as at a mount point. With none found, the root is the current
  directory.
- `--config FILE` reads that file instead. The root is `DIR` if one is
  given, else the file's directory. `--no-config` reads none; the root is
  `DIR` or the current directory.

Paths in the file are relative to the root. The file itself is not part of
the site: it is not copied or made a page.

On Unix, a `Liminal.toml` that is read without `--config` must belong to
you, as must the file it links to if it is a link, and neither everyone
nor a shared group may be able to write to it. Its directory must belong
to you or root, with the same rule. A file or directory that only your own
group may write to is fine: systems that give each user a group of their
own, with the same id as the user, use umask 002, which makes every file
so. Otherwise, or if `lim` cannot tell which user it runs as,
the file is not read and the command stops (`L0707`). Check what it says,
then make it safe with `chmod o-w Liminal.toml .`, or name it with
`--config PATH` to read it without these checks. `lim init` writes the
file, and a directory it makes, that way.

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
at that key, with its line and column (codes `L0702` to `L0704`, and
`L0706` for an `out` outside the root; see
[problems](problems.md#l07xx-settings)). The key is left out and the rest of
the file is used. A file that is not TOML stops the command with `L0701`,
and so does one that is not safe to read, with `L0707`. These are errors:
`lim check` exits 4 on them.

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
| `out` | string | The directory the site is written to, relative to the root. It must be inside the root and not in a directory whose name starts with `.`: an absolute path, a drive, `..`, the root itself or a path through `.git` is a problem (`L0706`) and the key is left out. It is checked again, with symbolic links resolved, before anything is cleared or written. `lim build` needs this or `--out`. `lim serve` writes to a temporary directory without either, or if this fails the check. Only `--out` may name a directory outside the root. |
| `markdown` | `"gfm"`, `"commonmark"` or `"gfmx"` | How `.md` and `.markdown` files are read: GitHub Flavored Markdown (the default), strict CommonMark, or the Markdown superset. `--markdown` wins. |
| `exclude` | list of strings | Files and directories to leave out, as patterns (see *Building a directory* in the README). A pattern here that matches nothing is not a problem, since the file may be copied to trees that do not have what it names; one given with `--exclude` is a warning. |
| `pages` | list of strings | Patterns of files to make pages of even though no dialect reads them, such as `"*.log"`; they are read as plain text. Without this, such files are copied as they are. |
| `copy` | list of strings | Patterns of files to copy as they are, even if a dialect reads them, such as `"downloads/*"`. |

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
