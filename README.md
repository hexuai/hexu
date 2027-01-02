<p align="center"><img src="docs/images/logo.png" alt="hexu" width="76" height="76"></p>
<h1 align="center">hexu</h1>

<p align="center"><strong>A fast home for all your coding agents</strong><br>Run agents across local and remote workspaces, follow their work, and review changes in one app for Linux, macOS, and Windows.</p>

<div align="center">

**[Website](https://hexu.ai/)** · **[Docs](docs/README.md)** · **[Quickstart](#quickstart)** · **[Plugins](#plugins)** · **[Architecture](docs/architecture.md)** · **[Development](docs/development.md)**

[![hexu-ui](https://img.shields.io/github/v/release/hexuai/hexu-ui?label=hexu-ui&filter=hexu-ui-v*&sort=date)](https://github.com/hexuai/hexu-ui/releases) [![hexu CLI](https://img.shields.io/github/v/release/hexuai/hexu-cli?label=hexu%20CLI&filter=hexu-v*&sort=date&color=2b7a78)](https://github.com/hexuai/hexu-cli/releases) [![hexu-server](https://img.shields.io/github/v/release/hexuai/hexu-server?label=hexu-server&filter=hexu-server-v*&sort=date&color=bd5200)](https://github.com/hexuai/hexu-server/releases) [![hexu-ui CI](https://img.shields.io/github/actions/workflow/status/hexuai/hexu-ui/ci.yml?branch=main&label=hexu-ui%20CI)](https://github.com/hexuai/hexu-ui/actions/workflows/ci.yml?query=branch%3Amain)

</div>

<p align="center"><a href="docs/user/desktop-app.md"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/screenshots/hexu-ui-hero-dark.webp"><img src="docs/images/screenshots/hexu-ui-hero-light.webp" alt="hexu desktop app showing agents grouped by project, conversation, and diff" width="100%"></picture></a></p>

<a id="install"></a>

## Quickstart

### Linux and macOS

```sh
curl -fsSL https://hexu.ai/install.sh | sh
hexu start && hexu status
```

Then open `hexu-ui` (`open -a hexu` on macOS). The setup wizard detects installed coding tools or imports existing sign-ins.

### Windows x64

Download `hexu-installer-windows-x64.exe` from [`hexuai/hexu` Releases](https://github.com/hexuai/hexu/releases) for guided setup (SHA-256 verified installs, Start Menu shortcut, and `PATH`), or download `hexu-windows-x64.exe` from [`hexuai/hexu-cli` Releases](https://github.com/hexuai/hexu-cli/releases) and run `hexu install`.

### Service management

Keep `hexu-server` running across reboots:

- `hexu service install`: register the user service (`hexu.service` on Linux, LaunchAgent on macOS, Scheduled Task on Windows) without stopping a running daemon.
- `hexu service status` / `hexu service remove`: inspect or remove the registered user service.
- `hexu start` / `stop` / `restart` / `reload`: control the local server directly ([CLI and remote hosts](docs/user/cli-and-hosts.md)).

### Connect to an existing host

`hexu-ui` connects to local or remote `hexu-server` hosts, custom [backends](docs/reference/backends.md), or an existing Paseo daemon without migration. State lives in `~/.hexu` (`~/.hexu/server/paseo` and `~/.paseo` are one folder, for drop-in interoperability). Preview `hexu migrate --dry-run` before switching an existing installation; see [Getting started](docs/user/getting-started.md).

## Repositories

| Component | Repository | Role |
| --- | --- | --- |
| **`hexu-ui`** | [`hexuai/hexu-ui`](https://github.com/hexuai/hexu-ui) | Native Rust desktop app (`egui`, `wgpu`, `libghostty-vt`; zero Electron/WebView), plus mobile and web targets. |
| **`hexu` CLI** | [`hexuai/hexu-cli`](https://github.com/hexuai/hexu-cli) | Standalone Rust CLI (`install`, `update`, `service`, `doctor`, SSH tunnels, skills). |
| **`hexu-installer`** | [`hexuai/hexu` Releases](https://github.com/hexuai/hexu/releases) | Native Windows x64 GUI installer ([source](installer/)). |
| **`hexu-server`** | [`hexuai/hexu-server`](https://github.com/hexuai/hexu-server) | Standalone Tokio gateway, backend supervision, and self-extracting server bundle. |
| **Plugins & skills** | [`hexuai/hexu`](https://github.com/hexuai/hexu) | Bundled extensions (Manager, Computer Use, Sortie, Visual Ask, Parquet recorder, Subscriptions, Aliases, Cleanup, Daybreak, YOLO), shared skills, and umbrella docs. |
| **`hexu-paseo` backend** | [`hexuai/hexu-paseo`](https://github.com/hexuai/hexu-paseo) | First supported backend, bundled and supervised as a sibling process by `hexu-server`. |

See [Architecture](docs/architecture.md) for the process model, backend boundary, and wire transport.

## Plugins

Author plugins once for **Hexu** (`hexu-ui` + `hexu-server`) and **upstream Paseo** (desktop, mobile, and web), or target **DSH**, **Headless Manager**, and experimental **WASM ABI v1** hosts.

- **Manifest metadata:** Ship [`paseo-plugin.json`](docs/guides/external-plugins.md#repository-layout) for two-way Hexu and upstream Paseo compatibility (stock Paseo ignores additive Hexu fields such as `managerSummary`, `managerActions`, and `wasm`), or `hexu-plugin.json` for Hexu-only packages; if both files exist, they must match identically or discovery fails closed. Follow the [metadata quality checklist](docs/guides/writing-plugins.md#plugin-metadata-quality-checklist) (`id`, `requirements.paseo`, verified `media`, explicit RPC `permissions`, and `context.paseo`).
- **Authoring and examples:** Follow [Write and ship a plugin](docs/guides/writing-plugins.md), [Recipe: Adding a plugin](docs/cookbook/adding-a-plugin.md), and the [plugin examples gallery](examples/plugins/README.md) across Native Hexu, Paseo React Native, Dual-Client, DSH, Headless Manager, and WASM ABI v1 adapters.
- **Contracts and community registry:** Check the [plugin interface](docs/reference/plugin-interface.md), [read-only summary contract](docs/reference/plugin-summaries.md), and [repository installation guide](docs/guides/external-plugins.md). Submit audited community plugins to [`hexuai/hexu-plugins`](https://github.com/hexuai/hexu-plugins).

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
| [Getting started](docs/user/getting-started.md) | Install, setup wizard, connecting hosts, and side-by-side trials. |
| [Migration guide](docs/migration.md) | Upgrade from Paseo or TurboPaseo to standalone Hexu with zero data loss and rollback safety. |
| [Architecture](docs/architecture.md) | Gateway and backend process model, transports, and repository ownership. |
| [Development](docs/development.md) | Building from source with `gust` + `sortie`, test commands, and CI/releases. |
| [Writing plugins](docs/guides/writing-plugins.md) | Cross-host plugin authoring for Hexu, upstream Paseo, DSH, Headless Manager, and WASM ABI v1. |
| [Glossary](docs/glossary.md) | Authoritative naming across `hexu`, `hexu-ui`, `hexu-server`, `hexu-installer`, and `hexu-paseo`. |
| [Roadmap](docs/roadmap.md) | Planned milestones across UI, Computer Use, and the gateway. |
| [Release tracks](docs/releases/releases.md) | Independent CLI, UI, and server releases. |
| [Repository rules](AGENTS.md) | Contributor invariants for docs, Rust UI hot paths, wire compatibility, and tooling. |
