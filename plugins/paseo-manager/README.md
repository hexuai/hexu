# Paseo Manager Plugin

Persistent, pinnable Manager assistant for TurboPaseo and Paseo with full workspace, Sortie, plugin, settings, and live TPUI awareness plus persistent preference memory.

## Features

- **Enabled and Pinned by Default:** `tp` seeds `paseo-manager` enabled by default. TPUI pins the Manager chat row in the sticky non-scrolling header at the top of both the left sidebar and the vertical side-tab rail across all views (unpinnable from the row context menu, sidebar menu, or Settings -> Sidebar). Shift-click or use the context menu to open Manager beside any view in a split pane.
- **Custom Manager Name:** Give the Manager any custom name (default `Manager`, e.g. `Jarvis` or `Alfred`) by right-clicking the pinned row (`Rename...`), editing **Settings -> Sidebar -> Manager name**, or asking the Manager (`manager_set_name` / `manager.set_name`). Persists across restarts and updates the agent title, sidebar/side-tab row, and voice dictation prompt.
- **Global Voice Dictation (`Cmd+Space` / `Alt+Space`):** Hold `Cmd+Space` on macOS or `Alt+Space` on Linux and Windows from anywhere in TPUI to open a centered "Ask Manager" voice prompt and send requests straight to the Manager agent.
- **Persistent State & Memory + Right-Side Memory Viewer:** Stores durable agent/pin/name state (`state.json`) and bounded user preference memory (`memory.json`, up to 200 entries) using atomic `0600` temp-file + rename writes in the plugin data directory. Opening the Manager chat auto-focuses the right-side **Memory** Explorer tab with fact/word/byte stats, live updates on every memory revision, inline editing, adding, confirmed deletion, error rollback, and a **Compress** button that instructs the Manager to tighten all saved facts without losing semantic meaning.
- **Full Contextual, Inbox & Spydr Awareness:** `manager.context.snapshot` aggregates workspaces, projects, agents, subagents, Inbox/Working/Waiting queues, live Spydr runs and settings, terminals, schedules, installed plugins, Sortie sessions, host health, saved memories, and live TPUI UI state. `manager.inbox.list` and `manager.inbox.action` inspect and triage the Inbox (jump to next attention item, expand/collapse Inbox and Working sections, mark reviewed/read, archive finished items safely, and respond to explicitly requested permissions or questions). `manager.spydr.list` and `manager.spydr.action` inspect and control Spydr (open Spydr on a fuzzy-resolved workspace, launch runs with prompt/depth/workers/merge/model/preset options and optional `dryRun`, inspect tasks, pause/resume/stop/retry/approve/reject/delete runs, open task agent chats, update settings, apply model presets, and switch Web/Tree view modes). `manager.agents.search` finds past conversations by title, workspace, or recency.
- **Settings Guide & Live RTS Radar Pings:** `manager.settings.guide` searches TurboPaseo, Paseo, and Sortie settings, config keys, CLI commands, and shortcuts. Navigating to a setting scrolls it into view and emits a concentric RTS-style radar ping (`PingMode::Locate`, static highlight when Settings -> Motion is off). Performed UI actions (such as pinning a workspace, collapsing a sidebar section, or toggling a plugin) emit a subtle radar ping only when the target control is already inside the viewport (`PingMode::Subtle`).
- **Safe Control, Bulk Agent Operations & UI Bridge:** `manager.agents.detach`, `manager.agents.bulk_action`, `manager.workspaces.action`, `manager.agents.manage`, `manager.schedules.action`, `manager.plugins.set_enabled`, `manager.ui.action`, and `manager.sortie.action` let the Manager resolve workspaces by fuzzy name/ID (with disambiguation), detach single/parent/workspace subagents, archive finished agents, cancel running agents, manage workspaces and schedules, change common TPUI settings, manage split panes/tabs/Quick Terminal/Built-in Browser/CUA/port forwarding, toggle plugins, and launch or manage Sortie VMs with confirmation and Manager self-protection guardrails.

## RPC Surface

- `manager.status`, `manager.ensure_agent`, `manager.set_pinned`, `manager.set_name`
- `manager.memory.remember`, `manager.memory.recall`, `manager.memory.list`, `manager.memory.forget`
- `manager.context.snapshot`, `manager.settings.guide`, `manager.agents.search`
- `manager.inbox.list`, `manager.inbox.action`
- `manager.spydr.list`, `manager.spydr.action`
- `manager.agents.detach`, `manager.agents.bulk_action`, `manager.agents.manage`
- `manager.workspaces.action`, `manager.schedules.action`
- `manager.ui_state.update`, `manager.ui.action`, `manager.ui.actions.poll`, `manager.ui.actions.watch`
- `manager.plugins.set_enabled`
- `manager.sortie.sessions`, `manager.sortie.profiles`, `manager.sortie.action`
