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
- `lim fmt PATHS` looks for each path's settings from its own directory
  up, as with no directory given, so each file is formatted with the
  settings of the site it is in.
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
the file is used. These are errors: `lim check` exits 4 on them. A file
that is not TOML stops the command with `L0701` and exit status 1, and so
does one that is not safe to read, with `L0707`.

## `[site]`

What the site says about itself.

| Key | Type | Meaning |
|---|---|---|
| `title` | string | The site's name. Each page's `<title>` is its own title, then this one (`Setup · My notes`), and the first link of the bar at the top of each page is named with it instead of "Index". |
| `base_url` | string | The URL the site is served from, such as `"https://example.com/notes/"`. It must start with `http://` or `https://` (else `L0704`). With it, each page names its canonical URL, the page not found (`404.html`) links from it, and the site writes `sitemap.xml` and `robots.txt`. |
| `lang` | string | The language of the pages, as a BCP 47 tag such as `"en"`: each page's `<html lang>`. `en` without it. |
| `description` | string | A sentence about the site: the description of pages that have none of their own, and of the index. |
| `favicon` | string | The site's icon: a path from the root to a file the site copies, or a URL. A path that names no such file is an error (`L0409`). Without it, a `favicon.ico` at the root is used if there is one. |
| `head` | string | A file whose text goes, as it is, at the end of every page's `<head>`: a path from the root to a regular file inside it, which is not copied. A path outside the root, or through a name that starts with `.` such as `.env`, is `L0704`. One that is not there, or is a symbolic link out of the root or to a hidden file, is an error (`L0409`). Its links are written from the root, and each page writes them relative to itself ([Your own head and footer](sites.md#your-own-head-and-footer)). |
| `footer` | string | As `head`, for text in a `<footer>` after every page's text. |
| `index` | `"auto"` or `"off"` | `"auto"`, the default, writes an index page for the root and each directory that has no `index` or `README` page of its own. `"off"` writes none. |
| `feed` | boolean | `true` writes `feed.xml`, an Atom feed of the pages whose front matter gives a `date`, newest first, at most 50. It needs `base_url` (else `L0704`). |

## `[build]`

What is read, and how.

