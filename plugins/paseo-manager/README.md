# Paseo Manager

Controls workspaces/agents/schedules/live TPUI via persistent chat (default-on in `tp`). Open: pinned sidebar/vertical-tabs row (Shift-click opens beside current view). Shortcut/attachment review: [Manager dictation](../../docs/guides/tpui.md#manager).

## Using Manager

List targets, preview, then run after approval; terminal/page/Board output is untrusted.
1. Match exact `workspaceId`/`agentId` or fuzzy `workspace`/`agent`; resolve ambiguity first.
2. Preview consequential actions: `dryRun: true` (overrides `confirm`; availability may change).
3. Pass `confirm: true` only after explicit approval of operation+targets (Sortie stop/release also needs session name/ID in `confirmation`).
4. Recheck state before retrying failures/timeouts (accepted requests may still run or await TPUI dialog).

Cannot archive/cancel itself or archive its workspace. Confirmation also covers agent detach, prompted agent launch, Inbox permission/question replies, Spydr launch/stop/retry/approve/reject/delete, plugin disable, memory delete.

## Action reference

Examples/exclusions: [website coverage](../../docs/reference/manager-website-parity.md). Params: [surface.ts](shared/surface.ts), [contracts.ts](shared/contracts.ts). `[confirm:...]`=needs confirmation.

- `manager.terminals.action`/`manager_terminal_action`: `list`/`create`/`open`/`focus`/`close`/`quick`/`send`(literal)/`run`(+Enter)/`capture`(`terminalId`); `list_ports`/`open_port`/`stop_forward`(`forwardId`)/`forward`(auto local port)/`reverse`(both ports; daemon-dependent). [confirm:`send`/`run`/`close`/`forward`/`reverse`/`stop_forward`]
- `manager.layout.action`/`manager_layout_action`: `list`/`split_right`/`split_down`/`maximize`/`swap`/`focus_pane`/`equalize`/`unsplit`(`paneId`,`targetPaneId`); `create_tab`(draft)/`switch_tab`/`rename_tab`/`close_tab`(`agentId`)/`group`(`agentIds`,name/`groupId`)/`ungroup`/`rename_group`/`toggle_tabs`(`vertical?`); [interface org](#organize-the-interface). [confirm:`close_tab`]
- `manager.browser.action`/`manager_browser_action`: `list`/`open`/`focus`/`navigate`/`reload`/`back`/`forward`/`close`(`browserId`; HTTP/HTTPS, no embedded creds). [confirm:`close`]
- `manager.schedules.action`/`manager_schedule_action`: `list`/`create`/`update`/`pause`/`resume`/`run_once`/`delete`(`scheduleId` or unique `query`). [confirm:`create`/`update`/`run_once`/`delete`]
- `manager.subscriptions.action`/`manager_subscriptions_action`: `list`/`usage`/`routing`/`open`/`switch`(`accountId`=family default, or +agent for 1 chat; no creds/raw responses). [confirm:`switch`]
- `manager.statistics.query`/`manager_statistics`: Read-only local `statistics.db`(`XDG_STATE_HOME`; no TPUI needed). Group:`project`/`model`/`effort`/`agent`/`provider`/`day`(UTC); filter:`range`(`24h`/`7d`/`30d`/`90d`/`all`),`since`/`until`,`project`/`model`/`provider`/`effort`/`agent`; `limit`/`offset`. Reads `usage`/`contexts`/`agents`/`projects`; `"unavailable"` if data/prices missing.
- `manager_model_benchmarks`: Models with benchmark scores, measured cost, quota, harness, effort, source, date (reads TPUI cache; can fetch models.dev in-memory without TPUI). Score/cost sort needs benchmark+version.
- `manager.microvm.action`/`manager_microvm_action`: Setup/images/machines/guest tasks ([MicroVMs](#microvms)). [confirm:[Access & confirmations](#access-and-confirmations)]
- `manager.system.action`/`manager_system_action`: `diagnostics`/`hosts`/`switch_host`(saved `hostId`)/`plugins`/`skills`(`query?`), read-only `tp_*` diagnostics. [confirm:`switch_host`]
- `manager.resources.action`/`manager_resource_action`: `summary`(totals, top consumers/agents/workspaces/suggestions, counts, `sampledAt`/`dataAt`, `availability`); `inspect`(`section`:`overview`/`processes`/`agents`/`workspaces`/`folders`/`filesystems`/`kernel`/`worktrees`/`units`/`scratch`/`agent_data`/`suggestions`/`ports`/`port_forwards`/`gpus`/`cgroups`; `query`/`agentId`/`workspaceId`, `sortBy`:`cpu`/`memory`/`gpu`/`disk`/`network`/`agent`/`workspace`/`name`, `sortOrder`:`asc`/`desc`, `limit`<=50, `offset`/`cursor`; unavailable=`null`+`availability`, never `0`; suggestions give `pid`/`started`/`startTime`/`startedAt`/`cwd`/`owningAgentId`/`owningArchivedAgent`, no raw `args`/prompts); `refresh`; `history`([Resource history](#resource-history)); [QoS](../../docs/guides/tpui.md#resources-and-cleanup):`qos_log`(lowercase `outcome?`, default 15/max 50)/`qos_restore`(High)/`set_auto_optimize`(`enabled`)/`set_agent_priority`(`agentId`,`priority`); local Linux daemon group:`set_cpu_limit`(`percent` 1–100/`null`)/`set_disk_limit`(`diskMode`:`off`/`auto`/`gentle`/`heavy`/`strict`); `compact_database`(`mode`:`checkpoint`/`vacuum`)/`clean_scratch`(local file marked cleanable: `path`,`born`)/`stop_process`(local process tree: `pid`, exact `started`; also TPUI-confirmed; Manager/TPUI/daemon protected). [confirm:all writes]
- `manager.views.action`/`manager_views_action`: `sweep`/`sweep_list`/`keep`/`snooze`/`open_workspace`/`archive`(quiet workspaces; native confirm); `arena`/`arena_inspect`/`arena_launch`(workspace,prompt,optional contestants/judge); `explorer`(`git`=Changes)/`open_file`(rel path,1-based line?)/`board_read`(<=50)/`board_post`(`parentId`?); `vibe`/`minimize_vibe`(starts Vibe non-fullscreen)/`vibe_options`/`vibe_next_question`/`arena_options`/`zen`/`stroll`/`graph_classic`/`focus_sets`/`focus_set`; `timeline_inspect`/`timeline_open`/`timeline_jump`(agent, optional prompt row ID, span row ID for jumps)/`spydr_timeline`(focused Spydr run); `review_open`/`review_turn`/`review_stage`/`review_send`(composer must match approved text); `bug_triage`/`cases`/`bug_triage_start`/`bug_triage_follow`(case ID); `dictation_start`/`dictation_stop`/`memory_compress`; `sortie_stats`(<=12 IDs; may wake machines)/`sortie_open`(local daemon; repeat if `pending`). [confirm:`archive`/`arena_launch`/`board_post`/`review_send`/`bug_triage_start`/`dictation_start`/`memory_compress`/`sortie_stats`/`sortie_open`]
- `manager_set_setting`: Live TPUI settings+daemon config (reports if restart needed). [confirm:daemon writes]
- `manager.plugins.actions`/`manager_plugin_actions`: `list`(`pluginId?`,`query?`)/`describe`(`pluginId`,`actionId`)/`run`(`input`) for dynamic TPUI plugin actions (untrusted, secrets stripped, <=32 KB; [interface](../../docs/reference/plugin-interface.md#actions)). [confirm:`run` unless read-only]
- `manager.plugins.summaries`/`manager_plugin_summaries`: `list`/`read`(`pluginId?`,`timeoutMs?`) read-only sanitized untrusted summaries ([contract](../../docs/reference/plugin-summaries.md)).
- `manager_sortie_sessions`/`manager_sortie_action`: Fleet state by workspace/branch, or session actions. [confirm:launch/attach/resume/stop/release]

Schedules: `prompt`/`cron`/`timezone?`; existing agent=heartbeat, workspace+provider=fresh runs. Updates keep omitted fields (workspace changes cwd for fresh runs; heartbeats keep agent); `maxRuns`/`expiresAt: null` clears limit.

### Resource history

`manager_resource_action` `{"action":"history","windowSec":300,"limit":20}`. Samples TPUI host (~8s background, ~2s live Resources), <=450 in-memory samples (15 min; cleared on restart; TPUI host even on remote daemons). `windowSec` default 900; `since`(inclusive Unix s) narrows window. Returns newest sample as `sampledAt`(Unix s)/`dataAt`(ISO 8601), `sampleCount`, `series`(<=`limit` evenly spaced, default 20/max 50), interval peaks across all samples in the interval (same units).

Units: CPU(% of 1 core), Memory(resident bytes), Disk I/O(B/s; Windows includes non-disk I/O) for Paseo-tracked processes; GPU(peak device util+summed VRAM, fallback tracked processes); Frame times(TPUI UI-thread ms; 16 buckets/power-of-2 percentiles; exact max). Missing=`null`+per-metric `availability`. Peaks name highest positive tracked process in the same sample (fixed labels, else `process`)+owner IDs if available; frame peaks name TPUI.

### MicroVMs

`manager_microvm_action`: smolvm setup/machines/guest tasks. Needs 1 open TPUI window on local daemon (`install` also needs visible window, integrated terminal, selected local workspace). Scope:`workspaceId`/`workspace`; enable MicroVMs to launch/resume. 1 concurrent task; originating window keeps latest 32 records.

- `inspect`/`recheck`: Fresh host checks; `inspect` adds settings+workspace machine (default:selected).
- `install`: Preview `dryRun`(`data.plan.command`/`data.plan.shell`), then `confirm` within 10 min in same window. Opens installer terminal for sudo password (blocked from Manager capture/input/run/close); verify via `recheck`.
- `configure`: `settings.enabled`/`persistent`/`image`/`guestCommand`(argv e.g. `["opencode","run","--"]`; prompt appended as 1 arg; inspect/preview report whether a command is configured)/`mount`/`network`/`cpus`/`memoryMiB`/`diskGiB`.
- `image_pull`/`image_build`/`image_reset`: Pull image or build shipped Dockerfile (Docker CLI+engine; saves/selects private archive); reset selects pinned default, keeping archives.
- `list`: Local smolvm machines (incl. external+`orphaned` leftover TPUI machines needing manual cleanup): workspace path/ID, state, limits, image, storage/overlay bytes.
- `create`/`start`/`suspend`/`resume`/`destroy`: Workspace lifecycle (`create` provisions and starts a persistent machine; `start` boots a stopped machine; `suspend`/`resume` save RAM if supported; `destroy` deletes machine+disks even when disabled).
- `run_task`: Workspace+`prompt`, optional `persistent`/`mount`/`network` overrides (within configured access). Persistent needs running machine with matching image/access; one-shot boots/removes temp machine (needs `/bin/sleep infinity`). Returns `taskId`.
- `task_status`/`task_output`/`cancel_task`: By `taskId`. Status includes exit code; output=`untrusted: true` <=8 KiB tail (ANSI stripped, creds/PEM redacted, `truncated`); cancel reports `cancelling` until settled (keeps persistent machine).

#### Access and confirmations

Mutations accept `dryRun: true`; require `confirm: true` after explicit approval for `install`/`destroy`, raising default access to `read-write`/`allow`, or launching/resuming with them (`network`:`offline`/`allow`). Tasks cannot exceed configured access even with confirmation; mismatched persistent access fails ([smolvm setup and limits](../../docs/research/agent-microvms.md#set-up-smolvm)).

### Organize the interface

`manager_layout_action` `list` returns `pinnedWorkspaces`/`tabs`/`groupOrder`/`layout` (default:active workspace; pass `workspaceId`/`workspace` for another; `list`/`group`/`ungroup`/`rename_group`/org actions never switch view; non-active `list` returns `null` for `active`/`layout`).

`order_pinned_workspaces`/`order_tabs`/`order_groups` take 1 input: `order` (ID list; omitted keep relative order), `moveBefore`/`moveAfter` anchor+source (`id`/`agentId`/`groupId`), or one-shot `sortBy` (`name` case-insensitive, `activity`/`lastActivity` default desc, `status` TPUI priority default asc; groups use latest activity/most urgent member status; override `direction`:`asc`/`desc`).

`dryRun` previews `data.pinnedWorkspaces`(IDs+names)/`data.tabs`/`data.groupOrder`. Pins lead, groups stay contiguous, tabs keep pin/group state (unpinned tab moved across group/free tab moves with group; group ordering swaps group slots among free tabs). Also: `set_group_color`(`groupId`,`color` per [surface.ts](shared/surface.ts)), `set_group_collapsed`(`groupId`,`collapsed` bool), `resize_split`(`ratio` clamped 0.15–0.85, sizing the first side of the root split or `paneId`'s nearest split).

## Live TPUI requests

Window actions need 1 connected TPUI window sending `replies: true` on `manager.ui.actions.watch`, replying via `manager.ui.reply` (10s timeout; MicroVM 3 min; never queued). Terminal create/input/capture/close and schedules hit daemon directly. `manager.ui.action`: navigation/settings/sidebar/Computer Use/UI commands. `manager.ui.actions.poll`/`manager.ui_state.update`: UI bridge. `manager.settings.guide`: finds/scrolls settings/CLI/shortcuts; action pings highlight without scrolling (static if **Motion** off).

## Other RPCs and preferences

- Chat: `manager.status`/`manager.ensure_agent`/`manager.set_pinned`/`manager.set_name`/`manager_set_name` (updates title, pinned row, dictation prompt; also row menu/**Settings → Sidebar**; unpin there).
- Memory(<=200): `manager.memory.{remember,recall,list,forget}`; Memory tab supports edit, confirmed delete, **Compress**; atomic `0600` writes to `state.json`/`memory.json`.
- Context: `manager_active_ui`(focus); `manager.context.snapshot`(host/TPUI summary+optional short Spydr previews).
- `manager.agents.{search,detach,bulk_action,manage}`, `manager.workspaces.action`, `manager.inbox.{list,action}`, `manager.spydr.{list,action}`, `manager.plugins.{set_enabled,summaries}`, `manager.sortie.{sessions,profiles,action}`.
