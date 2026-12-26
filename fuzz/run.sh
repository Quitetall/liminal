#!/bin/sh
# Run one fuzz target from its seeds for a while.
#
#   fuzz/run.sh TARGET SECONDS [LIBFUZZER-ARGS...]
#
# The corpus a run grows is fuzz/corpus/TARGET; seeds are read from
# fuzz/seeds/ and never written. Crashes go to fuzz/artifacts/TARGET/.
# Needs a nightly toolchain and cargo-fuzz (see fuzz/README.md).
set -eu

target=$1
seconds=$2
shift 2
here=$(cd "$(dirname "$0")" && pwd)

case $target in
parse_commonmark | convert_roundtrip) seeds=markdown max=8192 ;;
parse_chess) seeds=chess max=8192 ;;
parse_data) seeds=data max=8192 ;;
parse_org) seeds=org max=8192 ;;
parse_plaintext) seeds=text max=8192 ;;
parse_tessel) seeds=tessel max=8192 ;;
parse_grammar_documents) seeds=documents max=8192 ;;
bibliography) seeds=bibliography max=8192 ;;
cite_format) seeds=cite max=8192 ;;
pipeline | analyze) seeds="markdown pipeline" max=8192 ;;
workspace_ops) seeds=workspace max=16384 ;;
math) seeds=tex max=2048 ;;
query) seeds=query max=1024 ;;
lsp_session) seeds=lsp max=8192 ;;
serve_resolve) seeds=serve max=512 ;;
*)
    echo "no fuzz target $target" >&2
    exit 2
    ;;
esac

# The lock file starts as the workspace's, so a run builds the versions
# the workspace tests.
[ -f "$here/Cargo.lock" ] || cp "$here/../Cargo.lock" "$here/Cargo.lock"

corpus="$here/corpus/$target"
mkdir -p "$corpus"
dirs=$corpus
for family in $seeds; do
    dirs="$dirs $here/seeds/$family"
done

cd "$here"
# shellcheck disable=SC2086 # the corpus directories are separate words
exec cargo +nightly fuzz run --debug-assertions --sanitizer none "$target" $dirs -- \
    -max_total_time="$seconds" -max_len="$max" -rss_limit_mb=2048 -timeout=20 "$@"
