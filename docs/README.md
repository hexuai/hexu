# TurboPaseo documentation

[Take the interactive tour](https://maci0.github.io/turbopaseo/) or use the [quickstart](../README.md#quickstart) to open your first workspace.

[Getting started](#getting-started) · [TPUI](#using-tpui) · [Daemon and CLI](#native-daemon-and-cli) · [Plugins](#plugins-and-integrations) · [Performance](#performance-and-benchmarks) · [Research](#architecture-and-research) · [Releases](#releases-and-maintainer-guides)

## Getting started

Choose the path that matches what you already run.

| Starting point | Next step |
| --- | --- |
| I already run Paseo | [Install TPUI alone](guides/tpui.md#install-or-build), [connect to the daemon](guides/tpui.md#connect-to-a-daemon) and [compare runtimes](guides/tpui.md#daemon-compatibility). |
| I’m starting from scratch | [Run the setup wizard](guides/tpui.md#setup-wizard) to install a local daemon and a coding tool, or [install from the shell](guides/daemon.md#installation). |
| I want to try the native daemon | [Run a separate trial](guides/daemon.md#side-by-side-trial) before [migrating from Paseo or Paseo Bun](guides/daemon.md#migrate-from-paseo-or-paseo-bun). |
| I’m updating | [Check the release tracks](releases/releases.md#release-tracks) and [update the UI, daemon or launcher independently](guides/daemon.md#updates-and-rollback). |
| I use iOS or Android | [Pair a phone, connect directly or build the mobile client](../native/tpui/mobile/README.md). |

## Using TPUI

Use the [desktop guide](guides/tpui.md) for setup and keyboard shortcuts, or [search Settings](guides/tpui.md#find-a-setting) for a specific control.

- [Reuse a launch profile](guides/tpui.md#agent-profiles), [choose an account](guides/tpui.md#subscriptions) or [import sessions](guides/tpui.md#importing-sessions).
- [Find a workspace](guides/tpui.md#finding-a-workspace), [review a turn](guides/tpui.md#agents-and-changes) or [sort quiet workspaces with Sweep](guides/tpui.md#sweep).
- [Split and maximize panes](guides/tpui.md#terminals-and-browser-tabs), [search terminal output](guides/tpui.md#terminal-controls) or [forward ports and upload files](guides/tpui.md#remote-terminals).
- [Triage with Manager](guides/tpui.md#manager), [schedule work](guides/tpui.md#schedules) or [post to the workspace board](guides/tpui.md#workspace-board).
- [Compare answers in Agent arena](guides/tpui.md#agent-arena) or [divide work with Spydr](guides/tpui.md#spydr).
- [Model and reasoning usage](guides/model-usage.md). Interpret picker prices and effort hints, then check [recorded usage](guides/tpui.md#statistics) or [set a budget](guides/tpui.md#budgets-and-voice).
- [Inspect processes and clean up](guides/tpui.md#resources-and-cleanup) or [report a crash](guides/tpui.md#bug-reports).
- [Configure dictation](guides/tpui.md#budgets-and-voice), [notifications and shortcuts](guides/tpui.md#find-a-setting), [themes and Zen mode](guides/tpui.md#appearance-and-motion) or [ambient views including Vibe mode](guides/tpui.md#ambient-views).

## Native daemon and CLI

Use the [daemon guide](guides/daemon.md) to run the native service with `tp` or [manage it from TPUI](guides/tpui.md#local-daemon-control).

- [Command reference](guides/daemon.md#commands). Start, reload or restart the daemon and [diagnose connection problems](guides/daemon.md#diagnostics).
- [SSH connections](guides/daemon.md#connect-over-ssh-tp-ssh). Register a remote host, [control persistent terminals and stream events](guides/daemon.md#scriptable-terminals-and-events).
- [Resource limits](guides/daemon.md#memory-and-cpu-limits). Cap the daemon, [contain individual workspaces](guides/daemon.md#per-workspace-containment) or [limit disk I/O](guides/daemon.md#automatic-disk-io-limits-on-linux).
- [Storage](guides/daemon.md#temporary-filesystem). Configure temporary files, caches and [worktree locations](guides/daemon.md#worktrees-on-xfs).
- [Scripts and agents](guides/daemon.md#scripts-and-agents). Select an output format and inspect the command schema.

## Plugins and integrations

Start with [bundled plugins](guides/daemon.md#bundled-plugins) for the daemon or [plugin settings](guides/tpui.md#plugins-and-yolo-mode) for discovery, updates, [Daybreak and YOLO mode](guides/tpui.md#plugin-controls).

- [Computer Use](../plugins/cua-driver/README.md). Prepare the host and take control of a local or container desktop.
- [Manager](../plugins/paseo-manager/README.md). Pin the assistant, use voice commands and manage its saved preferences.
- [Sortie](../plugins/sortie/README.md). Browse VM sessions, logs and live resource use.
- [On-demand MCP proxy](../scripts/mcp-on-demand/README.md). Start Blender and SolidCraft servers on demand on Linux.
- [Skills](guides/tpui.md#skills). Install skills locally or on the daemon, including the [plugin UI adaptation guide](../native/tpui/skills/tpui-plugin/SKILL.md).
- [Server plugins without Node.js](guides/porffor-port.md#external-plugins-without-nodejs). Check compiler requirements and cache behavior.

## Performance and benchmarks

Use the [performance log](performance/performance.md) to find measurements by feature, rejected changes and links to [benchmark files](performance/benchmarks/).

- [Desktop performance](performance/performance-tpui.md). Compare Electron and TPUI, inspect frame latency and open CPU flamegraphs.
- [Daemon performance](performance/performance-runtime.md). Compare Porffor and Node.js startup, requests, memory and terminal throughput.
- [Picker and web timing](research/picker-performance.md). Reproduce the split and mention benchmarks and inspect profiles.
- [Transcription benchmark](research/transcription-benchmark.md). Compare speech engines by latency, noise tolerance and accuracy.
- [SQLite, libSQL and Turso](research/turso-vs-sqlite.md). Check query compatibility, contention and scaling results.

## Architecture and research

These studies record findings and proposals for specific revisions. Use the guides above for current behavior.

- [Atomicity audit](research/atomicity-audit.md). Trace failed actions, recovery requirements and proposed fixes across repositories.
- [Agent microVMs](research/agent-microvms.md). Compare local and remote isolation, try a one-shot job and check which runtimes preserve RAM.
- [Agent suspension](research/agent-suspend-research.md). Compare restart recovery with ways to preserve processes across a reboot.
- [Dictation research](research/dictation-research.md). Find sources of delay and recognition errors.
- [Dictation roadmap](research/dictation-roadmap.md). Follow the proposed experiments from recording to prediction.
- [Porffor research](research/porffor-research.md). Understand compilation, runtime tradeoffs and early measurements.
- [Porffor roadmap](research/porffor-roadmap.md). Find experiment priorities and acceptance criteria.
- [Port history](research/porffor-history.md). Look up compiler patch decisions, Paseo rebases and past test results.
- [Porffor upstream candidates](research/porffor-upstream.md). Find compiler fixes, reproducers and submission constraints.
- [Paseo and other upstream projects](research/upstream.md). Check which issues and fixes were reported or verified.
- [Ideas](research/ideas.md). Browse unscheduled proposals for comparisons, recovery and verification.

## Releases and maintainer guides

Download [published releases](https://github.com/maci0/turbopaseo/releases) or use these references to build and verify a release.

- [Porffor port](guides/porffor-port.md#build-from-source). Build from the pinned sources, replay the CLI and run the upstream tests.
- [Porffor patches](guides/porffor-patches.md). Reference active compiler, runtime and dependency patches, why each is needed and upstream PR rules.
- [Release checklist](releases/releases.md). Verify platform builds, tag a release and recover missing macOS assets.
- [Linux packaging](../native/tpui/linux/README.md) and [macOS builds](../native/tpui/macos/README.md). Build and test the desktop packages.
- [Rate table refresh](guides/model-usage.md#refresh-the-api-table). Regenerate and review model picker prices.
- [Site assets](images/). Find the [logo](images/logo.png), [screenshots](images/screenshots/), [charts](images/charts/) and [test badge](badges/upstream-paseo-tests.json).
