-- The `lim lsp` server, for vim.lsp.config/vim.lsp.enable (Neovim 0.11+).
---@type vim.lsp.Config
return {
  cmd = { 'lim', 'lsp' },
  filetypes = { 'markdown', 'org', 'tessel', 'iface', 'grammar', 'bib', 'fountain' },
  root_markers = { 'Liminal.toml', '.git' },
}
