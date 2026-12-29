# TurboPaseo

<img src="docs/logo.png" alt="TurboPaseo" width="128" />

**[TPUI](docs/tpui.md)** is a native Rust desktop client for [Paseo](https://github.com/getpaseo/paseo) v0.23.0. Use it with your existing daemon or try the experimental [native daemon](docs/daemon.md), compiled with Porffor. The native CLI, daemon, terminal and speech workers run without Node.js.

## Quickstart

**With an existing daemon**, leave Paseo or [Paseo Bun](https://github.com/maci0/paseo-bun) (archived) running. Download [TPUI](https://github.com/maci0/turbopaseo/releases/latest) for Linux, macOS or Windows and [open it](docs/tpui.md#install-or-build). The default address is `ws://127.0.0.1:6767/ws`. Use `tpui --url ws://<host>:<port>/ws` to connect elsewhere.

**For the native daemon**, install `tp`, native `paseo` and, on Linux x64, `tpui`. If another installation owns `~/.local/bin/paseo`, [choose a separate prefix](docs/daemon.md#use-tpui-with-an-existing-paseo-or-paseo-bun-daemon) first.

```sh
curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh
```

On Windows, download `tp-windows-x64.exe` from the
[latest release](https://github.com/maci0/turbopaseo/releases/latest), rename it to `tp.exe` and run
`tp install`.

If you already use port 6767 or `~/.paseo`, follow the [migration guide](docs/daemon.md#migrate-from-paseo-or-paseo-bun) first. Otherwise run `tp start`, then open TPUI (`tpui` on Linux x64).

## TPUI

![A conversation with its tool calls, tasks and background work](docs/tpui-chat.png)

- **Review work.** Press Ctrl+Shift+I to open the next agent who needs attention. Compare chats side by side, comment on diff lines and inspect each turn’s tool calls.
- **Work in one place.** Share terminals across clients, open browser tabs and import sessions. Use [Spydr](docs/tpui.md#spydr) to split a task among agents, or [Agent arena](docs/tpui.md#agent-arena) to compare answers.
- **Coordinate agents.** Use the [workspace board](docs/tpui.md#workspace-board) to post updates and queue turns with `@handle`.
- **Monitor agents.** Inspect processes, disk use and token costs. Follow activity in [Stroll, Vibe mode or the agent graph](docs/tpui.md#ambient-views).

[TPUI guide](docs/tpui.md) · [iOS and Android](native/tpui/mobile/) · [macOS](native/tpui/macos/) · [Daemon commands](docs/daemon.md#commands) · [Resource limits](docs/daemon.md#memory-and-cpu-limits) · [Scratch and cache mounts](docs/daemon.md#temporary-filesystem)

## Performance

These are medians from three alternating rounds on a four-core Linux VM with a 1200×800 window under Xvfb and software rendering. The [desktop comparison](docs/performance-tpui.md) used Paseo v0.23.0 and TurboPaseo v0.23.0-tp-6.

| Metric | Node Paseo + Electron | Node Paseo + TPUI | Native daemon + TPUI |
| --- | ---: | ---: | ---: |
| UI ready and connected | 1,512.8 ms | 137.9 ms | 133.3 ms |
| Cold start including daemon | 3,717.6 ms | 2,244.3 ms | 765.1 ms |
| Combined memory (RSS / PSS) | 1,175.1 / 721.2 MB | 655.2 / 468.3 MB | 355.5 / 299.5 MB |

In the [runtime tests](docs/performance-runtime.md), native `checkoutDiff` took 43.25–43.31 ms versus 436.7–438.8 ms on Node (warm median across two rounds). Node handled more concurrent `fetchAgents` requests and had lower median `checkoutStatus` latency.

<details>
<summary>Frame times, scaling and subsystem benchmarks</summary>

The following tests used different workloads and hardware. Each report gives its baseline and method.

| Layer | Benchmark | Before / Baseline | After / TurboPaseo | Gain | Report |
| --- | --- | ---: | ---: | ---: | --- |
| **TPUI UI thread** | Whole frame (p50, 320 agents, 2419x1623 @ 60 fps) | 1.47-2.06 ms (6.15-6.50 M ins) | 0.47-1.44 ms (1.50-2.89 M ins) | 2.2-4.1x fewer ins | [performance-tpui.md](docs/performance-tpui.md) |
| **TPUI scaling** | `update.agent` / `update.workspace` @ 10K agents | 179.1 M / 131.3 M ins | 1.43 M / 1.33 M ins | 125x / 99x (O(log N)) | [tpui-perf.html](docs/tpui-perf.html) |
| **TPUI pickers** | Empty split / `@` mention @ 10K agents | 1,160.3 M / 37.4 M ins | 3.05 M / 4.77 M ins | 381x / 7.8x | [picker-performance.md](docs/picker-performance.md) |
| **TPUI search & skills** | Find (10K rows) / warm `inotify` skills rescan | 226.1 M ins / 63.15 ms | 6.50 M ins / 0.029 ms | 34.8x / 2,155x | [performance-tpui.md](docs/performance-tpui.md) |
| **Native daemon** | Cold start wall / idle RSS vs Node `v24.22.3` | 5.83 s / 474.0 MB | 1.24 s / 144.9 MB | 4.7x faster / 3.3x less RAM | [performance-runtime.md](docs/performance-runtime.md) |
| **CLI & HTTP/Git** | `--version` / Brotli 2.52 MB / Git `checkoutDiff` | 93.1 ms / 10.25 ms / 490.4 ms | 9.2 ms / 1.60 ms / 46.2 ms | 10.2x / 7.0x (31x CPU) / 10.6x | [performance-runtime.md](docs/performance-runtime.md) |
| **Native PTY** | 1 MB burst / echo median / idle CPU | 2,570 ms / 6.33 ms / 6.59 ms/s | 115.4 ms / 0.36 ms / 0.034 ms/s | 22.3x / 17.6x / 194x | [performance-runtime.md](docs/performance-runtime.md) |
| **Local STT (GPU)** | 11 s speech (`transcribe.cpp` Vulkan vs `sherpa-onnx` CPU) | 763 ms (1,617 MB RSS) | 45 ms (346 MB RSS, 245x RT) | 17x faster / 4.7x less RAM | [transcription-benchmark.md](docs/transcription-benchmark.md) |
| **Embedded storage** | 16-reader WAL throughput (SQLite 3.55 vs libSQL / Turso) | 79K / 296K reads (4 s) | 987K reads (37.6 us p50) | 12.5x / 3.3x | [turso-vs-sqlite.md](docs/turso-vs-sqlite.md) |

[Frame times](docs/perf-tpui-frametime.svg) · [Scaling](docs/perf-tpui-scaling.svg) · [Runtime](docs/perf-runtime-comparison.svg) · [TPUI flamegraphs](docs/perf-flamegraph-tpui.svg) · [Porffor flamegraph](docs/perf-flamegraph-porffor.svg)

[Porffor primitive sweep](docs/porffor-primitive-sweep.html) · [Desktop regression checks](docs/tpui-desktop-check.html) · [Storage benchmarks](docs/turso-vs-sqlite.html)

</details>

## Porffor port

The `paseo` submodule tracks `maci0/paseo` (`0.23.0-tp`), which carries the guarded Porffor runtime paths. Builds apply patches from `patches/porffor/` (compiler) and `patches/porffor-node-modules/` (dependencies). Native binaries go to `builds/` (Paseo to `builds/porffor/`) and release files to `dist/`.

Builds need a C/C++ toolchain (clang is faster than gcc), `pkg-config`, Node 24 or
newer, and the libuv and OpenSSL development headers. Packaging also needs Zig and zstd.
See [TPUI build requirements](docs/tpui.md#install-or-build) to include the desktop client.

```
git submodule sync
git submodule update --init paseo
make porffor-deps     # npm dependencies of the pinned Paseo
make                  # the CLI
make daemon           # supervisor, daemon, terminal and speech workers
make dist             # release files in dist/ (UI= leaves out tpui)
```

The first build fetches Porffor at the commit in `porffor-revision`, applies
`patches/porffor/` and prepares it under `.scratch/porffor/`. Set `PORF` to use
another compiler. `make porffor-latest` moves the pin to Porffor's latest release and
runs the native smoke checks. A [scheduled workflow](.github/workflows/porffor-latest.yml) does the same daily.

`PORFFOR_OPT` sets the C optimisation flags and `PORFFOR_JOBS` the number of parallel C
compilers (default 4).

`make dist` packs the binaries with the assets they load from their own directory.
[Release CI](docs/releases.md) verifies the installed programs before publishing.

## Status

The Linux x64 build matches Node on the recorded CLI cases, runs the daemon
with its built-in plugins, and keeps terminals across a daemon restart. On one machine
(measured on v0.22.4), it started the daemon in 0.8 s (Node: 3.2 s) with about half the memory.

Claude and OpenCode agents, relay, speech and the browser app work natively. Plugins
run natively without Node.js. An external plugin with server code is compiled on first load,
which needs `clang` and takes about a minute. The result is cached. The release workflow builds and
checks Linux x64 (Ubuntu 24.04), macOS arm64 and x64, and Windows x64.

[Porffor verification and methodology](docs/porffor-port.md) ·
[Research](docs/porffor-research.md) ·
[Experiment roadmap](docs/porffor-roadmap.md) ·
[Fixes to send to Porffor](docs/porffor-upstream.md)

## Docs

- [Performance log](docs/performance.md) and [benchmark reports](docs/performance.md#performance-document-set)
- [Dictation research](docs/dictation-research.md) and [roadmap](docs/dictation-roadmap.md) for settings, delays, hints and word prediction
- [On-demand MCP proxy](scripts/mcp-on-demand/README.md) for Blender and SolidCraft on Linux
- [Ideas](docs/ideas.md) for model comparison, verified changes and configuration recovery
- [Fixes to send upstream](docs/upstream.md)
