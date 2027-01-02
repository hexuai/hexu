# Plugins

Plugins add daemon RPCs, agent tools, Manager actions and native `hexu-ui` screens. **Review source before enabling. Plugins inherit daemon permissions.**

## Install plugins from a repository or folder

### Desktop (`hexu-ui`)

[Discover and inspect plugins](../guides/external-plugins.md#desktop) under **Settings → Plugins → Add from repo / folder**. Choose **Install** to copy or **Link** for development.

### CLI (`hexu plugin`)

Follow the [CLI walkthrough](../guides/external-plugins.md#cli) to install a plugin and choose when to enable it.

See [Git sources, manifests and Manager actions](../guides/external-plugins.md#source-reference).

## Bundled plugins

[`hexu install`](../guides/daemon.md#bundled-plugins) seeds fresh or managed homes. Existing upstream Paseo homes require `hexu migrate` or `hexu plugins sync`.

- [`manager`](../../plugins/manager/README.md) (enabled) Pinned workspace assistant, voice commands, Memory, layout/schedule/MicroVM actions
- [`cua-driver`](../../plugins/cua-driver/README.md) (enabled) Host and container Computer Use (`Desktop` tab) with DMA-BUF/SHM, TailRemote, and VNC
- [`sortie`](../../plugins/sortie/README.md) (enabled if `sortie` on `PATH`) Remote Sortie VM sessions, live CPU/RAM/disk/net stats, saved logs, sync/shell
- [`visual-ask`](../../plugins/visual-ask/README.md) (enabled) Interactive native visual widgets for coding agents
- [`parquet`](../../plugins/parquet/README.md) (disabled) Local Parquet event recorder for DuckDB/Polars/Spark (stores full transcripts)
- [`kanban`](../../plugins/kanban/README.md) Workspace cards, exclusive claims, dependencies and cost tracking
- [`records`](../../plugins/records/README.md) Workspace ADRs, RFCs, PRDs and reports with cross-store search
- [`shared-board`](../../plugins/shared-board/README.md) (disabled) EXPERIMENTAL & POTENTIALLY DANGEROUS. Share untrusted workspace or project text by Tailcat ID
- [`subscriptions`](../guides/hexu-ui.md#subscriptions) (enabled) Multi-account quota tracking, failover, and per-agent account switching
- [`alias`](../guides/hexu-ui.md#plugin-controls) (enabled) Custom `/slash` command shortcuts
- [`cleanup`](../guides/hexu-ui.md#resources-and-cleanup) (enabled) Idle subagent, workspace, and worktree cleanup
- [`daybreak`](../guides/hexu-ui.md#plugin-controls) (enabled if eligible key found) Hardware-key-gated workflow mode
- [`yolo`](../guides/hexu-ui.md#plugin-controls) (enabled, unarmed) Time-boxed auto-approval mode (`/yolo`)

## Authoring plugins

[Build a plugin](../cookbook/adding-a-plugin.md) with [`index.hexu.tsx`, typed settings and Manager actions](../guides/writing-plugins.md).
