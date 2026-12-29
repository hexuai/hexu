<p align="center"><img src="docs/logo.png" alt="" width="64" height="64"></p>
<h1 align="center">TurboPaseo</h1>

<p align="center"><strong>A native Rust desktop client for Paseo</strong></p>

<div align="center">

[![Latest release](https://img.shields.io/github/v/release/maci0/turbopaseo?label=release&sort=date)](https://github.com/maci0/turbopaseo/releases/latest) [![TPUI cross-platform check](https://github.com/maci0/turbopaseo/actions/workflows/tpui-check.yml/badge.svg?branch=main)](https://github.com/maci0/turbopaseo/actions/workflows/tpui-check.yml)

[TPUI guide](docs/tpui.md) · [Native daemon guide](docs/daemon.md) · [Benchmarks](#performance)

</div>

## Quickstart

### Connect TPUI to an existing daemon

Leave [Paseo](https://github.com/getpaseo/paseo) v0.23.0 or [Paseo Bun](https://github.com/maci0/paseo-bun) (archived) running. [Download or build TPUI](docs/tpui.md#install-or-build) for Linux, macOS or Windows. It connects to `ws://127.0.0.1:6767/ws` by default. Use `tpui --url ws://<host>:<port>/ws` for another endpoint.

### Try the experimental native daemon

The Porffor build runs its CLI, daemon, terminal and speech workers without Node.js. On Linux x64 and macOS, this installs `tp` and `paseo-tp` alongside any existing `paseo` command. On Linux x64 it also installs TPUI when the release includes it.

```sh
curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh
```

On Windows x64, [download `tp-windows-x64.exe`](https://github.com/maci0/turbopaseo/releases/latest), rename it to `tp.exe` and run `tp install`.

> If you already use port 6767 or `~/.paseo`, follow the [migration guide](docs/daemon.md#migrate-from-paseo-or-paseo-bun) before starting the daemon.

Run `tp start`, then open TPUI (`tpui` on Linux x64).

## TPUI

<p align="center"><img src="docs/tpui-chat.png" alt="TPUI showing a conversation with its tool calls, tasks and background work" width="760"></p>

- **Review agents.** Ctrl+Shift+I opens the next agent who needs attention. Compare chats side by side, comment on diffs and inspect tool calls.
- **Coordinate work.** Share terminals across clients, open browser tabs and import sessions. Post to the [workspace board](docs/tpui.md#workspace-board), split tasks with [Spydr](docs/tpui.md#spydr) or compare answers in the [Agent arena](docs/tpui.md#agent-arena).
- **Follow activity.** Inspect processes, disk use and token costs, or watch [Stroll, Vibe mode and the agent graph](docs/tpui.md#ambient-views).

[Mobile clients](native/tpui/mobile/) · [macOS builds](native/tpui/macos/) · [On-demand Blender and SolidCraft MCP proxy](scripts/mcp-on-demand/README.md)

## Performance

Paseo v0.23.0 and TurboPaseo v0.23.0-tp-6 on a four-core Linux VM. Medians from three alternating rounds with a 1200×800 window and software rendering under Xvfb. [Desktop test setup](docs/performance-tpui.md#full-stack-comparison-electron-ui-vs-tpui-sortie-vm)

| Metric | Node + Electron | Node + TPUI | Native + TPUI |
| --- | ---: | ---: | ---: |
| UI ready and connected | 1,512.8 ms | 137.9 ms | 133.3 ms |
| Cold start including daemon | 3,717.6 ms | 2,244.3 ms | 765.1 ms |
| Combined memory (RSS / PSS) | 1,175.1 / 721.2 MB | 655.2 / 468.3 MB | 355.5 / 299.5 MB |

On separate runtime tests, warm median `checkoutDiff` took 43.25–43.31 ms on native versus 436.7–438.8 ms on Node across two rounds. Node handled more concurrent `fetchAgents` requests and had lower median `checkoutStatus` latency. [Runtime measurements](docs/performance-runtime.md)

[Frame times and scaling](docs/performance-tpui.md) · [Pickers](docs/picker-performance.md) · [Speech and storage](docs/performance-runtime.md#4-subsystem-lab-studies-speech-recognition-and-embedded-storage) · [All reports, charts and flamegraphs](docs/performance.md#performance-document-set)

## Porffor port

Build from the pinned [Paseo fork](https://github.com/maci0/paseo/tree/0.23.0-tp). Use a C/C++ toolchain, `pkg-config`, Node 24 or newer, and libuv and OpenSSL development headers. Packaging also needs Zig and zstd.

```sh
git submodule sync
git submodule update --init paseo
make porffor-deps
make                 # CLI
make daemon          # daemon and workers
make dist            # release files in dist/ (UI= leaves out TPUI)
```

The first build applies `patches/porffor/` to the pinned compiler in `.scratch/porffor/`. Set `PORF` to use another compiler, `PORFFOR_OPT` for C flags or `PORFFOR_JOBS` for parallelism (default 4). `make porffor-latest` updates the pin and runs the same smoke checks as the [daily workflow](.github/workflows/porffor-latest.yml).

[Port notes and verification](docs/porffor-port.md) · [Desktop build requirements](docs/tpui.md#install-or-build) · [Release checks](docs/releases.md)

## Docs

- [Daemon commands](docs/daemon.md#commands), [resource limits](docs/daemon.md#memory-and-cpu-limits) and [scratch and cache mounts](docs/daemon.md#temporary-filesystem)
- [Porffor research](docs/porffor-research.md), [roadmap](docs/porffor-roadmap.md) and [upstream fixes](docs/porffor-upstream.md)
- [Dictation research](docs/dictation-research.md) and [roadmap](docs/dictation-roadmap.md)
- [Ideas](docs/ideas.md) and [Paseo upstream fixes](docs/upstream.md)
