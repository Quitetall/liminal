# liminal.nvim

Neovim support for Liminal: `lim lsp` on Markdown and Org files, and four
commands. Needs Neovim 0.11 or later and `lim` on your PATH.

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
    ft = { "markdown", "org" },
    cmd = { "LimPreview", "LimCheck", "LimQuery", "LimRun" },
    config = function(plugin)
      vim.opt.rtp:append(plugin.dir .. "/integrations/nvim")
      vim.cmd("runtime plugin/liminal.lua")
      require("liminal").setup({})
    end,
  },
}
```

## Without a plugin manager

The server alone needs no plugin:

```lua
vim.lsp.config("liminal", {
  cmd = { "lim", "lsp" },
  filetypes = { "markdown", "org" },
  root_markers = { "Liminal.toml", ".git" },
})
vim.lsp.enable("liminal")
```

## Options

```lua
require("liminal").setup({
  cmd = { "lim", "lsp" }, -- how to start the server
  lim = "lim",            -- the binary :LimCheck runs
  enable = true,          -- start the server for markdown and org
})
```

## Testing

`LIM=path/to/lim tests/run.sh` runs Neovim headless against a small
workspace and checks diagnostics, go to definition, rename, queries and
running a block.
