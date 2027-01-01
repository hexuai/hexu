# TurboPaseo documentation

[Interactive tour](https://maci0.github.io/turbopaseo/) · [Architecture atlas](https://maci0.github.io/turbopaseo/architecture/) · [Printable diagrams](research/daemon-atlas/architecture.pdf) · [Quickstart](../README.md#quickstart)

[Getting started](#getting-started) · [TPUI](#using-tpui) · [Daemon and CLI](#native-daemon-and-cli) · [Plugins](#plugins-and-integrations) · [Performance](#performance-and-benchmarks) · [Research](#architecture-and-research) · [Releases](#releases-and-maintainer-guides)

## Getting started

Choose the path matching what you already run.

| Starting point | Next step |
| --- | --- |
| Existing Paseo | [Install TPUI](guides/tpui.md#install-or-build), [connect](guides/tpui.md#connect-to-a-daemon), [compare runtimes](guides/tpui.md#daemon-compatibility) |
| Fresh start | [Setup wizard](guides/tpui.md#setup-wizard) (local daemon + tool) or [shell install](guides/daemon.md#installation) |
| Try native daemon | [Separate trial](guides/daemon.md#side-by-side-trial), then [migrate from Paseo or Paseo Bun](guides/daemon.md#migrate-from-paseo-or-paseo-bun) |
| Updating | [Release tracks](releases/releases.md#release-tracks), [independent updates](guides/daemon.md#updates-and-rollback) |
| iOS or Android | [Pair, direct connect or build mobile client](../native/tpui/mobile/README.md) |

## Using TPUI

Use the [desktop guide](guides/tpui.md) for setup and shortcuts, or [search Settings](guides/tpui.md#find-a-setting).

- [Launch profiles](guides/tpui.md#agent-profiles), [accounts](guides/tpui.md#subscriptions), [import sessions](guides/tpui.md#importing-sessions)
- [Find workspaces](guides/tpui.md#finding-a-workspace), [review turns](guides/tpui.md#agents-and-changes), [Sweep](guides/tpui.md#sweep)
- [Split/maximize panes](guides/tpui.md#terminals-and-browser-tabs), [terminal search](guides/tpui.md#terminal-controls), [ports and uploads](guides/tpui.md#remote-terminals)
- [Manager](guides/tpui.md#manager), [schedules](guides/tpui.md#schedules), [workspace board](guides/tpui.md#workspace-board)
- [Agent Arena](guides/tpui.md#agent-arena), [Hive](guides/tpui.md#hive)
- [Model/reasoning usage](guides/model-usage.md): prices, effort hints, [recorded usage](guides/tpui.md#statistics), [budgets](guides/tpui.md#budgets-and-voice)
- [Processes/cleanup](guides/tpui.md#resources-and-cleanup), [crash reports](guides/tpui.md#bug-reports)
- [Dictation](guides/tpui.md#budgets-and-voice), [notifications/shortcuts](guides/tpui.md#find-a-setting), [themes/Zen](guides/tpui.md#appearance-and-motion), [ambient/Vibe mode](guides/tpui.md#ambient-views)

## Native daemon and CLI

Manage the native service with `tp` ([daemon guide](guides/daemon.md)) or from [TPUI](guides/tpui.md#local-daemon-control).

- [Commands](guides/daemon.md#commands) (start, reload, restart) · [diagnostics](guides/daemon.md#diagnostics)
- [SSH hosts](guides/daemon.md#connect-over-ssh-tp-ssh) · [persistent terminals/events](guides/daemon.md#scriptable-terminals-and-events)
- [Memory/CPU limits](guides/daemon.md#memory-and-cpu-limits), [workspace containment](guides/daemon.md#per-workspace-containment), [Linux disk I/O](guides/daemon.md#automatic-disk-io-limits-on-linux)
- [Temp/cache storage](guides/daemon.md#temporary-filesystem) · [XFS worktrees](guides/daemon.md#worktrees-on-xfs)
- [Scripts/agents](guides/daemon.md#scripts-and-agents): output formats, schema

## Plugins and integrations

Configure [bundled plugins](guides/daemon.md#bundled-plugins) on the daemon or [discovery/updates](guides/tpui.md#plugins-and-yolo-mode) and [Daybreak/YOLO](guides/tpui.md#plugin-controls) in TPUI.

- [Computer Use](../plugins/cua-driver/README.md): local/container desktop
- [Manager](../plugins/paseo-manager/README.md): pinned assistant, voice, preferences, [plugin summaries](reference/plugin-summaries.md), [website feature coverage](reference/manager-website-parity.md)
- [Sortie](../plugins/sortie/README.md): VM sessions, logs, live resources
- [Visual Ask](../plugins/paseo-visual-ask/README.md): interactive native visual widgets for coding agents
- [Parquet recorder](../plugins-optional/paseo-parquet/README.md): agent and workspace events in local files (optional, not bundled)
- [MCP proxy](../scripts/mcp-on-demand/README.md): on-demand Blender/SolidCraft (Linux)
- [Skills](guides/tpui.md#skills) · [plugin UI guide](../native/tpui/skills/tpui-plugin/SKILL.md)
- [Plugin interface](reference/plugin-interface.md): what TPUI runs, adapters, Manager actions, [examples](../examples/plugins/README.md)
- [Node-less server plugins](guides/porffor-port.md#external-plugins-without-nodejs): compiler, cache

## Performance and benchmarks

Use the [performance log](performance/performance.md) for measurements, rejected changes, and [benchmarks](performance/benchmarks/).

- [Desktop](performance/performance-tpui.md): Electron vs TPUI, latency, flamegraphs
- [Daemon](performance/performance-runtime.md): Porffor vs Node.js
- [Network and wire protocol](performance/performance-network.md)
- [Picker/web timing](research/picker-performance.md): split/mention benchmarks, profiles
- [Transcription](research/transcription-benchmark.md): latency, noise, accuracy
- [SQLite/libSQL/Turso](research/turso-vs-sqlite.md): queries, contention, scaling

## Architecture and research

- [Daemon adapters and plugin boundaries](research/daemon-adapters.md)

[TPUI backends](reference/backends.md) describes how TPUI connects to an agent server and how to add another kind.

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
- [TPUI cycle reduction handoff](research/tpui-cycle-reduction-handoff.md): GPU/CPU micro-probes, checkpoint results, continuation plan
- [TPUI user interaction catalog](research/tpui-ui-interaction-catalog.md): exhaustive inventory of TPUI screens, shortcuts, overlays, and widgets
- [Vellum research](research/vellum/README.md): [evidence](research/vellum/evidence.md), [history](research/vellum/history.md), [naming](research/vellum/naming.md), [sync](research/vellum/sync.md), [ui](research/vellum/ui.md), [probe](research/vellum/probe/README.md), [native probe](research/vellum/probe/native/README.md) ([bounded](research/vellum/probe/native/bounded.md), [sqlite](research/vellum/probe/native/sqlite.md), [workload](research/vellum/probe/native/workload.md))
- [Upstream projects](research/upstream.md): reported/verified issues, fixes
- [Ideas](research/ideas.md): unscheduled proposals

## Releases and maintainer guides

Download [published releases](https://github.com/maci0/turbopaseo/releases) or use these references to build and verify.

- [Porffor port](guides/porffor-port.md#build-from-source): build, replay CLI, upstream tests
- [Porffor patches](guides/porffor-patches.md): active patches, rationale, PR rules
- [Release checklist](releases/releases.md): verify, tag, recover macOS assets
- [Linux packaging](../native/tpui/linux/README.md) · [macOS builds](../native/tpui/macos/README.md)
- [Rate table refresh](guides/model-usage.md#refresh-the-api-table): picker prices
- [Site assets](images/): [logo](images/logo.png), [screenshots](images/screenshots/), [charts](images/charts/), [test badge](badges/upstream-paseo-tests.json)
