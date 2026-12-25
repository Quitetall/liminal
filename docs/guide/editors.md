# Editors

`lim lsp` is a language server: your editor starts it, and it checks your
files as you type, the way `lim check` checks them on the command line.
It speaks the Language Server Protocol on standard input and output, so
any editor with a language server client can use it.

## What it does

- **Problems as you type.** Broken links, `#fragments` that match nothing,
  ids given twice, what a dialect could not read, attributes that do not
  say what their class declares, citations of works no bibliography gives,
  and `lim-query` blocks that do not parse. Each problem carries
  its code and links to its entry in [Problems](problems.md).
- **Go to definition.** On a link, go to the file and heading it names; on
  a footnote reference, go to the note; on a citation's `@key`, go to the
  work's entry in its BibTeX file.
- **References.** On a heading, list the links to it. On a link, list the
  other links to its target. On a citation's `@key`, or on an entry of a
  BibTeX file, list every citation of the work. Anywhere else, list the
  links to the file you are in: its backlinks.
- **Hover.** On a link, see the title and first paragraph of its target.
  On a citation's `@key`, see the work's title, author and year.
  On a code block marked `run`, see the output [`lim run`](run.md) kept
  for it.
- **Completion.** Paths after `](`, `#fragments` of the target file, and
  footnote labels. In the Markdown superset, the keys of the workspace's
  BibTeX files after an `@` in a bracket (see
  [Citations](writing.md#citations)); and in an attribute block, classes,
  and the attributes and values a class declares under
  [`[classes]`](config.md#classes).
- **Rename.** Rename a heading, and every `#fragment` that names it
  changes too. Rename an `{#id}` the same way. Rename a file, from a link
  to it or in the editor's file tree, and every link to it changes.
- **Quick fixes.** For a broken link, and for a footnote with no note.
- **Outline.** Headings as document symbols, and headings and files across
  the workspace as workspace symbols. Folding by section.
- **Preview.** The `liminal.preview` command starts `lim serve` for a
  workspace folder and returns its address, as
  `{"url": "http://127.0.0.1:PORT/"}`. Given a document's URI, it serves
  the folder that holds the document; without one, the first folder.
  Asked again for the same folder, it returns the address of the server
  already running.
- **Queries.** The `liminal.query` command takes `{"query": "..."}` and
  returns what the [query](query.md) finds across the workspace, as a list
  of `{uri, range, kind, id, text, classes, attributes}`. A query that does
  not parse is an error (`-32602`) whose message gives the column and what
  to write instead.
- **Run.** The `liminal.run` command takes `{"uri": "...", "block":
  "..."}` and runs [`lim run`](run.md) on that saved page, for that block
  or, without `block`, for all of them. It answers with `lim run`'s exit
  `status` and `messages` when the run ends, and the new output shows at
  once. A lens over each block marked `run` offers the command. Nothing
  else the server does runs a block: opening, hovering, showing lenses and
  saving only read the output kept.

It works on Markdown and Org files, and on code in Tessel and the
languages a project's grammars define ([Make a language](make-a-language.md)):

- **Problems as you type**, of the language's own and the IR checker's,
  such as a name that is not defined. Saving a grammar reads its files
  again with the language as it now is.
- **Go to definition.** On a name, go to where it is defined: a local, a
  parameter or a function of the file; for a function another part of the
  program defines, the file that exports it, or else the interface file
  that describes it.
- **References.** On a name, every use of it; for a function parts of a
  program share, its uses in every file.
- **Hover.** On a name, what it is, such as `fn quad(x: i64) -> i64`, and
  whether it is exported, imported or described by an interface.
- **Outline.** The file's functions as document symbols, and every
  function a file defines as workspace symbols.

The names come from the IR the grammar's templates make, as the checker
resolves them, so a grammar needs no marks to say what defines or uses a
name.

The root of the workspace is the nearest directory at or above the folder
you open that holds a `Liminal.toml`, or else that folder. The server
reads the files under the root when it starts, and answers from what it
has read so far meanwhile. Your open, unsaved buffers stand in for the
files on disk.

The server reads at most 50,000 files, nearest the root first, and says
so when a root has more. A link to a file it did not read is then looked
for on disk, so it is not called broken. To keep a large tree you do not
write in, such as vendored code, out of the count, exclude it in
`Liminal.toml` (see [Settings](config.md)).

## Zed

Until the extension is in Zed's registry, install it from a clone of
Liminal:

1. Install Rust with [rustup](https://rustup.rs). Zed uses it to build the
   extension.
2. Open the command palette and run `zed: install dev extension`.
3. Pick the `integrations/zed` directory.

The extension runs `lim lsp` on Markdown files. It does not yet run it on
BibTeX, Fountain, Tessel, interface files or the languages of a project's
grammars, which Zed has no language for: for those, use Neovim or another
editor below.
Zed starts no language
server in a folder it has not been told to trust: if it opens your notes
in Restricted Mode, choose *Trust and Continue*. It looks for `lim` in
this order:

1. the path in the `lsp.liminal.binary.path` setting;
2. `lim` on your PATH;
3. the latest `lim` release from GitHub.

In the third case, each time Zed runs, the extension asks GitHub for the
latest release when it first starts the server, and downloads it if it is
new. When GitHub cannot be reached, it uses the release it downloaded
before.

```json
{
  "lsp": {
    "liminal": {
      "binary": { "path": "/home/me/.cargo/bin/lim", "arguments": ["lsp"] }
    }
  }
}
```

Zed asks a language server for lenses only when its `code_lens` setting
is `"on"` or `"menu"`, and it is `"off"` by default. To run code blocks
from the editor, turn it on:

```json
{
  "code_lens": "on"
}
```

A *Run* lens then sits over each code block marked `run`. Save the page
and click the lens to run the block; hover over the block to see its
output. `"code_lens": "menu"` puts the lenses in the code actions menu
instead. `lim run` in Zed's terminal works too.

To use Liminal beside another Markdown language server, list both:

```json
{
  "languages": {
    "Markdown": { "language_servers": ["liminal", "..."] }
  }
}
```

## Neovim and LazyVim

`liminal.nvim` needs Neovim 0.11 or later and `lim` on your PATH. With
LazyVim, save this as `~/.config/nvim/lua/plugins/liminal.lua`:

```lua
return {
  {
    "Quitetall/liminal",
    name = "liminal.nvim",
    -- Before a file's type is known: Neovim learns Tessel's and the
    -- others' from the plugin.
    event = { "BufReadPre", "BufNewFile" },
    cmd = { "LimPreview", "LimCheck", "LimQuery", "LimRun" },
    config = function(plugin)
      vim.opt.rtp:append(plugin.dir .. "/integrations/nvim")
      vim.cmd("runtime plugin/liminal.lua")
      require("liminal").setup({
        -- The extensions of your projects' own languages, such as { "plumb" }.
        languages = {},
      })
    end,
  },
}
```

The plugin starts `lim lsp` for Markdown and Org buffers, BibTeX
(`.bib`), Tessel (`.tessel`), interface files (`.iface`), grammar files
(`.grammar`) and Fountain screenplays (`.fountain`), the last four of
which it tells Neovim about, and for the languages named in `languages`:
a file ending `.plumb` is then of filetype `plumb`. It adds these
commands:

| Command | What it does |
|---|---|
| `:LimPreview` | Builds the site and opens it in your browser |
| `:LimCheck` | Runs `lim check` on the workspace and fills the quickfix list |
| `:LimQuery QUERY` | Runs a [query](query.md) over the workspace and fills the quickfix list with what it finds, such as `:LimQuery class:task attr.status!=done` |
| `:LimRun [BLOCK]` | Writes the buffer if it changed, then runs its code blocks marked `run`, or the one named, with [`lim run`](run.md) |

Its options, with their defaults:

```lua
require("liminal").setup({
  cmd = { "lim", "lsp" }, -- how to start the server
  lim = "lim",            -- the program :LimCheck runs
  enable = true,          -- start the server for Liminal's files
  languages = {},         -- the extensions of your own languages
})
```

Without a plugin manager, the server alone needs no plugin:

```lua
vim.filetype.add({
  extension = { tessel = "tessel", iface = "iface", grammar = "grammar", fountain = "fountain" },
})
vim.lsp.config("liminal", {
  cmd = { "lim", "lsp" },
  filetypes = { "markdown", "org", "tessel", "iface", "grammar", "bib", "fountain" },
  root_markers = { "Liminal.toml", ".git" },
})
vim.lsp.enable("liminal")
```

## Any other editor

Configure your editor's language server client with:

| Setting | Value |
|---|---|
| Command | `lim lsp` |
| Transport | standard input and output |
| Files | Markdown (`.md`, `.markdown`), Org (`.org`), BibTeX (`.bib`), Fountain (`.fountain`), Tessel (`.tessel`), interface files (`.iface`), and the languages of a project's grammars |
| Root | the nearest directory with a `Liminal.toml` |

The server counts positions in UTF-8 when the client can, and else in
UTF-16, so every client works.

### Helix

In `~/.config/helix/languages.toml`:

```toml
[language-server.liminal]
command = "lim"
args = ["lsp"]

[[language]]
name = "markdown"
roots = ["Liminal.toml"]
language-servers = ["liminal"]
```

`language-servers` replaces Helix's default list for Markdown. To keep
another server, list it too, such as `["liminal", "marksman"]`.

### VS Code

There is no Liminal extension for VS Code yet. A small extension of your
own can start the server with the `vscode-languageclient` package:

```js
// extension.js
const { LanguageClient } = require("vscode-languageclient/node");

let client;

exports.activate = () => {
  client = new LanguageClient(
    "liminal",
    "Liminal",
    { command: "lim", args: ["lsp"] },
    { documentSelector: [{ scheme: "file", language: "markdown" }] },
  );
  return client.start();
};

exports.deactivate = () => client?.stop();
```

In its `package.json`, add `"activationEvents": ["onLanguage:markdown"]`
and `vscode-languageclient` to `dependencies`.

## Without a language server

Without one, run `lim check` in a terminal, or on save, to see the same
problems. `--message-format json` writes one JSON object a line, for
tools: see [Problems](problems.md#the-json-format).