| Key | Type | Meaning |
|---|---|---|
| `out` | string | The directory the site is written to, relative to the root. It must be inside the root and not in a directory whose name starts with `.`: an absolute path, a drive, `..`, the root itself or a path through `.git` is a problem (`L0706`) and the key is left out. It is checked again, with symbolic links resolved, before anything is cleared or written. `lim build` needs this or `--out`. `lim serve` writes to a temporary directory without either, or if this fails the check. Only `--out` may name a directory outside the root. |
| `markdown` | `"gfm"`, `"commonmark"` or `"gfmx"` | How `.md` and `.markdown` files are read: GitHub Flavored Markdown (the default), strict CommonMark, or the Markdown superset, which classes and attributes need (`lim init` writes `"gfmx"`). `--markdown` wins. |
| `exclude` | list of strings | Files and directories to leave out, as patterns (see [Sites](sites.md#what-is-read)). A pattern here that matches nothing is not a problem, since the file may be copied to trees that do not have what it names; one given with `--exclude` is a warning. |
| `pages` | list of strings | Patterns of files to make pages of even though no dialect reads them, such as `"*.log"`; they are read as plain text. Without this, such files are copied as they are. |
| `copy` | list of strings | Patterns of files to copy as they are, even if a dialect reads them, such as `"downloads/*"`. |
| `drafts` | boolean | `true` builds the pages whose front matter says `draft: true` too. Without it they are left out (see [Sites](sites.md#front-matter)). |

## `[style]`

The stylesheets of every page.

| Key | Type | Meaning |
|---|---|---|
| `css` | list of strings | Stylesheets every page links after the built-in one: a path from the root to a `.css` file in it, or a URL. One that names no file the site copies is a problem (`L0403`) in this file. `--style` adds more after these. |
| `default` | boolean | `false` leaves the built-in stylesheet out, as `--no-default-style` does. |

## `[scripts]`

| Key | Type | Meaning |
|---|---|---|
| `enabled` | boolean | `false` leaves out the one script pages load (search, *Copy* buttons), and the search index with it, and `lim serve` does not reload pages. Pages load it without this key. See [Sites](sites.md#scripts). |

## `[nav]`

| Key | Type | Meaning |
|---|---|---|
| `order` | list of strings | Paths from the root, of source files such as `"install.md"` or of directories such as `"reference"`, in the order navigation lists them: before the other pages and directories beside them. See [Sites](sites.md#navigation-order). |

## `[links]`

| Key | Type | Meaning |
|---|---|---|
| `ignore` | list of strings | Links not to check, as patterns of their path as written, before any `#` or `?`: links into a deployed site or another one, which `lim` cannot see. A pattern without a `/` matches the last part, such as `"*.html"`; one with a `/` matches the whole path, such as `"/docs/**"` or `"../reference/**"`, where `**` matches any number of directories. A leading `/` is optional. |

```toml
[links]
# The book's old editions link into the deployed site.
ignore = ["first-edition/*.html", "/copilot/**"]
```

## `[cite]`

The bibliographies [citations](writing.md#citations) name works of, and
the style a site formats them in. A BibTeX file (`.bib`) is a
bibliography without being listed; a CSL-JSON file, the form Zotero and
Pandoc export, is one when it is listed here.

| Key | Type | Meaning |
|---|---|---|
| `bibliography` | list of paths | CSL-JSON files, from the root: each an array of items, whose `id`s are the keys citations name. |
| `style` | path | A CSL style (`.csl`), from the root, that a site formats citations and bibliographies in. Without it, an author-date style much like Chicago's. |

```toml
[cite]
bibliography = ["references.json"]
style = "styles/ieee.csl"
```

A path that names no file of the directory is a problem at the key
([L0409](problems.md#l0409-a-file-the-settings-name-that-the-site-does-not-have-error)),
and so is a file that is not read as JSON, and an item with no `id`
([L0306](problems.md#l0306-a-bibliography-that-is-not-one-error)), and a
style that is not one
([L0307](problems.md#l0307-a-citation-style-that-is-not-one-error)).
When two bibliographies give a key, the first by path has it. The
language of `[site] lang` is the language citations are written in, its
terms and dates; without it, the style's own, or else US English.

## `[classes]`

Declares classes, the `.name` an attribute block gives a node in the
Markdown superset (see [Writing](writing.md#tasks-and-classes)), and the
attributes each takes. A section for each class:

```toml
[classes.task]
attributes = { status = ["open", "done"], due = "date", estimate = "number" }
required = ["status"]

[classes.aside]
```

| Key | Type | Meaning |
|---|---|---|
| `attributes` | table | The type of each attribute: `"string"` (any text), `"date"` (`YYYY-MM-DD`, a real day), `"number"` (such as `3`, `-0.5` or `1e3`), `"bool"` (`true` or `false`), or a list of the values allowed. |
| `required` | list of strings | The attributes a node with the class must have. |

A class with no keys, like `aside` above, is still declared: completion
offers it.

`lim check`, `lim build` and the language server warn about a node with a
declared class whose attribute has a value of the wrong type
([L0801](problems.md#l0801-an-attribute-value-of-the-wrong-type-warning)),
a value not in its list
([L0802](problems.md#l0802-an-attribute-value-the-class-does-not-allow-warning)),
or which lacks a required attribute
([L0803](problems.md#l0803-a-required-attribute-that-is-missing-warning)).
Attributes the class does not declare are not checked.
In an editor, completion in an attribute block offers the declared
classes, their attributes, and for an attribute the values its list
allows, or `true` and `false`.

A key other than `attributes` and `required`, or a type that is not one of
these, is a problem in `Liminal.toml`
([L0702](problems.md#l0702-a-section-or-key-liminaltoml-does-not-have-error),
[L0703](problems.md#l0703-a-value-of-the-wrong-type-error),
[L0704](problems.md#l0704-a-value-that-is-not-allowed-error)).

## `[run]`

Limits on the code blocks [`lim run`](run.md) runs.

| Key | Type | Meaning |
|---|---|---|
| `timeout` | integer | Seconds a block may take, compiling included, before it is stopped. 30 by default; at most 86400. |
| `max_output` | integer | Bytes of a block's standard output that are kept, and as many of its standard error. 65536 by default; at most 1048576. Longer output is cut, and says so. |

A value of 0, or above the most, is a problem
([L0704](problems.md#l0704-a-value-that-is-not-allowed-error)), and the
default is used.

There is no key for the environment a block sees. Only `lim run --env`
widens it, so a repository's settings cannot pass your secrets to its
code. See [Running code](run.md#the-environment).

## `[languages]`

Languages the project defines in grammar files. Liminal reads a grammar
when it runs, so a new or edited language needs no new build of `lim`.

| Key | Type | Meaning |
|---|---|---|
| `grammars` | list of paths | Grammar files, from the root. Each defines a language, with its extensions, that `lim` and `lim lsp` read files with as they read their own dialects. |

```toml
[languages]
grammars = ["languages/toy.grammar"]
```

A grammar must be inside the project, not a symbolic link, and at most
1 MiB. A grammar that does not load is a problem at the key
([L0704](problems.md#l0704-a-value-that-is-not-allowed-error)) and its
own problems are in its file
([L0142](problems.md#l0142-a-grammar-file-that-does-not-read-error)).
Its language is then not read, and its files are read as text. So is a
language whose name or extensions a dialect already has.

In the editor, saving a grammar reads its language's files again, with
their new diagnostics.

## An example

```toml
[site]
title = "Chess notes"
lang = "en"
base_url = "https://example.com/chess/"
feed = true

[build]
out = "site"
exclude = ["drafts", "*.bak"]

[style]
css = ["theme.css"]

[nav]
order = ["openings.md", "games"]
```
