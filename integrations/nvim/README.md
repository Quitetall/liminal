# liminal.nvim

Neovim support for Liminal: `lim lsp` on Markdown and Org files, BibTeX
and Fountain, Tessel, interface files (`.iface`), grammar files and the
languages they define, and four commands. Needs Neovim 0.11 or later and `lim` on your PATH.

- `:LimPreview` builds the site and opens it in your browser.
- `:LimCheck` checks the whole workspace and fills the quickfix list.
- `:LimQuery QUERY` lists what a query finds (headings, tasks and nodes
  with classes or attributes) in the quickfix list, for example
  `:LimQuery class:task attr.status!=done`. The query language is in the
  guide's `query.md`.
- `:LimRun [BLOCK]` writes the buffer if it changed, then runs its code
  blocks marked `run`, or the one named, and keeps their output. Hover
  over a block to see it. The guide's `run.md` says more.

## LazyVim

Save as `~/.config/nvim/lua/plugins/liminal.lua`:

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

## Without a plugin manager

The server alone needs no plugin:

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

## Options

```lua
require("liminal").setup({
  cmd = { "lim", "lsp" }, -- how to start the server
  lim = "lim",            -- the binary :LimCheck runs
  enable = true,          -- start the server for Liminal's files
  languages = {},         -- the extensions of your own languages, such as { "plumb" }
})
```

## Testing

`LIM=path/to/lim tests/run.sh` runs Neovim headless against a small
workspace and checks diagnostics, go to definition, rename, queries,
running a block, and the server on Tessel, interface, grammar and a
project language's files.
