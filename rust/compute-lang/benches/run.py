#!/usr/bin/env python3
"""Compares ComputePy (release build) with CPython, and with Lua 5.4 (PUC-Rio, not
LuaJIT) when it is installed, on each benchmark. Each benchmark's Lua port is in lua/
and prints the same output.

Runs the two interpreters alternately and keeps each one's lowest CPU time (user +
system, from the OS), which is much steadier than wall-clock time on a busy machine.
Usage: benches/run.py [-n RUNS] [benchmark.py ...]
"""
import argparse
import os
import resource
import shutil
import subprocess
import sys

here = os.path.dirname(os.path.abspath(__file__))
binary = os.path.join(here, "..", "..", "target", "release", "computepy")


def cpu_time(cmd):
    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    out = subprocess.run(cmd, stdout=subprocess.PIPE, check=True).stdout
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    used = (after.ru_utime - before.ru_utime) + (after.ru_stime - before.ru_stime)
    return used * 1000, out


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("-n", type=int, default=7, help="runs per interpreter")
    parser.add_argument("benchmarks", nargs="*")
    args = parser.parse_args()
    subprocess.run(
        ["cargo", "build", "-q", "--release", "-p", "compute-lang"],
        cwd=os.path.join(here, ".."),
        check=True,
    )
    benches = args.benchmarks or sorted(
        os.path.join(here, f) for f in os.listdir(here) if f.endswith(".py") and f != "run.py"
    )
    lua = shutil.which("lua5.4") or shutil.which("lua")
    print(
        f"{'benchmark':<20}{'computepy':>11}{'cpython':>11}{'lua':>11}"
        f"{'vs cpython':>12}{'vs lua':>9}"
    )
    for b in benches:
        port = os.path.join(here, "lua", os.path.basename(b)[:-3] + ".lua")
        runs = {
            "ours": [binary, "--memory", "268435456", b],
            "cpython": [sys.executable, "-I", b],
        }
        if lua and os.path.exists(port):
            runs["lua"] = [lua, port]
        best = {k: float("inf") for k in runs}
        outputs = {}
        for _ in range(args.n):
            for k, cmd in runs.items():
                t, outputs[k] = cpu_time(cmd)
                best[k] = min(best[k], t)
        for k in runs:
            if outputs[k] != outputs["cpython"]:
                print(f"OUTPUT DIFFERS ({k}): {b}")
        name = os.path.basename(b)
        ours, cpy = best["ours"], best["cpython"]
        if "lua" in best:
            l = best["lua"]
            print(f"{name:<20}{ours:>9.1f}ms{cpy:>9.1f}ms{l:>9.1f}ms{cpy / ours:>11.2f}x{l / ours:>8.2f}x")
        else:
            print(f"{name:<20}{ours:>9.1f}ms{cpy:>9.1f}ms{'-':>11}{cpy / ours:>11.2f}x{'-':>9}")

main()
