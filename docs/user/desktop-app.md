# Desktop app (`hexu-ui`)

`hexu-ui` is a native Rust desktop application (fastframe, egui, wgpu, libghostty-vt; no Electron or WebView) built for multi-host coding-agent workflows. For exhaustive shortcuts and every control, see the [full desktop reference](../guides/hexu-ui.md).

## Core workspace features

| Area | What it does | Reference |
| --- | --- | --- |
| Workspaces and agents | Sidebar grouping, multi-word filter, Inbox/Finished/Working views, diffs, turn edits, process tree | [Workspaces and agents](../guides/hexu-ui.md#workspaces-and-agents) |
| Split panes and terminals | Drag tabs to split or swap, embedded libghostty-vt terminals (search, OSC 8 links, inline IME), embedded Chromium browser, port forwarding, uploads | [Terminals and browser tabs](../guides/hexu-ui.md#terminals-and-browser-tabs) |
| Manager and voice | Pinned assistant row, hold `Ctrl+Space` dictation, instant local UI commands, Inbox triage, Memory, layout control | [Manager](../guides/hexu-ui.md#manager) |
| Hive and Agent Arena | Split tasks into parallel worker trees with reviews (**Hive**); compare two contestants with a judge (**Agent Arena**) | [Hive](../guides/hexu-ui.md#hive) · [Agent Arena](../guides/hexu-ui.md#agent-arena) |
| Profiles, accounts, schedules | Reusable agent launch profiles, multi-account quota routing (**Subscriptions**), cron schedules and heartbeats | [Profiles](../guides/hexu-ui.md#agent-profiles) · [Subscriptions](../guides/hexu-ui.md#subscriptions) · [Schedules](../guides/hexu-ui.md#schedules) |
| Resources and statistics | Live CPU/RAM/GPU/disk telemetry, experimental Auto-optimize QoS, local token/cost database (`statistics.db`), bug report triage | [Resources](../guides/hexu-ui.md#resources-and-cleanup) · [Statistics](../guides/hexu-ui.md#statistics) · [Bug reports](../guides/hexu-ui.md#bug-reports) |
| Appearance and ambient views | 27 themes + **Auto**, **Zen Mode** (grayscale E-ink), **Vibe Mode** (audio grooves + dock orb), **Stroll**, **Agent Graph**, **Sweep** | [Appearance](../guides/hexu-ui.md#appearance-and-motion) · [Vibe Mode](../guides/hexu-ui.md#vibe-mode) · [Stroll](../guides/hexu-ui.md#stroll) |

## Desktop tab (Computer Use / CUA)

Computer Use is a first-class workspace tab (**Desktop**, or **Desktop · `<remote-host>`** on remote daemons) powered by [`plugins/cua-driver/`](../../plugins/cua-driver/README.md). Open it from the `+` new tab menu, tab rail, Command Center (**Desktop tab**), composer CUA pill, or by popping out the Explorer Computer Use panel.

### Execution modes

Choose where an agent works per agent or workspace default:

- **Off:** No Computer Use tools exposed.
- **Let it choose (`auto`):** Uses **Its own desktop** when running, otherwise **This computer** if local control is enabled.
- **This computer:** Controls the host desktop via `cua-driver` (opt-in via **Enable local control**).
- **Its own desktop:** Runs an isolated Podman or Docker Linux desktop container (`docker.io/trycua/xfce-cua:latest`).

Click **Take control** to pause agent input and forward mouse/keyboard directly; click **Hand back** to resume agent control.

### Transport selection and remote TailRemote support

`hexu-ui` picks the fastest available transport automatically:

| Host type | Transport path | Notes |
| --- | --- | --- |
| Local Linux host | Zero-copy GPU DMA-BUF (`VK_EXT_external_memory_dma_buf`) or POSIX shared memory (`tp3+unix://` / `tp3+shm://`) | Automatically disabled for remote or SSH-forwarded hosts. |
| Remote host with optional TailRemote | Embedded Chromium viewer over [TailRemote](https://github.com/LewisOrton/tailremote/releases) WebRTC (when externally installed on macOS arm64, Windows x64, or Linux Wayland) | Switch between **Auto**, **TailRemote**, and **VNC** in the Desktop tab; supports start/refresh controls and external browser pop-out. `?token=` query values are redacted from display and logs. |
| Remote host fallback / Linux X11 | Zero-network binary RFB/VNC stream over the daemon WebSocket | Works over LAN, SSH tunnels, and relay without extra ports; falls back automatically if TailRemote is absent or unsupported. |

If `cua-driver` is missing on a remote daemon, the Desktop tab displays host setup instructions and prerequisites (mirrored in `hexu doctor`).

## Mobile and web clients

- **iOS and Android:** Native mobile clients sharing `protocol.rs` for direct (`wss://`) or paired (`hexu pair --relay`) connections. See [mobile README](https://github.com/maci0/hexu-ui/blob/main/mobile/README.md).
- **Web (experimental):** Full `hexu-ui` compiled to WebAssembly (`wasm32-unknown-unknown`, WebGL2/WebGPU) with an in-page `?demo` mode. See [web README](https://github.com/maci0/hexu-ui/blob/main/web/README.md).
