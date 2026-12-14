#!/bin/sh
# Machine instructions per operation (callgrind), for the one-operation loops in micro/.
# Each micro benchmark runs one operation 300000 times inside a `for i in range(...)`
# loop; base.py is the empty loop, whose cost is subtracted. Usage: benches/micro.sh [file ...]
dir=$(cd "$(dirname "$0")" && pwd)
bin="$dir/../../target/release/computepy"
# (From the workspace, so its .cargo/config.toml applies.)
(cd "$dir/../.." && cargo build -q --release -p compute-lang) || exit 1
count() { valgrind --tool=callgrind --callgrind-out-file=/dev/null "$bin" "$1" 2>&1 | awk '/refs/ {gsub(",","",$4); print $4}'; }
empty=$(mktemp --suffix=.py); echo 'pass' > "$empty"
startup=$(count "$empty"); rm -f "$empty"
base=$(count "$dir/micro/base.py")
echo "empty for-range loop: $(( (base - startup) / 300000 )) instructions per iteration"
[ $# -eq 0 ] && set -- "$dir"/micro/*.py
for f in "$@"; do
    [ "$(basename "$f")" = base.py ] && continue
    n=$(count "$f")
    printf "%-10s %6d instructions per operation\n" "$(basename "$f" .py)" $(( (n - base) / 300000 ))
done
