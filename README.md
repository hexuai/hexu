<p align="center"><img src="docs/images/logo.png" alt="hexu" width="76" height="76"></p>
<h1 align="center">hexu</h1>

<p align="center"><strong>A fast home for all your coding agents</strong><br>Run agents across local and remote workspaces, follow their work, and review changes in one native app for Linux, macOS, and Windows.</p>

<div align="center">

**[Website](https://hexu.ai/)** · **[Plugin Shop](https://hexu.ai/plugins/)** · **[Docs](docs/README.md)** · **[Quickstart](#quickstart)** · **[Architecture](docs/architecture.md)** · **[Development](docs/development.md)**

[![hexu-ui](https://img.shields.io/github/v/release/hexuai/hexu-ui?label=hexu-ui&filter=hexu-ui-v*&sort=date)](https://github.com/hexuai/hexu-ui/releases) [![hexu CLI](https://img.shields.io/github/v/release/hexuai/hexu-cli?label=hexu%20CLI&filter=hexu-v*&sort=date&color=2b7a78)](https://github.com/hexuai/hexu-cli/releases) [![hexu-server](https://img.shields.io/github/v/release/hexuai/hexu-server?label=hexu-server&filter=hexu-server-v*&sort=date&color=bd5200)](https://github.com/hexuai/hexu-server/releases) [![hexu-ui CI](https://img.shields.io/github/actions/workflow/status/hexuai/hexu-ui/ci.yml?branch=main&label=hexu-ui%20CI)](https://github.com/hexuai/hexu-ui/actions/workflows/ci.yml?query=branch%3Amain)

</div>

<p align="center"><a href="docs/user/desktop-app.md"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/hexu-ui-hero-dark.webp"><img src="docs/images/screenshots/hexu-ui-hero-light.webp" alt="hexu desktop app showing agents grouped by project, conversation, and diff" width="100%"></picture></a></p>

<a id="install"></a>

## Quickstart

### Linux x64

Install `hexu`, `hexu-server`, and `hexu-ui` with the shell installer:

```sh
curl -fsSL https://hexu.ai/install.sh | sh
```

Or download a package from unified desktop releases ([`hexu-packages-v*`](https://github.com/hexuai/hexu/releases)):
- **Guided GUI installer (`hexu-installer-linux-x64`):** 3.7 MB statically linked musl binary with native Wayland/X11 UI and automatic headless fallback.
- **Desktop packages:** `hexu-ui-linux-x64.AppImage` or `hexu-ui-linux-x64.flatpak`.

### macOS 13+

```sh
curl -fsSL https://hexu.ai/install.sh | sh
```

Or download the universal `hexu-ui-macos.dmg` from [`hexu-packages-v*`](https://github.com/hexuai/hexu/releases). See [Getting started](docs/user/getting-started.md#linux-x64-and-macos-13) for headless setup or delayed downloads.

### Windows x64

Download `hexu-installer-windows-x64.exe` and its `.sha256` file from [`hexu-packages-v*`](https://github.com/hexuai/hexu/releases). Follow [Windows setup](docs/user/getting-started.md#windows-x64) to verify and run the installer.

### Service management

Keep `hexu-server` running across reboots:

- `hexu service install`: register the user service (`hexu.service` on Linux with `Type=notify`, LaunchAgent on macOS, Scheduled Task on Windows) without stopping a running daemon.
- `hexu service status` / `hexu service remove`: inspect or remove the registered user service.
- `hexu start` / `stop` / `restart` / `reload`: control the local server directly. `hexu restart` and `hexu update --apply` warm a replacement daemon before handover when supported ([CLI and remote hosts](docs/user/cli-and-hosts.md)).

### Connect to an existing host

`hexu-ui` connects to local or remote `hexu-server` hosts, custom [backends](docs/reference/backends.md), or an existing Paseo daemon without migration. State lives in `~/.hexu` (`~/.hexu/server/paseo` and `~/.paseo` are one folder, for drop-in interoperability). Preview `hexu migrate --dry-run` before switching an existing installation; see [Getting started](docs/user/getting-started.md).

## Repositories

| Component | Repository | Role |
| --- | --- | --- |
| **Umbrella, plugins & installers** | [`hexuai/hexu`](https://github.com/hexuai/hexu) | Platform docs, bundled plugins (`manager`, `cua-driver`, `autoresearch`, `visual-ask`, `kanban`, `records`, `forge`, `approval-advisor`, `agent-freeze`, `parquet`, `shared-board`, `subscriptions`, `alias`, `cleanup`, `daybreak`, `yolo`), skills, static musl Linux & Windows GUI installers ([source](installer/)), and unified desktop releases (`hexu-packages-v*`). |
| **`hexu-ui`** | [`hexuai/hexu-ui`](https://github.com/hexuai/hexu-ui) | Native Rust desktop app (`egui`, `wgpu`, `libghostty-vt`; zero Electron/WebView), `hexu.ui.elements@1` UI/SciViz library, Connectors, Agent Profiler, Workspace Hive & Arena, unified Tasks Kanban, experimental browser build, and shared code for [mobile apps](docs/user/mobile.md). |
| **`hexu` CLI** | [`hexuai/hexu-cli`](https://github.com/hexuai/hexu-cli) | Standalone Rust CLI (`install`, `update`, `service`, `doctor`, `migrate`, `headless`, `proxy`, `plugins validate`, SSH tunnels, skills) and `install.sh`. |
| **`hexu-server`** | [`hexuai/hexu-server`](https://github.com/hexuai/hexu-server) | Standalone Tokio gateway, warm-handover control plane, native WASM plugin host, backend supervision, and self-extracting server bundle (`hexu-server-v*`). |
| **`hexu-core`** | [`hexuai/hexu-core`](https://github.com/hexuai/hexu-core) | Shared Rust crates (protocol, auth, events, domain, plugin/backend/connector/storage/update contracts) across Hexu clients, servers, and workers. |
| **`hexu-paseo` backend** | [`hexuai/hexu-paseo`](https://github.com/hexuai/hexu-paseo) | First supported backend (`0.23.3-hexu`), bundled and supervised as a sibling process by `hexu-server`. |
| **Plugin Shop** | [`hexuai/hexu-plugins`](https://github.com/hexuai/hexu-plugins) | Community plugin registry (SHA-pinned, screenshot-verified, security-audited) spanning 5 WASM languages (Rust, Go/TinyGo, Zig, C, AssemblyScript) and TypeScript. Standalone plugins such as `devtools` and `sortie` live here. |
| **Website** | [`hexuai/hexu.ai`](https://github.com/hexuai/hexu.ai) | Official site, interactive tour, benchmarks, architecture atlas, and `/plugins/` catalog. |

See [Architecture](docs/architecture.md) for the process model, backend boundary, and wire transport.

## Performance

Measured on a 4-core Linux VM, 3 alternating rounds, 1200x800 Xvfb ([methodology](docs/performance/performance-hexu-ui.md#full-stack-comparison-electron-ui-vs-hexu-ui-sortie-vm)):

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
| [Getting started](docs/user/getting-started.md) | Install (Linux GUI/shell, macOS DMG/shell, Windows installer), setup wizard, connecting hosts, and side-by-side trials. |
| [Migration guide](docs/migration.md) | Upgrade from Paseo or TurboPaseo to standalone Hexu with zero data loss and rollback safety. |
| [Architecture](docs/architecture.md) | Gateway and backend process model, warm handover, transports, and repository ownership. |
| [Development](docs/development.md) | Building from source with `gust` + `sortie`, test commands, and CI/releases. |
| [Documentation standard](docs/documentation-standard.md) | Audience-first hierarchy, prose rules, single-owner policy, and automated doc verification. |
| [Release notes standard](docs/release-notes-standard.md) | Required sections, verified checksums table, and release note template. |
| [Glossary](docs/glossary.md) | Authoritative naming across `hexu`, `hexu-ui`, `hexu-server`, `hexu-installer`, `hexu-core`, and `hexu-paseo`. |
| [Roadmap](docs/roadmap.md) | Planned milestones across UI, Computer Use, and the gateway. |
| [Release tracks](docs/releases/releases.md) | Independent CLI, UI, desktop package, and server releases. |
| [Repository rules](AGENTS.md) | Contributor invariants for docs, Rust UI hot paths, wire compatibility, and tooling. |
