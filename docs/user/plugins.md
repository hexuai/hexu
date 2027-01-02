# Plugins

Plugins add daemon RPCs, agent tools, Manager actions and native `hexu-ui` screens. **Review source before enabling. Plugins inherit daemon permissions.**

## Install plugins from a repository or folder

### Desktop (`hexu-ui`)

[Discover and inspect plugins](../guides/external-plugins.md#desktop) under **Settings → Plugins → Add from repo / folder**. Choose **Install** to copy or **Link** for development.

### CLI (`hexu plugin`)

Follow the [CLI walkthrough](../guides/external-plugins.md#cli). Installs default to disabled. Use `--enable` to activate at next daemon start.

See [Git sources, manifests and Manager actions](../guides/external-plugins.md#source-reference).

## Bundled plugins

[`hexu install`](../guides/daemon.md#bundled-plugins) seeds fresh or managed homes. Existing upstream Paseo homes require `hexu migrate` or `hexu plugins sync`.

- [`manager`](../../plugins/manager/README.md) (enabled) Pinned workspace assistant, voice commands, Memory, layout/schedule/MicroVM actions
- [`cua-driver`](../../plugins/cua-driver/README.md) (enabled) Host and container Computer Use (`Desktop` tab) with DMA-BUF/SHM, TailRemote, and VNC
- [`sortie`](../../plugins/sortie/README.md) (enabled if `sortie` on `PATH`) Remote Sortie VM sessions, live CPU/RAM/disk/net stats, saved logs, sync/shell
- [`visual-ask`](../../plugins/visual-ask/README.md) (enabled) Interactive native visual widgets for coding agents
- [`parquet`](../../plugins/parquet/README.md) (disabled) Local Parquet event recorder for DuckDB/Polars/Spark (stores full transcripts)
- [`shared-board`](../../plugins/shared-board/README.md) opens in the desktop Board tab. The native helper shares untrusted text over Tailcat after explicit consent.
- [`subscriptions`](../guides/hexu-ui.md#subscriptions) (enabled) Multi-account quota tracking, failover, and per-agent account switching
- [`alias`](../guides/hexu-ui.md#plugin-controls) (enabled) Custom `/slash` command shortcuts
- [`cleanup`](../guides/hexu-ui.md#resources-and-cleanup) (enabled) Idle subagent, workspace, and worktree cleanup
- [`daybreak`](../guides/hexu-ui.md#plugin-controls) (enabled if eligible key found) Hardware-key-gated workflow mode
- [`yolo`](../guides/hexu-ui.md#plugin-controls) (enabled, unarmed) Time-boxed auto-approval mode (`/yolo`)

## Authoring plugins

Plugins packaged with `paseo-plugin.json` and `index.client.tsx` (or dual `index.hexu.tsx` + `index.client.tsx`) work across both Hexu and upstream Paseo clients, while native `index.hexu.tsx`, DSH, headless `managerActions`, and experimental WASM ABI v1 plugins run on Hexu hosts. See [Hexu and the Paseo backend](../reference/paseo-compatibility.md#plugins-cli-and-storage) for host boundaries.

- [Recipe: Adding a plugin](../cookbook/adding-a-plugin.md) · Scaffold, link, and validate a new plugin
- [Write and ship a plugin](../guides/writing-plugins.md) · Adapter decision table, [metadata quality checklist](../guides/writing-plugins.md#plugin-metadata-quality-checklist), [cross-host compatibility rules](../guides/writing-plugins.md#cross-host-compatibility-rules), and [testing matrix](../guides/writing-plugins.md#cross-host-testing-matrix)
- [Repository layout and manifests](../guides/external-plugins.md#repository-layout) · `paseo-plugin.json` vs `hexu-plugin.json`, discovery rules, and packaging
