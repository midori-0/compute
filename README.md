<p align="center">
  <img src="docs/logo.png" alt="Compute" width="738">
</p>

Programmable computers, multi-block monitors, and networked devices for **Minecraft 1.21.1** (Fabric and NeoForge).

Programs are written in **ComputePy**, a Python subset executed in an isolated Rust VM (`compute-vm`) that runs alongside Minecraft and communicates over shared memory.

## Features

- **Modular computers**: Assemble a computer with a Screwdriver using a Hard Drive, Memory, and Graphics Card to set its disk space, memory limit, and screen resolution. Computers boot into a built-in terminal (`edit`, `clear`, `link`) or run `/startup.py` automatically.
- **ComputePy runtime**: Custom bytecode compiler and register-based VM with garbage collection, per-computer memory limits, fuel preemption, and built-in modules (`screen`, `events`, `fs`, `devices`, `redstone`, `recipes`, `time`, `computer`, `math`, `traceback`).
- **Monitor walls**: Place monitor blocks side by side to form shared multi-block screens that programs draw to over the network and players can right-click to trigger touch events.
- **Cables and devices**: Wire computers to inventories, furnaces, workstations, redstone interfaces, and compatible energy blocks using cables and connectors, with support for batched single-tick device calls.
- **Discs and Handheld Programmer**: Burn music discs into writable Data Discs in a Disc Drive, add read-only ROM Discs through data packs, and edit or launch programs remotely with the Handheld Programmer (syntax highlighting and autocomplete) and Link Cards.

## Quick Example

```python
import devices
from events import events

mon = devices.find(devices.Monitor)
mon.clear(0x101820)
mon.text(6, 6, "Touch anywhere")

for e in events():
    if e.name == "monitor_touched":
        mon.rect(e.x - 1, e.y - 1, 3, 3, 0x4EE67A)
```

See [docs/computepy.md](docs/computepy.md) for the language and API reference, and [docs/examples/demo.py](docs/examples/demo.py) for a larger example.

## Benchmarks

<p align="center">
  <img src="docs/benchmarks.png" alt="ComputePy VM benchmarks compared against Lua 5.5.1 and CPython 3.15.2" width="760">
</p>

ComputePy runs as a non-JIT bytecode interpreter with per-computer memory caps and instruction-budget preemption so one script cannot stall a server. Across the seven workloads in [`rust/compute-lang/benches`](rust/compute-lang/benches) (median of 5 runs), it averages **2.78× faster than CPython 3.15.2** and **1.79× faster than Lua 5.5.1**, using NaN-boxed 64-bit values, register bytecode with inline caches, and fixed-layout class instances.

Numbers vary by CPU; run `python3 rust/compute-lang/benches/run.py` to measure on your own machine.

## Building

Requires **JDK 21** and **Rust 1.95+**.

```sh
# Build the native Rust VM and both Fabric & NeoForge mod jars
./gradlew build

# Launch a development client or server
./gradlew :fabric:runClient
./gradlew :fabric:runServer
./gradlew :neoforge:runClient
./gradlew :neoforge:runServer
```

Compiled jars are written to `java/fabric/build/libs` and `java/neoforge/build/libs`. Local builds bundle the VM binary for the current machine; release builds include binaries for `linux-x86_64`, `linux-aarch64`, `windows-x86_64`, `macos-x86_64`, and `macos-aarch64`.

### Testing & Benchmarks

```sh
# Rust VM, protocol, and host test suites (includes CPython oracle checks)
cd rust && cargo test --release

# Run a ComputePy script standalone from the command line
cd rust && cargo run --release -p compute-lang --bin computepy -- program.py

# VM benchmarks against local CPython and Lua installations
python3 rust/compute-lang/benches/run.py

# Java bridge tests and IPC latency benchmark (no Minecraft download required)
./gradlew -Pcompute.bridgeOnly :bridge:test
./gradlew -Pcompute.bridgeOnly :bridge:benchmark
```

## Project Layout

| Directory | Contents |
|---|---|
| `java/bridge` | Shared-memory ring bridge and VM process supervisor (no Minecraft dependency). |
| `java/common` | Loader-independent Minecraft blocks, items, GUIs, networking, and device APIs. |
| `java/fabric`, `java/neoforge` | Loader entrypoints and packaging; each jar embeds `common`, `bridge`, and VM binaries. |
| `rust/compute-lang` | ComputePy lexer, parser, bytecode compiler, VM, garbage collector, and `computepy` CLI. |
| `rust/compute-protocol` | Shared-memory header, ring buffer, message codec, and cross-language constant table. |
| `rust/compute-vm` | Multi-computer runtime host, virtual filesystem, screen encoder, ROM, and editor language service. |
| `docs/` | ComputePy reference and example programs. |

## Server Configuration

Server limits and settings live in `config/compute-server.toml`. By default, the mod extracts its bundled `compute-vm` executable into `<server dir>/.compute/vm/`.

On restricted or `noexec` hosts, you can override how the binary is located:

- `-Dcompute.vm.binary=/path/to/compute-vm`: launch a pre-installed VM binary directly.
- `-Dcompute.vm.extractDir=/path/to/dir`: extract the bundled binary to a different writable, executable directory.

## License

Licensed under the [MIT License](LICENSE).
