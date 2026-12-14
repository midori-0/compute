#!/bin/sh
# Counts machine instructions (valgrind/callgrind) for small versions of the benchmarks.
# Exact and repeatable, unlike wall-clock times. Usage: benches/count.sh [name ...]
dir=$(cd "$(dirname "$0")" && pwd)
bin="$dir/../../target/release/computepy"
# (From the workspace, so its .cargo/config.toml applies.)
(cd "$dir/../.." && CARGO_PROFILE_RELEASE_DEBUG=true CARGO_PROFILE_RELEASE_STRIP=false cargo build -q --release -p compute-lang) || exit 1
tmp=$(mktemp -d)
[ $# -eq 0 ] && set -- loop_global loop_local fib objects dicts_strings lists generators
for name in "$@"; do
    # Shrink the workload ~10x so callgrind stays quick.
    perl -pe 's/\b(\d+)0000\b/${1}000/g; s/fib\(27\)/fib(20)/' "$dir/$name.py" > "$tmp/$name.py"
    valgrind --tool=callgrind --callgrind-out-file="$tmp/cg.$name" "$bin" "$tmp/$name.py" > /dev/null 2>&1
    printf "%-16s %14s\n" "$name" "$(callgrind_annotate "$tmp/cg.$name" 2>/dev/null | awk '/PROGRAM TOTALS/ {print $1}')"
done
rm -rf "$tmp"
