#!/usr/bin/env bash
# Usage: gfm-diff.sh <path to lim> <dir or file>...
#
# Reads every *.md and *.markdown file under the given roots three ways and
# prints one row per file whose results are not all `same`, then the counts:
#
#   gfm         cmark-gfm 0.29.0.gfm.14 (--unsafe and all six extensions),
#               given the file with its front matter stripped, against
#               `lim compile --dialect gfm` of the whole file.
#   round-trip  `lim compile --to canonical --dialect gfm` (the gfm emitter),
#               read back with `lim compile --dialect gfm`, against the HTML
#               of the file itself. `loss` means the emitter refused to write
#               the file without loss.
#   commonmark  cmark 0.31.2 --unsafe against `lim compile --dialect
#               commonmark`, as tools/cmark-diff.sh compares them.
#
# Each column is `same`, `diff`, `loss` (round-trip only) or `fail` (lim
# exited with an error or ran over 60 seconds). Front matter is stripped by
# the rule of src/front_matter.rs: a first line `---`, a second line that
# starts a YAML mapping, and a later `---` or `...` line.
#
# Options (before the lim path):
#   -a        print a row for every file, not only the ones that differ
#   -k DIR    keep the outputs of every file that differs under DIR
#
# Run it from the directory the roots are relative to, usually the
# repository root. It needs cmark-gfm 0.29.0.gfm.14 and cmark 0.31.2 on PATH.
set -u
all=0 keep=
while getopts ak: opt; do
  case $opt in
    a) all=1 ;;
    k) keep=$OPTARG ;;
    *) echo "usage: $0 [-a] [-k DIR] <lim> <dir or file>..." >&2; exit 2 ;;
  esac
done
shift $((OPTIND - 1))
if [ $# -lt 2 ]; then
  echo "usage: $0 [-a] [-k DIR] <lim> <dir or file>..." >&2; exit 2
fi
L=$1; shift
case $(cmark-gfm --version 2>/dev/null | head -1) in
  *0.29.0.gfm.14*) ;;
  *) echo "cmark-gfm 0.29.0.gfm.14 is not on PATH" >&2; exit 2 ;;
esac
case $(cmark --version 2>/dev/null | head -1) in
  *0.31.2*) ;;
  *) echo "cmark 0.31.2 is not on PATH" >&2; exit 2 ;;
esac

tmp=$(mktemp -d); trap '/usr/bin/rm -rf "$tmp"' EXIT
gfm() { cmark-gfm --unsafe -e table -e strikethrough -e autolink -e tagfilter -e tasklist -e footnotes; }

# The file on stdin without its byte order mark and front matter, if it has
# front matter; else as it is.
strip_front_matter() {
  python3 -I -c '
import sys
b = sys.stdin.buffer.read()
at = 3 if b.startswith(b"\xef\xbb\xbf") else 0

def line(at):
    end = at
    while end < len(b) and b[end] not in b"\r\n":
        end += 1
    if b[end:end + 2] == b"\r\n":
        return end, end + 2
    return end, min(end + 1, len(b))

def fence(text, f):
    return text.startswith(f) and all(c in b" \t" for c in text[len(f):])

def mapping(text):
    if not text or text[0] in b" \t#-":
        return False
    return any(c == 58 and i > 0 and text[i + 1:i + 2] in (b"", b" ", b"\t")
               for i, c in enumerate(text))

def strip():
    end, nxt = line(at)
    if not fence(b[at:end], b"---") or nxt == end:
        return b
    start, first = nxt, True
    while start < len(b):
        end, nxt = line(start)
        text = b[start:end]
        if first:
            if not mapping(text):
                return b
            first = False
        elif fence(text, b"---") or fence(text, b"..."):
            return b[nxt:]
        start = nxt
    return b

sys.stdout.buffer.write(strip())
'
}

n=0
declare -A count
for key in gfm.same gfm.diff gfm.fail rt.same rt.diff rt.loss rt.fail cm.same cm.diff cm.fail; do
  count[$key]=0
done
[ "$all" = 1 ] && printf '%-6s %-6s %-6s %s\n' gfm round commonmark file
while IFS= read -r f; do
  n=$((n + 1))
  # gfm: cmark-gfm against lim, front matter stripped for cmark-gfm.
  if timeout 60 "$L" compile --dialect gfm "$f" > "$tmp/lim.html" 2>/dev/null; then
    strip_front_matter < "$f" | gfm > "$tmp/cmark-gfm.html"
    if cmp -s "$tmp/cmark-gfm.html" "$tmp/lim.html"; then g=same; else g=diff; fi
  else
    g=fail
  fi
  # round-trip: the gfm emitter's text, read back.
  if [ "$g" = fail ]; then
    r=fail
  else
    timeout 60 "$L" compile --to canonical --dialect gfm "$f" > "$tmp/canonical.md" 2>/dev/null
    rc=$?
    if [ "$rc" = 3 ]; then
      r=loss
    elif [ "$rc" != 0 ]; then
      r=fail
    elif ! timeout 60 "$L" compile --dialect gfm "$tmp/canonical.md" > "$tmp/round.html" 2>/dev/null; then
      r=fail
    elif cmp -s "$tmp/lim.html" "$tmp/round.html"; then
      r=same
    else
      r=diff
    fi
  fi
  # commonmark: cmark against lim.
  if timeout 60 "$L" compile --dialect commonmark "$f" > "$tmp/lim-cm.html" 2>/dev/null; then
    cmark --unsafe "$f" > "$tmp/cmark.html"
    if cmp -s "$tmp/cmark.html" "$tmp/lim-cm.html"; then c=same; else c=diff; fi
  else
    c=fail
  fi
  count[gfm.$g]=$((count[gfm.$g] + 1))
  count[rt.$r]=$((count[rt.$r] + 1))
  count[cm.$c]=$((count[cm.$c] + 1))
  if [ "$all" = 1 ] || [ "$g$r$c" != samesamesame ]; then
    printf '%-6s %-6s %-6s %s\n' "$g" "$r" "$c" "$f"
  fi
  if [ -n "$keep" ] && [ "$g$r$c" != samesamesame ]; then
    d=$keep/$(printf '%s' "$f" | tr '/' '_')
    mkdir -p "$d"
    for out in lim.html cmark-gfm.html canonical.md round.html lim-cm.html cmark.html; do
      [ -f "$tmp/$out" ] && cp "$tmp/$out" "$d/$out"
    done
  fi
  /usr/bin/rm -f "$tmp"/*
done < <(command find "$@" -type f \( -name '*.md' -o -name '*.markdown' \) | sort)
echo "files=$n" \
  "gfm: same=${count[gfm.same]} diff=${count[gfm.diff]} fail=${count[gfm.fail]};" \
  "round-trip: same=${count[rt.same]} diff=${count[rt.diff]} loss=${count[rt.loss]} fail=${count[rt.fail]};" \
  "commonmark: same=${count[cm.same]} diff=${count[cm.diff]} fail=${count[cm.fail]}"
