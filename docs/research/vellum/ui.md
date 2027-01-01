# Vellum as a backend for TPUI

**Start with focus sets and Board read markers. Build the session archive as the common source for historical screens. Choose Spydr as the first substantial workflow moved out of desktop.** Preferences need cross-device agreement, history needs pre-deletion capture, and Spydr needs a coordinator that survives window close.

The [running experiment](README.md) proves private per-user deferrals and revision checks. Below is a proposed mapping from this checkout and linked SpacetimeDB docs covering TPUI's [22 active views](../../../native/tpui/src/state.rs), [10 Explorer tabs](../../../native/tpui/src/state/explorer.rs), and shared controls, without assuming every host advertises every feature.

[Mechanisms](#which-spacetimedb-feature-does-the-work) · [Desktop views](#inventory-of-desktop-views) · [Explorer](#explorer-tabs) · [Shared controls](#shared-controls-and-decisions) · [Workflow designs](#five-places-where-the-rules-matter) · [Verification](#decision-and-verification-plan)

## What changes for a user?

Starting a run on a workstation, checking from a laptop, and reopening after provider session cleanup:

1. Laptop receives saved focus sets and Board read positions; selecting a set on one device leaves the other's selection alone.
2. Both devices show identical task dependencies, review decisions, and session history; a workstation worker keeps launching approved work while windows are closed.
3. Post-cleanup, runs, usage, agents, outcomes, and gaps remain; playback requires explicit content retention, and a historical row never implies provider resumability.

Step 1 needs DB + clients; step 2 adds an execution worker; step 3 adds a per-host collector. All three can share one host process with separate authorization roles.

## Four ways to map an existing feature

Authoritative writer determines the mapping; two writable copies of an upstream feature create silent conflicts with stock clients.

| Treatment | Authoritative writer | Vellum role | Code removable in connected mode |
| --- | --- | --- | --- |
| Own | Vellum reducer | Validate command, commit private rows, publish caller's view | Per-device merge and bespoke UI-only state sync |
| Derive | Existing daemon, plugin, or host observer | Read-only summary with source, revision, freshness | Repeated historical scans/aggregation per device with full coverage |
| Coordinate | Vellum (decisions), host (external effects) | Record workflow transitions, claims, outcomes | Window ownership, local checkpoints, client-driven advancement for migrated runs |
| Keep | Existing client, daemon, or plugin | No Vellum dependency | None (extra round trip adds failure modes) |

### Which SpacetimeDB feature does the work?

| Mechanism | Concrete use | Design constraint |
| --- | --- | --- |
| [Private tables & ACLs](https://spacetimedb.com/docs/tables/access-permissions/) | Read positions, case state, normalized session facts | Check writer authority and reader membership; ID possession proves neither. |
| [Transactional reducers](https://spacetimedb.com/docs/functions/reducers/) | Allocate unique focus name, advance cursor, close task + update parent | Retries must have no external effects; use stable command IDs across reconnects. |
| [Sender-specific views](https://spacetimedb.com/docs/functions/views/) | Caller's sets or inspectable workspaces | Enforce access inside view; anonymous views only for identical non-sensitive data. |
| [Indexes](https://spacetimedb.com/docs/tables/indexes/) & [table design](https://spacetimedb.com/docs/tables/performance/) | Seek by `(owner, host)`, `(run, parent)`, `(session, time)` | Index transition reads; split hot counters from large descriptions (small results can still scan wide). |
| [Subscriptions](https://spacetimedb.com/docs/clients/subscriptions/) & [pagination](https://spacetimedb.com/docs/how-to/app-patterns/pagination/) | Subscribe to small lists; load runs/history pages on demand | Subscription SQL lacks `ORDER BY`/`LIMIT`; bound inside views or indexed ranges and sort deterministically on client. |
| [Scheduled tables](https://spacetimedb.com/docs/tables/schedule-tables/) | Reconsider snooze, reclaim lease, roll up old facts | Missed ticks can skip and overdue rows fire out of order; recheck deadline/revision and reconcile after restart. |
| [Event tables](https://spacetimedb.com/docs/tables/event-tables/) | Optional transient activity pulses for connected viewers | Disappear post-transaction; never the sole record for alerts, approvals, jobs, or archive facts. |
| [Rust SDK](https://spacetimedb.com/docs/clients/rust/) | Background conn, initial snapshot, change callbacks, confirmed reads | Use confirmed reads for durable handoffs; external effects still require independent host evidence. |
| [Procedures](https://spacetimedb.com/docs/functions/procedures/) | Optional HTTP enrichment (e.g. versioned public price catalog) | HTTP + DB are not atomic; keep credentials and provider actions in existing host integrations. |

## Inventory of desktop views

Identifiers match the Rust `ActiveView` enum so new views can be checked against this list.

| ActiveView | Proposed server logic | Existing boundary (must still work offline) |
| --- | --- | --- |
| Conversation | Derive session/turn/tool summaries, last activity, model changes, historical links | Live [timeline](../../../native/tpui/src/timeline_cache.rs), stream assembly, command delivery, permissions, local find, cached rendering |
| NewWorkspace | Own optional named launch presets and recent target IDs | [Workspace creation](../../../native/tpui/src/state/workspaces.rs), path/Git validation, failure recovery on live host; unsent drafts local |
| BetterPaseoTasks | Derive lane counts and cross-host review list from normalized agent facts | [Kanban](../../../native/tpui/src/ui/better_paseo.rs) represents agents (distinct from provider todos and Board); local keyboard nav/availability |
| Schedules | Derive cross-host run history, next deadlines, missed-outcome warnings | [Schedules/heartbeats](../../../native/tpui/src/ui/schedules.rs) keep upstream writer/timer; never add a 2nd launch trigger |
| Processes | Derive low-frequency per-project resource history and cleanup findings | [Resource probes](../../../native/tpui/src/processes.rs), live samples, PID identity checks, signals, CPU limits stay on host |
| Skills | Derive installed versions, target host, last observed drift | [Skills](../../../native/tpui/src/skills.rs) install/validation stay target-local; avoid copying skill bodies by default |
| Subscriptions | Derive opt-in redacted quota snapshots and reset times | [Accounts](../../../native/tpui/src/accounts.rs) owns auth, switching, selection; cache no tokens |
| Aliases | Derive searchable alias directory reported by plugin | Preserve [plugin](../../../plugins/alias/) resolution/mutation; never shadow a rename |
| Cleanup | Derive candidates with risk reasons and observation times | [Stale detection](../../../native/tpui/src/stale.rs) requires live activity/worktree/in-use checks; old assessment never authorizes removal |
| Yolo | Keep (at most redacted expiring observation of host mode) | [Permission mode](../../../native/tpui/src/ui/yolo.rs) and expiry stay under existing controls; never restore auth from preference sync |
| AotPlugin | Own optional per-user presentation prefs keyed by `(plugin, schema_ver)` | [Plugin runtime](../../../native/tpui/src/plugin_aot.rs) owns state, capabilities, actions; require explicit per-integration contract |
| Settings | Own allowlisted portable prefs, focus sets, saved layouts | [Local config](../../../native/tpui/src/config.rs) keeps device overrides; daemon settings, pairing, upgrades, OS-conflicting shortcuts, secrets keep current owners |
| AgentGraph | Derive identity links, time-bounded edges, first/last observation, replay buckets | [Graph rendering](../../../native/tpui/src/ui/agent_graph.rs), camera, selection, animation local; preserve unknown links as unknown |
| Arena | Coordinate participants, completion barriers, judge eligibility, verdict, history | [Arena](../../../native/tpui/src/arena.rs) still needs worker for launches, late cancels, answer extraction; duel/timing/theme local |
| Spydr | Coordinate task trees, holds, retries, reviews, concurrency, claims | [Hive](../../../native/tpui/src/hive.rs) needs executor for worktrees, provider calls, collection, cancellation (see below) |
| Terminal | Keep (optional named layout of reconnectable session IDs) | [Terminal](../../../native/tpui/src/terminal.rs) byte order, input, replay offsets, screen buffers, search stay existing; never replicate keystrokes |
| Browser | Keep (opt-in named bookmarks excluding sensitive params) | [Browser](../../../native/tpui/src/browser.rs) nav, scheme checks, cookies, screenshots, input, live pages stay outside Vellum |
| Statistics | Derive corrected usage buckets, project totals, model/effort breakdowns, calendar summaries | [Readers](../../../native/tpui/src/statistics/readers.rs) parse host files; chart layout, date selection, formatting local |
| Map | Reuse sidebar workspace summaries; optional named groupings | [Tile placement](../../../native/tpui/src/ui/workspace_map.rs), zoom, hit testing local |
| Sweep | Own keep/snooze decisions and conditional undo; derive candidates only with adequate visit coverage | [Sweep](../../../native/tpui/src/ui/sweep.rs) keeps local order, filters, progress, selection, confirmation |
| ImportSessions | Derive discovered session IDs, import links, coverage, duplicate warnings | [Import](../../../native/tpui/src/session_import.rs) needs live source and host support; archived metadata cannot recreate provider files |
| BugReports | Coordinate case milestones, review gates, artifact refs, duplicate detection | [Bug reports](../../../native/tpui/src/bug_reports.rs) keep crash detection, redaction, sandbox checks, credentials, publishing on authorized host |

## Explorer tabs

Share one dataset across Explorer, Overview, and workspace cards instead of per-widget tables.

| ExplorerTab | Useful shared result | Keep at source or device |
| --- | --- | --- |
| Files | Optional recent file refs scoped to `(repo, rev)` | [Directory listings](../../../native/tpui/src/state/explorer.rs), unsaved files, editor state, permissions, bounded caches |
| Changes | Change counts and review marks keyed by `(repo, base, head, worktree_rev)` | [Diff construction](../../../native/tpui/src/diff_cache.rs), live hunks, split widths, scroll, Git mutations; invalidate marks on content change |
| Tasks | Per-agent completed/total and last observed todo state | [Provider todos](../../../native/tpui/src/ui/explorer/tasks.rs) stay provider-owned; missing partial snapshot does not complete a task |
| Disk | Timestamped size totals and trends per workspace | [Measurement](../../../native/tpui/src/worktrees.rs), path resolution, deletion checks |
| Processes | Reuse Processes view summaries | Live process trees and actions; reused PID is a new process |
| Subagents | Stable parent/child links and historical outcomes | [Provider tree](../../../native/tpui/src/ui/explorer/subagents.rs) and archive controls need live agent state |
| Board | Per-`(user, host, workspace, feed_gen)` read cursor | [Board](../../../native/tpui/src/board.rs) posts, replies, pins, delivery stay plugin-owned; drafts and scroll-follow local |
| Sortie | Last known session status/expiry if exposed | [Plugin UI](../../../native/tpui/src/ui/explorer/sortie.rs), VM provisioning, credentials, transfers, commands |
| Cua | At most redacted availability indicator | [Computer Use](../../../native/tpui/src/cua.rs) streams, input, private desktops, control permissions |
| Memory | Optional counts by category and last update | [Manager memory](../../../native/tpui/src/ui/explorer/memory.rs) text/edits/deletes stay with owner; never copy private memory into generic index by default |

## Shared controls and decisions

| Consumer | Share | Keep local or upstream |
| --- | --- | --- |
| [Sidebar](../../../native/tpui/src/ui/sidebar.rs), inbox, Map, Kanban, [Overview](../../../native/tpui/src/ui/overview.rs) | Single agent summary + single workspace summary with visible category counts | Live permission prompts, selection, subagent visibility, pin order, naming mode, grouping, hit testing, row heights |
| [Focus sets & nav](../../../native/tpui/src/navigate.rs) | Named sets, project/workspace membership, optional last-visited timestamps | Active set, back/forward stack, held keys, switcher order, temporary filters |
| [Command center](../../../native/tpui/src/ui/command_center.rs) & [search](../../../native/tpui/src/search.rs) | Saved scopes, bounded historical ID/label catalog | Fuzzy scoring, prefix parsing, keyboard selection, dropping superseded replies; live transcript search keeps existing index |
| [Composer](../../../native/tpui/src/ui/composer.rs), profiles, broadcast, Daybreak, heartbeats | Named recipient groups, non-sensitive model prefs | Re-resolve recipients pre-send; keep plugin behavior, provider availability, queues, attachments, mic, drafts; never auto-send synced drafts |
| [Queue](../../../native/tpui/src/queue.rs), permission prompts, [Manager](../../../native/tpui/src/manager.rs) | Observed outcome history and unresolved work refs | Existing APIs own delivery, edit, cancel, approval, memory; window-acting Manager requests still target a live client |
| [Execution waterfall](../../../native/tpui/src/ui/execution_timeline.rs), [turn rail](../../../native/tpui/src/ui/turn_rail.rs), tool details | Finalized step counts, spans, category durations, turn outcomes | Partial tool streams, markdown, hover, crosshairs, turn positions, previews local; summed parallel spans can exceed wall time |
| [Budgets](../../../native/tpui/src/budgets.rs), [model hints](../../../native/tpui/src/ui/mode_rates.rs), [context bars](../../../native/tpui/src/compaction.rs) | Threshold crossings, compaction points, billing-route price revisions | Provider checks, typing estimates, formatting, live stop decisions stay on existing path |
| [Desktop alerts](../../../native/tpui/src/alerts.rs) & badges | Durable event ID, per-user ack, optional device claim/expiry | OS sound, quiet mode, focus, click routing, replacement; delivery across OS crash is not guaranteed exactly once |
| [Tabs](../../../native/tpui/src/tabs_layout.rs), splits, workspace presets, [session restore](../../../native/tpui/src/session.rs) | Explicitly saved layout templates with stable target refs | Never drive another device's live tabs; monitor geometry, cursor, scroll, open cards, selection, unsent inputs stay local |
| [Stroll](../../../native/tpui/src/ui/stroll.rs), [Vibe](../../../native/tpui/src/band.rs), graph, themes | Status transitions and optional historical buckets | Audio, animation timing, previews, fonts, motion policy, textures, frame invalidation stay local |
| [Clipboard](../../../native/tpui/src/clipboard_sync.rs), voice, pairing, terminal, ports, uploads | None | Opt-in transport, filtering, OS permissions, short-lived capabilities; do not archive content |
| [Compact layout](../../../native/tpui/src/ui/phone.rs) & [mobile bridge](../../../native/tpui/mobile/src/lib.rs) | Small versioned read models if mobile adopts Vellum | Distinct clients; Rust bindings alone don't add support; keep stock connections usable |

## Five places where the rules matter

### 1. Focus sets and Board cursors

**Focus sets are the lowest-risk first feature.** [FocusSet::holds](../../../native/tpui/src/navigate.rs) accepts either a workspace or its project; preserve this so adding a project includes future workspaces without per-workspace membership rows.

Store sets by `(stable ID, owner, display name, revision)` and membership by `(set, host, kind, target)`. Allocate names in the create tx with the current blank-name fallback and numeric suffix rule. Use explicit add/remove ops (never toggles), make repeated adds idempotent, reject edits to deleted sets, retain tombstones until devices reconcile, keep selection by ID per device, and preserve missing upstream project refs until user removal.

**Board cursor:** [mark_read](../../../native/tpui/src/board.rs) keeps the maximum post ID. On a first feed with no saved position, existing code starts at the latest post—initialize only when both shared cursor and prior local position are absent, so opening a fresh laptop never clears unread posts elsewhere.

| Input in one feed generation | Expected result |
| --- | --- |
| A has seen 40, B reconnects with 32 | Reducer keeps 40 |
| Visible post IDs: 38, 40, 45, 49 (incl. replies) | 2 unread (subtracting `49 - 40` is wrong) |
| New device opens feed before cursor sub applies | Wait for initial result before initializing; show unknown badge meanwhile |
| Feed recreated, IDs restart at 1 | Require new verified generation; without one, keep marker local or offer explicit reset |

Cursor sync needs no post bodies; keep unread counting local until the source provides complete visible post IDs (incl. deletions/replies).

### 2. One status record, several interpretations

[AgentSnapshot::agent_status](../../../native/tpui/src/protocol.rs), [attention_priority](../../../native/tpui/src/state/index.rs), and [KanbanLane::from_status](../../../native/tpui/src/ui/better_paseo.rs) answer different questions. Normalize once on the observer using existing Rust logic; store `(status, rule_ver, host, agent, workspace, parent, obs_rev, last_user_msg, last_activity)`. Never send permission bodies or raw error strings for classification.

| Effective agent status | Attention order | Kanban lane |
| --- | --- | --- |
| Needs input | 1 | Waiting |
| Failed | 2 | Review |
| Rate limited | 3 | Review |
| Unread | 4 | Review |
| Running | 5 | Running |
| Idle | 6 | Done |

Archived membership is separate; order is a comparator, not a rule to show all 6 statuses in inbox. Pending permissions can beat running; a newer user message can clear quota state; daemon-failed workspaces can be rate-limited in TPUI—persisting one "priority" loses information.

On agent move, update old and new workspace contributions in one reducer, indexing next-newest activity and most urgent status, separating subagent and ordinary counts. Partial pages cannot prove deletion; reconcile absence only on complete scoped snapshot or explicit delete event. Compare costs before dropping TPUI's existing O(1) local indexes for single-host use.

### 3. Sweep, budgets and context estimates

- **Sweep:** uses latest visit or user message (creation fallback); selected workspace counts as touched now; non-idle excluded; file mtimes must not postpone review. [Keep = 90 d, Snooze = 7 d](../../../native/tpui/src/ui/sweep.rs). Extend [deferral experiment](module.ts) with conditional undo (undo A's rev only if B has not superseded it, restoring prior absolute deadline including none; current demo accepts only positive durations).
- **Budgets:** Pi/OMP usage is cumulative with lower bounds for rounded totals. Preserve missing values; never add cumulative snapshots to accumulated totals. Persist token and cost threshold transitions by `(session, policy_rev)` including recovery below limit; alert once per crossing. Historical price estimates cannot authorize cancellation.
- **Compaction:** scope shared positive observations by `(provider, model, host, settings_fingerprint, window_size)` (keep hosts separate when settings unavailable); distinguish observed point from provider default.

### 4. Spydr as a durable coordinator

[hive.rs](../../../native/tpui/src/hive.rs) currently drives tasks, state, agent creation, reads, retries, and cancellation from one window ([Hive guide](../../guides/tpui.md#hive) requires keeping TPUI open). Keep sensitive task descriptions/results on host unless replication is opted in, with independent retention for refs outliving provider cleanup.

| Record | Key / index | Invariant |
| --- | --- | --- |
| Run | `(host, run_id)` | Store depth choice; enforce current host-wide capacity across runs. |
| Task | `(run, task_id)`, indexed by `parent` | 1 parent/child; enforce depth, task, attempt limits (incl. unlimited); only parent creates children. |
| Call | `(task, attempt, role, worker_seat)` | 1 logical creation key/call; keep returned agent ID even if different from requested. |
| Claim | `(call, generation)` | Only current holder advances; lost lease alone does not prove external failure. |
| Decision | `(task, offered_result_rev)` | Approve/return only the exact reviewed result. |
| Activity | `(run, monotonic_seq)` | Ordered milestones for reconnecting viewers; bound live window separately from archive retention. |

Advance only affected tasks/ancestors while preserving transition rules:
1. Parent waits until all children are closed and unheld (failed != closed); recheck on hold changes.
2. Ready leaf queues configured worker seats; ready parent queues 1 synthesizer; keep decomposer/aggregator/reviewer roles distinct; enforce total capacity at claim time across workers.
3. Authorized host executor claims call, persists stable creation key before launch, submits via existing client protocol; retry only with verified daemon deduplication.
4. Executor reports agent ID + result ref; stale generations cannot advance; reconcile late successful launches even post-stop (no orphan agents); isolate sibling worker inputs.
5. Reviewed root awaits approval or closes per settings; rejection invalidates old offer; closing a child wakes only affected ancestors.
6. Scheduled checks find expired claims; successor verifies external state first; on lost reply without safe lookup/dedup, surface uncertain state for review—never start another paid run merely because a timer fired.

**Migration boundary:** import inactive runs or start new Vellum-owned runs; never let window scheduler and host worker advance the same run. Existing local runs keep their owner until handed over. Vellum outage freezes new claims while executor queues observations for reconciliation; stock agent controls stay usable.

### 5. Arena and bug reports

Adopt only after Spydr executor is reliable:
- [Arena](../../../native/tpui/src/arena.rs): requires 2 successful final submissions before 1 judge call (partial text + error insufficient); preserve first-line verdict parsing and late-agent cancellation; make background continuation after window close explicit.
- [Bug reports](../../../native/tpui/src/bug_reports.rs): Cause, Issue, Fix, Pull steps require separate versioned consent against exact target/artifact (patch edits invalidate prior approval); host rechecks sandbox/repo pre-action and reconciles existing issue/PR after lost reply; DB changes never grant unattended publishing.

## Subscription lifetime and recovery

Combine archived turns with live streams per [history.md](history.md#how-the-ui-reads-history); never stream the full archive for an ordinary sidebar.

| Lifetime | Subscribe to | Release / recover |
| --- | --- | --- |
| Signed-in user | Accessible hosts, focus sets, small prefs, counts | Logout/revocation clears protected rows, cached previews, subscriptions |
| Selected host | Active workspace summaries, viewer cursors | Bump connection generation on switch; drop prior-generation callbacks |
| Visible screen | Bounded card page, 1 run tree, 1 graph neighborhood, or visible date range | Replace subs on scope change; bound overlaps and dedup by stable ID |
| Historical detail | Page before `(time, id)` under fixed cutoff when consistency needed | Load older pages explicitly; new arrivals must not shift selection |
| Active interaction | No new DB dependency | Keystrokes, pointer, scroll, frame build read local state only |

Handle SDK callbacks on a worker, publish coherent batches to UI via normal state updates, and dirty affected [retained panes](../../../native/tpui/src/pane.rs). Initial snapshots replace only their own scope; row absence from a page does not imply archive deletion. Stop serving cached protected data on permission loss (disallow offline cache when immediate revocation is required).

Use additive [schema migrations](https://spacetimedb.com/docs/databases/automatic-migrations/) and version views separately from daemon protocol; keep an older client in release tests; disable incompatible module connections without spawning a 2nd coordinator.

## Decision and verification plan

Evaluate phases separately on synthetic data in isolated homes against pinned upstream daemon and fork (no live providers or billable external actions during fault injection).

| Phase | Evidence | Reject or revise if… |
| --- | --- | --- |
| 1. Focus sets, Board, Sweep | Concurrent 2-client edits, old-device reconnect, feed reset, undo superseded deferral, access revocation, user switch | Offline edit reverts newer decision, unreads vanish, or prior user data remains visible |
| 2. Archive & history | Capture provider-only + daemon sessions; delete roots, wipe caches, restore backup on fresh client; verify graph/tokens/coverage | Missing data looks complete, purged session resurrects, or totals double-count |
| 3. Status views | Feed identical snapshots (partial pages, agent move, subagent filters, quota stop, new work) to Rust indexes and module | Active client regresses vs daemon or summaries disagree without explicit coverage gap |
| 4. Spydr | Match transition logs to [existing Hive tests](../../../native/tpui/src/hive.rs); kill worker pre-submit, post-create/pre-ack, during collect, post-approval; race 2 claimants | Paid action duplicates, sibling sees peer result, paused parent advances, or late agent escapes reconciliation |
| 5. Optional integrations | Replay Arena cancellation and changed-artifact consent with fake executors + concurrent stock client | Background action runs without authority or requires patching upstream |

Compare local-only, connected, and reconnecting modes on identical inputs: initial sub bytes/rows, fan-out, reducer/worker CPU, peak client/server RAM, disk growth, cold start, time to visible change, desktop whole-frame p50/p95/p99 + cycles/instructions separate from GPU time, and retired local sync paths (no speedup or code-size claim is made here).

**Decision rule:** single-device durable history alone should compare against collector-owned SQLite first; Vellum justifies its operational cost when multiple clients share decisions or workflows outlive open windows. Neither requires rewriting TPUI's UI state model.
