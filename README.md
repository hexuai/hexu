<p align="center"><img src="docs/images/logo.png" alt="" width="36" height="36"></p>
<h1 align="center">hexu</h1>

<p align="center"><strong>A blazingly fast home for all your coding agents</strong><br>Multi-host agent control plane and native Rust desktop UI (<code>hexu-ui</code>) for Linux, macOS, and Windows. <code>hexu-paseo</code> is the first supported backend.<br>UI ready in 137.9 ms against 1,512.8 ms for the Electron baseline on <a href="#performance">the same Linux VM</a>.</p>

<div align="center">

**[Website](https://hexu.ai/)** · **[Docs](docs/README.md)** · [Quickstart](#quickstart) · [Architecture](docs/architecture.md) · [Development](docs/development.md) · [Releases](https://github.com/maci0/hexu/releases)

[![hexu-ui](https://img.shields.io/github/v/release/maci0/hexu-ui?label=hexu-ui&filter=hexu-ui-v*&sort=date)](https://github.com/maci0/hexu-ui/releases) [![hexu CLI](https://img.shields.io/github/v/release/maci0/hexu-cli?label=hexu%20CLI&filter=hexu-v*&sort=date&color=2b7a78)](https://github.com/maci0/hexu-cli/releases) [![hexu-server](https://img.shields.io/github/v/release/maci0/hexu-server?label=hexu-server&sort=date&color=bd5200)](https://github.com/maci0/hexu-server/releases) [![hexu-ui checks](https://img.shields.io/github/actions/workflow/status/maci0/hexu-ui/ci.yml?branch=main&label=hexu-ui%20checks)](https://github.com/maci0/hexu-ui/actions/workflows/ci.yml?query=branch%3Amain) [![hexu-paseo tests](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/maci0/hexu/main/docs/badges/upstream-paseo-tests.json)](docs/guides/porffor-port.md#upstream-paseo-test-suite)

</div>

<p align="center"><a href="docs/user/desktop-app.md"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/hexu-ui-hero-dark.webp"><img src="docs/images/screenshots/hexu-ui-hero-light.webp" alt="hexu-ui showing agents grouped by project, conversation, and diff" width="100%"></picture></a></p>

<a id="install"></a>

## Quickstart

### Linux and macOS

```sh
curl -fsSL https://raw.githubusercontent.com/maci0/hexu/main/install.sh | sh
hexu start && hexu status
```

Then open `hexu-ui` (`open -a hexu` on macOS). The setup wizard detects installed coding tools or imports existing sign-ins.

### Windows x64

Download `hexu-installer-windows-x64.exe` from [`maci0/hexu-cli` Releases](https://github.com/maci0/hexu-cli/releases) for guided installation (SHA-256 verified downloads, Start Menu shortcut, and `PATH` setup), or download `hexu-windows-x64.exe` and run `hexu install`.

### Run from source

Each component lives in its own standalone repository:

```sh
cd ../hexu-cli && HOME=/home/maci gust cargo test --locked -j 64
cd ../hexu-ui  && HOME=/home/maci gust cargo test --locked -j 64
cd ../hexu-server && HOME=/home/maci gust cargo test --locked -j 64
```

See [Development](docs/development.md) for prerequisites, `gust` + `sortie` workflows, and building `hexu-server` with `hexu-paseo`.

### Service management

Keep the local daemon starting across reboots with `hexu service`:

- `hexu service install`: registers the user service (`hexu.service` on Linux, LaunchAgent on macOS, Scheduled Task on Windows) without stopping a running daemon.
- `hexu service status` / `hexu service remove`: inspect or remove the registered user service.
- `hexu start` / `stop` / `restart` / `reload`: control the running daemon directly (see [CLI and remote hosts](docs/user/cli-and-hosts.md)).

### Connect to an existing backend

`hexu-ui` connects to local or remote `hexu-server` / `hexud` hosts, custom [backends](docs/reference/backends.md), or an existing Paseo daemon without migration. State lives in `~/.hexu` (`~/.hexu/<backend>` for backend data, with `~/.hexu/paseo` linked to `~/.paseo` for interop). Preview `hexu migrate --dry-run` before switching an existing installation; see [Getting started](docs/user/getting-started.md).

## Architecture

| Component | Path / repo | Role |
| --- | --- | --- |
| **`hexu` CLI** | [`maci0/hexu-cli`](https://github.com/maci0/hexu-cli) | Standalone Rust CLI for installs, updates, daemon control, resource limits, SSH tunnels, skills, and `hexu doctor`. |
| **`hexu-installer`** | [`maci0/hexu-cli` (`installer/`)](https://github.com/maci0/hexu-cli/tree/main/installer) | Standalone native Windows GUI onboarding installer (`hexu-installer-windows-x64.exe`). |
| **`hexu-ui`** | [`maci0/hexu-ui`](https://github.com/maci0/hexu-ui) | Native Rust desktop app (fastframe, egui, wgpu, libghostty-vt; no Electron/WebView), plus mobile and experimental web targets. |
| **`hexu-server`** | [`maci0/hexu-server`](https://github.com/maci0/hexu-server) | Optional experimental native background service compiled ahead of time with Porffor (no Node.js). |
| **`hexu-paseo` backend** | [`maci0/hexu-paseo`](https://github.com/maci0/hexu-paseo) | First supported agent backend (Paseo protocol compatible), kept as a separate sibling repository. |
| **Plugins** | [`plugins/`](plugins/) | Bundled extensions: Manager, Computer Use (`cua-driver`), Sortie, Visual Ask, Parquet recorder, Subscriptions, Aliases, Cleanup, Daybreak, YOLO. |

See [Architecture](docs/architecture.md) for the process model, multi-backend seam, and transport rules.

## Performance

Measured on a 4-core Linux VM, 3 alternating rounds, 1200x800 Xvfb (hexu v0.23.0-tp-6 vs Paseo v0.23.0; [methodology](docs/performance/performance-hexu-ui.md#full-stack-comparison-electron-ui-vs-hexu-ui-sortie-vm)):

| Metric | Node + Electron | Node + `hexu-ui` | Native + `hexu-ui` |
| --- | ---: | ---: | ---: |
| UI ready and connected | 1,512.8 ms | 137.9 ms | 133.3 ms |
| Cold start including daemon | 3,717.6 ms | 2,244.3 ms | 765.1 ms |
| Combined memory (RSS / PSS) | 1,175.1 / 721.2 MB | 655.2 / 468.3 MB | 355.5 / 299.5 MB |

TP3 binary wire framing reduces full-session payload by 97.9% (377,452 B JSON to 7,842 B TP3; [network report](docs/performance/performance-network.md)). See [all performance reports](docs/performance/performance.md#performance-document-set).

## Documentation

| Document | Contents |
| --- | --- |
| [Documentation index](docs/README.md) | Complete guide, architecture, cookbook, and reference map. |
| [Getting started](docs/user/getting-started.md) | Install, setup wizard, connecting hosts, and side-by-side trials. |
| [Architecture](docs/architecture.md) | System overview, multi-backend seam, transport, and component ownership. |
| [Development](docs/development.md) | Prerequisites, `gust` + `sortie` builds, test commands, and CI/release pipeline. |
| [Glossary](docs/glossary.md) | Authoritative naming for `hexu`, `hexu-ui`, `hexu-server`, `hexu-paseo`, `hexu-installer`, and `hexu-cloud`. |
| [Roadmap](docs/roadmap.md) | Active and planned milestones across UI, CUA, multi-backend, and multi-repo split. |
| [Repository rules](AGENTS.md) | Contributor invariants for docs, Rust UI hot paths, wire compatibility, and tooling. |
