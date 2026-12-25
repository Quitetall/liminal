-- Drives `lim lsp` through Neovim's own client: diagnostics, go to
-- definition, rename across files, :LimQuery and :LimRun. Run by
-- tests/run.sh.
local failures = 0

local function check(ok, what)
  if ok then
    print('ok   ' .. what)
  else
    failures = failures + 1
    print('FAIL ' .. what)
  end
end

local function write(path, text)
  local file = assert(io.open(path, 'w'))
  file:write(text)
  file:close()
end

local root = vim.fn.tempname()
vim.fn.mkdir(root, 'p')
write(root .. '/Liminal.toml', '[languages]\ngrammars = ["toy.grammar"]\n')
write(
  root .. '/toy.grammar',
  'language toy 1\nextensions toy\ntoken space /[ \\t\\r\\n]+/ skip\n'
    .. 'token number /[0-9]+/ number "a number"\nitems item\n'
    .. 'item = "fn" ~ body:e => (func main entry () i64 $body)\ne = n:number => $n\n'
)
write(root .. '/a.toy', 'fn x\n')
write(root .. '/bad.tessel', 'fn main() = missing\n')
write(root .. '/lib.iface', 'fn clamp(x: i64) -> i64\n')
write(root .. '/refs.bib', '@book{knuth84, publisher = nope}\n')
write(root .. '/play.fountain', 'INT. ROOM - DAY\n\nShe waits.\n')
write(root .. '/a.md', '# A\n\nSee [the real part](b.md#real) and [nothing](c.md).\n')
write(root .. '/b.md', '# B\n\n## Real\n\nText.\n\n- [ ] Write it\n- [x] Read it\n')
write(root .. '/r.md', '# R\n\n```sh run {#hello}\necho kept\n```\n')

