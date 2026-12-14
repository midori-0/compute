#!/bin/sh
# Compares ComputePy (release build) with CPython, and with Lua 5.4 (PUC-Rio, not LuaJIT)
# when it is installed, on each benchmark, taking the best of several runs of each to cut
# down noise. Each benchmark's Lua port is in lua/ and prints the same output.
# Usage: benches/run.sh [benchmark.py ...]   (RUNS=n to change the number of runs)
dir=$(cd "$(dirname "$0")" && pwd)
bin="$dir/../../target/release/computepy"
runs=${RUNS:-5}
# (From the workspace, so its .cargo/config.toml applies.)
(cd "$dir/../.." && cargo build -q --release -p compute-lang) || exit 1
[ $# -eq 0 ] && set -- $(ls "$dir"/*.py | grep -v /run.py)
# Best wall time in ms of running "$@" $runs times.
best() {
    min=
    i=0
    while [ $i -lt "$runs" ]; do
        t0=$(date +%s%N); "$@" > /dev/null || exit 1; t1=$(date +%s%N)
        t=$(( (t1 - t0) / 1000000 ))
        if [ -z "$min" ] || [ "$t" -lt "$min" ]; then min=$t; fi
        i=$((i + 1))
    done
    echo "$min"
}
lua=$(command -v lua5.4 || command -v lua)
printf "%-20s %10s %10s %10s %9s %9s\n" benchmark computepy cpython lua vs-cpython vs-lua
for f in "$@"; do
    "$bin" --memory 268435456 "$f" > /tmp/computepy-bench.out || exit 1
    python3 -I "$f" > /tmp/cpython-bench.out
    cmp -s /tmp/computepy-bench.out /tmp/cpython-bench.out || echo "OUTPUT DIFFERS: $f"
    a=$(best "$bin" --memory 268435456 "$f"); b=$(best python3 -I "$f")
    port="$dir/lua/$(basename "$f" .py).lua"
    if [ -n "$lua" ] && [ -f "$port" ]; then
        "$lua" "$port" > /tmp/lua-bench.out
        cmp -s /tmp/lua-bench.out /tmp/cpython-bench.out || echo "LUA OUTPUT DIFFERS: $port"
        c=$(best "$lua" "$port")
        printf "%-20s %8sms %8sms %8sms %8sx %8sx\n" "$(basename "$f")" "$a" "$b" "$c" \
            "$(echo "scale=2; $b / $a" | bc)" "$(echo "scale=2; $c / $a" | bc)"
    else
        printf "%-20s %8sms %8sms %10s %8sx %9s\n" "$(basename "$f")" "$a" "$b" - \
            "$(echo "scale=2; $b / $a" | bc)" -
    fi
done
