# integrations/

Tools that work with Liminal, each outside the main Cargo workspace.

- [`zed/`](zed/): the Zed extension. It runs `lim lsp` on Markdown files.
  Until it is in Zed's registry, install it as a dev extension.
- [`nvim/`](nvim/): liminal.nvim, for Neovim 0.11 or later. It starts
  `lim lsp` for Markdown and Org files, and adds `:LimPreview`,
  `:LimCheck`, `:LimQuery` and `:LimRun`.
- [`blut-cookbook/`](blut-cookbook/): the BLUT cookbook that runs Liminal's
  effect requests. Its own Cargo workspace, AGPL-3.0 because it links BLUT;
  Liminal does not link it.

[Editors](../docs/guide/editors.md) has the setup for each editor.
