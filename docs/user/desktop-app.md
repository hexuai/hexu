# Desktop app (`hexu-ui`)

[Manage coding agents across hosts](../guides/hexu-ui.md) in native Rust (`fastframe`, `egui`, `wgpu`, `libghostty-vt`; no Electron or WebView).

## Core workspace features

- **Workspaces, previews, and diffs:** [Group workspaces and filter by multiple words](../guides/hexu-ui.md#workspaces-and-agents), open Markdown and source files in **File preview** workspace tabs (with splits, pinning, and session restore), review Inbox/Finished/Working, inspect diffs and the process tree, and edit turns.
- **Tasks Kanban:** Switch the native **Tasks** board between **Agents** and workspace **Work cards** (`kanban` plugin) in one Kanban renderer.
- **Workspace Hive & Agent Arena:** Run per-workspace [Hive](../guides/hexu-ui.md#hive) worker trees and [Agent Arena](../guides/hexu-ui.md#agent-arena) contestant duels concurrently across workspaces (with Host Hive for existing runs and shared Blind Compare ratings).
- **Connectors:** Configure 15 curated built-in MCP connectors (Mail & Calendar, Files & Storage, Knowledge, Engineering, Communication) plus custom remote URL or local stdio servers in **Settings > Connectors** and the Setup Wizard, defaulting to read-only, lazy-on-demand startup with typed `SecretRef` storage.
- **Zero-cost Agent Profiler & Flamegraph:** Open the **Profile** tab in the Activity Inspector (or Command Palette **Open agent profiler**) for an interactive GPU Flamegraph, chronological Waterfall, slowest-tools table, and Chrome Trace JSON / `.folded` export. Computes strictly on demand from in-memory timeline rows with zero overhead when closed, across both Hexu and stock Paseo daemons.
- **Splits, terminals, and browser:** Drag tabs to split or swap. [Terminals and Chromium](../guides/hexu-ui.md#terminals-and-browser-tabs) support search, OSC 8 links, inline IME, port forwarding, and uploads.
- **Voice and Manager:** Hold `Ctrl+Space` to dictate. The pinned [Manager](../guides/hexu-ui.md#manager) handles instant local commands, Inbox triage, Memory, and layouts.
- **Autoresearch and reusable UI elements:** Explore scientific benchmark dashboards in [Autoresearch](../../plugins/autoresearch/README.md) powered by `hexu.ui.elements@1` (`LinePlot`, `ScatterPlot`, `BarChart`, `Histogram`, `Heatmap`, `MetricCard`, `DataTable`, and structural widgets).
- **Profiles, subscriptions, and schedules:** Reuse [launch profiles](../guides/hexu-ui.md#agent-profiles), route by [account quota](../guides/hexu-ui.md#subscriptions), and [schedule cron jobs and heartbeats](../guides/hexu-ui.md#schedules).
- **Resources, statistics, and diagnostics:** Monitor [live CPU/RAM/GPU/disk, vertical hold-and-drag tree depth scrubbing, and experimental Auto-optimize QoS](../guides/hexu-ui.md#resources-and-cleanup), track [local token usage and costs](../guides/hexu-ui.md#statistics) (`statistics.db`), inspect plugin and skill context footprints, tune local adaptive prefetch (**Settings > Performance**), and triage [bug reports](../guides/hexu-ui.md#bug-reports).
- **Themes and ambient views:** Explore [30 themes plus Auto and motion controls](../guides/hexu-ui.md#appearance-and-motion), grayscale E-ink Zen Mode, [Vibe Mode](../guides/hexu-ui.md#vibe-mode), [Agent Office](../guides/hexu-ui.md#agent-office), Agent Graph, and Sweep.

## Desktop tab (Computer Use / CUA)

Open **Desktop** (remote **Desktop · `<remote-host>`**) via `+`, tab rail, Command Center (**Desktop tab**), composer CUA pill, or Explorer's Computer Use pop-out. Missing remote `cua-driver`? See [host setup](../../plugins/cua-driver/README.md#set-up-the-daemon-host) in the tab or run `hexu doctor`.

### Execution modes

[Choose per agent or workspace](../../plugins/cua-driver/README.md#choose-where-an-agent-works). **Off** hides tools. **Let it choose** (`auto`) prefers a running **Its own desktop** (isolated Podman/Docker Linux container), otherwise **This computer** if **Enable local control** is on.

**Take control** pauses agent input. Use your mouse and keyboard, then **Hand back** to resume.

### Transport selection and remote TailRemote support

**Auto** picks the fastest available transport:

- Local Linux only (remote and SSH-forwarded connections disable both local options): zero-copy GPU DMA-BUF (`VK_EXT_external_memory_dma_buf`) or POSIX shared memory (`tp3+unix://`, `tp3+shm://`).
- On remote hosts, [externally installed TailRemote](../../plugins/cua-driver/README.md#optional-tailremote-host) streams WebRTC in Chromium. Start, refresh, pop out to a browser, or switch between **Auto**, **TailRemote**, and **VNC**. Displays and logs redact `?token=` values.
- If TailRemote is absent or unsupported (including Linux X11), binary RFB/VNC automatically uses the daemon WebSocket over LAN, SSH, or relay without extra ports.

## Mobile and web clients

- [Connect an Android or iOS app](mobile.md) to a Hexu host.
- [Experimental web client](https://github.com/hexuai/hexu-ui/blob/main/web/README.md) runs full `hexu-ui` in WebAssembly (`wasm32-unknown-unknown`, WebGL2/WebGPU). Try `?demo` in-page.
