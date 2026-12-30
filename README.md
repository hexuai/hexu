<p align="center"><img src="docs/images/logo.png" alt="" width="36" height="36"></p>
<h1 align="center">TurboPaseo (UI)</h1>

<p align="center"><strong>TPUI, a full, fresh native Rust rewrite of the Paseo UI</strong><br>built from scratch without Electron or a WebView, plus an experimental daemon that runs without Node.js</p>

<div align="center">

[Quickstart](#quickstart) · [TPUI guide](docs/guides/tpui.md) · [Native daemon guide](docs/guides/daemon.md) · [Benchmarks](#performance)

[![Latest release](https://img.shields.io/github/v/release/maci0/turbopaseo?label=release&sort=date&color=bd5200)](https://github.com/maci0/turbopaseo/releases/latest) [![TPUI cross-platform check](https://img.shields.io/github/actions/workflow/status/maci0/turbopaseo/tpui-check.yml?branch=main&label=TPUI%20checks)](https://github.com/maci0/turbopaseo/actions/workflows/tpui-check.yml?query=branch%3Amain) [![Upstream Paseo tests](https://img.shields.io/endpoint?url=https://maci0.github.io/turbopaseo/badges/upstream-paseo-tests.json)](docs/guides/porffor-port.md#upstream-paseo-test-suite)

</div>

<p align="center"><a href="docs/guides/tpui.md"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/tpui-hero-dark.webp"><img src="docs/images/screenshots/tpui-hero-light.webp" alt="TPUI with agents grouped by project on the left, a running conversation in the middle and its diff on the right" width="100%"></picture></a><br><sub>TPUI v0.23.0-tp-6 with demo data</sub></p>

## Quickstart

### Connect TPUI to an existing daemon

Leave [Paseo](https://github.com/getpaseo/paseo) v0.23.0 or [Paseo Bun](https://github.com/maci0/paseo-bun) (archived) running. [Download or build TPUI](docs/guides/tpui.md#install-or-build) for Linux, macOS or Windows. On Windows x64, `tpui-windows-x64.exe` is a single standalone file you can place anywhere writable (including your Desktop) and double-click: no installer, no console window, no runtime DLLs, and automatic SHA-256 self-updates in place. TPUI connects to `ws://127.0.0.1:6767/ws` by default, and automatically upgrades to the local TP3 Unix socket and shared-memory ring (`SHM`) when connected to a same-host TurboPaseo daemon on Linux or macOS. Use `tpui --url ws://<host>:<port>/ws` for another endpoint.

### Try the experimental native daemon

The Porffor build runs its CLI, daemon, terminal and speech workers without Node.js. On Linux x64 and macOS, this installs `tp` and `paseo-tp` alongside any existing `paseo` command and seeds the [bundled Paseo plugins](docs/guides/daemon.md#bundled-plugins). It also installs TPUI: as `tpui` on Linux x64, and as `TurboPaseo.app` on macOS 13 or newer.

```sh
curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh
```

On Windows x64, [download `tp-windows-x64.exe`](https://github.com/maci0/turbopaseo/releases/latest), rename it to `tp.exe` and run `tp install`.

> [!IMPORTANT]
> If you already use port 6767 or `~/.paseo`, run `tp migrate` and follow the [migration guide](docs/guides/daemon.md#migrate-from-paseo-or-paseo-bun) before starting the daemon.

Run `tp start`, then open TPUI (`tpui` on Linux x64, `open -a TurboPaseo` on macOS).

## TPUI

TPUI is a full, fresh rewrite of the Paseo desktop interface in Rust (`egui`/`wgpu`)—not an Electron or WebView wrapper.

- **Review agents.** Ctrl+Shift+I opens the next agent who needs attention. Compare chats side by side, comment on diffs and inspect tool calls.
- **Coordinate work.** Share terminals across clients, open browser tabs, import sessions and post to the [workspace board](docs/guides/tpui.md#workspace-board).
- **Follow activity.** Inspect processes, disk use and [token costs](docs/guides/tpui.md#statistics), or watch [Stroll and Vibe mode](docs/guides/tpui.md#ambient-views).

<table>
  <tr>
    <td width="50%" valign="top"><a href="docs/guides/tpui.md#computer-use-cua"><img src="docs/images/screenshots/tpui-cua.png" alt="CUA side panel showing local driver controls, isolated desktop status and a live screen preview beside an agent driving checkout"></a><br><strong>Computer use (CUA)</strong> lets agents drive your computer or an isolated desktop with live preview and takeover controls.</td>
    <td width="50%" valign="top"><a href="docs/guides/tpui.md#terminals-and-browser-tabs"><img src="docs/images/screenshots/tpui-split.png" alt="Unified split panes showing an agent conversation with an inline diff beside an embedded browser and a terminal"></a><br><strong>Split panes</strong> combine agents, terminals, embedded browsers and CUA in one workspace.</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><a href="docs/guides/tpui.md#spydr"><img src="docs/images/screenshots/tpui-spydr.png" alt="Spydr showing a task split into subtasks, each with its status"></a><br><strong>Spydr</strong> splits a large task among agents and has each result reviewed.</td>
    <td width="50%" valign="top"><a href="docs/guides/tpui.md#agent-graph"><img src="docs/images/screenshots/tpui-graph.png" alt="Agent graph showing agents as planets joined by their messages"></a><br><strong>Agent graph</strong> maps every agent and the messages between them.</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><a href="docs/guides/tpui.md#agent-arena"><img src="docs/images/screenshots/tpui-arena.png" alt="Agent arena showing the winner of a round above both answers"></a><br><strong>Agent arena</strong> has two agents answer a question and a third judge them.</td>
    <td width="50%" valign="top"><a href="docs/guides/tpui.md#resources-and-cleanup"><img src="docs/images/screenshots/tpui-resources.png" alt="Resources showing CPU, memory and disk use by project and agent"></a><br><strong>Resources</strong> shows what each project and agent uses.</td>
  </tr>
</table>

[Mobile clients](native/tpui/mobile/) · [macOS builds](native/tpui/macos/) · [On-demand Blender and SolidCraft MCP proxy](scripts/mcp-on-demand/README.md)

## Performance

Paseo v0.23.0 and TurboPaseo v0.23.0-tp-6 on a four-core Linux VM. Medians from three alternating rounds with a 1200×800 window and software rendering under Xvfb. [Desktop test setup](docs/performance/performance-tpui.md#full-stack-comparison-electron-ui-vs-tpui-sortie-vm)

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/charts/perf-readme-dark.svg"><img src="docs/images/charts/perf-readme-light.svg" alt="Bar chart of the medians in the table below, lower is better: Native + TPUI is lowest in UI startup, cold start and combined memory" width="640"></picture><br><sub>Lower is better</sub></p>

<details>
<summary>Exact medians, with RSS and PSS</summary>

| Metric | Node + Electron | Node + TPUI | Native + TPUI |
| --- | ---: | ---: | ---: |
| UI ready and connected | 1,512.8 ms | 137.9 ms | 133.3 ms |
| Cold start including daemon | 3,717.6 ms | 2,244.3 ms | 765.1 ms |
| Combined memory (RSS / PSS) | 1,175.1 / 721.2 MB | 655.2 / 468.3 MB | 355.5 / 299.5 MB |

</details>

On separate runtime tests, warm median `checkoutDiff` took 43.25–43.31 ms on native versus 436.7–438.8 ms on Node across two rounds. Node handled more concurrent `fetchAgents` requests and had lower median `checkoutStatus` latency. [Runtime measurements](docs/performance/performance-runtime.md)

[Frame times and scaling](docs/performance/performance-tpui.md) · [Pickers](docs/research/picker-performance.md) · [Speech and storage](docs/performance/performance-runtime.md#4-subsystem-lab-studies-speech-recognition-and-embedded-storage) · [All reports, charts and flamegraphs](docs/performance/performance.md#performance-document-set)

## Porffor port

Build from the pinned [Paseo fork](https://github.com/maci0/paseo/tree/0.23.0-tp). Use a C/C++ toolchain, `pkg-config`, Node 24 or newer, and libuv and OpenSSL development headers. Packaging also needs Zig and zstd.

```sh
git submodule sync
git submodule update --init
make porffor-deps
make                 # CLI
make daemon          # daemon and workers
make dist            # release files in dist/ (UI= leaves out TPUI)
```

The first build applies `patches/porffor/` to the pinned compiler in `.scratch/porffor/`. Set `PORF` to use another compiler, `PORFFOR_OPT` for C flags or `PORFFOR_JOBS` for parallelism (default 4). `make porffor-latest` updates the pin and runs the same smoke checks as the [daily workflow](.github/workflows/porffor-latest.yml).

[Port notes and verification](docs/guides/porffor-port.md) · [Desktop build requirements](docs/guides/tpui.md#install-or-build) · [Release checks](docs/releases/releases.md)

## Docs

- [Documentation index](docs/README.md)
- [Daemon commands](docs/guides/daemon.md#commands), [resource limits](docs/guides/daemon.md#memory-and-cpu-limits) and [scratch and cache mounts](docs/guides/daemon.md#temporary-filesystem)
- [Porffor research](docs/research/porffor-research.md), [roadmap](docs/research/porffor-roadmap.md) and [upstream fixes](docs/research/porffor-upstream.md)
- [Dictation research](docs/research/dictation-research.md) and [roadmap](docs/research/dictation-roadmap.md)
- [Ideas](docs/research/ideas.md), [agent suspend research](docs/research/agent-suspend-research.md) and [Paseo upstream fixes](docs/research/upstream.md)
