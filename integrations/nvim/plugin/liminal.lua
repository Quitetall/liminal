if vim.g.loaded_liminal then
  return
end
vim.g.loaded_liminal = true

-- Neovim does not know Liminal's languages: Tessel, interface files, the
-- grammar files that define a project's own, and Fountain screenplays.
vim.filetype.add({
  extension = { tessel = 'tessel', iface = 'iface', grammar = 'grammar', fountain = 'fountain' },
})

vim.api.nvim_create_user_command('LimPreview', function()
  require('liminal').preview()
end, { desc = 'Preview the Liminal site in a browser' })

vim.api.nvim_create_user_command('LimCheck', function()
  require('liminal').check()
end, { desc = 'Check the Liminal workspace into the quickfix list' })

vim.api.nvim_create_user_command('LimQuery', function(args)
  require('liminal').query(args.args)
end, { nargs = '+', desc = 'Query the Liminal workspace into the quickfix list' })

vim.api.nvim_create_user_command('LimRun', function(args)
  require('liminal').run(args.args)
end, { nargs = '?', desc = 'Run the code blocks marked run, or the one named, and keep their output' })
