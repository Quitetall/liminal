#!/bin/sh
# Runs liminal.nvim's test against a `lim` binary: LIM=path/to/lim tests/run.sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
scratch=$(mktemp -d)
trap '/usr/bin/rm -rf "$scratch"' EXIT
export XDG_CONFIG_HOME="$scratch/config" XDG_DATA_HOME="$scratch/data" \
  XDG_STATE_HOME="$scratch/state" XDG_CACHE_HOME="$scratch/cache"
export LIM="${LIM:-lim}"
exec timeout 60 nvim --headless --noplugin -u "$here/minimal_init.lua" \
  -c "luafile $here/lsp_test.lua"
