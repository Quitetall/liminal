#!/usr/bin/env bash
# Usage: gfmx-diff.sh [-a] [-k DIR] [-n NORM] <path to lim> <dir or file>...
#
# Reads every *.md and *.markdown file under the given roots as the
# Markdown superset (`gfmx@1`) and prints one row per file whose results
# are not all `same`, then the counts:
#
#   gfm         `lim compile --dialect gfmx` against `lim compile --dialect
#               gfm`. `diff` means the file uses (or trips) syntax that
#               only the superset reads; a file without it must be `same`.
#   round-trip  `lim compile --to canonical --dialect gfmx` (the gfmx
#               emitter), read back with `lim compile --dialect gfmx`,
#               against the gfmx HTML of the file itself. `loss` means the
#               emitter refused to write the file without loss.
#   from-gfm    `lim convert --dialect gfm --to gfmx`, read back with `lim
#               compile --dialect gfmx`, against the gfm HTML of the file:
#               a GFM file rewritten in the superset means the same. `loss`
#               means the conversion was refused.
#
# Each column is `same`, `diff`, `loss` or `fail` (lim exited with an
# error or ran over 60 seconds).
#
# Options (before the lim path):
#   -a        print a row for every file, not only the ones that differ
#   -k DIR    keep the outputs of every file that differs under DIR
#   -n NORM   then compare the same files with pandoc 3.11 by
#             `gfmx-reference.py compare NORM` (NORM is the gfmx_norm
#             example of liminal-commonmark)
#
# Run it from the directory the roots are relative to, usually the
# repository root.
set -u
all=0 keep= norm=
while getopts ak:n: opt; do
  case $opt in
    a) all=1 ;;
    k) keep=$OPTARG ;;
    n) norm=$OPTARG ;;
    *) echo "usage: $0 [-a] [-k DIR] [-n NORM] <lim> <dir or file>..." >&2; exit 2 ;;
  esac
done
shift $((OPTIND - 1))
if [ $# -lt 2 ]; then
  echo "usage: $0 [-a] [-k DIR] [-n NORM] <lim> <dir or file>..." >&2; exit 2
fi
L=$1; shift
here=$(cd "$(dirname "$0")" && pwd)

tmp=$(mktemp -d); trap '/usr/bin/rm -rf "$tmp"' EXIT

n=0
declare -A count
for key in gfm.same gfm.diff gfm.fail rt.same rt.diff rt.loss rt.fail \
  fg.same fg.diff fg.loss fg.fail; do
  count[$key]=0
done
[ "$all" = 1 ] && printf '%-6s %-6s %-6s %s\n' gfm round from-gfm file
while IFS= read -r f; do
  n=$((n + 1))
  # gfm: the superset's HTML against gfm's.
  if timeout 60 "$L" compile --dialect gfmx "$f" > "$tmp/gfmx.html" 2>/dev/null &&
    timeout 60 "$L" compile --dialect gfm "$f" > "$tmp/gfm.html" 2>/dev/null; then
    if cmp -s "$tmp/gfm.html" "$tmp/gfmx.html"; then g=same; else g=diff; fi
  else
    g=fail
  fi
  r=fail c=fail
  if [ "$g" != fail ]; then
    # round-trip: the gfmx emitter's text, read back.
    timeout 60 "$L" compile --to canonical --dialect gfmx "$f" > "$tmp/canonical.md" 2>/dev/null
    rc=$?
    if [ "$rc" = 2 ]; then
      r=loss
    elif [ "$rc" != 0 ]; then
      r=fail
    elif ! timeout 60 "$L" compile --dialect gfmx "$tmp/canonical.md" > "$tmp/round.html" 2>/dev/null; then
      r=fail
    elif cmp -s "$tmp/gfmx.html" "$tmp/round.html"; then
      r=same
    else
      r=diff
    fi
    # from-gfm: the file read as gfm, written as gfmx, read back.
    timeout 60 "$L" convert --dialect gfm --to gfmx "$f" > "$tmp/from-gfm.md" 2>/dev/null
    rc=$?
    if [ "$rc" = 2 ]; then
      c=loss
    elif [ "$rc" != 0 ]; then
      c=fail
    elif ! timeout 60 "$L" compile --dialect gfmx "$tmp/from-gfm.md" > "$tmp/from-gfm.html" 2>/dev/null; then
      c=fail
    elif cmp -s "$tmp/gfm.html" "$tmp/from-gfm.html"; then
      c=same
    else
      c=diff
    fi
  fi
  count[gfm.$g]=$((count[gfm.$g] + 1))
  count[rt.$r]=$((count[rt.$r] + 1))
  count[fg.$c]=$((count[fg.$c] + 1))
  if [ "$all" = 1 ] || [ "$g$r$c" != samesamesame ]; then
    printf '%-6s %-6s %-6s %s\n' "$g" "$r" "$c" "$f"
  fi
  if [ -n "$keep" ] && [ "$g$r$c" != samesamesame ]; then
    d=$keep/$(printf '%s' "$f" | tr '/' '_')
    mkdir -p "$d"
    for out in gfm.html gfmx.html canonical.md round.html from-gfm.md from-gfm.html; do
      [ -f "$tmp/$out" ] && /usr/bin/cp "$tmp/$out" "$d/$out"
    done
  fi
  /usr/bin/rm -f "$tmp"/*
done < <(command find "$@" -type f \( -name '*.md' -o -name '*.markdown' \) | sort)
echo "files=$n" \
  "gfm: same=${count[gfm.same]} diff=${count[gfm.diff]} fail=${count[gfm.fail]};" \
  "round-trip: same=${count[rt.same]} diff=${count[rt.diff]} loss=${count[rt.loss]} fail=${count[rt.fail]};" \
  "from-gfm: same=${count[fg.same]} diff=${count[fg.diff]} loss=${count[fg.loss]} fail=${count[fg.fail]}"
if [ -n "$norm" ]; then
  python3 -I "$here/gfmx-reference.py" compare "$norm" "$@"
fi
