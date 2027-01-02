# hexu documentation

[Website](https://hexu.ai/) · [Plugin Shop](https://hexu.ai/plugins/) · [Architecture atlas](https://hexu.ai/architecture/) · [Host trace](https://hexu.ai/architecture/hosts.html) · [Quickstart](../README.md#quickstart)

[User guides](#user-guides) · [Architecture and subsystems](#architecture-and-subsystems) · [Development and cookbooks](#development-and-cookbooks) · [Roadmap and reference](#roadmap-and-reference)

## User guides

- [Getting started](user/getting-started.md) · Install on Linux (shell or static musl GUI installer), macOS, or Windows, run setup, connect or try side by side
- [Migration guide](migration.md) · Upgrade from Paseo or TurboPaseo to standalone Hexu on Linux, macOS, or Windows, including backups, service cutover, and rollback
- [Desktop app (`hexu-ui`)](user/desktop-app.md) · Workspaces, Connectors, Agent Profiler, Workspace Hive & Arena, unified Tasks Kanban, splits, Computer Use, Manager, and themes
- [Mobile apps](user/mobile.md) · Pair a phone or enter a direct WebSocket address
- [CLI and remote hosts](user/cli-and-hosts.md) · Services, warm-handover restarts, SSH, pairing, terminals, events, limits, and mounts
- [Plugins](user/plugins.md) · Bundled plugins, 5-language WASM Plugin Shop (`hexuai/hexu-plugins`), and repository installation
- [Skills](user/skills.md) · Manage local `SKILL.md` directories

Stable references for `hexu.ai`:

- [Full desktop app reference](guides/hexu-ui.md)
- [Daemon and CLI reference including migration, limits, XFS, and scripting](guides/daemon.md)
- [Repository plugin installation](guides/external-plugins.md)
- [Model pricing, reasoning effort, and rate updates](guides/model-usage.md)
- [Web client (experimental)](https://github.com/hexuai/hexu-ui/blob/main/web/README.md)

## Architecture and subsystems

- [Architecture](architecture.md) · 1.0 Tokio gateway, warm handover, boundaries, transports, `hexu-core`, and release ownership
- [`hexu-ui` backend contract](reference/backends.md) · Features and adapters
- [Paseo backend compatibility](reference/paseo-compatibility.md) · v1 JSON, TP3, mobile, capabilities, and shared storage
- [Plugin interface](reference/plugin-interface.md) · Client adapters, synchronous UI, and Manager safeguards
- [Plugin summary contract](reference/plugin-summaries.md) · Read-only, sanitized `manager_plugin_summaries` and fallbacks
- [Manager website parity](reference/manager-website-parity.md) · Supported and excluded actions
- [Interchangeable agent daemons](research/daemon-adapters.md) · Proposed host operations and adapters beyond 1.0

### Bundled plugins and integrations

Standalone community plugins such as `devtools` (`maci0/hexu-plugin-devtools`) and `sortie` (`maci0/hexu-plugin-sortie`) are distributed through the [Plugin Shop](https://github.com/hexuai/hexu-plugins) rather than bundled.

- [Manager](../plugins/manager/README.md) · Pinned workspace assistant, voice commands, Inbox triage, Memory, and UI actions
- [Autoresearch](../plugins/autoresearch/README.md) · Scientific experiment dashboard with `hexu.ui.elements@1` charts, Pareto analysis, and SVG/CSV/JSONL export
- [Computer Use (`cua-driver`)](../plugins/cua-driver/README.md) · Host and container desktop streaming (DMA-BUF/SHM, TailRemote, VNC)
- [Visual Ask](../plugins/visual-ask/README.md) · Interactive native visual widgets and `chart` specs for coding agents
- [Kanban](../plugins/kanban/README.md) · Workspace work cards integrated with the native Tasks Kanban board
- [Engineering Records](../plugins/records/README.md) · Workspace ADRs, RFCs, PRDs, and reports with cross-store search
- [Forge](../plugins/forge/README.md) · Pull request and merge request inbox workflow
- [Approval Advisor](../plugins/approval-advisor/README.md) · Risk-scored review hints for agent approval requests
- [Agent Freeze](../plugins/agent-freeze/README.md) · Experimental rootless CRIU / `smolvm` suspend-to-disk helper
- [Parquet recorder (disabled by default)](../plugins/parquet/README.md) · Local NDJSON-to-Parquet event recording
- [Shared Board (disabled by default)](../plugins/shared-board/README.md) · Experimental cross-host board over Tailcat
- [On-demand MCP proxy](../scripts/mcp-on-demand/README.md) · Blender and SolidCraft on Linux

## Development and cookbooks

- [Development](development.md) · Prerequisites, distributed builds, tests, and CI
- [Documentation standard](documentation-standard.md) · Audience-first structure, prose rules, single-owner policy, and `scripts/check-docs.py`
- [Release notes standard](release-notes-standard.md) · Required sections, verified SHA-256 table, and release template
- [Repository rules](../AGENTS.md) · Documentation, 1 ms frame budget, protocol, and tests
- [Recipe: Adding a plugin](cookbook/adding-a-plugin.md) · Native or dual-client
- [Recipe: Adding a backend](cookbook/adding-a-backend.md) · Managed process or client adapter
- [Recipe: Releasing and CI](cookbook/releasing-and-ci.md) · Publish CLI, desktop, unified package, and server releases

Maintainer references:

- [Write and ship a plugin](guides/writing-plugins.md) · [Plugin examples gallery](../examples/plugins/README.md) · [Plugin UI skill](https://github.com/hexuai/hexu-ui/blob/main/skills/hexu-ui-plugin/SKILL.md)
- [Porting `hexu-paseo` to Porffor](guides/porffor-port.md#build-from-source)
- [Porffor patches pointer](guides/porffor-patches.md) (canonical owner: [`hexu-server/docs/porffor-patches.md`](https://github.com/hexuai/hexu-server/blob/main/docs/porffor-patches.md))
- [Release tracks and checklist](releases/releases.md) · [Linux packaging](https://github.com/hexuai/hexu-ui/blob/main/linux/README.md) · [macOS builds](https://github.com/hexuai/hexu-ui/blob/main/macos/README.md)

## Roadmap and reference

- [Glossary](glossary.md) · Canonical names and paths
- [Roadmap](roadmap.md) · Spellcheck, WebRTC, switching, backends, and cloud

### Performance and benchmarks

Use the [performance log](performance/performance.md) for measurements, rejected changes, and [raw benchmarks](performance/benchmarks/).

- [Desktop (`hexu-ui`)](performance/performance-hexu-ui.md)
- [Native Porffor runtime](performance/performance-runtime.md)
- [Network and wire protocol (JSON, TP3, Zstd, and SHM)](performance/performance-network.md)
- [Picker and web timing](research/picker-performance.md) · [Transcription](research/transcription-benchmark.md) · [SQLite vs Turso](research/turso-vs-sqlite.md)

### Research notes

Historical findings and proposals. For current behavior, see [user guides](#user-guides) and [architecture](architecture.md).

- [Adaptive probabilistic prefetch model](research/adaptive-prefetch-model.md)
- [Build and release latency](research/99-percent-build-speedup.md) (critical paths and the 99% target)
- [WASM server plugins](research/wasm-server-plugin-poc.md) (Rust and C)
- [Atomicity audit](research/atomicity-audit.md) · [Agent microVMs](research/agent-microvms.md) · [Agent suspension](research/agent-suspend-research.md)
- [Dictation context biasing](research/dictation-context-biasing.md) · [Dictation research](research/dictation-research.md) · [Dictation roadmap](research/dictation-roadmap.md)
- [Portable Wasm plugin screens](research/wasm-plugin-poc.md)
- [Porffor research](research/porffor-research.md) · [Porffor roadmap](research/porffor-roadmap.md) · [Port history](research/porffor-history.md) · [Porffor upstream](research/porffor-upstream.md)
- [Secrets Vault](research/secrets-vault.md) · [SpacetimeDB research](research/spacetimedb.md) · [Upstream issues](research/upstream.md) · [Ideas](research/ideas.md)
- [`hexu-ui` cycle reduction handoff](research/hexu-ui-cycle-reduction-handoff.md) · [`hexu-ui` interaction catalog](research/hexu-ui-interaction-catalog.md) · [`hexu-ui` roadmap pointer](research/hexu-ui-roadmap.md)
- [Vellum research](research/vellum/README.md): [evidence](research/vellum/evidence.md), [history](research/vellum/history.md), [naming](research/vellum/naming.md), [sync](research/vellum/sync.md), [ui](research/vellum/ui.md), [probe](research/vellum/probe/README.md), [native probe](research/vellum/probe/native/README.md) ([bounded](research/vellum/probe/native/bounded.md), [sqlite](research/vellum/probe/native/sqlite.md), [workload](research/vellum/probe/native/workload.md))
- [Images](images/): [logo](images/logo.png), [screenshots](images/screenshots/), [charts](images/charts/)
