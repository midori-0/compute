#!/bin/sh
# Builds with debug info, runs a program under callgrind and attributes the instructions to
# the interpreter's opcode handlers and macros (see byarm.py), then lists the hottest
# out-of-line functions. Usage: benches/tools/profile.sh program.py [divisor]
# `divisor` (e.g. the loop count) turns totals into per-iteration costs.
set -e
dir=$(cd "$(dirname "$0")" && pwd)
root="$dir/../.."
out=$(mktemp -d)
CARGO_PROFILE_RELEASE_DEBUG=true CARGO_PROFILE_RELEASE_STRIP=false \
    sh -c 'cd "$1" && cargo build -q --release -p compute-lang' sh "$root/.."
bin="$root/../target/release/computepy"
valgrind --tool=callgrind --dump-instr=yes --callgrind-out-file="$out/cg" \
    "$bin" --memory 268435456 "$1" > /dev/null 2> "$out/log"
grep refs "$out/log"
objdump -d --no-show-raw-insn -l --inlines -M intel "$bin" > "$out/dis" 2>/dev/null
python3 "$dir/byarm.py" "$out/cg" "$out/dis" "$root/src/vm/interp/mod.rs" "${2:-1}"
echo "callgrind output kept in $out/cg (callgrind_annotate --inclusive=yes $out/cg)"
