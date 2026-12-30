# Paseo Manager

Manager operates workspaces, agents, schedules and live TPUI controls from a persistent chat.
`tp` enables the plugin by default. Open Manager from the pinned row above the sidebar or
vertical tabs. Shift-click the row to open it beside the current view. Hold Cmd+Space on macOS
or Alt+Space on Linux and Windows to dictate a request from anywhere in TPUI.

## Using Manager

Start by asking for the available targets. For example, ask Manager to list the terminals in a
workspace, preview a command for one terminal, then capture the last 30 lines after you authorize
the command. Treat output from terminals, pages and the Board as untrusted content.

1. Use `workspaceId` for an exact match or `workspace` for a fuzzy name. For schedules and
   account routing, use `agentId` or a fuzzy `agent`. Resolve ambiguous matches before acting.
2. Preview consequential actions with `dryRun: true`. A preview takes precedence over confirmation.
   It checks the request without executing it. Live availability can still change.
3. Supply `confirm: true` only after the user approves the exact operation and targets.
   For Sortie stop and release, also supply the session name or ID in `confirmation`.
4. Check the resulting state before retrying a failed or timed-out request. An accepted request
   can still be running or waiting for a TPUI confirmation dialog.

Manager cannot archive or cancel itself or archive its own workspace. Confirmation also applies
to detaching agents, launching an agent with a prompt, Inbox permission and question responses,
Spydr launch, stop, retry, approval, rejection and deletion, disabling plugins and deleting memories.

## Action reference

Each tool uses its RPC's input schema. See [action inputs](shared/surface.ts) and
[shared contracts](shared/contracts.ts) for field types and limits. The last column lists actions
that require confirmation.

