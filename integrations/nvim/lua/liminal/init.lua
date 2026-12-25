-- liminal.nvim: `lim lsp` and the :Lim commands.
local M = {}

---@class liminal.Options
---@field cmd? string[] how to start the server (default { 'lim', 'lsp' })
---@field lim? string the lim binary for :LimCheck (default 'lim')
---@field enable? boolean start the server for Liminal's files (default true)
---@field languages? string[] the extensions of a project's own languages, such as { 'plumb' }

---@type liminal.Options
M.options = { lim = 'lim', enable = true, languages = {} }

--- The filetypes the server starts for, before a project's own languages.
M.filetypes = { 'markdown', 'org', 'tessel', 'iface', 'grammar', 'bib', 'fountain' }

--- The running Liminal client for a buffer, if any.
---@param bufnr? integer
---@return vim.lsp.Client?
local function client(bufnr)
  return vim.lsp.get_clients({ bufnr = bufnr or 0, name = 'liminal' })[1]
end

--- Runs a `workspace/executeCommand` on the Liminal server.
---@param command string
---@param arguments any[]
---@param done fun(result: any)
local function execute(command, arguments, done)
  local c = client()
  if not c then
    vim.notify('liminal: no Liminal language server for this buffer', vim.log.levels.WARN)
    return
  end
  c:request('workspace/executeCommand', { command = command, arguments = arguments }, function(err, result)
    if err then
      vim.notify('liminal: ' .. (err.message or tostring(err)), vim.log.levels.ERROR)
      return
    end
    done(result)
  end, 0)
end

--- Builds the site in the background and opens it in a browser.
function M.preview()
  execute('liminal.preview', { vim.uri_from_bufnr(0) }, function(result)
    local url = type(result) == 'table' and result.url or result
    if type(url) ~= 'string' then
      vim.notify('liminal: the server returned no preview address', vim.log.levels.ERROR)
      return
    end
    vim.notify('liminal: previewing at ' .. url)
    vim.ui.open(url)
  end)
end

--- One quickfix item from a `--message-format json` problem.
---@param problem table
---@param root string
local function item(problem, root)
  local file = problem.file
  if file and not file:match('^/') then
    file = root .. '/' .. file
  end
  return {
    filename = file or root,
    lnum = problem.line or 1,
    col = problem.column or 1,
    type = (problem.severity == 'warning' and 'W') or (problem.severity == 'note' and 'N') or 'E',
    text = (problem.code and ('[' .. problem.code .. '] ') or '') .. (problem.message or ''),
  }
end

--- The workspace root of the current buffer.
local function root()
  local c = client()
  if c and c.config.root_dir then
    return c.config.root_dir
  end
  local found = vim.fs.root(0, { 'Liminal.toml', '.git' })
  return found or vim.fn.getcwd()
end

--- Runs `lim check` on the workspace and puts its problems in the quickfix list.
function M.check()
  local dir = root()
  vim.system({ M.options.lim, 'check', '--message-format', 'json', dir }, { text = true }, function(out)
    vim.schedule(function()
      local items = {}
      for line in (out.stderr or ''):gmatch('[^\n]+') do
        local ok, problem = pcall(vim.json.decode, line)
        if ok and type(problem) == 'table' and problem.type == 'problem' then
          table.insert(items, item(problem, dir))
        end
      end
      vim.fn.setqflist({}, ' ', { title = 'lim check', items = items })
      if #items == 0 then
        if out.code == 0 then
          vim.notify('liminal: no problems')
        else
          vim.notify('liminal: lim check failed: ' .. (out.stderr or ''), vim.log.levels.ERROR)
        end
      else
        vim.cmd('copen')
      end
    end)
  end)
end

--- One quickfix item from a match of `liminal.query`: its place, and its
--- kind, text, classes and attributes.
---@param match table
local function found(match)
  local range = match.range or { start = { line = 0, character = 0 } }
  local text = '[' .. (match.kind or '?') .. '] ' .. (match.text or '')
  for _, class in ipairs(match.classes or {}) do
    text = text .. ' .' .. class
  end
  local keys = vim.tbl_keys(match.attributes or {})
  table.sort(keys)
  for _, key in ipairs(keys) do
    text = text .. ' ' .. key .. '=' .. tostring(match.attributes[key])
  end
  return {
    filename = vim.uri_to_fname(match.uri),
    lnum = range.start.line + 1,
    col = range.start.character + 1,
    text = text,
  }
end

--- Runs a query over the workspace and puts what it finds in the quickfix
--- list: headings, tasks and nodes with classes or attributes.
---@param query string such as 'class:task attr.status!=done'
function M.query(query)
  execute('liminal.query', { { query = query } }, function(result)
    local items = {}
    for _, match in ipairs(result or {}) do
      table.insert(items, found(match))
    end
    vim.fn.setqflist({}, ' ', { title = 'lim query ' .. query, items = items })
    if #items == 0 then
      vim.notify('liminal: no matches for ' .. query)
    else
      vim.cmd('copen')
    end
  end)
end

--- Runs the buffer's code blocks marked `run`, or the one named `block`,
--- with `lim run`, writing the buffer first if it changed. The output is
--- kept, and shown when hovering over a block.
---@param block? string a block's id, or its place among the blocks marked run
function M.run(block)
  if vim.bo.modified then
    vim.cmd('silent update')
  end
  local argument = { uri = vim.uri_from_bufnr(0) }
  if block and block ~= '' then
    argument.block = block
  end
  vim.notify('liminal: running ' .. (argument.block or 'the blocks marked run'))
  execute('liminal.run', { argument }, function(result)
    local said = 'ran'
    for _, message in ipairs((result or {}).messages or {}) do
      if message.type == 'note' and type(message.message) == 'string' then
        said = message.message
      end
    end
    if (result or {}).status == 0 then
      vim.notify('liminal: ' .. said)
    else
      vim.notify('liminal: a block failed; ' .. said, vim.log.levels.WARN)
    end
  end)
end

--- Sets the plugin up. Calling it is optional: the server and commands are
--- available without it.
---@param opts? liminal.Options
function M.setup(opts)
  M.options = vim.tbl_deep_extend('force', M.options, opts or {})
  local filetypes = vim.list_extend({}, M.filetypes)
  -- Each language of a project's own is a filetype named for its extension.
  for _, extension in ipairs(M.options.languages or {}) do
    vim.filetype.add({ extension = { [extension] = extension } })
    table.insert(filetypes, extension)
  end
  local config = { filetypes = filetypes }
  if M.options.cmd then
    config.cmd = M.options.cmd
  end
  vim.lsp.config('liminal', config)
  if M.options.enable then
    vim.lsp.enable('liminal')
  end
end

return M
