# integrations/

Tools that work with Liminal, each outside the main Cargo workspace.

- [`blut-cookbook/`](blut-cookbook/): the BLUT cookbook that runs Liminal's
  effect requests. Its own Cargo workspace, AGPL-3.0 because it links BLUT;
  Liminal does not link it.

Editor support for `lim lsp` (Zed and Neovim) will live here too.
