# Desktop app (`hexu-ui`)

[Manage coding agents across hosts](../guides/hexu-ui.md) in native Rust (fastframe, egui, wgpu, libghostty-vt, no Electron or WebView).

## Core workspace features

- [Group workspaces and filter by multiple words](../guides/hexu-ui.md#workspaces-and-agents), review Inbox/Finished/Working, inspect diffs and the process tree, edit turns.
- Drag tabs to split or swap. [Terminals and Chromium](../guides/hexu-ui.md#terminals-and-browser-tabs) support workflows with search, OSC 8 links, inline IME, port forwarding and uploads.
- Hold `Ctrl+Space` to dictate. The pinned [Manager](../guides/hexu-ui.md#manager) handles instant local commands, Inbox triage, Memory and layouts.
- [Hive](../guides/hexu-ui.md#hive) coordinates parallel worker trees and reviews. [Agent Arena](../guides/hexu-ui.md#agent-arena) pits two contestants against each other with a judge.
- Reuse [launch profiles](../guides/hexu-ui.md#agent-profiles), route by [account quota](../guides/hexu-ui.md#subscriptions), [schedule cron jobs and heartbeats](../guides/hexu-ui.md#schedules).
- Monitor [live CPU/RAM/GPU/disk and experimental Auto-optimize QoS](../guides/hexu-ui.md#resources-and-cleanup), [local token usage and costs](../guides/hexu-ui.md#statistics) (`statistics.db`) and triage [bug reports](../guides/hexu-ui.md#bug-reports).
- Explore [27 themes, Auto and motion](../guides/hexu-ui.md#appearance-and-motion), grayscale E-ink Zen Mode, [Vibe Mode](../guides/hexu-ui.md#vibe-mode) (grooves and dock orb), [Stroll](../guides/hexu-ui.md#stroll), Agent Graph and Sweep.

## Desktop tab (Computer Use / CUA)

Open **Desktop** (remote **Desktop · `<remote-host>`**) via `+`, tab rail, Command Center (**Desktop tab**), composer CUA pill or Explorer’s Computer Use pop-out. Missing remote `cua-driver`? See [host setup](../../plugins/cua-driver/README.md#set-up-the-daemon-host) in the tab or `hexu doctor`.

### Execution modes

[Choose per agent or workspace](../../plugins/cua-driver/README.md#choose-where-an-agent-works). **Off** hides tools. **Let it choose** (`auto`) prefers a running **Its own desktop** (isolated Podman/Docker Linux container), otherwise **This computer** if **Enable local control** is on.

**Take control** pauses agent input. Use your mouse and keyboard, then **Hand back** to resume.

### Transport selection and remote TailRemote support

**Auto** picks the fastest available transport.

- Local Linux only. Remote and SSH-forwarded connections disable both options. Zero-copy GPU DMA-BUF (`VK_EXT_external_memory_dma_buf`) or POSIX shared memory (`tp3+unix://`, `tp3+shm://`).
- On remote hosts, [externally installed TailRemote](../../plugins/cua-driver/README.md#optional-tailremote-host) streams WebRTC in Chromium. Start, refresh, pop out to a browser or switch between **Auto**, **TailRemote** and **VNC**. Displays and logs redact `?token=` values.
- If TailRemote is absent or unsupported (including Linux X11), binary RFB/VNC automatically uses the daemon WebSocket over LAN, SSH or relay without extra ports.

## Mobile and web clients

- [Native iOS and Android](https://github.com/hexuai/hexu-ui/blob/main/mobile/README.md) share `protocol.rs`. Connect directly (`wss://`) or pair (`hexu pair --relay`).
- [Experimental web client](https://github.com/hexuai/hexu-ui/blob/main/web/README.md) runs full `hexu-ui` in WebAssembly (`wasm32-unknown-unknown`, WebGL2/WebGPU). Try `?demo` in-page.
