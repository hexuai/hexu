# Vellum as a backend for hexu-ui

The [prototype](README.md) demonstrates private per-user deferrals and revision checks. This proposal maps [22 desktop views](https://github.com/hexuai/hexu-ui/blob/main/src/state.rs), [10 Explorer tabs](https://github.com/hexuai/hexu-ui/blob/main/src/state/explorer.rs) and shared controls. The snapshot excludes standalone `Cua` and `VisualAsk` views. Host capabilities vary.

[Mechanisms](#which-spacetimedb-feature-does-the-work) · [Desktop views](#inventory-of-desktop-views) · [Explorer](#explorer-tabs) · [Shared controls](#shared-controls-and-decisions) · [Workflow designs](#five-places-where-the-rules-matter) · [Verification](#decision-and-verification-plan)

## What changes for a user?

Adopt in stages. One host process could serve separately authorized roles.

1. **Sync focus sets and Board read markers** between workstation and laptop using clients and database alone. Set selection stays device-local.
2. **Archive sessions** for all historical screens. Collect before provider cleanup on every host where unobserved files might disappear. Preserve runs, usage, agents, outcomes and gaps. Playback requires explicit content retention. History never guarantees resumability.
3. **Move Spydr coordination out of the desktop first** among substantial workflows. Both devices see common dependencies, reviews and history. An authorized workstation worker launches approved tasks with both windows closed.

## Four ways to map an existing feature

Assign one writer per fact to prevent silent conflicts with stock clients.

- **Own** · Reducers validate commands, commit private rows and publish caller views. Retire device-side merging and custom propagation for connected UI-only state.
- **Derive** · Daemon, plugin or host observer writes. Read-only summaries include source, revision and freshness. Complete coverage can replace per-device historical scans and aggregation.
- **Coordinate** · Vellum records decisions, transitions, claims and outcomes. Hosts execute effects. Migrated runs shed window ownership, local checkpoints and client advancement.
- **Keep** · Existing client, daemon or plugin remains independent. Extra requests would add failure modes without retiring code.

### Which SpacetimeDB feature does the work?

- [Private tables and access controls](https://spacetimedb.com/docs/tables/access-permissions/) · For read positions, cases and normalized sessions, verify writer authority and current reader membership. IDs prove neither.
- [Transactional reducers](https://spacetimedb.com/docs/functions/reducers/) · Allocate unique focus names, advance cursors or close tasks and update parents atomically. Retry across connections with stable command IDs and no external effects.
- [Sender-specific views](https://spacetimedb.com/docs/functions/views/) · Check access inside views returning personal sets or authorized workspaces. Anonymous views require identical, nonsensitive results for everyone.
- [Indexes](https://spacetimedb.com/docs/tables/indexes/) and [table design](https://spacetimedb.com/docs/tables/performance/) · Index transition reads by owner/host, run/parent or session/time. Separate volatile counters from large descriptions. Small results can require large scans.
- [Subscriptions](https://spacetimedb.com/docs/clients/subscriptions/) and [pagination](https://spacetimedb.com/docs/how-to/app-patterns/pagination/) · Subscribe continuously to small lists, loading runs/history pages on demand. Subscription SQL lacks `ORDER BY` and `LIMIT`. Bound results inside views or by indexed ranges. Sort deterministically on clients.
- [Scheduled tables](https://spacetimedb.com/docs/tables/schedule-tables/) · Revisit snoozes, reclaim leases and aggregate old facts. Ticks may be skipped and overdue rows dispatched out of order. Recheck deadlines/revisions and reconcile pending work after restart.
- [Event tables](https://spacetimedb.com/docs/tables/event-tables/) · Optional activity pulses reach connected viewers. Inserts vanish after commit. Never rely on them alone for alerts, approvals, jobs or archives.
- [Rust SDK](https://spacetimedb.com/docs/clients/rust/) · Background connections, snapshots and callbacks. Require confirmed reads for durable handoffs and independent host evidence of external effects.
- [Procedures](https://spacetimedb.com/docs/functions/procedures/) · Optional HTTP enrichment, e.g. versioned public prices. HTTP and database changes cannot commit atomically. Keep credentials and provider actions in host integrations.

## Inventory of desktop views

Rust names link to related source. Existing responsibilities must work without Vellum.

| ActiveView | Proposed Vellum role | Existing responsibility |
| --- | --- | --- |
| [Conversation](https://github.com/hexuai/hexu-ui/blob/main/src/timeline_cache.rs) | Derive session/turn/tool summaries, last activity, model changes and history links | Live timeline, stream assembly, command delivery, permissions, local find and cached rendering |
| [NewWorkspace](https://github.com/hexuai/hexu-ui/blob/main/src/state/workspaces.rs) | Own optional named launch presets and recent target IDs | Host creates projects/workspaces, validates paths and Git, recovers failures. Drafts stay local. |
| [BetterPaseoTasks](https://github.com/hexuai/hexu-ui/blob/main/src/ui/better_paseo.rs) | Derive lane counts and cross-host review from normalized agents | Kanban tracks agents separately from provider todos and Board. Local keyboard navigation and action availability. |
| [Schedules](https://github.com/hexuai/hexu-ui/blob/main/src/ui/schedules.rs) | Derive cross-host runs, known deadlines and missing outcomes | Upstream owns schedules, heartbeats and timers. Never duplicate triggers. |
| [Processes](https://github.com/hexuai/hexu-ui/blob/main/src/processes.rs) | Derive low-frequency project resource history and cleanup findings | Host probes, live samples, process identity checks, signals and CPU limits |
| [Skills](https://github.com/hexuai/hexu-ui/blob/main/src/skills.rs) | Derive installed versions, host and last observed drift | Target-specific installation and validation. Avoid copying bodies by default. |
| [Subscriptions](https://github.com/hexuai/hexu-ui/blob/main/src/accounts.rs) | Derive opt-in redacted quota comparisons and reset times | Account integration handles authentication, changes and agent selection. Never cache tokens. |
| [Aliases](../../../plugins/alias/) | Derive a searchable index of plugin-reported aliases | Preserve plugin resolution and mutations. Never shadow renames. |
| [Cleanup](https://github.com/hexuai/hexu-ui/blob/main/src/stale.rs) | Derive timestamped candidates and observed risks | Recheck activity, worktree and current use. Stale assessments never authorize removal. |
| [Yolo](https://github.com/hexuai/hexu-ui/blob/main/src/ui/yolo.rs) | Keep. At most show redacted, expiring host mode. | Existing permissions and expiry controls. Never restore authorization via sync. |
| [AotPlugin](https://github.com/hexuai/hexu-ui/blob/main/src/plugin_aot.rs) | Own optional presentation preferences per user/plugin/schema version | Runtime owns state tree, capabilities and actions. Require explicit integration contracts. |
| [Settings](https://github.com/hexuai/hexu-ui/blob/main/src/config.rs) | Own allowlisted portable preferences, focus sets and saved layouts | Device overrides, daemon settings, pairing, upgrades, OS-conflicting shortcuts and secrets |
| [AgentGraph](https://github.com/hexuai/hexu-ui/blob/main/src/ui/agent_graph.rs) | Derive identity links, time-bounded edges, observation range and replay buckets | Local rendering, camera, selection and animation. Preserve unknown relationships. |
| [Arena](https://github.com/hexuai/hexu-ui/blob/main/src/arena.rs) | Coordinate contestants, completion barriers, judge eligibility, verdict and history | Worker launches, cancels late agents and extracts answers. Local duel, timing and theme. |
| [Spydr](https://github.com/hexuai/hexu-ui/blob/main/src/spydr.rs) | Coordinate task trees, holds, retries, reviews, concurrency and claims | Executor manages worktrees, provider calls, results and cancellation. |
| [Terminal](https://github.com/hexuai/hexu-ui/blob/main/src/terminal.rs) | Keep. Optionally own named layouts referencing reconnectable session IDs. | Byte ordering, input, replay offsets, buffers and search. Never replicate keystrokes. |
| [Browser](https://github.com/hexuai/hexu-ui/blob/main/src/browser.rs) | Keep. Consider opt-in bookmarks excluding sensitive parameters. | Navigation, scheme checks, cookies, screenshots, input and live pages |
| [Statistics](https://github.com/hexuai/hexu-ui/blob/main/src/statistics/readers.rs) | Derive corrected usage buckets, project totals, model/effort breakdowns and calendar | Host file parsing, local chart layout, date selection and formatting |
| [Map](https://github.com/hexuai/hexu-ui/blob/main/src/ui/workspace_map.rs) | Reuse sidebar summaries, optionally own named groups | Screen-specific tile placement, zoom and hit testing |
| [Sweep](https://github.com/hexuai/hexu-ui/blob/main/src/ui/sweep.rs) | Own keep/snooze and conditional undo. Derive candidates only with adequate visit coverage. | Local review order, filters, progress, selection and confirmation |
| [ImportSessions](https://github.com/hexuai/hexu-ui/blob/main/src/session_import.rs) | Derive session identities, import links, coverage and duplicate warnings | Imports require available sources and host support. Metadata cannot recreate provider files. |
| [BugReports](https://github.com/hexuai/hexu-ui/blob/main/src/bug_reports.rs) | Coordinate milestones, reviews, artifact references and duplicate detection | Authorized host handles crashes, redaction, sandbox checks, credentials and publishing. |

## Explorer tabs

Share records across Explorer, Overview and workspace cards.

| ExplorerTab | Shared | Source or device |
| --- | --- | --- |
| [Files](https://github.com/hexuai/hexu-ui/blob/main/src/state/explorer.rs) | Optional recent references per repository/revision | Listings, unsaved files, editor state, permissions and bounded caches |
| [Changes](https://github.com/hexuai/hexu-ui/blob/main/src/diff_cache.rs) | Counts and review marks per repository/base/head/worktree revision | Diffs, live hunks, split widths, scroll and Git mutations. Invalidate marks on content changes. |
| [Tasks](https://github.com/hexuai/hexu-ui/blob/main/src/ui/explorer/tasks.rs) | Completed/total and last observed todos per agent | Provider owns todos. Partial omissions never establish completion. |
| [Disk](https://github.com/hexuai/hexu-ui/blob/main/src/worktrees.rs) | Timestamped workspace sizes and trends | Measurement, path resolution and deletion checks |
| Processes | Reuse Processes summaries | Live trees and actions. Reused PIDs identify different processes. |
| [Subagents](https://github.com/hexuai/hexu-ui/blob/main/src/ui/explorer/subagents.rs) | Stable parent/child links and historical outcomes | Provider tree and archive controls require current agent state. |
| [Board](https://github.com/hexuai/hexu-ui/blob/main/src/board.rs) | Own cursor per user/host/workspace/feed generation | Plugin owns posts, replies, pins and delivery. Local drafts and scroll following. |
| [Sortie](https://github.com/hexuai/hexu-ui/blob/main/src/ui/explorer/sortie.rs) | Last status and expiry if exposed | Plugin UI, VM provisioning, credentials, transfers and commands |
| [Cua](https://github.com/hexuai/hexu-ui/blob/main/src/cua.rs) | At most redacted availability | Display streams, input, private desktops and control permissions |
| [Memory](https://github.com/hexuai/hexu-ui/blob/main/src/ui/explorer/memory.rs) | Optional category counts and last update | Manager retains text, edits and deletion. No generic indexing of private memory by default. |

## Shared controls and decisions

| Consumer | Shared | Local or upstream |
| --- | --- | --- |
| [Sidebar](https://github.com/hexuai/hexu-ui/blob/main/src/ui/sidebar.rs), inbox, Map, Kanban, [Overview](https://github.com/hexuai/hexu-ui/blob/main/src/ui/overview.rs) | Agent and workspace summaries with visible category counts | Live permissions, selection, subagent visibility, pinned order, naming, grouping, hit tests and row heights |
| [Focus sets and navigation](https://github.com/hexuai/hexu-ui/blob/main/src/navigate.rs) | Named sets, project/workspace membership, optional visit times | Active set, history stack, held keys, switcher order and temporary filters |
| [Command center](https://github.com/hexuai/hexu-ui/blob/main/src/ui/command_center.rs) and [search](https://github.com/hexuai/hexu-ui/blob/main/src/search.rs) | Saved scopes and bounded historical ID/label catalog | Fuzzy ranking, prefix parsing, keyboard selection, stale-query rejection and existing live transcript index |
| [Composer](https://github.com/hexuai/hexu-ui/blob/main/src/ui/composer.rs), profiles, broadcast, Daybreak and heartbeats | Recipient groups and nonsensitive model preferences | Revalidate recipients before sending. Preserve plugin behavior, provider availability, queues, attachments, microphone and drafts. Never auto-send synced drafts. |
| [Queue](https://github.com/hexuai/hexu-ui/blob/main/src/queue.rs), permission prompts and [Manager](https://github.com/hexuai/hexu-ui/blob/main/src/manager.rs) | Observed outcomes and unresolved references | Existing delivery, edit, cancellation, approval and memory APIs. Window actions require a specific running client. |
| [Execution waterfall](https://github.com/hexuai/hexu-ui/blob/main/src/ui/execution_timeline.rs), [turn rail](https://github.com/hexuai/hexu-ui/blob/main/src/ui/turn_rail.rs) and tool details | Final step counts, spans, category durations and outcome per turn | Partial streams, Markdown, hover, crosshairs, turn positions and previews. Parallel durations can exceed elapsed time. |
| [Budget notices](https://github.com/hexuai/hexu-ui/blob/main/src/budgets.rs), [model hints](https://github.com/hexuai/hexu-ui/blob/main/src/ui/mode_rates.rs) and [context bars](https://github.com/hexuai/hexu-ui/blob/main/src/compaction.rs) | Billing-route thresholds crossed, observed compactions and price revisions | Provider checks, typing estimates, formatting and live stop decisions |
| [Desktop alerts](https://github.com/hexuai/hexu-ui/blob/main/src/alerts.rs) and badges | Durable event ID, user acknowledgment, optional device claim and expiry | OS sound, quiet mode, focus, click routing and replacement. OS crashes preclude exactly-once guarantees. |
| [Tabs](https://github.com/hexuai/hexu-ui/blob/main/src/tabs_layout.rs), splits, workspace presets and [session restore](https://github.com/hexuai/hexu-ui/blob/main/src/session.rs) | Explicitly saved templates with stable targets | Never control another device’s live tabs. Keep monitor geometry, cursor, scroll, open cards, last selection and unsent input local. |
| [Stroll](https://github.com/hexuai/hexu-ui/blob/main/src/ui/stroll.rs), [Vibe](https://github.com/hexuai/hexu-ui/blob/main/src/band.rs), graph and visual themes | Status transitions and optional history buckets | Audio, animation timing, appearance previews, fonts, motion policy, textures and frame invalidation |
| [Clipboard](https://github.com/hexuai/hexu-ui/blob/main/src/clipboard_sync.rs), voice, pairing, terminal, ports and uploads | No new payload | Preserve opt-in transport, filtering, OS permissions and short-lived capabilities. Never archive content. |
| [Compact layout](https://github.com/hexuai/hexu-ui/blob/main/src/ui/phone.rs) and [mobile bridge](https://github.com/hexuai/hexu-ui/blob/6dd6afd3b90d2618176da97dcae17735b9740ca8/mobile/src/lib.rs) | Small versioned read models if adopted | Distinct clients need separate integration beyond Rust bindings. Preserve stock connections. |

## Five places where the rules matter

### 1. Focus sets and Board cursors

**Start with focus sets for lowest risk.** Preserve [FocusSet::holds](https://github.com/hexuai/hexu-ui/blob/main/src/navigate.rs) semantics. Project membership includes future workspaces without enumerating them.

- Store set ID, owner, name and revision. Allocate names transactionally using existing blank fallback and numeric suffixes.
- Key memberships by set, host, kind and target. Use explicit add/remove, allowing safe repeat adds. Select locally by stable set ID.
- Reject edits after deletion. Retain deletion markers until outstanding devices reconcile. Keep missing upstream project references resolvable until user removal.

[mark_read](https://github.com/hexuai/hexu-ui/blob/main/src/board.rs) takes the maximum post ID. Initialize to latest only after confirming both shared and prior local cursors absent. Otherwise a new laptop could clear unread posts elsewhere.

- Within one feed generation, keep cursor 40 when another device reconnects at 32. IDs 38, 40, 45 and 49 mean two unread including replies. Count posts, never subtract IDs.
- Show unknown until initial subscription applies. If recreated IDs restart at 1, verify a new generation or keep markers local/offer explicit reset.
- Sync without bodies. Count locally until complete visible IDs, deletions and replies support central counting.

### 2. One status record, several interpretations

Normalize once on the observer using Rust [AgentSnapshot::agent_status](https://github.com/hexuai/hexu-ui/blob/main/src/protocol.rs). Store status, rule version, host, agent, workspace, parent, observation revision, last user message and last activity. Exclude permission bodies and raw errors from classification.

[attention_priority](https://github.com/hexuai/hexu-ui/blob/main/src/state/index.rs) ranks agents. [KanbanLane::from_status](https://github.com/hexuai/hexu-ui/blob/main/src/ui/better_paseo.rs) assigns lanes.

| Effective agent status | Attention order | Kanban lane |
| --- | --- | --- |
| Needs input | 1 | Waiting |
| Failed | 2 | Review |
| Rate limited | 3 | Review |
| Unread | 4 | Review |
| Running | 5 | Running |
| Idle | 6 | Done |

Keep archive membership and inbox inclusion separate from rank. Pending permissions can outrank running. New messages may supersede quota notices. Daemon failures may appear rate-limited locally. Storing priority alone loses these distinctions.

Move workspace contributions atomically in one reducer. Replace departing newest or most urgent agents by indexed lookup. Count subagents separately. Infer removal only from complete scoped snapshots or explicit deletions, never partial pages.

Local waiting counts and latest activity already have constant-time lookups. Shared indexes help historical or incomplete cross-host views but can cost more on one connected desktop. Compare before retiring local indexes.

### 3. Sweep, budgets and context estimates

- **Sweep** · Idle only. Use latest visit or user message, otherwise creation. Selection counts as now. Ignore file timestamps. [Keep lasts 90 days and Snooze lasts a week](https://github.com/hexuai/hexu-ui/blob/main/src/ui/sweep.rs). Extend the [deferral experiment](module.ts) with conditional undo. Undo only unsuperseded revisions, restoring the prior absolute deadline or none. The demo only accepts positive durations.
- **Budgets** · Pi/OMP totals are cumulative. Never add snapshots to prior totals. Preserve missing values and use rounded totals’ lower bounds. Track token and cost crossings separately by session/policy revision, including recovery. Alert once per crossing. Historical price estimates cannot authorize cancellation.
- **Compaction** · Preserve latest positive observations per provider/model separately from defaults. Add host, settings fingerprint and window size where available. Never merge hosts when settings are missing.

### 4. Spydr as a durable coordinator

In [Spydr’s current implementation](https://github.com/hexuai/hexu-ui/blob/main/src/spydr.rs), one window owns each run, advancing tasks, saving state and handling agent creation, reads, retries and cancellation. [Launches require an open window](../../guides/hexu-ui.md#hive).

Proposed private records follow. Keep sensitive descriptions/results on hosts unless replication is explicitly enabled. References surviving provider cleanup need retention policies.

| Record | Key | Invariant |
| --- | --- | --- |
| Run | Host/run | Save depth. Enforce current host capacity across runs. |
| Task | Run/task, parent index | Only the sole parent creates children. Respect depth, task and attempt limits including unlimited settings. |
| Call | Task/attempt/role/worker seat | One creation key. Preserve returned agent ID even if different from requested. |
| Claim | Call/generation | Only current holder advances. Lease loss cannot prove external failure. |
| Decision | Task/offered revision | Approve or return exactly the reviewed result. |
| Activity | Run/monotonic sequence | Ordered reconnect milestones. Bound live data separately from retention. |

Preserve transitions before optimizing. Advance affected tasks and ancestors without full client scans.

1. Parents wait for all children closed and unheld. Failures remain open. Recheck hold changes.
2. Ready leaves queue configured worker seats, ready parents one synthesizer. Separate decomposer, aggregator and reviewer. Enforce global capacity at claim.
3. Authorized host executor claims, durably records the stable creation key **before launch**, then submits via existing client protocol. Retry only with verified daemon deduplication.
4. Report agent ID and result reference. Reject stale advancement. Reconcile late launches even after stop to prevent orphan agents. Never expose sibling results to workers.
5. Reviewed roots await approval or close per settings. Rejection invalidates offers. Child closure wakes affected ancestors only.
6. Schedule expiry checks. Replacement workers inspect recorded external state first. Without safe lookup or deduplicated retry, flag lost replies as uncertain for review. **Timers alone never justify paid reruns.**

Import inactive runs or create Vellum-owned runs. Existing runs retain window ownership until handoff. Never advance from both window and worker. During outages freeze claims, save executor observations for reconciliation and retain stock agent controls.

### 5. Arena and bug reports

Reuse claim and decision rules only after the Spydr executor proves reliable.

- [Arena](https://github.com/hexuai/hexu-ui/blob/main/src/arena.rs) · Require two successful final submissions before one judge call. Partial text followed by failure never qualifies. Preserve first-line parsing and late-agent cancellation. Closing windows currently affects active work. Explicitly decide background continuation per new round.
- [Bug reports](https://github.com/hexuai/hexu-ui/blob/main/src/bug_reports.rs) · Require separate Cause, Issue, Fix and Pull consent. Version decisions against exact targets and artifacts. Changed patches invalidate approval. Hosts recheck sandbox and repository. Reconcile existing issues/PRs before retrying lost replies. Row changes never authorize unattended publishing.

## Subscription lifetime and recovery

[Combine archived turns and live streams](history.md#how-the-ui-reads-history) without streaming entire archives for sidebars.

- **User** · Subscribe to accessible hosts, named sets, small preferences and counts. On logout/access loss drop protected rows, cached previews and subscriptions for that identity. For immediate revocation forbid offline access.
- **Host** · Active workspace summaries and relevant viewer cursors. Advance generation on switch. Discard stale callbacks.
- **Screen** · Bound cards, one run tree, graph neighborhood or visible dates. Replace on scope changes. Limit overlapping pages and deduplicate stable IDs.
- **History** · Page explicitly before stable time/ID boundaries. Fix observation cutoff when consistency matters. Preserve selection across arrivals.
- **Interaction** · Keystrokes, pointer, scrolling and frames depend only on ready local data.

Process SDK callbacks on workers. Apply coherent batches through existing UI state changes. Invalidate affected [retained panes](https://github.com/hexuai/hexu-ui/blob/main/src/pane.rs). Initial snapshots replace only subscribed scope. Page eviction never implies archive deletion.

Use additive [schema migrations](https://spacetimedb.com/docs/databases/automatic-migrations/). Version public views independently of daemon protocol. Release-test an older client. Disable incompatible modules per connection. Never start a fallback coordinator.

## Decision and verification plan

Test phases separately on isolated synthetic homes with pinned upstream daemon and fork. Exclude live providers and billable actions from fault injection.

| Phase | Exercise | Reject or revise on |
| --- | --- | --- |
| 1. Focus, Board, Sweep | Concurrent edits from two clients, stale reconnect, feed reset, superseded undo, revocation and user switch | Reversed newer decisions, lost unread counts or exposed prior data |
| 2. Archive | Capture provider-only and daemon sessions, remove fixtures, wipe caches, restore backup on fresh client. Check graph links, token buckets and coverage against fixtures. | Hidden gaps, resurrected purges or double counting |
| 3. Status | Compare every Rust index/module transition on identical partial pages, moves, subagent filters, quota stop and new work | Client lagging current daemon or unexplained summary differences without coverage gaps |
| 4. Spydr | Compare logs against [existing Spydr tests](https://github.com/hexuai/hexu-ui/blob/main/src/spydr.rs). Race claimants. Kill worker before submission, between creation and acknowledgment, during collection and after approval. | Duplicate paid actions, sibling leakage, paused parent advancement or unreconciled late agents |
| 5. Optional | Replay Arena cancellation and changed-artifact consent with fake executors alongside stock client | Unauthorized background effects or required upstream patches |

Compare identical local-only, connected and reconnecting inputs per phase. Measure initial subscription bytes/rows, update fan-out, reducer latency, worker CPU, peak client/server memory, disk growth, cold start and visible latency. Separate whole-frame p50/p95/p99, cycles and instructions from GPU time. Count removable writers and reconciliation paths. No measured savings claimed.

**Decision** · Compare SQLite collection first for single-device history. Shared decisions or window-independent workflows can justify Vellum’s operating costs without rewriting UI state.
