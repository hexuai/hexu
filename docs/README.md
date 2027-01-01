# hexu documentation

[Interactive tour](https://hexu.ai/) · [Architecture atlas](https://hexu.ai/architecture/) · [Printable diagrams](research/daemon-atlas/architecture.pdf) · [Quickstart](../README.md#quickstart)

[Getting started](#getting-started) · [Desktop app](#using-hexu) · [Daemon and CLI](#native-daemon-and-cli) · [Plugins](#plugins-and-integrations) · [Performance](#performance-and-benchmarks) · [Research](#architecture-and-research) · [Releases](#releases-and-maintainer-guides)

## Getting started

Choose the path matching what you already run.

| Starting point | Next step |
| --- | --- |
| Existing Paseo | [Install hexu](guides/hexu-ui.md#install-or-build), [connect](guides/hexu-ui.md#connect-to-a-daemon), [compare runtimes](guides/hexu-ui.md#daemon-compatibility) |
| Fresh start | [Setup wizard](guides/hexu-ui.md#setup-wizard) (local daemon + tool) or [shell install](guides/daemon.md#installation) |
| Try native daemon | [Separate trial](guides/daemon.md#side-by-side-trial), then [migrate from Paseo or Paseo Bun](guides/daemon.md#migrate-from-paseo-or-paseo-bun) |
| Updating | [Release tracks](releases/releases.md#release-tracks), [independent updates](guides/daemon.md#updates-and-rollback) |
| iOS or Android | [Pair, direct connect or build mobile client](../native/hexu-ui/mobile/README.md) |

## Using hexu

Use the [desktop guide](guides/hexu-ui.md) for setup and shortcuts, or [search Settings](guides/hexu-ui.md#find-a-setting).

- [Launch profiles](guides/hexu-ui.md#agent-profiles), [accounts](guides/hexu-ui.md#subscriptions), [import sessions](guides/hexu-ui.md#importing-sessions)
- [Find workspaces](guides/hexu-ui.md#finding-a-workspace), [review turns](guides/hexu-ui.md#agents-and-changes), [Sweep](guides/hexu-ui.md#sweep)
- [Split/maximize panes](guides/hexu-ui.md#terminals-and-browser-tabs), [terminal search](guides/hexu-ui.md#terminal-controls), [ports and uploads](guides/hexu-ui.md#remote-terminals)
- [Manager](guides/hexu-ui.md#manager), [schedules](guides/hexu-ui.md#schedules), [workspace board](guides/hexu-ui.md#workspace-board)
- [Agent Arena](guides/hexu-ui.md#agent-arena), [Hive](guides/hexu-ui.md#hive)
- [Model/reasoning usage](guides/model-usage.md): prices, effort hints, [recorded usage](guides/hexu-ui.md#statistics), [budgets](guides/hexu-ui.md#budgets-and-voice)
- [Processes/cleanup](guides/hexu-ui.md#resources-and-cleanup), [crash reports](guides/hexu-ui.md#bug-reports)
- [Dictation](guides/hexu-ui.md#budgets-and-voice), [notifications/shortcuts](guides/hexu-ui.md#find-a-setting), [themes/Zen](guides/hexu-ui.md#appearance-and-motion), [ambient/Vibe Mode](guides/hexu-ui.md#ambient-views)

## Native daemon and CLI

Manage the native service with `hexu` ([daemon guide](guides/daemon.md)) or from [the app](guides/hexu-ui.md#local-daemon-control).

[hexu and Paseo compatibility](reference/paseo-compatibility.md) compares desktop, web, and mobile connections, plugin support, and storage.

- [Commands](guides/daemon.md#commands) (start, reload, restart) · [diagnostics](guides/daemon.md#diagnostics)
- [SSH hosts](guides/daemon.md#connect-over-ssh-hexu-ssh) · [persistent terminals/events](guides/daemon.md#scriptable-terminals-and-events)
- [Memory/CPU limits](guides/daemon.md#memory-and-cpu-limits), [workspace containment](guides/daemon.md#per-workspace-containment), [Linux disk I/O](guides/daemon.md#automatic-disk-io-limits-on-linux)
- [Temp/cache storage](guides/daemon.md#temporary-filesystem) · [XFS worktrees](guides/daemon.md#worktrees-on-xfs)
- [Scripts/agents](guides/daemon.md#scripts-and-agents): output formats, schema

## Plugins and integrations

Configure [bundled plugins](guides/daemon.md#bundled-plugins) on the daemon or [discovery/updates](guides/hexu-ui.md#plugins-and-yolo-mode) and [Daybreak/YOLO](guides/hexu-ui.md#plugin-controls) in hexu.

- [Write and ship a plugin](guides/writing-plugins.md): first install, adapter selection, Manager actions, and tests
- [Install from a repository or folder](guides/external-plugins.md) with Settings, the CLI or Manager
- [Computer Use](../plugins/cua-driver/README.md): local/container desktop
- [Manager](../plugins/paseo-manager/README.md): pinned assistant, voice, preferences, [plugin summaries](reference/plugin-summaries.md), [website feature coverage](reference/manager-website-parity.md)
- [Sortie](../plugins/sortie/README.md): VM sessions, logs, live resources
- [Visual Ask](../plugins/paseo-visual-ask/README.md): interactive native visual widgets for coding agents
- [Parquet recorder](../plugins-optional/paseo-parquet/README.md): agent and workspace events in local files (optional, not bundled)
- [MCP proxy](../scripts/mcp-on-demand/README.md): on-demand Blender/SolidCraft (Linux)
- [Skills](guides/hexu-ui.md#skills) · [plugin UI guide](../native/hexu-ui/skills/hexu-ui-plugin/SKILL.md)
- [Plugin interface](reference/plugin-interface.md): what hexu runs, adapters, Manager actions, [examples](../examples/plugins/README.md)
- [Node-less server plugins](guides/porffor-port.md#external-plugins-without-nodejs): compiler, cache

## Performance and benchmarks

Use the [performance log](performance/performance.md) for measurements, rejected changes, and [benchmarks](performance/benchmarks/).

- [Desktop](performance/performance-hexu-ui.md): Electron vs hexu, latency, flamegraphs
- [Daemon](performance/performance-runtime.md): Porffor vs Node.js
- [Network and wire protocol](performance/performance-network.md)
- [Picker/web timing](research/picker-performance.md): split/mention benchmarks, profiles
- [Transcription](research/transcription-benchmark.md): latency, noise, accuracy
- [SQLite/libSQL/Turso](research/turso-vs-sqlite.md): queries, contention, scaling

## Architecture and research

- [Daemon adapters and plugin boundaries](research/daemon-adapters.md)

[`hexu-ui` backends](reference/backends.md) describes how the app connects to an agent server and how to add another kind.

Findings/proposals for specific revisions; see guides above for current behavior.

- [Atomicity audit](research/atomicity-audit.md): failures, recovery, fixes
- [Agent microVMs](research/agent-microvms.md): isolation, one-shot, RAM preservation
- [Agent suspension](research/agent-suspend-research.md): restart vs reboot preservation
- [Dictation context biasing](research/dictation-context-biasing.md): zero-I/O context extraction, phonetic rescoring, before/after benchmark
- [Dictation research](research/dictation-research.md): delay, errors
- [Dictation roadmap](research/dictation-roadmap.md): recording-to-prediction experiments
- [Porffor research](research/porffor-research.md): compilation, tradeoffs, early data
- [Porffor roadmap](research/porffor-roadmap.md): priorities, acceptance criteria
- [Port history](research/porffor-history.md): patches, rebases, past tests
- [Porffor upstream](research/porffor-upstream.md): fixes, reproducers, submission rules
- [Secrets Vault](research/secrets-vault.md): paused proposal for zero-exposure secret use and local proxy pickup scope
- [SpacetimeDB research](research/spacetimedb.md): shared state and sync brief
- [`hexu-ui` roadmap](research/hexu-ui-roadmap.md): planned desktop UI features, including text input spellcheck and autocorrect
- [`hexu-ui` cycle reduction handoff](research/hexu-ui-cycle-reduction-handoff.md): GPU/CPU micro-probes, checkpoint results, continuation plan
- [`hexu-ui` user interaction catalog](research/hexu-ui-interaction-catalog.md): exhaustive inventory of `hexu-ui` screens, shortcuts, overlays, and widgets
- [Vellum research](research/vellum/README.md): [evidence](research/vellum/evidence.md), [history](research/vellum/history.md), [naming](research/vellum/naming.md), [sync](research/vellum/sync.md), [ui](research/vellum/ui.md), [probe](research/vellum/probe/README.md), [native probe](research/vellum/probe/native/README.md) ([bounded](research/vellum/probe/native/bounded.md), [sqlite](research/vellum/probe/native/sqlite.md), [workload](research/vellum/probe/native/workload.md))
- [Upstream projects](research/upstream.md): reported/verified issues, fixes
- [Ideas](research/ideas.md): unscheduled proposals

## Releases and maintainer guides

Download [published releases](https://github.com/maci0/hexu/releases) or use these references to build and verify.

- [Porffor port](guides/porffor-port.md#build-from-source): build, replay CLI, upstream tests
- [Porffor patches](guides/porffor-patches.md): active patches, rationale, PR rules
- [Release checklist](releases/releases.md): verify, tag, recover macOS assets
- [Linux packaging](../native/hexu-ui/linux/README.md) · [macOS builds](../native/hexu-ui/macos/README.md)
- [Rate table refresh](guides/model-usage.md#refresh-the-api-table): picker prices
- [Images](images/): [logo](images/logo.png), [screenshots](images/screenshots/), [charts](images/charts/), [test badge](badges/upstream-paseo-tests.json)