local function main()
  require('liminal').setup({ cmd = { vim.env.LIM or 'lim', 'lsp' }, languages = { 'toy' } })

  vim.cmd.edit(root .. '/a.md')
  local a = vim.api.nvim_get_current_buf()
  check(
    vim.wait(10000, function()
      return #vim.lsp.get_clients({ bufnr = a, name = 'liminal' }) > 0
    end, 20),
    'the server starts for a Markdown buffer'
  )

  -- The link to c.md is broken; the link to b.md#real is not.
  check(
    vim.wait(10000, function()
      return #vim.diagnostic.get(a) > 0
    end, 20),
    'diagnostics arrive'
  )
  local diagnostics = vim.diagnostic.get(a)
  check(#diagnostics == 1, 'exactly one problem in a.md (got ' .. #diagnostics .. ')')
  check(
    diagnostics[1] ~= nil and diagnostics[1].lnum == 2 and diagnostics[1].message:find('c.md', 1, true) ~= nil,
    'the problem is the link to c.md on line 3'
  )

  -- Go to definition on the link to b.md#real lands on the heading.
  local client = vim.lsp.get_clients({ bufnr = a, name = 'liminal' })[1]
  local encoding = client.offset_encoding
  local line = vim.api.nvim_buf_get_lines(a, 2, 3, false)[1]
  local at = line:find('the real part', 1, true)
  vim.api.nvim_win_set_cursor(0, { 3, at })
  local params = vim.lsp.util.make_position_params(0, encoding)
  local answers = vim.lsp.buf_request_sync(a, 'textDocument/definition', params, 5000) or {}
  local target
  for _, answer in pairs(answers) do
    local result = answer.result
    if result then
      target = result[1] or result
    end
  end
  local uri = target and (target.uri or target.targetUri)
  local range = target and (target.range or target.targetSelectionRange)
  check(uri ~= nil and uri:sub(-5) == '/b.md', 'definition goes to b.md')
  check(range ~= nil and range.start.line == 2, 'definition goes to the Real heading')

  -- Renaming the heading in b.md updates the link in a.md.
  vim.cmd.edit(root .. '/b.md')
  local b = vim.api.nvim_get_current_buf()
  vim.wait(5000, function()
    return #vim.lsp.get_clients({ bufnr = b, name = 'liminal' }) > 0
  end, 20)
  vim.api.nvim_win_set_cursor(0, { 3, 4 })
  local rename = vim.lsp.util.make_position_params(0, encoding)
  rename.newName = 'Better'
  local edits = vim.lsp.buf_request_sync(b, 'textDocument/rename', rename, 5000) or {}
  for _, answer in pairs(edits) do
    if answer.result then
      vim.lsp.util.apply_workspace_edit(answer.result, encoding)
    end
  end
  local a_text = table.concat(vim.api.nvim_buf_get_lines(a, 0, -1, false), '\n')
  local b_text = table.concat(vim.api.nvim_buf_get_lines(b, 0, -1, false), '\n')
  check(b_text:find('## Better', 1, true) ~= nil, 'the heading is renamed')
  check(a_text:find('b.md#better', 1, true) ~= nil, 'the link in a.md follows the rename')

  -- :LimQuery puts what a query finds in the quickfix list.
  vim.fn.setqflist({}, 'r')
  vim.cmd('LimQuery kind:task attr.done=false')
  check(
    vim.wait(5000, function()
      return #vim.fn.getqflist() > 0
    end, 20),
    'the query fills the quickfix list'
  )
  local items = vim.fn.getqflist()
  local first = items[1] or {}
  check(#items == 1, 'one open task (got ' .. #items .. ')')
  check(
    first.bufnr ~= nil and vim.api.nvim_buf_get_name(first.bufnr):sub(-5) == '/b.md' and first.lnum == 7,
    'the task is on line 7 of b.md'
  )
  check(first.text == '[task] Write it done=false', 'the item says what it is (got ' .. tostring(first.text) .. ')')
  vim.cmd('cclose')

  -- A query that does not parse is an error that says why.
  local said
  local notify = vim.notify
  vim.notify = function(message, level)
    said = { message = message, level = level }
  end
  require('liminal').query('kind:nope')
  vim.wait(5000, function()
    return said ~= nil
  end, 20)
  vim.notify = notify
  check(
    said ~= nil and said.level == vim.log.levels.ERROR and said.message:find('`nope` is not a kind', 1, true) ~= nil,
    'a malformed query is an error'
  )

  -- :LimRun runs a block and keeps its output, which a hover shows.
  vim.cmd.edit(root .. '/r.md')
  local c = vim.api.nvim_get_current_buf()
  vim.wait(5000, function()
    return #vim.lsp.get_clients({ bufnr = c, name = 'liminal' }) > 0
  end, 20)
  local function hover()
    vim.api.nvim_win_set_cursor(0, { 4, 1 })
    local at = vim.lsp.util.make_position_params(0, encoding)
    local text = ''
    for _, answer in pairs(vim.lsp.buf_request_sync(c, 'textDocument/hover', at, 5000) or {}) do
      if answer.result then
        text = text .. answer.result.contents.value
      end
    end
    return text
  end
  check(hover():find('Not run yet', 1, true) ~= nil, 'a block not run says so')
  said = nil
  vim.notify = function(message, level)
    if message:find('liminal: ran', 1, true) or (level or 0) >= vim.log.levels.WARN then
      said = { message = message, level = level }
    end
  end
  vim.cmd('LimRun hello')
  vim.wait(20000, function()
    return said ~= nil
  end, 20)
  vim.notify = notify
  check(
    said ~= nil and said.message:find('ran 1 block', 1, true) ~= nil,
    ':LimRun runs the block (got ' .. vim.inspect(said) .. ')'
  )
  check(vim.fn.isdirectory(root .. '/.liminal/receipts') == 1, 'its output is kept at the root')
  check(
    vim.wait(5000, function()
      return hover():find('kept', 1, true) ~= nil
    end, 50),
    'a hover shows the output'
  )

  -- Code: Tessel, interface files, grammars and a project's own language.
  local function opened(name)
    vim.cmd.edit(root .. '/' .. name)
    local buffer = vim.api.nvim_get_current_buf()
    local attached = vim.wait(10000, function()
      return #vim.lsp.get_clients({ bufnr = buffer, name = 'liminal' }) > 0
    end, 20)
    check(attached, 'the server starts for ' .. name .. ' (' .. vim.bo[buffer].filetype .. ')')
    return buffer
  end
  local function problem(buffer, text, what)
    check(
      vim.wait(10000, function()
        local found = vim.diagnostic.get(buffer)
        return #found == 1 and found[1].message:find(text, 1, true) ~= nil
      end, 20),
      what .. ' (got ' .. vim.inspect(vim.tbl_map(function(d)
        return d.message
      end, vim.diagnostic.get(buffer))) .. ')'
    )
  end
  problem(opened('bad.tessel'), '`missing` is not a variable', 'a Tessel buffer has its problem')
  opened('lib.iface')
  opened('toy.grammar')
  problem(opened('refs.bib'), '`nope` is not defined', 'a BibTeX buffer has its problem')
  opened('play.fountain')
  problem(opened('a.toy'), '`x` has no meaning here', "a buffer of the project's language has its problem")
end

local ok, err = pcall(main)
check(ok, 'the test ran to the end' .. (ok and '' or (': ' .. tostring(err))))

vim.fn.delete(root, 'rf')
if failures > 0 then
  print(failures .. ' failed')
  vim.cmd('cquit 1')
else
  print('all passed')
  vim.cmd('qall!')
end
