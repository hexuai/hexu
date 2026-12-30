<p align="center"><img src="docs/images/logo.png" alt="" width="36" height="36"></p>
<h1 align="center">TurboPaseo</h1>

<p align="center"><strong>Run coding agents, review their changes and keep a shell open beside the conversation.</strong><br>TPUI is a native Rust desktop for Paseo on Linux, macOS and Windows. Keep your daemon or use the optional native one.</p>

<div align="center">

**[Website & Interactive Tour](https://maci0.github.io/turbopaseo/)** · **[Docs](docs/README.md)** · [Quickstart](#quickstart) · [Downloads](https://maci0.github.io/turbopaseo/#install) · [Benchmarks](#performance)

[![TPUI release](https://img.shields.io/github/v/release/maci0/turbopaseo?label=TPUI&filter=tpui-v*&sort=date)](https://github.com/maci0/turbopaseo/releases) [![Daemon release](https://img.shields.io/badge/dynamic/json?url=https%3A%2F%2Fapi.github.com%2Frepos%2Fmaci0%2Fturbopaseo%2Freleases%2Flatest&query=%24.tag_name&label=daemon&color=bd5200)](https://github.com/maci0/turbopaseo/releases/latest) [![TPUI cross-platform check](https://img.shields.io/github/actions/workflow/status/maci0/turbopaseo/tpui-check.yml?branch=main&label=TPUI%20checks)](https://github.com/maci0/turbopaseo/actions/workflows/tpui-check.yml?query=branch%3Amain) [![Upstream Paseo tests](https://img.shields.io/endpoint?url=https://maci0.github.io/turbopaseo/badges/upstream-paseo-tests.json)](docs/guides/porffor-port.md#upstream-paseo-test-suite)

</div>

<p align="center"><a href="docs/guides/tpui.md"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/tpui-hero-dark.webp"><img src="docs/images/screenshots/tpui-hero-light.webp" alt="TPUI with agents grouped by project on the left, a conversation in the middle and its diff on the right" width="100%"></picture></a><br><sub>Demo workspace in TPUI v0.23.0-tp-6</sub></p>

<a id="install"></a>

## Quickstart

### Connect TPUI to an existing daemon

Leave [Paseo](https://github.com/getpaseo/paseo) running. [Download TPUI alone](docs/guides/tpui.md#install-or-build) and open it. Select **Connect** to use the detected service or [choose another host](docs/guides/tpui.md#connect-to-a-daemon). Chat, workspaces and terminals work on [Standard Paseo](docs/guides/tpui.md#daemon-compatibility) without migration.

### Try the experimental native daemon

> [!IMPORTANT]
> **Already use Paseo?** With the launcher on `main`, `install.sh` installs alongside Paseo and preserves your command, configuration, plugins and running service. Older released launchers can change an existing home. [Use separate paths for a trial](docs/guides/daemon.md#side-by-side-trial) or install TPUI alone. Both daemons default to `~/.paseo` and port 6767. Preview changes with `tp migrate --dry-run` before [switching with `tp migrate`](docs/guides/daemon.md#migrate-from-paseo-or-paseo-bun).

For a fresh setup, let the [setup wizard](docs/guides/tpui.md#setup-wizard) install and start the daemon. On Linux x64 or macOS, you can also install `tp`, `paseo-tp` and TPUI with the [installer](install.sh). The macOS app requires macOS 13 or newer.

```sh
curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh
```

On Windows x64, [download the launcher](docs/guides/daemon.md#installation) and run `tp install`.

On a fresh home, run `tp start`, then `tp status`. Open `tpui` on Linux or Windows, or `open -a TurboPaseo` on macOS. The [setup wizard](docs/guides/tpui.md#setup-wizard) can install your first coding tool or import existing sign-ins. It checks `PATH`, Homebrew, winget and MSYS2.

## TPUI

[TPUI v1.0.0](native/tpui/Cargo.toml) uses Rust and fastframe without Electron or a WebView. Its [independent release track](docs/releases/releases.md#release-tracks) lets desktop updates ship between daemon releases.

| [Spydr](docs/guides/tpui.md#spydr) | [Subscriptions](docs/guides/tpui.md#subscriptions) |
| --- | --- |
| [![Spydr task tree with active workers and reviews](docs/images/screenshots/tpui-spydr.png)](docs/guides/tpui.md#spydr) | [![Account usage, reset times and routing priorities](docs/images/screenshots/tpui-subscriptions.png)](docs/guides/tpui.md#subscriptions) |
| Give a team one task. Check the workload warning before launch and follow active runs and approvals from the sidebar. | Import a sign-in, compare remaining quota and choose an account from the composer. |
| **[Split panes](docs/guides/tpui.md#terminals-and-browser-tabs)** | **[Vibe mode](docs/guides/tpui.md#vibe-mode)** |
| [![Conversation, browser and terminal side by side](docs/images/screenshots/tpui-split.png)](docs/guides/tpui.md#terminals-and-browser-tabs) | [![Vibe mode with a groove for each agent](docs/images/screenshots/tpui-vibe-full.webp)](docs/guides/tpui.md#vibe-mode) |
| Put a browser, shell or [Computer Use](docs/guides/tpui.md#computer-use) beside a diff. Maximize a pane and customize the shortcuts. | Hear agents work and minimize to a [dock orb](docs/images/screenshots/tpui-vibe-dock.webp) to keep the music playing. Choose [Zen mode](docs/guides/tpui.md#appearance-and-motion) for a still, grayscale view. |

- **Run the workspace.** Dictate to the pinned [Manager](docs/guides/tpui.md#manager) from anywhere in TPUI. Triage the Inbox, manage Spydr, terminals, layout, browser tabs, schedules and subscriptions, or review saved Memory.
- **Launch an agent.** Save launch settings and instructions as [Agent profiles](docs/guides/tpui.md#agent-profiles). Pick a profile in the composer, New Workspace or Command Center.
- **Manage workspaces.** Check the destination of each [schedule](docs/guides/tpui.md#schedules) and sort quiet workspaces with [Sweep](docs/guides/tpui.md#sweep). Undo a Keep or Snooze.
- **Review a turn.** [Select across Markdown blocks](docs/guides/tpui.md#agents-and-changes), tick checkboxes and inspect a foreground command from the waiting pill. Toggle [Daybreak](docs/guides/tpui.md#plugin-controls) or hover to see why it’s unavailable.
- **Work remotely.** [Terminals](docs/guides/tpui.md#terminals-and-browser-tabs) support Cmd/Ctrl+F, OSC 8 links, URLs, file paths, inline IME preedit and pixel-aligned box drawing. [Resume without losing output](docs/guides/tpui.md#remote-terminals) while the daemon retains it. Open a remote port in one click, forward a local port in reverse, drop files to upload and opt into clipboard sync.
- **Tune the desktop.** Try [Light, Paseo Dark, macOS Liquid Glass, Windows Vista Aero, Windows XP Luna or classic Windows 2000](docs/guides/tpui.md#appearance-and-motion). Choose [desktop notifications](docs/guides/tpui.md#find-a-setting) and [mute speakers during dictation](docs/guides/tpui.md#budgets-and-voice).

## Native daemon and CLI

The experimental Porffor build on `main` uses [Paseo v0.23.2](https://github.com/maci0/paseo/tree/0.23.2-tp). Its CLI, daemon, terminal and speech workers run without Node.js. Check your installed version with `tp --version` since released builds can lag behind `main`.

- [Check the runtime](docs/guides/daemon.md#diagnostics) with `tp status` and `tp doctor`. Review the Standard Paseo warning before [switching local daemons](docs/guides/tpui.md#local-daemon-control) or setting [resource limits](docs/guides/daemon.md#memory-and-cpu-limits).
- [Connect with `tp ssh`](docs/guides/daemon.md#connect-over-ssh-tp-ssh), [drive terminals with `tp term` and stream activity with `tp events`](docs/guides/daemon.md#scriptable-terminals-and-events).
- [Update independently](docs/guides/daemon.md#updates-and-rollback) with `tp update --only ui` or `tp update --only daemon`.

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

[Build the native CLI and daemon](docs/guides/porffor-port.md#build-from-source) or [build TPUI](docs/guides/tpui.md#install-or-build). See [compiler patches](docs/guides/porffor-patches.md) and [release checks](docs/releases/releases.md) for maintainer details.

## Docs

Browse the [documentation index](docs/README.md) for [plugins and integrations](docs/README.md#plugins-and-integrations), [daemon configuration](docs/README.md#native-daemon-and-cli), [research](docs/README.md#architecture-and-research) and [maintainer guides](docs/README.md#releases-and-maintainer-guides).
