# Vellum as a backend for hexu-ui

**Start with focus sets and Board read markers. Build the session archive as the common source for historical screens. Choose Spydr as the first substantial workflow to move out of the desktop.** Those choices solve different problems. Preferences need agreement across devices, history needs capture before deletion, and Spydr needs a coordinator that survives a window closing.

The [running experiment](README.md) establishes private per-user deferrals and revision checks. Everything below is a proposed mapping based on the checkout and the linked SpacetimeDB documentation. The inventory covers the desktop’s [22 active views](https://github.com/maci0/hexu-ui/blob/main/src/state.rs), [10 Explorer tabs](https://github.com/maci0/hexu-ui/blob/main/src/state/explorer.rs) and controls shared across screens. It does not assume every host advertises every feature.

[Mechanisms](#which-spacetimedb-feature-does-the-work) · [Desktop views](#inventory-of-desktop-views) · [Explorer](#explorer-tabs) · [Shared controls](#shared-controls-and-decisions) · [Workflow designs](#five-places-where-the-rules-matter) · [Verification](#decision-and-verification-plan)

## What changes for a user?

Imagine starting a run on a workstation, checking it from a laptop and opening the project again after the provider cleans up its session folder.

1. The laptop receives your saved focus sets and Board read positions. Selecting a set on the laptop leaves the workstation’s selection alone.
2. Both devices show the same recorded task dependencies, review decisions and session history. A separate worker on the workstation can continue launching approved work while both windows are closed.
3. After source cleanup, the project still has a history of runs, model usage, agents, outcomes and gaps. Playback depends on an explicit content retention policy. A historical row never implies that the provider can resume the session.

The first step needs only a database and clients. The second needs a worker with execution access. The third needs a collector on each host where unobserved files might disappear. They can share one host process with separately authorized roles.

## Four ways to map an existing feature

The decisive question is who can change the underlying fact. Two writable copies of an upstream feature would make a stock client a source of silent conflicts.

| Treatment | Authoritative writer | What Vellum does | What code could go away in connected mode |
| --- | --- | --- | --- |
| Own | Vellum reducer | Validate a command, commit private rows, publish the caller’s view | Per-device merge rules and bespoke propagation for UI-only state |
| Derive | Existing daemon, plugin or host observer | Maintain a read-only summary with source, revision and freshness | Repeated historical scans and aggregation on each device with complete coverage |
| Coordinate | Vellum for decisions, host for external effects | Record workflow transitions, claims and outcomes | Window ownership, local workflow checkpoints and client-driven advancement for migrated runs |
| Keep | Existing client, daemon or plugin | No dependency on Vellum | None. Adding a round trip would add failure modes. |

### Which SpacetimeDB feature does the work?

| Mechanism | Concrete use | Constraint that changes the design |
| --- | --- | --- |
| [Private tables and access controls](https://spacetimedb.com/docs/tables/access-permissions/) | Read positions, case state, normalized session facts | Check both the writer’s authority and the reader’s current membership. Possession of an ID proves neither. |
| [Transactional reducers](https://spacetimedb.com/docs/functions/reducers/) | Allocate a unique focus name, advance a cursor, close a task and update its parent | A retry must have no external effects. Use stable command IDs for retries across connections. |
| [Sender-specific views](https://spacetimedb.com/docs/functions/views/) | Return just my sets or the workspaces I can inspect | Put the access check inside the view. Use anonymous views only for identical, non-sensitive results across users. |
| [Indexes](https://spacetimedb.com/docs/tables/indexes/) and [table design](https://spacetimedb.com/docs/tables/performance/) | Seek by owner and host, run and parent, session and time | Index the rows read by a transition. Keep frequently changing counters separate from large descriptions. A small result can still require a large scan. |
| [Subscriptions](https://spacetimedb.com/docs/clients/subscriptions/) and [pagination](https://spacetimedb.com/docs/how-to/app-patterns/pagination/) | Always subscribe to small lists. Load an individual run or historical page on demand. | Subscription SQL has no `ORDER BY` or `LIMIT`. Bound results inside a view or by indexed ranges. Sort the returned set deterministically on the client. |
| [Scheduled tables](https://spacetimedb.com/docs/tables/schedule-tables/) | Reconsider a snooze, reclaim a lease, roll up old facts | Missed interval ticks can be skipped. Overdue rows can dispatch out of order. Recheck the deadline and revision and reconcile outstanding work after restart. |
| [Event tables](https://spacetimedb.com/docs/tables/event-tables/) | Optional transient activity pulses for viewers already connected | Inserts disappear after the transaction. Never use them as the only record of an alert, an approval, a job or an archive fact. |
| [Rust SDK](https://spacetimedb.com/docs/clients/rust/) | Background connection, initial snapshot, change callbacks, confirmed reads | Use confirmed reads for durable handoffs. A response about an external effect still needs independent evidence from the host. |
| [Procedures](https://spacetimedb.com/docs/functions/procedures/) | Optional HTTP enrichment, such as importing a versioned public price catalog | HTTP and database changes cannot commit atomically. Keep credentials and provider actions in the existing host integrations. |

## Inventory of desktop views

Each entry names the proposed server responsibility and the part that must still work without it. The identifiers match the Rust enum so a new view can be checked against this list.

| ActiveView | Treatment and possible server logic | Existing boundary |
| --- | --- | --- |
| Conversation | Derive session, turn and tool summaries, last activity, model changes and historical links | Keep the live [timeline](https://github.com/maci0/hexu-ui/blob/main/src/timeline_cache.rs), stream assembly, command delivery, permissions, local find and cached rendering |
| NewWorkspace | Own optional named launch presets and recent target IDs | [Project and workspace creation](https://github.com/maci0/hexu-ui/blob/main/src/state/workspaces.rs), path validation, Git checks and failure recovery stay on the live host. Keep unsent drafts local. |
| BetterPaseoTasks | Derive lane counts and a cross-host review list from normalized agent facts | [Kanban](https://github.com/maci0/hexu-ui/blob/main/src/ui/better_paseo.rs) represents agents. It is separate from provider todos and the workspace message board. Keep keyboard navigation and action availability local. |
| Schedules | Derive a cross-host run history, next known deadlines and missed-outcome warnings | [Schedules and heartbeats](https://github.com/maci0/hexu-ui/blob/main/src/ui/schedules.rs) keep their upstream writer and timer. Never create a second launch trigger. |
| Processes | Derive low-frequency per-project resource history and cleanup findings | [Resource probes](https://github.com/maci0/hexu-ui/blob/main/src/processes.rs), live samples, process identity checks, signals and CPU limits stay on the host |
| Skills | Derive installed versions, target host and last observed drift | [Skills](https://github.com/maci0/hexu-ui/blob/main/src/skills.rs) installation and validation remain specific to the target. Avoid copying skill bodies by default. |
| Subscriptions | Derive opt-in redacted quota snapshots and reset times for comparison | The [account integration](https://github.com/maci0/hexu-ui/blob/main/src/accounts.rs) owns authentication, account changes and agent selection. Cache no tokens. |
| Aliases | Derive a searchable directory of aliases reported by the plugin | Preserve [plugin](../../../plugins/alias/) resolution and mutation semantics. Never shadow a rename. |
| Cleanup | Derive candidates with observed risk reasons and observation times | [Stale detection](https://github.com/maci0/hexu-ui/blob/main/src/stale.rs) needs current activity, worktree and in-use checks before action. An old assessment never authorizes removal. |
| Yolo | Keep. At most display a redacted, expiring observation of host mode. | [Permission mode](https://github.com/maci0/hexu-ui/blob/main/src/ui/yolo.rs) and expiry stay under existing controls. Never restore authorization from preference sync. |
| AotPlugin | Own optional per-user presentation preferences keyed by plugin and schema version | [Plugin runtime](https://github.com/maci0/hexu-ui/blob/main/src/plugin_aot.rs) owns its state tree, capabilities and actions. Require an explicit data contract per integration. |
| Settings | Own an allowlist of portable preferences, focus sets and saved layouts | [Local config](https://github.com/maci0/hexu-ui/blob/main/src/config.rs) retains device overrides. Daemon settings, pairing, upgrades, shortcuts with OS conflicts and secrets retain their existing owners. |
| AgentGraph | Derive identity links, time-bounded edges, first and last observation and historical replay buckets | Keep [graph rendering](https://github.com/maci0/hexu-ui/blob/main/src/ui/agent_graph.rs), camera, selection and animation local. Preserve unknown relationships as unknown. |
| Arena | Coordinate participants, completion barriers, judge eligibility, verdict and history | [Arena](https://github.com/maci0/hexu-ui/blob/main/src/arena.rs) still needs a worker for launches, late cancellations and answer extraction. Keep the duel, timing and theme local. |
| Spydr | Coordinate task trees, holds, retries, reviews, concurrency and claims | [Spydr](https://github.com/maci0/hexu-ui/blob/main/src/spydr.rs) requires an executor for worktrees, provider calls, result collection and cancellation. See the transition design below. |
| Terminal | Keep. Optionally own a named layout referring to reconnectable session IDs. | [Terminal](https://github.com/maci0/hexu-ui/blob/main/src/terminal.rs) byte ordering, input, replay offsets, screen buffers and search stay on the existing path. Never replicate keystrokes. |
| Browser | Keep. Consider opt-in named bookmarks with sensitive parameters excluded. | [Browser](https://github.com/maci0/hexu-ui/blob/main/src/browser.rs) navigation, scheme checks, cookies, screenshots, input and live pages stay outside Vellum. |
| Statistics | Derive corrected usage buckets, project totals, model/effort breakdowns and calendar summaries | [Readers](https://github.com/maci0/hexu-ui/blob/main/src/statistics/readers.rs) parse host files. Chart layout, date selection and formatting remain local. |
| Map | Reuse workspace summaries from the sidebar and optionally own named groupings | [Tile placement](https://github.com/maci0/hexu-ui/blob/main/src/ui/workspace_map.rs), zoom and hit testing depend on this screen. |
| Sweep | Own keep/snooze decisions and conditional undo. Derive candidates only with adequate visit coverage. | [Sweep](https://github.com/maci0/hexu-ui/blob/main/src/ui/sweep.rs) keeps local review order, filters, progress, current selection and confirmation. |
| ImportSessions | Derive discovered session identities, import links, coverage and duplicate warnings | [Import](https://github.com/maci0/hexu-ui/blob/main/src/session_import.rs) requires actual source availability and a supported host operation. Archived metadata cannot recreate the provider’s files. |
| BugReports | Coordinate case milestones, review gates, captured artifact references and duplicate detection | [Bug reports](https://github.com/maci0/hexu-ui/blob/main/src/bug_reports.rs) keep local crash detection, redaction, sandbox checks, credentials and publishing on the authorized host. |

## Explorer tabs

Reuse the same data for Explorer, Overview and workspace cards. A separate table per widget would reproduce the duplication this design is meant to remove.

| ExplorerTab | Useful shared result | Keep at the source or on the device |
| --- | --- | --- |
| Files | Optional recent file references scoped to repository and revision | [Directory listings](https://github.com/maci0/hexu-ui/blob/main/src/state/explorer.rs), unsaved files, editor state, permissions and bounded directory caches |
| Changes | Change counts and review marks keyed by repository, base, head and working-tree revision | [Diff construction](https://github.com/maci0/hexu-ui/blob/main/src/diff_cache.rs), live hunks, split widths, scroll and Git mutations. Invalidate marks when content changes. |
| Tasks | Per-agent completed/total and last observed todo state | [Provider todos](https://github.com/maci0/hexu-ui/blob/main/src/ui/explorer/tasks.rs) remain provider-owned. A missing partial snapshot does not complete a task. |
| Disk | Timestamped size totals and trends per workspace | [Measurement](https://github.com/maci0/hexu-ui/blob/main/src/worktrees.rs), path resolution and deletion checks |
| Processes | Reuse the Processes view’s summaries | Live process trees and actions. A reused PID is a different process. |
| Subagents | Persist stable parent/child links and historical outcomes | [Provider tree](https://github.com/maci0/hexu-ui/blob/main/src/ui/explorer/subagents.rs) and archive controls require current agent state |
| Board | Own a read cursor per user, host, workspace and feed generation | [Board](https://github.com/maci0/hexu-ui/blob/main/src/board.rs) posts, replies, server pins and delivery remain plugin-owned. Keep drafts and scroll following local. |
| Sortie | Last known session status and expiry if the plugin exposes them | [Plugin UI](https://github.com/maci0/hexu-ui/blob/main/src/ui/explorer/sortie.rs), VM provisioning, credentials, file transfers and commands |
| Cua | At most a redacted availability indicator | [Computer Use](https://github.com/maci0/hexu-ui/blob/main/src/cua.rs) display streams, input, private desktops and control permissions |
| Memory | Optional counts by category and last update | [Manager memory](https://github.com/maci0/hexu-ui/blob/main/src/ui/explorer/memory.rs) text, edits and deletion stay with its current owner. Never copy private memory into a generic index by default. |

## Shared controls and decisions

These are the opportunities that a screen-by-screen migration would miss. Each row describes one reusable result and its limits.

| Consumer | What to share | What stays local or upstream |
| --- | --- | --- |
| [Sidebar](https://github.com/maci0/hexu-ui/blob/main/src/ui/sidebar.rs), inbox, Map, Kanban, [Overview](https://github.com/maci0/hexu-ui/blob/main/src/ui/overview.rs) | One agent summary and one workspace summary, with counts for visible categories | Live permission requests, selected row, subagent visibility, pinned order, naming mode, grouping, hit testing and row heights |
| [Focus sets and navigation](https://github.com/maci0/hexu-ui/blob/main/src/navigate.rs) | Named sets, project and workspace membership, optional last-visited timestamps | Active set, back/forward stack, held keys, switcher order and temporary filters |
| [Command center](https://github.com/maci0/hexu-ui/blob/main/src/ui/command_center.rs) and [search](https://github.com/maci0/hexu-ui/blob/main/src/search.rs) | Saved scopes and a bounded historical catalog of IDs and labels | Fuzzy scoring, prefix parsing, keyboard selection and rejecting replies to superseded queries. Keep live transcript search on its existing index. |
| [Composer](https://github.com/maci0/hexu-ui/blob/main/src/ui/composer.rs), profiles, broadcast, Daybreak and heartbeats | Named recipient groups and non-sensitive model preferences | Resolve every recipient again before sending. Preserve plugin behavior, provider availability, queued messages, attachments, microphone input and drafts. Never auto-send a synced draft. |
| [Queue](https://github.com/maci0/hexu-ui/blob/main/src/queue.rs), permission prompts and [Manager](https://github.com/maci0/hexu-ui/blob/main/src/manager.rs) | History of observed outcomes and references to unresolved work | Existing APIs own delivery, edit, cancel, approval and memory. Manager actions that navigate or manipulate windows must still reach a specific running client. |
| [Execution waterfall](https://github.com/maci0/hexu-ui/blob/main/src/ui/execution_timeline.rs), [turn rail](https://github.com/maci0/hexu-ui/blob/main/src/ui/turn_rail.rs) and tool details | Finalized step counts, spans, category durations and outcome per turn | Keep partial tool streams, markdown, hover, crosshairs, turn positions and previews local. Summed parallel durations can exceed wall time. |
| [Budget notices](https://github.com/maci0/hexu-ui/blob/main/src/budgets.rs), [model hints](https://github.com/maci0/hexu-ui/blob/main/src/ui/mode_rates.rs) and [context bars](https://github.com/maci0/hexu-ui/blob/main/src/compaction.rs) | Threshold crossings, observed compaction points and price revisions scoped to the billing route | Keep current provider capability checks, estimates while typing, formatting and any decision to stop a live agent on the existing path |
| [Desktop alerts](https://github.com/maci0/hexu-ui/blob/main/src/alerts.rs) and badges | Durable event ID, per-user acknowledgment, optional device claim and expiry | Each OS handles sound, quiet mode, focus, click routing and notification replacement. Delivery across an OS crash cannot be guaranteed exactly once. |
| [Tabs](https://github.com/maci0/hexu-ui/blob/main/src/tabs_layout.rs), splits, workspace presets and [session restore](https://github.com/maci0/hexu-ui/blob/main/src/session.rs) | Explicitly saved layout templates with stable target references | Do not drive another device’s live tabs. Keep monitor geometry, cursor, scroll, open cards, last selection and unsent inputs local. |
| [Stroll](https://github.com/maci0/hexu-ui/blob/main/src/ui/stroll.rs), [Vibe](https://github.com/maci0/hexu-ui/blob/main/src/band.rs), graph and visual themes | Reuse status transitions and optional historical buckets | Keep audio, animation timing, appearance previews, fonts, motion policy, textures and frame invalidation on device |
| [Clipboard](https://github.com/maci0/hexu-ui/blob/main/src/clipboard_sync.rs), voice, pairing, terminal, ports and uploads | No new shared payload | Preserve opt-in transport, filtering, OS permissions and short-lived capabilities. Do not persist content through the archive. |
| [Compact layout](https://github.com/maci0/hexu-ui/blob/main/src/ui/phone.rs) and [mobile bridge](https://github.com/maci0/hexu-ui/blob/main/mobile/src/lib.rs) | Reuse small, versioned read models if a mobile client adopts Vellum | Compact layout and native mobile are different clients. Neither gains support simply because Rust bindings exist. Keep stock connections usable. |

## Five places where the rules matter

The following designs specify what to write, how to handle concurrency and what must still work after a disconnect.

### 1. Focus sets and Board cursors

**Focus sets are the lowest-risk first feature.** Today [FocusSet::holds](https://github.com/maci0/hexu-ui/blob/main/src/navigate.rs) accepts either a workspace or its project. Preserve that distinction. Adding a project should include tomorrow’s workspaces without writing membership rows for each one.

Store a set under a stable ID, an owner, a display name and a revision. Store membership separately by set, host, kind and target. Allocate names in the create transaction using the current blank-name fallback and numeric suffix rule. On concurrent edits, use explicit add/remove operations instead of toggles. Retry a repeated add safely. Reject edits to a deleted set and retain a deletion marker until outstanding devices have reconciled. Keep selection by ID on each device. An upstream project deletion should leave a resolvable missing reference until the user removes it.

**Board has a simpler merge rule.** [mark_read](https://github.com/maci0/hexu-ui/blob/main/src/board.rs) records the maximum post ID. On a first feed without a saved position, the existing code starts at the latest post. Initialize only when both the shared cursor and the prior local position are absent. Otherwise opening a fresh laptop could clear unread posts elsewhere.

| Input in one feed generation | Expected result |
| --- | --- |
| A has seen 40, B reconnects with 32 | The reducer keeps 40 |
| Available post IDs are 38, 40, 45 and 49, including replies | Two unread posts. Subtracting 40 from 49 gives the wrong count. |
| A new device opens the feed before its cursor subscription applies | Wait for the initial result before initializing. Display an unknown badge in the interim. |
| A feed is recreated and IDs restart at 1 | Use a new verified generation. If no stable generation exists, keep the marker local or offer an explicit reset. |

A cursor sync needs no post bodies. Computing an unread count centrally would additionally require a complete set of visible post IDs, including deletions and replies. Keep that calculation local until the source supplies them.

### 2. One status record, several interpretations

[AgentSnapshot::agent_status](https://github.com/maci0/hexu-ui/blob/main/src/protocol.rs), [attention_priority](https://github.com/maci0/hexu-ui/blob/main/src/state/index.rs) and [KanbanLane::from_status](https://github.com/maci0/hexu-ui/blob/main/src/ui/better_paseo.rs) answer different questions. Normalize the snapshot once using the existing Rust logic on the observer. Store the resulting status, its rule version, host, agent, workspace, parent, observation revision, last user message and last activity. Do not send permission bodies or raw error strings to classify rows.

| Effective agent status | Attention order | Kanban lane |
| --- | --- | --- |
| Needs input | 1 | Waiting |
| Failed | 2 | Review |
| Rate limited | 3 | Review |
| Unread | 4 | Review |
| Running | 5 | Running |
| Idle | 6 | Done |

Archived membership is separate. The order is a comparator, not a rule to show all six statuses in the inbox. A pending permission can win over running. A quota notice may cease to apply after a newer user message. A workspace marked failed by the daemon can be rate limited in hexu-ui. A single persisted “priority” would lose information.

For an agent move, remove its old workspace contribution and add its new one in the same reducer. If the former newest agent leaves, look up the next newest in an index. Do the same for the most urgent status. Include subagent and ordinary counts separately. A partial page cannot establish that absent agents were removed. Only reconcile absence after a complete snapshot for that scope or an explicit deletion event.

hexu-ui already has constant-time lookups for waiting counts and latest workspace activity. The gain is a historical or cross-host view when a window lacks full state. Keeping the same indexes live in both places for a single connected desktop could cost more. Compare both paths before removing any local index.

### 3. Sweep, budgets and context estimates

Three seemingly simple indicators have different definitions of time or completeness.

- **Sweep** uses the latest visit or user message, falling back to creation. The selected workspace counts as touched now. Non-idle workspaces stay out. A script touching file timestamps should not postpone review. [Keep lasts 90 days and Snooze lasts a week](https://github.com/maci0/hexu-ui/blob/main/src/ui/sweep.rs). Extend the [deferral experiment](module.ts) with conditional undo. Undo A’s revision only if B has not superseded it. Restore the previous absolute deadline, including no deadline. The demo accepts only positive durations and cannot do this yet.
- **Budgets** currently treat Pi and OMP usage as cumulative and use lower bounds for rounded totals. Preserve missing values. Never add a cumulative snapshot to a previously accumulated total. Persist separate token and cost threshold transitions by session and policy revision, including recovery below the limit. Record an alert once per crossing. A price estimate from historical statistics is insufficient authority for cancellation.
- **Compaction** currently remembers the latest positive observation by provider and model. A shared version should also scope by host, settings fingerprint and window size where available. If those settings are unavailable, keep observations separate across hosts. Retain the distinction between an observed point and a provider default.

### 4. Spydr as a durable coordinator

This is the clearest case for moving substantial logic. [Spydr’s current implementation](https://github.com/maci0/hexu-ui/blob/main/src/spydr.rs) advances tasks, saves state, owns a run from one window and handles agent creation, reads, retries and cancellation. [The user guide](../../guides/hexu-ui.md#hive) tells users to keep hexu-ui open for launching agents.

A proposed module would own the following private records. Keep sensitive task descriptions and results in host storage unless their replication is explicitly enabled. A reference needs a retention policy of its own if the workflow must outlive provider cleanup.

| Record | Key or index | Invariant |
| --- | --- | --- |
| Run | Host and run ID | Record the run’s depth choice. Read current host-wide limits and enforce capacity across runs. |
| Task | Run and task ID, indexed by parent | One parent per child. Enforce configured depth, task and attempt limits, including unlimited options. Only the parent creates children. |
| Call | Task, attempt, role and worker seat | One logical creation key per call. Keep the returned agent ID even if it differs from the requested ID. |
| Claim | Call and generation | Only the current holder can advance a claimed call. A lost lease alone does not prove the external operation failed. |
| Decision | Task and offered result revision | Approve or return only the exact result the reviewer saw |
| Activity | Run and monotonic sequence | Preserve ordered milestones for reconnecting viewers. Bound the live window independently of archival retention. |

The module should advance affected tasks and ancestors instead of scanning every run on every client. Preserve the current transition rules before optimizing them.

1. A parent waits until all children are closed and unheld. Recheck them when a hold changes. A failed child is not closed.
2. A ready leaf queues the configured worker seats. A ready parent queues one synthesizer. Keep the decomposer, aggregator and reviewer roles distinct. Enforce total capacity at claim time across simultaneous workers.
3. An authorized host executor claims a call, records the stable creation key durably and submits it through the existing client protocol. Preserve the identifier before launching. Only use a retry path with a verified daemon deduplication guarantee.
4. The executor reports the agent ID and result reference. A stale generation cannot advance a task. Reconcile a late successful launch even after a stop so a real agent is never orphaned. Keep sibling results out of worker inputs.
5. A reviewed root either awaits user approval or closes according to its settings. Rejecting a result invalidates the old offer. Closing a child wakes only the affected ancestors.
6. A scheduled check identifies expired claims. A new worker first checks the recorded external state. For a lost response on a host without a safe lookup or deduplicated retry, expose an uncertain state for review. Never start another paid run merely because a timer fired.

**Migration boundary:** import an inactive run or create a new Vellum-owned run. Never let the current window scheduler and a host worker both advance the same run. Existing local runs keep their original owner until handed over. Losing Vellum should freeze new claims while the executor saves observations for reconciliation. Stock agent controls remain usable.

### 5. Arena and bug reports

Reuse the claim and decision rules only after the Spydr executor is reliable.

- [Arena](https://github.com/maci0/hexu-ui/blob/main/src/arena.rs) needs two successful final submissions before creating one judge call. Partial text followed by an error is insufficient. Preserve first-line verdict parsing and the cancellation of late-created agents. Closing a window currently has consequences for work in flight. Explicitly choose whether a new round should continue in the background.
- [Bug reports](https://github.com/maci0/hexu-ui/blob/main/src/bug_reports.rs) have Cause, Issue, Fix and Pull steps with separate consent. Store a versioned decision against the exact target and artifact. A changed patch invalidates earlier approval. A host must recheck the sandbox and repository before acting. Reconcile an existing issue or pull request after a lost reply before retrying. Never grant unattended publishing merely because a database row changed.

## Subscription lifetime and recovery

The [history design](history.md#how-the-ui-reads-history) shows how the client combines archived turns with live streams. Do not stream the entire archive to reconstruct an ordinary sidebar.

| Lifetime | Subscribe to | Release or recover |
| --- | --- | --- |
| Signed-in user | Accessible hosts, named focus sets, small preferences and counts | On logout or access loss, clear protected rows, cached previews and subscriptions for that identity |
| Selected host | Active workspace summaries and the viewer’s relevant cursors | Change the connection generation on switch. Discard late callbacks from the prior generation. |
| Visible screen | A bounded page of cards, one run’s task tree, one neighborhood of the graph or a visible date range | Replace subscriptions as scope changes. Bound overlapping pages and deduplicate by stable ID. |
| Historical detail | A page before a stable time and ID boundary, with a fixed observation cutoff if consistency is required | Explicitly load older pages. New arrivals should not move the reader’s current selection. |
| Active interaction | No new database dependency | Keystrokes, pointer movement, scrolling and frame construction use ready local data |

Process SDK callbacks on a worker. Publish coherent batches to the UI. Apply them through the existing state change mechanism and invalidate affected [retained panes](https://github.com/maci0/hexu-ui/blob/main/src/pane.rs). A subscription’s initial snapshot must replace only its own scope. Removing a row from a page does not establish deletion in the archive. On permission loss, stop serving previously cached protected data. If immediate revocation is required, disallow offline access to that class of records.

Use additive [schema migrations](https://spacetimedb.com/docs/databases/automatic-migrations/) and version public views separately from the daemon protocol. Keep an older client in the release test. If the module is incompatible, disable its integration for that connection. Never fall back to starting a second workflow coordinator.

## Decision and verification plan

Evaluate each phase separately. Run synthetic data in isolated homes with a pinned upstream daemon and the fork. Keep live providers and chargeable external actions out of fault injection.

| Phase | Evidence to collect | Reject or revise the design if… |
| --- | --- | --- |
| 1. Focus sets, Board cursors and Sweep | Two clients edit concurrently. Reconnect an old device, reset a feed, undo a superseded deferral, revoke access and sign in as another user. | An offline edit reverses a newer decision, unread counts disappear, or a prior user’s data remains visible. |
| 2. Archive and history | Capture provider-only and daemon sessions. Remove fixture roots, wipe client caches and restore from backup on a fresh client. Compare graph links, token buckets and coverage against known inputs. | Missing data looks complete, a deleted session reappears after intentional purge, or totals double count. |
| 3. Status views | Feed identical snapshot sequences to existing Rust indexes and the module. Include partial pages, an agent move, subagent filters, a quota stop and new work. Compare every transition. | The active client regresses behind its current daemon, or summaries disagree without an explicit coverage gap. |
| 4. Spydr | Compare transition logs against the [existing Spydr tests](https://github.com/maci0/hexu-ui/blob/main/src/spydr.rs). Kill the worker before submission, after creation but before acknowledgment, during result collection and after approval. Race two claimants. | A paid action is duplicated, a sibling sees another worker’s result, a paused parent advances, or a late-created agent escapes reconciliation. |
| 5. Optional integrations | Replay Arena cancellation and changed-artifact consent cases with fake executors. Exercise a stock client concurrently. | A background action runs without current authority or compatibility requires patching upstream. |

For each phase compare local-only, connected and reconnecting modes on identical inputs. Record bytes and rows per initial subscription, update fan-out, reducer time, worker CPU, peak client and server memory, disk growth, cold start and time to visible change. For desktop changes measure whole-frame p50/p95/p99, cycles and instructions separately from GPU time. Track how many local writers and reconciliation paths can actually be retired. No benchmark or code-size reduction is claimed here.

**Decision rule:** a single-device deployment that only needs durable history should first compare against a collector writing SQLite. Vellum earns its ongoing operational cost when multiple clients share decisions or a workflow must continue without a window. A complete rewrite of the UI state model is unnecessary for either benefit.