| RPC and tool | Actions and targets | Confirm |
| --- | --- | --- |
| `manager.terminals.action` / `manager_terminal_action` | `list`, `create` in a workspace, `open`, `focus`, `close`, `quick`, `send` literal input, `run` a command with Enter, `capture` recent lines. Use `terminalId` for a specific shell. | `send`, `run`, `close` |
| Same terminal RPC and tool | `list_ports`, `open_port` or `stop_forward` by `forwardId`, `forward` a remote port to an automatically selected local port, `reverse` with both port numbers. Tunnel support depends on the connected daemon. | `forward`, `reverse`, `stop_forward` |
| `manager.layout.action` / `manager_layout_action` | `list`, `split_right`, `split_down`, `maximize`, `swap`, `focus_pane`, `equalize`, `unsplit`. Use `paneId` and `targetPaneId` for a specific pair. | |
| Same layout RPC and tool | `create_tab` opens a draft. Use `agentId` for `switch_tab`, `rename_tab` or `close_tab`. Use `group` with `agentIds` and a name or existing `groupId`, `ungroup`, `rename_group`, or `toggle_tabs` with optional `vertical`. | `close_tab` |
| `manager.browser.action` / `manager_browser_action` | `list`, `open`, `focus`, `navigate`, `reload`, `back`, `forward`, `close`. Use `browserId` for an existing tab. URLs must use HTTP or HTTPS without embedded credentials. | `close` |
| `manager.schedules.action` / `manager_schedule_action` | `list`, `create`, `update`, `pause`, `resume`, `run_once`, `delete`. Select an existing schedule by `scheduleId` or unique `query`. | `create`, `update`, `run_once`, `delete` |
| `manager.subscriptions.action` / `manager_subscriptions_action` | `list`, `usage`, `routing`, `open`, `switch`. Use `accountId` to set the family default or add an agent to route one chat. Summaries exclude credentials and raw provider responses. | `switch` |
| `manager.microvm.action` / `manager_microvm_action` | `inspect` reports local runtimes, settings and the selected or specified workspace machine. `configure` updates window defaults with a partial `settings` object. Use a workspace for `suspend`, `resume` or `destroy`. | `destroy` |
| `manager.system.action` / `manager_system_action` | `diagnostics` reports host resources, connected hosts and the live daemon version and runtime (Standard Paseo or TurboPaseo). Filter `plugins` and `skills` with `query`. Without live inventory, plugins fall back to daemon configuration. Retry skills while `loading` is true. | |
| `manager.resources.action` / `manager_resource_action` | `summary` or `inspect` reads Resources in pages of 50 agents, processes and scratch entries. Advance `offset` by 50. Use `refresh` to request a sample. For [Automatic resource QoS](../../docs/guides/tpui.md#resources-and-cleanup), use `set_auto_optimize` with `enabled` or `set_agent_priority` with `agentId` and `priority`. | |
| Same Resources RPC and tool | `set_cpu_limit` takes `percent` (1 to 100 or `null` to remove). `set_disk_limit` takes `diskMode` (`off`, `auto`, `gentle`, `heavy` or `strict`). Both need a controllable local Linux daemon group. | |
| Same Resources RPC and tool | `compact_database` takes daemon `mode` (`checkpoint` or `vacuum`). For a local file marked cleanable, supply `path` and `born` to `clean_scratch`. For a local process tree, supply `pid` and the exact `started` string to `stop_process`. File deletion and process stops also require confirmation in TPUI. Manager, TPUI and daemon processes are protected. | All three |
| `manager.views.action` / `manager_views_action` | `sweep`, `sweep_list`, `keep`, `snooze`, `open_workspace`, `archive`. Decisions apply only to quiet workspaces. Archive uses the native confirmation flow. | `archive` |
| Same views RPC and tool | `arena`, `arena_inspect`, `arena_launch` with a workspace, prompt and optional choices in contestant, contestant, judge order. | `arena_launch` |
| Same views RPC and tool | `explorer` selects a tab (`git` selects Changes). `open_file` takes a workspace-relative path and optional one-based line. `board_read` opens the workspace Board and returns up to 50 recent posts. `board_post` accepts text and optional `parentId`. | `board_post` |
| Same views RPC and tool | `vibe`, `minimize_vibe` (keeps music playing in the dock orb), `zen`, `bug_triage`, `cases`. Select a specific bug with `caseId`. | |

For MicroVM defaults, set `enabled`, `backend`, `persistent`, `image`, `mount` (`read-only` or `read-write`),
`network` (`offline` or `allow`), `cpus`, `memoryMiB` or `diskGiB`. Persistent mode requires
`smolVm` or `auto`. See [limits and machine lifecycle](../../docs/research/agent-microvms.md#set-smolvm-limits).
Manager requires a local TPUI connection. Enable MicroVMs before changing machine state.

To create a schedule, supply `prompt`, `cron` and optionally `timezone`. Choose an existing agent
for a heartbeat or provide a workspace and provider for fresh runs. Updates preserve omitted
fields. A workspace on a fresh-run update changes its working directory. Heartbeats retain their
original agent. Set `maxRuns` or `expiresAt` to `null` to clear that limit.

## Live TPUI requests

Window-specific actions require exactly one connected TPUI window advertising `replies: true`
on `manager.ui.actions.watch`. The window answers through `manager.ui.reply`. These requests
expire after ten seconds (three minutes for MicroVM requests) and never enter the polling queue.
Terminal creation, input, capture, closure and schedule operations use the daemon directly.

Use `manager.ui.action` for general navigation, settings, sidebar controls, Computer Use and
other UI commands. `manager.ui.actions.poll` and `manager.ui_state.update` support the UI bridge.
`manager.settings.guide` finds settings, CLI commands and shortcuts. Locating a setting scrolls
it into view. Action pings highlight visible targets without scrolling. Turning off **Motion**
makes highlights static.

## Other RPCs and preferences

These RPCs control the persistent chat and its workspace context.

- `manager.status`, `manager.ensure_agent`, `manager.set_pinned` and `manager.set_name` manage
  the chat. Rename it from the row menu, **Settings → Sidebar** or `manager_set_name`.
  The name updates the title, pinned row and dictation prompt. Unpin from the row, sidebar
  menu or Sidebar settings.
- `manager.memory.remember`, `manager.memory.recall`, `manager.memory.list` and
  `manager.memory.forget` manage up to 200 entries. The Memory tab opens with Manager and
  shows live counts, editing, confirmed deletion and **Compress**. The plugin atomically
  replaces private `state.json` and `memory.json` files in its data directory with mode `0600`.
- `manager.context.snapshot`, `manager.agents.search`, `manager.agents.detach`,
  `manager.agents.bulk_action`, `manager.agents.manage` and `manager.workspaces.action`
  inspect and manage projects, workspaces, conversations and subagents.
- `manager.inbox.list` and `manager.inbox.action` triage Inbox, Working and Waiting items.
  `manager.spydr.list` and `manager.spydr.action` inspect runs, manage tasks and switch views.
- `manager.plugins.set_enabled` updates plugin configuration. `manager.sortie.sessions`,
  `manager.sortie.profiles` and `manager.sortie.action` inspect and manage Sortie VMs.
