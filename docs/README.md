# hexu documentation

[Website](https://hexu.ai/) · [Architecture atlas](https://hexu.ai/architecture/) · [Host trace](https://hexu.ai/architecture/hosts.html) · [Quickstart](../README.md#quickstart)

[User guides](#user-guides) · [Architecture and subsystems](#architecture-and-subsystems) · [Development and cookbooks](#development-and-cookbooks) · [Plugin authoring](#plugin-authoring) · [Roadmap and reference](#roadmap-and-reference)

## User guides

- [Getting started](user/getting-started.md) · Install, set up, connect or try side by side
- [Migration guide](migration.md) · Upgrade from Paseo or TurboPaseo to standalone Hexu on Linux, macOS or Windows, including backups, service cutover and rollback
- [Desktop app (`hexu-ui`)](user/desktop-app.md) · Workspaces, splits, Computer Use, Manager, Hive, Arena, themes, mobile and web
- [CLI and remote hosts](user/cli-and-hosts.md) · Services, SSH, pairing, terminals, events, limits and mounts
- [Plugins](user/plugins.md) · Install via Settings or CLI, check bundled defaults
- [Skills](user/skills.md) · Manage local `SKILL.md` directories

Stable references for `hexu.ai`

- [Full desktop app reference](guides/hexu-ui.md)
- [Daemon and CLI reference including migration, limits, XFS and scripting](guides/daemon.md)
- [Repository plugin installation](guides/external-plugins.md)
- [Model pricing, reasoning effort and rate updates](guides/model-usage.md)
- [Mobile client](https://github.com/hexuai/hexu-ui/blob/main/mobile/README.md) · [Web client (experimental)](https://github.com/hexuai/hexu-ui/blob/main/web/README.md)

## Architecture and subsystems

- [Architecture](architecture.md) · 1.0 Tokio gateway, boundaries, transports and release ownership
- [`hexu-ui` backend contract](reference/backends.md) · Features and adapters
- [Paseo backend compatibility](reference/paseo-compatibility.md) · v1 JSON, TP3, mobile, capabilities and shared storage
- [Plugin interface](reference/plugin-interface.md) · Dual-compatible manifests, client adapters (Hexu, Paseo, DSH, Headless Manager, WASM ABI v1), synchronous UI, and Manager safeguards
- [Plugin summary contract](reference/plugin-summaries.md) · Read-only, sanitized headless `manager.summary` / `manager_plugin_summaries` and fallbacks
- [Manager website parity](reference/manager-website-parity.md) · Supported and excluded actions
- [Interchangeable agent daemons](research/daemon-adapters.md) · Proposed host operations and adapters beyond 1.0

### Bundled plugins and integrations

- [Computer Use (`cua-driver`)](../plugins/cua-driver/README.md)
- [Manager](../plugins/manager/README.md)
- [Sortie VM sessions](../plugins/sortie/README.md)
- [Visual Ask widgets](../plugins/visual-ask/README.md)
- [Parquet recorder (disabled by default)](../plugins/parquet/README.md)
- [On-demand MCP proxy](../scripts/mcp-on-demand/README.md) · Blender and SolidCraft on Linux

## Development and cookbooks

- [Development](development.md) · Prerequisites, distributed builds, tests and CI
- [Repository rules](../AGENTS.md) · Documentation, 1 ms frame budget, protocol and tests
- [Recipe: Adding a plugin](cookbook/adding-a-plugin.md) · Cross-host scaffold, linking, and validation (Hexu, upstream Paseo, DSH, Headless Manager, WASM ABI v1)
- [Recipe: Adding a backend](cookbook/adding-a-backend.md) · Managed process or client adapter
- [Recipe: Releasing and CI](cookbook/releasing-and-ci.md) · Publish CLI, desktop and server releases

### Plugin authoring

Build plugins compatible with both Hexu and upstream Paseo (desktop, mobile, and web), or target DSH, Headless Manager, and experimental WASM ABI v1 hosts. Ship `paseo-plugin.json` for two-way Hexu and upstream Paseo compatibility (or `hexu-plugin.json` for Hexu-only packages; dual manifests must match identically or discovery fails closed), and submit audited community plugins to [`hexuai/hexu-plugins`](https://github.com/hexuai/hexu-plugins).

- [Write and ship a plugin](guides/writing-plugins.md) · Adapter decision table, [metadata quality checklist](guides/writing-plugins.md#plugin-metadata-quality-checklist), [cross-host compatibility rules](guides/writing-plugins.md#cross-host-compatibility-rules), and testing matrix
- [Repository layout and manifests](guides/external-plugins.md#repository-layout) · `paseo-plugin.json` vs `hexu-plugin.json`, discovery rules, CLI/Desktop install, and Manager actions
- [Plugin interface](reference/plugin-interface.md) · Dual-compatible manifest specification, client adapters, and Manager safeguards
- [Plugin summary contract](reference/plugin-summaries.md) · Read-only, sanitized headless `manager.summary` contract and fallbacks
- [Plugin examples gallery](../examples/plugins/README.md) · 14 runnable examples across Native Hexu, Paseo React Native, Dual-Client, DSH, Headless Manager, and WASM ABI v1
- [Plugin UI skill](https://github.com/hexuai/hexu-ui/blob/main/skills/hexu-ui-plugin/SKILL.md) · `hexu-ui` component and slot guidelines

Maintainer references

- [Porting `hexu-paseo` to Porffor](guides/porffor-port.md#build-from-source)
- [Porffor patches](guides/porffor-patches.md)
- [Release tracks and checklist](releases/releases.md) · [Linux packaging](https://github.com/hexuai/hexu-ui/blob/main/linux/README.md) · [macOS builds](https://github.com/hexuai/hexu-ui/blob/main/macos/README.md)

## Roadmap and reference

- [Glossary](glossary.md) · Canonical names and paths
- [Roadmap](roadmap.md) · Spellcheck, WebRTC, switching, backends and cloud

### Performance and benchmarks

Use the [performance log](performance/performance.md) for measurements, rejected changes, and [raw benchmarks](performance/benchmarks/).

- [Desktop (`hexu-ui`)](performance/performance-hexu-ui.md)
- [Native Porffor runtime](performance/performance-runtime.md)
- [Network and wire protocol (JSON, TP3, Zstd and SHM)](performance/performance-network.md)
- [Picker and web timing](research/picker-performance.md) · [Transcription](research/transcription-benchmark.md) · [SQLite vs Turso](research/turso-vs-sqlite.md)

### Research notes

Historical findings and proposals. For current behavior, see [user guides](#user-guides) and [architecture](architecture.md).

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
