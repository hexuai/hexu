<p align="center"><img src="docs/images/logo.png" alt="" width="36" height="36"></p>
<h1 align="center">hexu</h1>

<p align="center"><strong>A blazingly fast home for all your coding agents</strong><br>Native Rust desktop app for Linux, macOS, and Windows that builds on <a href="https://github.com/getpaseo/paseo">Paseo</a>. Run coding agents, review diffs, and keep a shell beside the conversation.<br>Ready in 137.9 ms, against 1,512.8 ms for the Electron app of Paseo v0.23.0 on <a href="#performance">the same Linux VM</a>.</p>

<div align="center">

**[Website & Tour](https://hexu.ai/)** · **[Docs](docs/README.md)** · [Quickstart](#quickstart) · [Downloads](https://hexu.ai/#install) · [Benchmarks](#performance)

[![hexu-ui release](https://img.shields.io/github/v/release/maci0/hexu?label=hexu-ui&filter=hexu-ui-v*&sort=date)](https://github.com/maci0/hexu/releases) [![hexu CLI release](https://img.shields.io/github/v/release/maci0/hexu?label=hexu%20CLI&filter=hexu-v*&sort=date&color=2b7a78)](https://github.com/maci0/hexu/releases) [![Daemon release](https://img.shields.io/github/v/release/maci0/hexu?label=hexud%20daemon&filter=v*-hexu-*&sort=date&color=bd5200)](https://github.com/maci0/hexu/releases) [![hexu-ui cross-platform check](https://img.shields.io/github/actions/workflow/status/maci0/hexu/hexu-ui-check.yml?branch=main&label=hexu-ui%20checks)](https://github.com/maci0/hexu/actions/workflows/hexu-ui-check.yml?query=branch%3Amain) [![Upstream Paseo tests](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/maci0/hexu/main/docs/badges/upstream-paseo-tests.json)](docs/guides/porffor-port.md#upstream-paseo-test-suite)

</div>

| Component | Latest | What it is |
| --- | --- | --- |
| **hexu (`hexu-ui`)** | [![hexu-ui](https://img.shields.io/github/v/release/maci0/hexu?label=hexu-ui&filter=hexu-ui-v*&sort=date)](https://github.com/maci0/hexu/releases) | Native Rust desktop app for Linux, macOS, and Windows (no Electron/WebView). |
| **`hexu` CLI** | [![hexu](https://img.shields.io/github/v/release/maci0/hexu?label=hexu&filter=hexu-v*&sort=date&color=2b7a78)](https://github.com/maci0/hexu/releases) | Standalone Rust CLI for installs, updates, daemon control, resource limits, SSH, and `hexu doctor`. |
| **`hexud` daemon** | [![hexud](https://img.shields.io/github/v/release/maci0/hexu?label=hexud&filter=v*-hexu-*&sort=date&color=bd5200)](https://github.com/maci0/hexu/releases) | hexu's background service. Optional and experimental. It currently runs Paseo, compiled ahead of time with Porffor (no Node.js). |

<p align="center"><a href="docs/guides/hexu-ui.md"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/hexu-ui-hero-dark.webp"><img src="docs/images/screenshots/hexu-ui-hero-light.webp" alt="hexu-ui with agents grouped by project on the left, a conversation in the middle and its diff on the right" width="100%"></picture></a><br><sub>Demo workspace in hexu v0.23.0-tp-6</sub></p>

<a id="install"></a>

## Quickstart

### Connect hexu to an existing daemon

Keep [Paseo](https://github.com/getpaseo/paseo) running, [download hexu](docs/guides/hexu-ui.md#install-or-build), open it, and click **Connect** (or [pick another host](docs/guides/hexu-ui.md#connect-to-a-daemon)). Chat, workspaces, and terminals work on [Standard Paseo](docs/guides/hexu-ui.md#daemon-compatibility) without migration.

### Try the experimental native daemon

> [!IMPORTANT]
> **Already use Paseo?** The `main` launcher installs alongside Paseo without touching its command, config, plugins, or service; older released launchers can modify an existing home. hexu keeps its own state in `~/.hexu` and shares `~/.paseo` and port `6767` with Paseo, so you can [switch back and forth](docs/guides/daemon.md#switch-between-hexu-and-paseo). Use a [side-by-side trial](docs/guides/daemon.md#side-by-side-trial) or `hexu-ui` alone, and preview with `hexu migrate --dry-run` before [`hexu migrate`](docs/guides/daemon.md#migrate-from-paseo-or-paseo-bun).

Fresh setup: let the [setup wizard](docs/guides/hexu-ui.md#setup-wizard) install and start the daemon, or install `hexu`, `hexud`, and `hexu-ui` with the [installer](install.sh) (Linux x64, macOS 13+):

```sh
curl -fsSL https://raw.githubusercontent.com/maci0/hexu/main/install.sh | sh
```

Windows x64: [download `hexu`](docs/guides/daemon.md#installation) and run `hexu install`.

On a fresh home, run `hexu start`, then `hexu status`, and open `hexu-ui` (`open -a hexu` on macOS). The [setup wizard](docs/guides/hexu-ui.md#setup-wizard) installs coding tools (checking `PATH`, Homebrew, winget, MSYS2) or imports sign-ins.

## Desktop app

[`hexu-ui`](native/hexu-ui/Cargo.toml): Rust + fastframe (no Electron/WebView), on an [independent release track](docs/releases/releases.md#release-tracks).

| [Hive](docs/guides/hexu-ui.md#hive) | [Subscriptions](docs/guides/hexu-ui.md#subscriptions) |
| --- | --- |
| [![Hive task tree with active workers and reviews](docs/images/screenshots/hexu-ui-spydr.png)](docs/guides/hexu-ui.md#hive) | [![Account usage, reset times and routing priorities](docs/images/screenshots/hexu-ui-subscriptions.png)](docs/guides/hexu-ui.md#subscriptions) |
| Split one task across agents; check workload warning before launch; track runs and approvals. | Import sign-ins, compare quota, switch accounts in composer. |
| **[Split panes](docs/guides/hexu-ui.md#terminals-and-browser-tabs)** | **[Vibe Mode](docs/guides/hexu-ui.md#vibe-mode)** |
| [![Conversation, browser and terminal side by side](docs/images/screenshots/hexu-ui-split.png)](docs/guides/hexu-ui.md#terminals-and-browser-tabs) | [![Vibe Mode with a groove for each agent](docs/images/screenshots/hexu-ui-vibe-full.webp)](docs/guides/hexu-ui.md#vibe-mode) |
| Browser, shell, or [Computer Use](docs/guides/hexu-ui.md#computer-use) beside diffs; maximize, custom shortcuts. | Hear agent activity; minimize to [dock orb](docs/images/screenshots/hexu-ui-vibe-dock.webp), or use [Zen Mode](docs/guides/hexu-ui.md#appearance-and-motion) (still, grayscale). |

- **Workspace:** pinned [Manager](docs/guides/hexu-ui.md#manager) (voice, Inbox, Hive, layout, schedules, Memory), [Agent profiles](docs/guides/hexu-ui.md#agent-profiles), [schedules](docs/guides/hexu-ui.md#schedules), [Sweep](docs/guides/hexu-ui.md#sweep) (undo Keep/Snooze).
- **Review:** cross-block Markdown copy & checkboxes, waiting command pill ([changes](docs/guides/hexu-ui.md#agents-and-changes)), [Daybreak](docs/guides/hexu-ui.md#plugin-controls).
- **Remote:** [terminals](docs/guides/hexu-ui.md#terminals-and-browser-tabs) (Find, OSC 8/URL/path links, inline IME, pixel-aligned box glyphs), [resume without losing output while daemon retains it, port/reverse forwarding, uploads, opt-in clipboard sync](docs/guides/hexu-ui.md#remote-terminals).
- **Look:** [Light, Dark, Liquid Glass, Vista Aero, XP Luna, Win2k](docs/guides/hexu-ui.md#appearance-and-motion), [notifications](docs/guides/hexu-ui.md#find-a-setting), [dictation mute](docs/guides/hexu-ui.md#budgets-and-voice).

## Native daemon and CLI

Experimental Porffor build on `main` uses [Paseo v0.23.2](https://github.com/maci0/hexu-paseo/tree/0.23.2-tp) without Node.js (check `hexu --version`; releases can lag).

- [`hexu status` / `hexu doctor`](docs/guides/daemon.md#diagnostics); review Standard Paseo warning before [switching local daemons](docs/guides/hexu-ui.md#local-daemon-control) or setting [resource limits](docs/guides/daemon.md#memory-and-cpu-limits)
- [`hexu ssh`](docs/guides/daemon.md#connect-over-ssh-hexu-ssh), [`hexu term` / `hexu events`](docs/guides/daemon.md#scriptable-terminals-and-events), [`hexu update --only ui|daemon`](docs/guides/daemon.md#updates-and-rollback)

### Service management

Keep `hexud` starting automatically after a reboot with `hexu service`:

- `hexu service install`: registers the user service (`~/.config/systemd/user/hexu.service` on Linux, LaunchAgent on macOS, Scheduled Task on Windows) without stopping a running daemon. On Linux, run `loginctl enable-linger "$USER"` if you want it to start before login.
- `hexu service status`: checks whether the user service is registered, enabled, and active.
- `hexu service remove`: disables and removes the hexu user service.
- `hexu start` / `hexu stop` / `hexu restart` / `hexu reload`: manage the running daemon directly (see [daemon guide](docs/guides/daemon.md)).

## Performance

Paseo v0.23.0 vs hexu v0.23.0-tp-6, 4-core Linux VM, 3 alternating rounds, 1200×800 Xvfb with software rendering ([setup](docs/performance/performance-hexu-ui.md#full-stack-comparison-electron-ui-vs-hexu-ui-sortie-vm)):

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/charts/perf-readme-dark.svg"><img src="docs/images/charts/perf-readme-light.svg" alt="Bar chart of the medians in the table below, lower is better: Native + hexu-ui is lowest in UI startup, cold start and combined memory" width="640"></picture><br><sub>Lower is better</sub></p>

<details>
<summary>Exact medians, with RSS and PSS</summary>

| Metric | Node + Electron | Node + `hexu-ui` | Native + `hexu-ui` |
| --- | ---: | ---: | ---: |
| UI ready and connected | 1,512.8 ms | 137.9 ms | 133.3 ms |
| Cold start including daemon | 3,717.6 ms | 2,244.3 ms | 765.1 ms |
| Combined memory (RSS / PSS) | 1,175.1 / 721.2 MB | 655.2 / 468.3 MB | 355.5 / 299.5 MB |

</details>

Separate [runtime tests](docs/performance/performance-runtime.md): warm median `checkoutDiff` `43.25–43.31` ms native vs `436.7–438.8` ms Node; Node led concurrent `fetchAgents` and median `checkoutStatus`.

[Frames/scaling](docs/performance/performance-hexu-ui.md) · [Pickers](docs/research/picker-performance.md) · [Speech/storage](docs/performance/performance-runtime.md#4-subsystem-lab-studies-speech-recognition-and-embedded-storage) · [All reports](docs/performance/performance.md#performance-document-set)

### Wire protocol: Standard Paseo JSON vs TP3

[Full network and wire protocol benchmarks](docs/performance/performance-network.md)

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/charts/perf-wire-tp3-dark.svg"><img src="docs/images/charts/perf-wire-tp3-light.svg" alt="Bar charts comparing Standard Paseo JSON and TP3 wire benchmarks and Dict-Zstd encode latency. Exact values are in the table below." width="640"></picture><br><sub>Lower is better</sub></p>

| Benchmark | Standard Paseo JSON / baseline | TP3 / native | Improvement |
| --- | ---: | ---: | ---: |
| Full session wire payload | 377,452 B | 7,842 B | 48.1× smaller (-97.9%) |
| Full session packet count | 769 pkts | 30 pkts | 25.6× fewer |
| Cold 180-entry timeline | 57,676 B | 2,228 B (Zstd) | 25.9× smaller |
| 3,638 B WAN frame | 3,638 B | 230 B (Dict-Zstd) | 15.8× smaller |
| Dict-Zstd encode latency (4,125 B) | 42.97 µs (`node:zlib`) | 1.12 µs (`tp3_native.node`) | 38.4× faster |

## Porffor port

[Build daemon/CLI](docs/guides/porffor-port.md#build-from-source) · [Build `hexu-ui`](docs/guides/hexu-ui.md#install-or-build) · [Patches](docs/guides/porffor-patches.md) · [Releases](docs/releases/releases.md)

## Docs

[Index](docs/README.md): [plugins](docs/README.md#plugins-and-integrations) · [daemon](docs/README.md#native-daemon-and-cli) · [research](docs/README.md#architecture-and-research) · [maintainers](docs/README.md#releases-and-maintainer-guides)
