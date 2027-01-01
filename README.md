<p align="center"><img src="docs/images/logo.png" alt="" width="36" height="36"></p>
<h1 align="center">TurboPaseo</h1>

<p align="center"><strong>Native Rust desktop for Paseo on Linux, macOS, and Windows.</strong><br>Run coding agents, review diffs, and keep a shell beside the conversation. Keep your daemon or use the optional native one.</p>

<div align="center">

**[Website & Tour](https://maci0.github.io/turbopaseo/)** · **[Docs](docs/README.md)** · [Quickstart](#quickstart) · [Downloads](https://maci0.github.io/turbopaseo/#install) · [Benchmarks](#performance)

[![TPUI release](https://img.shields.io/github/v/release/maci0/turbopaseo?label=TPUI&filter=tpui-v*&sort=date)](https://github.com/maci0/turbopaseo/releases) [![tp CLI release](https://img.shields.io/github/v/release/maci0/turbopaseo?label=tp%20CLI&filter=tp-v*&sort=date&color=2b7a78)](https://github.com/maci0/turbopaseo/releases) [![Daemon release](https://img.shields.io/github/v/release/maci0/turbopaseo?label=paseo-tp%20daemon&filter=v*-tp-*&sort=date&color=bd5200)](https://github.com/maci0/turbopaseo/releases) [![TPUI cross-platform check](https://img.shields.io/github/actions/workflow/status/maci0/turbopaseo/tpui-check.yml?branch=main&label=TPUI%20checks)](https://github.com/maci0/turbopaseo/actions/workflows/tpui-check.yml?query=branch%3Amain) [![Upstream Paseo tests](https://img.shields.io/endpoint?url=https://maci0.github.io/turbopaseo/badges/upstream-paseo-tests.json)](docs/guides/porffor-port.md#upstream-paseo-test-suite)

</div>

| Component | Latest | What it is |
| --- | --- | --- |
| **TurboPaseo (`tpui`)** | [![TPUI](https://img.shields.io/github/v/release/maci0/turbopaseo?label=tpui&filter=tpui-v*&sort=date)](https://github.com/maci0/turbopaseo/releases) | Native Rust desktop app for Linux, macOS, and Windows (no Electron/WebView). |
| **`tp` CLI** | [![tp](https://img.shields.io/github/v/release/maci0/turbopaseo?label=tp&filter=tp-v*&sort=date&color=2b7a78)](https://github.com/maci0/turbopaseo/releases) | Standalone Rust CLI for installs, updates, daemon control, resource limits, SSH, and `tp doctor`. |
| **`paseo-tp` daemon** | [![paseo-tp](https://img.shields.io/github/v/release/maci0/turbopaseo?label=paseo-tp&filter=v*-tp-*&sort=date&color=bd5200)](https://github.com/maci0/turbopaseo/releases) | Optional experimental Paseo daemon compiled ahead of time with Porffor (runs without Node.js). |

<p align="center"><a href="docs/guides/tpui.md"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/tpui-hero-dark.webp"><img src="docs/images/screenshots/tpui-hero-light.webp" alt="TPUI with agents grouped by project on the left, a conversation in the middle and its diff on the right" width="100%"></picture></a><br><sub>Demo workspace in TPUI v0.23.0-tp-6</sub></p>

<a id="install"></a>

## Quickstart

### Connect TPUI to an existing daemon

Keep [Paseo](https://github.com/getpaseo/paseo) running, [download TPUI](docs/guides/tpui.md#install-or-build), open it, and click **Connect** (or [pick another host](docs/guides/tpui.md#connect-to-a-daemon)). Chat, workspaces, and terminals work on [Standard Paseo](docs/guides/tpui.md#daemon-compatibility) without migration.

### Try the experimental native daemon

> [!IMPORTANT]
> **Already use Paseo?** The `main` launcher installs alongside Paseo without touching its command, config, plugins, or service; older released launchers can modify an existing home. Both default to `~/.paseo` and port `6767`. Use a [side-by-side trial](docs/guides/daemon.md#side-by-side-trial) or TPUI alone, and preview with `tp migrate --dry-run` before [`tp migrate`](docs/guides/daemon.md#migrate-from-paseo-or-paseo-bun).

Fresh setup: let the [setup wizard](docs/guides/tpui.md#setup-wizard) install and start the daemon, or install `tp`, `paseo-tp`, and TPUI with the [installer](install.sh) (Linux x64, macOS 13+):

```sh
curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh
```

Windows x64: [download `tp`](docs/guides/daemon.md#installation) and run `tp install`.

On a fresh home, run `tp start`, then `tp status`, and open `tpui` (`open -a TurboPaseo` on macOS). The [setup wizard](docs/guides/tpui.md#setup-wizard) installs coding tools (checking `PATH`, Homebrew, winget, MSYS2) or imports sign-ins.

## TPUI

[TPUI](native/tpui/Cargo.toml): Rust + fastframe (no Electron/WebView), on an [independent release track](docs/releases/releases.md#release-tracks).

| [Hive](docs/guides/tpui.md#hive) | [Subscriptions](docs/guides/tpui.md#subscriptions) |
| --- | --- |
| [![Hive task tree with active workers and reviews](docs/images/screenshots/tpui-spydr.png)](docs/guides/tpui.md#hive) | [![Account usage, reset times and routing priorities](docs/images/screenshots/tpui-subscriptions.png)](docs/guides/tpui.md#subscriptions) |
| Split one task across agents; check workload warning before launch; track runs and approvals. | Import sign-ins, compare quota, switch accounts in composer. |
| **[Split panes](docs/guides/tpui.md#terminals-and-browser-tabs)** | **[Vibe mode](docs/guides/tpui.md#vibe-mode)** |
| [![Conversation, browser and terminal side by side](docs/images/screenshots/tpui-split.png)](docs/guides/tpui.md#terminals-and-browser-tabs) | [![Vibe mode with a groove for each agent](docs/images/screenshots/tpui-vibe-full.webp)](docs/guides/tpui.md#vibe-mode) |
| Browser, shell, or [Computer Use](docs/guides/tpui.md#computer-use) beside diffs; maximize, custom shortcuts. | Hear agent activity; minimize to [dock orb](docs/images/screenshots/tpui-vibe-dock.webp), or use [Zen mode](docs/guides/tpui.md#appearance-and-motion) (still, grayscale). |

- **Workspace:** pinned [Manager](docs/guides/tpui.md#manager) (voice, Inbox, Hive, layout, schedules, Memory), [Agent profiles](docs/guides/tpui.md#agent-profiles), [schedules](docs/guides/tpui.md#schedules), [Sweep](docs/guides/tpui.md#sweep) (undo Keep/Snooze).
- **Review:** cross-block Markdown copy & checkboxes, waiting command pill ([changes](docs/guides/tpui.md#agents-and-changes)), [Daybreak](docs/guides/tpui.md#plugin-controls).
- **Remote:** [terminals](docs/guides/tpui.md#terminals-and-browser-tabs) (Find, OSC 8/URL/path links, inline IME, pixel-aligned box glyphs), [resume without losing output while daemon retains it, port/reverse forwarding, uploads, opt-in clipboard sync](docs/guides/tpui.md#remote-terminals).
- **Look:** [Light, Dark, Liquid Glass, Vista Aero, XP Luna, Win2k](docs/guides/tpui.md#appearance-and-motion), [notifications](docs/guides/tpui.md#find-a-setting), [dictation mute](docs/guides/tpui.md#budgets-and-voice).

## Native daemon and CLI

Experimental Porffor build on `main` uses [Paseo v0.23.2](https://github.com/maci0/paseo/tree/0.23.2-tp) without Node.js (check `tp --version`; releases can lag).

- [`tp status` / `tp doctor`](docs/guides/daemon.md#diagnostics); review Standard Paseo warning before [switching local daemons](docs/guides/tpui.md#local-daemon-control) or setting [resource limits](docs/guides/daemon.md#memory-and-cpu-limits)
- [`tp ssh`](docs/guides/daemon.md#connect-over-ssh-tp-ssh), [`tp term` / `tp events`](docs/guides/daemon.md#scriptable-terminals-and-events), [`tp update --only ui|daemon`](docs/guides/daemon.md#updates-and-rollback)

### Service management

Keep `paseo-tp` starting automatically after a reboot with `tp service`:

- `tp service install`: registers the user service (`~/.config/systemd/user/paseo.service` on Linux, LaunchAgent on macOS, Scheduled Task on Windows) without stopping a running daemon. On Linux, run `loginctl enable-linger "$USER"` if you want it to start before login.
- `tp service status`: checks whether the user service is registered, enabled, and active.
- `tp service remove`: disables and removes the TurboPaseo user service.
- `tp start` / `tp stop` / `tp restart` / `tp reload`: manage the running daemon directly (see [daemon guide](docs/guides/daemon.md)).

## Performance

Paseo v0.23.0 vs TurboPaseo v0.23.0-tp-6, 4-core Linux VM, 3 alternating rounds, 1200×800 Xvfb with software rendering ([setup](docs/performance/performance-tpui.md#full-stack-comparison-electron-ui-vs-tpui-sortie-vm)):

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/charts/perf-readme-dark.svg"><img src="docs/images/charts/perf-readme-light.svg" alt="Bar chart of the medians in the table below, lower is better: Native + TPUI is lowest in UI startup, cold start and combined memory" width="640"></picture><br><sub>Lower is better</sub></p>

<details>
<summary>Exact medians, with RSS and PSS</summary>

| Metric | Node + Electron | Node + TPUI | Native + TPUI |
| --- | ---: | ---: | ---: |
| UI ready and connected | 1,512.8 ms | 137.9 ms | 133.3 ms |
| Cold start including daemon | 3,717.6 ms | 2,244.3 ms | 765.1 ms |
| Combined memory (RSS / PSS) | 1,175.1 / 721.2 MB | 655.2 / 468.3 MB | 355.5 / 299.5 MB |

</details>

Separate [runtime tests](docs/performance/performance-runtime.md): warm median `checkoutDiff` `43.25–43.31` ms native vs `436.7–438.8` ms Node; Node led concurrent `fetchAgents` and median `checkoutStatus`.

[Frames/scaling](docs/performance/performance-tpui.md) · [Pickers](docs/research/picker-performance.md) · [Speech/storage](docs/performance/performance-runtime.md#4-subsystem-lab-studies-speech-recognition-and-embedded-storage) · [All reports](docs/performance/performance.md#performance-document-set)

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

[Build daemon/CLI](docs/guides/porffor-port.md#build-from-source) · [Build TPUI](docs/guides/tpui.md#install-or-build) · [Patches](docs/guides/porffor-patches.md) · [Releases](docs/releases/releases.md)

## Docs

[Index](docs/README.md): [architecture](docs/architecture.md) · [development](docs/development.md) · [glossary](docs/glossary.md) · [plugins](docs/README.md#plugins-and-integrations) · [daemon](docs/README.md#native-daemon-and-cli) · [research](docs/README.md#research) · [maintainers](docs/README.md#releases-and-maintainer-guides)
