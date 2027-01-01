# hexu documentation

[Website](https://hexu.ai/) · [Architecture atlas](https://hexu.ai/architecture/) · [Host trace](https://hexu.ai/architecture/hosts.html) · [Quickstart](../README.md#quickstart)

[User guides](#user-guides) · [Architecture and subsystems](#architecture-and-subsystems) · [Development and cookbooks](#development-and-cookbooks) · [Roadmap and reference](#roadmap-and-reference)

## User guides

Task-oriented guides for installing, running, and customizing hexu.

| Guide | What it covers |
| --- | --- |
| [Getting started](user/getting-started.md) | Linux/macOS `install.sh`, Windows `hexu-installer-windows-x64.exe`, setup wizard, connecting existing backends, and side-by-side trials. |
| [Migration guide](migration.md) | Step-by-step upgrade from Paseo or TurboPaseo to standalone Hexu on Linux, macOS, and Windows with backups, service cutover, and rollback. |
| [Desktop app (`hexu-ui`)](user/desktop-app.md) | Workspaces, split panes, Desktop/CUA tab (local SHM/DMA-BUF, remote TailRemote, binary VNC), Manager, Hive, Arena, themes, mobile and web clients. |
| [CLI and remote hosts](user/cli-and-hosts.md) | `hexu` lifecycle, `hexu service`, `hexu ssh`, `hexu pair`, `hexu term` / `hexu events`, resource limits, and Linux mount containment. |
| [Plugins](user/plugins.md) | Discovering and installing repository plugins in Settings or CLI, plus the bundled plugins table. |
| [Skills](user/skills.md) | Installing, updating, and removing local `SKILL.md` directories via `hexu skills` and **Settings → Skills**. |

Deep reference guides (stable links used by `hexu.ai`):

- [Full desktop app reference](guides/hexu-ui.md): every screen, shortcut, setting, ambient view, and troubleshooting step
- [Full daemon and CLI reference](guides/daemon.md): installation layout, shared home, switching/migrating from Paseo or TurboPaseo, limits, XFS worktrees, and scripting schema
- [Repository plugin installation](guides/external-plugins.md): source URL syntax, discovery rules, manifests, and Manager actions
- [Model and reasoning usage](guides/model-usage.md): pricing table, effort hints, and refreshing rate tables
- [Mobile client](https://github.com/maci0/hexu-ui/blob/main/mobile/README.md) · [Web client (experimental)](https://github.com/maci0/hexu-ui/blob/main/web/README.md)

## Architecture and subsystems

| Document | Scope |
| --- | --- |
| [Architecture](architecture.md) | 1.0 Tokio gateway, process and client backend boundaries, transports, and release ownership. |
| [`hexu-ui` backend contract](reference/backends.md) | Client-side `Backend` trait, feature negotiation, and adapter requirements. |
| [Paseo backend compatibility](reference/paseo-compatibility.md) | Wire negotiation (v1 JSON / TP3), daemon capabilities, upstream Paseo / mobile interop, and shared `~/.hexu/paseo` storage. |
| [Plugin interface](reference/plugin-interface.md) | Client adapters (`hexu/plugin`, Paseo React Native, DSH), synchronous UI runs, and Manager action safety limits. |
| [Plugin summary contract](reference/plugin-summaries.md) | Read-only sanitized `manager_plugin_summaries` contract and fallback table. |
| [Manager website parity](reference/manager-website-parity.md) | Action coverage and exclusions for Manager tools. |
| [Interchangeable agent daemons](research/daemon-adapters.md) | Research on future host operations and adapters beyond the 1.0 gateway. |

### Bundled plugins and integrations

- [Computer Use (`cua-driver`)](../plugins/cua-driver/README.md): host/container desktop control, local DMA-BUF/SHM, optional external TailRemote, and binary VNC
- [Manager](../plugins/manager/README.md): pinned assistant, voice commands, Memory, resource history, MicroVMs, and layout actions
- [Sortie](../plugins/sortie/README.md): remote VM sessions, live resource stats, saved logs, and workspace sync/shell
- [Visual Ask](../plugins/visual-ask/README.md): interactive native visual widgets for coding agents
- [Parquet recorder](../plugins/parquet/README.md): local Parquet event recorder for DuckDB/Polars/Spark (disabled by default)
- [On-demand MCP proxy](../scripts/mcp-on-demand/README.md): Linux Blender/SolidCraft proxy

## Development and cookbooks

| Document | Scope |
| --- | --- |
| [Development](development.md) | Prerequisites, fast builds/tests with `gust` + `sortie`, Makefile/Cargo/Bun commands, testing invariants, and CI summary. |
| [Repository rules](../AGENTS.md) | Normative rules for docs, Rust UI hot paths (1 ms frame budget), wire format evolution, and tests. |
| [Recipe: Adding a plugin](cookbook/adding-a-plugin.md) | Scaffold, link, compile, and test a native or dual-client plugin. |
| [Recipe: Adding a backend](cookbook/adding-a-backend.md) | Integrate a managed process behind `hexu-server` or a protocol adapter in `hexu-ui`. |
| [Recipe: Releasing and CI](cookbook/releasing-and-ci.md) | Publishing `hexu-v*`, `hexu-ui-v*`, and `hexu-server-v*` releases. |

Maintainer deep dives:

- [Write and ship a plugin](guides/writing-plugins.md) · [Plugin examples gallery](../examples/plugins/README.md) · [Plugin UI skill](https://github.com/maci0/hexu-ui/blob/main/skills/hexu-ui-plugin/SKILL.md)
- [Porting `hexu-paseo` to Porffor](guides/porffor-port.md#build-from-source): building the Porffor backend, replay checks, upstream test suite, and native plugins
- [Porffor patches](guides/porffor-patches.md): active compiler and dependency patches, reproducers, and upstream PR rules
- [Release tracks and checklist](releases/releases.md) · [Linux packaging](https://github.com/maci0/hexu-ui/blob/main/linux/README.md) · [macOS builds](https://github.com/maci0/hexu-ui/blob/main/macos/README.md)

## Roadmap and reference

| Document | Scope |
| --- | --- |
| [Glossary](glossary.md) | Authoritative naming (`hexu`, `hexu-ui`, `hexu-server`, `hexu-paseo`, `hexu-installer`, `hexu-cloud`) and paths. |
| [Roadmap](roadmap.md) | Spellcheck/autocorrect, clean-room native WebRTC CUA streamer, symmetric `hexu switch`, future backends and `hexu-cloud`. |

### Performance and benchmarks

Use the [performance log](performance/performance.md) for measurements, rejected changes, and [raw benchmarks](performance/benchmarks/).

- [Desktop (`hexu-ui`)](performance/performance-hexu-ui.md): Electron vs `hexu-ui`, frame latency, scaling, flamegraphs
- [Native Porffor runtime](performance/performance-runtime.md): the native backend vs Node.js, PTY, SQLite, and speech
- [Network and wire protocol](performance/performance-network.md): JSON vs TP3 payloads, Zstd/Dict-Zstd, local SHM
- [Picker and web timing](research/picker-performance.md) · [Transcription](research/transcription-benchmark.md) · [SQLite vs Turso](research/turso-vs-sqlite.md)

### Research notes

Point-in-time investigations and proposals (see User guides and Architecture above for current behavior):

- [WASM server plugins](research/wasm-server-plugin-poc.md) · Rust and C examples, shared UI contract, limits and measurements
- [Atomicity audit](research/atomicity-audit.md) · [Agent microVMs](research/agent-microvms.md) · [Agent suspension](research/agent-suspend-research.md)
- [Dictation context biasing](research/dictation-context-biasing.md) · [Dictation research](research/dictation-research.md) · [Dictation roadmap](research/dictation-roadmap.md)
- [Portable Wasm plugin screens](research/wasm-plugin-poc.md)
- [Porffor research](research/porffor-research.md) · [Porffor roadmap](research/porffor-roadmap.md) · [Port history](research/porffor-history.md) · [Porffor upstream](research/porffor-upstream.md)
- [Secrets Vault](research/secrets-vault.md) · [SpacetimeDB research](research/spacetimedb.md) · [Upstream issues](research/upstream.md) · [Ideas](research/ideas.md)
- [`hexu-ui` cycle reduction handoff](research/hexu-ui-cycle-reduction-handoff.md) · [`hexu-ui` interaction catalog](research/hexu-ui-interaction-catalog.md) · [`hexu-ui` roadmap pointer](research/hexu-ui-roadmap.md)
- [Vellum research](research/vellum/README.md): [evidence](research/vellum/evidence.md), [history](research/vellum/history.md), [naming](research/vellum/naming.md), [sync](research/vellum/sync.md), [ui](research/vellum/ui.md), [probe](research/vellum/probe/README.md), [native probe](research/vellum/probe/native/README.md) ([bounded](research/vellum/probe/native/bounded.md), [sqlite](research/vellum/probe/native/sqlite.md), [workload](research/vellum/probe/native/workload.md))
- [Images](images/): [logo](images/logo.png), [screenshots](images/screenshots/), [charts](images/charts/)
