#!/usr/bin/env bash
# Usage: cmark-diff.sh <path to lim> <dir or file>...
# Compiles every *.md under the given roots with `lim compile --dialect commonmark` and with cmark, and lists the files
# whose HTML differs. Run it from the directory the roots are relative to.
L=$1; shift; out=$(mktemp); trap '/usr/bin/rm -f "$out"' EXIT; n=0; fail=0; diffc=0
while IFS= read -r f; do
  n=$((n+1))
  timeout 60 "$L" compile --dialect commonmark "$f" > "$out" 2>/dev/null || { fail=$((fail+1)); echo "FAIL $f"; continue; }
  cmark --unsafe "$f" | cmp -s - "$out" || { diffc=$((diffc+1)); echo "DIFF $f"; }
done < <(command find "$@" -name '*.md' -type f | sort)
echo "files=$n fail=$fail diff=$diffc"
