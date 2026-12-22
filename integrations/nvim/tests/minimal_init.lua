-- A clean Neovim with only liminal.nvim on the runtimepath.
local tests = vim.fs.dirname(debug.getinfo(1, 'S').source:sub(2))
local plugin = vim.fs.dirname(tests)
vim.opt.runtimepath = { plugin, vim.env.VIMRUNTIME }
vim.opt.swapfile = false
vim.opt.shadafile = 'NONE'
vim.cmd('filetype on')
vim.cmd('runtime plugin/liminal.lua')
