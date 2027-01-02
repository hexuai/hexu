# Plugins

Plugins add daemon RPCs, agent tools, Manager actions, and native `hexu-ui` screens. **Review source before enabling. Non-WASM daemon plugins inherit daemon permissions.**

## Plugin Shop (`hexuai/hexu-plugins`)

Browse SHA-pinned, screenshot-verified, security-audited community and standalone plugins at [hexu.ai/plugins](https://hexu.ai/plugins/) ([registry source](https://github.com/hexuai/hexu-plugins)). The Plugin Shop supports both TypeScript plugins and sandboxed ABI v1 WebAssembly plugins authored in **5 languages**: Rust, Go (TinyGo), Zig, C, and AssemblyScript.

Standalone plugins that live in the Plugin Shop (not bundled in `hexu-server`) include:
- **`devtools`** (`maci0/hexu-plugin-devtools`): opt-in debugger and evaluation kernels
- **`sortie`** (`maci0/hexu-plugin-sortie`): remote Sortie VM sessions, live telemetry, sync, and shell
- **WASM showcase plugins:** `feynman` (Rust), `gauntlet` and `chatjimmy` (Go/TinyGo), `loopback-llm` (Zig), `loop` (C), and `ponytail` (AssemblyScript)

Install from the Plugin Shop with a one-click `hexu://plugin/install/<owner>/<slug>` link (opens an in-app review and confirmation dialog in `hexu-ui`) or from the CLI:

```sh
hexu plugin add <owner>/<slug>
```

## Install plugins from a repository or folder

### Desktop (`hexu-ui`)

[Discover and inspect plugins](../guides/external-plugins.md#desktop) under **Settings > Plugins > Add from repo / folder**. Choose **Install** to copy or **Link** for development. The **Plugins** view also reports each plugin's context footprint (tools and prompt injection size).

### CLI (`hexu plugin` and `hexu plugins validate`)

Follow the [CLI walkthrough](../guides/external-plugins.md#cli) to discover, install, reload, or remove plugins, and run [`hexu plugins validate`](https://github.com/hexuai/hexu-cli/blob/main/docs/user/plugin-validation.md) before installing or in CI.

See [Git sources, manifests, and Manager actions](../guides/external-plugins.md#source-reference).

## Bundled plugins

[`hexu install`](../guides/daemon.md#bundled-plugins) seeds fresh or managed homes. Existing upstream Paseo homes require `hexu migrate` or `hexu plugins sync`.

- [`manager`](../../plugins/manager/README.md) (enabled): Pinned workspace assistant, voice commands, Memory, layout/schedule/MicroVM actions
- [`autoresearch`](../../plugins/autoresearch/README.md) (enabled): Scientific experiment dashboard powered by `hexu.ui.elements@1` with Hero KPI strip, trajectory curves (EMA, frontier, baseline), Pareto scatter, waterfall, histogram, multi-run overlay, and SVG/CSV/JSONL export
- [`cua-driver`](../../plugins/cua-driver/README.md) (enabled): Host and container Computer Use (`Desktop` tab) with DMA-BUF/SHM, TailRemote, and VNC
- [`visual-ask`](../../plugins/visual-ask/README.md) (enabled): Interactive native visual widgets and scientific `chart` specs for coding agents
- [`kanban`](../../plugins/kanban/README.md) (enabled): Workspace work cards, exclusive claims, dependencies, and cost tracking integrated with the native Tasks Kanban board
- [`records`](../../plugins/records/README.md) (enabled): Workspace ADRs, RFCs, PRDs, and reports with cross-store search
- [`forge`](../../plugins/forge/README.md) (enabled): Pull request and merge request inbox workflow
- [`approval-advisor`](../../plugins/approval-advisor/README.md) (enabled): Risk-scored review hints for agent approval requests
- [`agent-freeze`](../../plugins/agent-freeze/README.md) (disabled): Experimental rootless CRIU / `smolvm` suspend-to-disk helper
- [`parquet`](../../plugins/parquet/README.md) (disabled): Local Parquet event recorder for DuckDB/Polars/Spark (stores full transcripts)
- [`shared-board`](../../plugins/shared-board/README.md) (disabled): Experimental cross-host sharing over Tailcat (treats remote posts as untrusted)
- [`subscriptions`](../guides/hexu-ui.md#subscriptions) (enabled): Multi-account quota tracking, failover, and per-agent account switching
- [`alias`](../guides/hexu-ui.md#plugin-controls) (enabled): Custom `/slash` command shortcuts
- [`cleanup`](../guides/hexu-ui.md#resources-and-cleanup) (enabled): Idle subagent, workspace, and worktree cleanup
- [`daybreak`](../guides/hexu-ui.md#plugin-controls) (enabled if eligible key found): Hardware-key-gated workflow mode
- [`yolo`](../guides/hexu-ui.md#plugin-controls) (enabled, unarmed): Time-boxed auto-approval mode (`/yolo`)

## Authoring plugins

[Build a plugin](../cookbook/adding-a-plugin.md) with [`index.hexu.tsx`, typed settings, and Manager actions](../guides/writing-plugins.md), or target the ABI v1 WASM server/UI interface documented in [`hexu-server`](https://github.com/hexuai/hexu-server/blob/main/docs/architecture.md#wasm-server-plugin-host).
