#!/bin/sh
# Counts taken branches (callgrind --collect-jumps): unconditional ones, including the
# dispatch's indirect jumps, and taken conditional ones, per unit of work. Each taken
# branch redirects instruction fetch, and on the dev machine they, not instruction counts,
# decided loop_global's and fib's times.
# Usage: benches/tools/branches.sh program.py [divisor]
set -e
dir=$(cd "$(dirname "$0")" && pwd)
root="$dir/../.."
out=$(mktemp -d)
(cd "$root/.." && cargo build -q --release -p compute-lang)
valgrind --tool=callgrind --collect-jumps=yes --dump-instr=yes \
    --callgrind-out-file="$out/cg" "$root/../target/release/computepy" \
    --memory 268435456 "$1" > /dev/null 2> "$out/log"
grep refs "$out/log"
python3 - "$out/cg" "${2:-1}" <<'EOF'
import sys
uncond = taken = cond = 0
for line in open(sys.argv[1]):
    if line.startswith("jump="):
        uncond += int(line[5:].split()[0])
    elif line.startswith("jcnd="):
        t, n = line[5:].split()[0].split("/")
        taken += int(t)
        cond += int(n)
d = float(sys.argv[2])
print(f"taken branches {(uncond + taken) / d:.1f} per unit: unconditional {uncond / d:.1f}, "
      f"conditional {taken / d:.1f} taken of {cond / d:.1f}")
EOF
rm -rf "$out"
