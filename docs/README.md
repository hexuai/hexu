# TurboPaseo documentation

[Interactive tour](https://maci0.github.io/turbopaseo/) · [Quickstart](../README.md#quickstart)

[Getting started](#getting-started) · [TPUI](#using-tpui) · [Daemon and CLI](#native-daemon-and-cli) · [Plugins](#plugins-and-integrations) · [Performance](#performance-and-benchmarks) · [Research](#architecture-and-research) · [Releases](#releases-and-maintainer-guides)

## Getting started

| Starting point | Next step |
| --- | --- |
| Existing Paseo | [Install TPUI](guides/tpui.md#install-or-build), [connect](guides/tpui.md#connect-to-a-daemon), [compare runtimes](guides/tpui.md#daemon-compatibility) |
| Fresh start | [Setup wizard](guides/tpui.md#setup-wizard) (local daemon + tool) or [shell install](guides/daemon.md#installation) |
| Try native daemon | [Separate trial](guides/daemon.md#side-by-side-trial), then [migrate](guides/daemon.md#migrate-from-paseo-or-paseo-bun) |
| Updating | [Release tracks](releases/releases.md#release-tracks), [independent updates](guides/daemon.md#updates-and-rollback) |
| iOS or Android | [Mobile client](../native/tpui/mobile/README.md) (pair, direct connect, build) |

## Using TPUI

[Desktop guide](guides/tpui.md) · [Search Settings](guides/tpui.md#find-a-setting)

- [Profiles](guides/tpui.md#agent-profiles), [accounts](guides/tpui.md#subscriptions), [import sessions](guides/tpui.md#importing-sessions), [workspaces](guides/tpui.md#finding-a-workspace), [turns](guides/tpui.md#agents-and-changes), [Sweep](guides/tpui.md#sweep)
- [Split/maximize panes](guides/tpui.md#terminals-and-browser-tabs), [terminal search](guides/tpui.md#terminal-controls), [ports/uploads](guides/tpui.md#remote-terminals), [Manager](guides/tpui.md#manager), [schedules](guides/tpui.md#schedules), [board](guides/tpui.md#workspace-board)
- [Arena](guides/tpui.md#agent-arena), [Spydr](guides/tpui.md#spydr), [model/reasoning usage](guides/model-usage.md) ([recorded](guides/tpui.md#statistics), [budgets](guides/tpui.md#budgets-and-voice))
- [Processes/cleanup](guides/tpui.md#resources-and-cleanup), [crash reports](guides/tpui.md#bug-reports), [dictation](guides/tpui.md#budgets-and-voice), [notifications/shortcuts](guides/tpui.md#find-a-setting), [themes/Zen](guides/tpui.md#appearance-and-motion), [ambient/Vibe](guides/tpui.md#ambient-views)

## Native daemon and CLI

Manage via `tp` ([daemon guide](guides/daemon.md)) or [TPUI](guides/tpui.md#local-daemon-control):
- [Commands](guides/daemon.md#commands) · [diagnostics](guides/daemon.md#diagnostics) · [SSH hosts](guides/daemon.md#connect-over-ssh-tp-ssh) · [terminals/events](guides/daemon.md#scriptable-terminals-and-events)
- [Memory/CPU limits](guides/daemon.md#memory-and-cpu-limits) · [workspace containment](guides/daemon.md#per-workspace-containment) · [Linux disk I/O](guides/daemon.md#automatic-disk-io-limits-on-linux) · [temp/cache](guides/daemon.md#temporary-filesystem) · [XFS worktrees](guides/daemon.md#worktrees-on-xfs) · [scripts/agents](guides/daemon.md#scripts-and-agents)

## Plugins and integrations

[Bundled plugins](guides/daemon.md#bundled-plugins) · [TPUI discovery/updates](guides/tpui.md#plugins-and-yolo-mode) · [Daybreak/YOLO](guides/tpui.md#plugin-controls)

- [Computer Use](../plugins/cua-driver/README.md) · [Manager](../plugins/paseo-manager/README.md) ([summaries](reference/plugin-summaries.md), [website parity](reference/manager-website-parity.md)) · [Sortie](../plugins/sortie/README.md) · [Visual Ask](../plugins/paseo-visual-ask/README.md)
- [Parquet recorder](../plugins-optional/paseo-parquet/README.md) (optional, unbundled) · [MCP proxy](../scripts/mcp-on-demand/README.md) (Linux Blender/SolidCraft)
- [Skills](guides/tpui.md#skills) · [plugin UI guide](../native/tpui/skills/tpui-plugin/SKILL.md) · [plugin interface](reference/plugin-interface.md) ([examples](../examples/plugins/README.md)) · [Node-less server plugins](guides/porffor-port.md#external-plugins-without-nodejs)

## Performance and benchmarks

[Performance log](performance/performance.md) · [benchmarks](performance/benchmarks/)
- [Desktop](performance/performance-tpui.md) · [Daemon](performance/performance-runtime.md) · [Network/wire](performance/performance-network.md) · [Pickers/web](research/picker-performance.md) · [Transcription](research/transcription-benchmark.md) · [SQLite/libSQL/Turso](research/turso-vs-sqlite.md)

## Architecture and research

[TPUI backends](reference/backends.md) (server connection contract and adding a backend). Below are revision-specific findings/proposals (see guides for current behavior):
- [Atomicity audit](research/atomicity-audit.md) · [Agent microVMs](research/agent-microvms.md) · [Agent suspension](research/agent-suspend-research.md)
- [Dictation research](research/dictation-research.md) · [Dictation roadmap](research/dictation-roadmap.md)
- [Porffor research](research/porffor-research.md) · [roadmap](research/porffor-roadmap.md) · [history](research/porffor-history.md) · [upstream](research/porffor-upstream.md)
- [Secrets Vault](research/secrets-vault.md) (paused: zero-exposure secret use and local proxy pickup) · [SpacetimeDB](research/spacetimedb.md) · [Upstream projects](research/upstream.md) · [Ideas](research/ideas.md) (unscheduled)
- [Vellum](research/vellum/README.md): [evidence](research/vellum/evidence.md), [history](research/vellum/history.md), [naming](research/vellum/naming.md), [sync](research/vellum/sync.md), [ui](research/vellum/ui.md), [probe](research/vellum/probe/README.md), [native probe](research/vellum/probe/native/README.md) ([bounded](research/vellum/probe/native/bounded.md), [sqlite](research/vellum/probe/native/sqlite.md), [workload](research/vellum/probe/native/workload.md))

## Releases and maintainer guides

[Published releases](https://github.com/maci0/turbopaseo/releases) · [Release checklist](releases/releases.md)
- [Porffor port](guides/porffor-port.md#build-from-source) · [Porffor patches](guides/porffor-patches.md) · [Linux packaging](../native/tpui/linux/README.md) · [macOS builds](../native/tpui/macos/README.md) · [Rate table refresh](guides/model-usage.md#refresh-the-api-table)
- [Site assets](images/): [logo](images/logo.png), [screenshots](images/screenshots/), [charts](images/charts/), [test badge](badges/upstream-paseo-tests.json)
