# Could SpacetimeDB carry Paseo’s server logic and preserve TPUI history?

**Pilot a shared session catalog with usage and lineage in one SpacetimeDB module.** Keep SQLite for local startup, timeline reads and disposable caches. Run an independent collector on the daemon host so history accumulates even when TPUI is closed. If the only goal is surviving Claude or Codex cleanup, the same capture policy in collector-owned SQLite is the simpler solution.

The reason to try SpacetimeDB is how much application code it could replace. A single transaction could accept a turn, update session activity, attribute tokens to a model, link a child agent and change the rows visible to every connected client. The [live delivery study](vellum/sync.md) identifies which synchronization code a pilot could retire and which reconciliation work remains.

The [matched SQLite and SpacetimeDB comparison](vellum/probe/native/sqlite.md) measures the local access paths. See the [research index](vellum/README.md) for the retention design, feature inventory and working prototype. The [libSQL and Turso study](turso-vs-sqlite.md) covers other engines.

## What survives today

Consider a project whose provider directory disappears six months after the last turn.

| Evidence | What TPUI can still know | Limit |
| --- | --- | --- |
| [Statistics store](../../native/tpui/src/statistics/store.rs) | Captured usage by time slot and context, including model, session, effort, cache tokens and edit counts | Aggregates cannot reconstruct individual turns. Prompt text has its own storage and needs a separate retention decision. |
| [Agent graph](../../native/tpui/src/agent_graph/store.rs) | Saved agent records keyed by server and agent, plus observed history relationships. A newer snapshot without history preserves the prior history. | Coverage depends on what the graph observed. |
| Paseo catalog (`paseo/packages/server/src/server/agent/agent-catalog-storage.ts`) and timeline (`paseo/packages/server/src/server/agent/timeline/internal/sqlite-backend.ts`) | Independently stored Paseo records and timeline rows remain available while the daemon retains them. | A provider session may never have entered Paseo. A stored conversation does not establish provider resumability. |
| [Session import](../../native/tpui/src/session_import.rs) and [timeline cache](../../native/tpui/src/timeline_cache.rs) | Recently viewed content may remain cached. | The cache evicts entries. Discovery cannot import a vanished source. |

**The gap is the interval between creation and capture.** A CLI-only session created and deleted while every collector is offline may leave no evidence. Changing databases cannot recover it. Track coverage by source and show the last successful scan, capture gaps and whether the original is still available.

## What could run inside the database?

A [module](https://spacetimedb.com/docs/databases) defines tables and server functions. Organize one deployment into the following areas so related writes can commit together. These are proposed boundaries, ordered by migration priority. The final two rows are fork-only options.

| Area | Logic to move into the module | What stays outside |
| --- | --- | --- |
| Session catalog | Resolve provider aliases, apply newer field revisions, preserve title and workspace history, maintain recent and archived listings. Replace archive-specific filtering and merge logic first. | Agent manager (`paseo/packages/server/src/server/agent/agent-manager.ts`) owns live processes, provider switching and resume checks. Keep the operational catalog authoritative during the pilot. |
| Usage and graph | Deduplicate source events, update usage buckets, link parents and children, resolve late-arriving edges and maintain last activity. Replace per-client accumulation for covered hosts. | [Provider readers](../../native/tpui/src/statistics/readers.rs) decode files. TPUI formats costs and lays out the graph. Keep raw counts so price changes can be applied later. |
| Live lists | Expose authorized workspace summaries, unread markers per viewer and recent activity. Subscriptions can replace initial fetch plus custom change delivery for migrated lists. | Socket ownership (`paseo/packages/server/src/server/session/owned-subscriptions/index.ts`) remains for legacy clients, terminals, streaming and request cancellation. |
| Schedules | Store cadence, claim each due slot once, track leases, record completion and schedule the next wake. This covers much of the state handling around claimDueRun and finishRun (`paseo/packages/server/src/server/schedule/service.ts`). | Workers create worktrees, launch agents, inspect surviving runs and clean up. Preserve missed-run and restart semantics before switching owners. |
| Command receipts | Atomically validate a request fingerprint, reserve an ID and enqueue work. Expose completion by ID using the semantics of message receipts (`paseo/packages/server/src/server/message-receipts/receipts-table.ts`). | The daemon delivers to the provider. A receipt cannot prove an external process acted exactly once. Defer this migration until recovery is tested. |

[Reducers](https://spacetimedb.com/docs/functions/reducers/) run transactional database logic and can be retried. Keep filesystem access, credentials and process control in the daemon. [Scheduled calls](https://spacetimedb.com/docs/tables/schedule-tables) can drive expiry, rollups and due work. [Procedures](https://spacetimedb.com/docs/functions/procedures) can make HTTP requests, but an HTTP effect cannot roll back with a database write. Keep provider integrations in existing host workers.

For example, a scheduled reducer inserts a job keyed by schedule and due time. A daemon claims it with an expiring lease and receives a generation number. Completion must match that generation. If the daemon dies after launching the agent, its successor looks up the existing run before retrying. If execution is uncertain, surface it for reconciliation. Never blindly resend an undeduplicated command.

## A retention contract independent of the engine

Use a stable archive ID. Associate it with scoped provider identities (host, account, provider, native session ID) and separate Paseo agent links. A provider switch can give one agent multiple sessions. A path rename must never create a second session.

1. **Capture at the host.** Record Paseo lifecycle events as they happen. Scan existing provider roots read-only, watch for changes and reconcile on startup and after missed notifications. Persist normalized facts in a private local queue before advancing file offsets. Handle rotation, truncation and incomplete trailing records. A queued filename alone is useless after deletion.
2. **Commit a bounded batch.** A proposed `ingest_batch` reducer verifies the writer’s host scope, rejects purged identities, records stable event IDs and updates session, relationship, usage and coverage rows together. Acknowledge only after commit. Replay unacknowledged batches after reconnect. Keep deduplication evidence as long as old data can be replayed.
3. **Resolve overlap explicitly.** Use Paseo for workspace membership and user edits, provider records for measured usage. Never sum both reports of one turn. Convert cumulative counters to deltas per stream with reset handling. Apply corrections by replacing the old contribution. Late observations can fill gaps without reverting newer fields.
4. **Separate absence from erasure.** Record missing, inaccessible and unknown sources separately. Keep captured facts through routine cleanup. Show historical sessions read-only when resume is unavailable. An explicit forget action must remove linked facts, adjust aggregates, clear queued copies and prevent reimport through a minimal suppression record. Apply the same policy on backup restore.

Default to identifiers, timestamps, provider/model settings, project links, lineage, outcomes, token counts, edit counts, compaction markers and provenance where available. Treat titles and paths as sensitive. Keep prompts, tool payloads, diffs, attachments and full transcripts out of the shared archive by default. If future conversation playback matters, capture content separately before cleanup with explicit retention and access controls.

Backfill surviving sources first. Import graph-only records with their provenance. Keep historical statistics buckets separate where event IDs cannot be matched, with an explicit cutover per source. Do not fabricate turns or add overlapping totals. Preserve the old stores until parity is established.

## Keeping upstream Paseo compatible

Treat SpacetimeDB as an optional companion with its own connection. TPUI continues speaking Paseo directly. An unmodified upstream client can use the same daemon and see ordinary Paseo changes. It will have no knowledge of TPUI-only preferences or archived sessions. The source links above describe this checkout. Compatibility with specific stock releases needs integration tests.

| Configuration | What the user gets | Coverage limit |
| --- | --- | --- |
| Stock Paseo alone | Existing supported TPUI features and local persistence | No shared archive or preference sync |
| Stock Paseo plus TPUI connected to SpacetimeDB | Shared UI preferences and history captured by connected clients | Remote CLI-only sessions and activity between connections may be missed |
| Stock Paseo plus an independent collector on the daemon host | Background provider capture while TPUI is closed, plus Paseo observations through a supported authenticated client connection | Requires host access. Only collect fields the provider or negotiated API exposes. |
| TurboPaseo plus the companion | Same design with optional richer events where advertised | No fork-specific field is required for baseline reads |

Keep the collector outside the Paseo checkout. Avoid triggers, writes to `paseo.db`, imports of server internals and dependencies on private SQLite schemas. Use one designated collector per source, or deduplicate observations across clients. Bind each connection to a verified host and user identity before joining records. A sidecar login must never confer Paseo access.

- **Paseo owns live state.** Send messages, rename agents, archive workspaces and answer permissions through Paseo alone. Update the historical projection from confirmed observations. An old projection must never override a live response or enable a command. If only the archive is reachable, expose history read-only.
- **Negotiate independently.** Follow [wire negotiation](../../native/tpui/src/protocol.rs) and [state.features()](../../native/tpui/src/state.rs) for daemon capabilities. Version the companion schema separately. Missing configuration, schema mismatch or failed login must leave the normal Paseo connection usable.
- **Keep a single writer for each rule.** With stock compatibility required, leave schedule execution, command receipts and operational subscriptions in Paseo. Moving those into a module would require every writer to participate. A stock client could otherwise bypass the rule or cause a second execution.

## Which UI logic could move?

See the [desktop feature inventory and migration designs](vellum/ui.md) for every active view, Explorer tab and the rules shared across screens.

Move decisions that depend on shared facts and benefit multiple devices. Keep frame construction and immediate interaction in TPUI. Much of the relevant state already lives in [session.json](../../native/tpui/src/session.rs), so replacing SQLite alone would leave it untouched.

| UI surface | Module responsibility | TPUI responsibility |
| --- | --- | --- |
| Sidebar and history | Maintain per-workspace activity, model and usage summaries, archive filters and saved searches | Merge live rows by host and agent ID, show freshness, preserve selection and scroll, virtualize visible rows |
| Workspace cleanup | Store per-user deferrals and derive candidates from observed activity, pins and deadlines | Recheck live eligibility and request confirmation before any archive action |
| Agent graph and statistics | Resolve edges, aggregate time buckets and expose bounded neighborhoods | Lay out nodes, draw charts, handle zoom and apply display preferences |
| Cross-device workspace setup | Sync opt-in saved tab groups and named layout presets by stable workspace IDs | Apply a preset explicitly, adapt it to the screen and skip unavailable workspaces |
| Composer and window | No shared state by default | Keep drafts, pasted images, cursor, focus, open cards, active tabs, window geometry and permission modes local |

### A first UI experiment

Use [workspace cleanup](../../native/tpui/src/navigate.rs) to test the split. Today TPUI excludes pinned and deferred workspaces from a list of workspaces idle for a week. On laptop A, deferring a workspace should remove it from desktop B’s suggestions without changing either device’s active tab.

1. A updates the local list immediately and submits a user-scoped deferral with a request ID and expected revision. On rejection, restore the confirmed value and show the error. Ignore responses superseded by newer input.
2. The module checks ownership and revision, stores the deadline and publishes the change. A scheduled call can reconsider the row at expiry. Check the current revision before applying an old timer. Time passing alone need not produce a subscription update.
3. B receives the change on a worker. Apply it through the normal state update path, mark the affected [retained panes](../../native/tpui/src/pane.rs) dirty and request a repaint. Keep network waits, queries and full-list scans off the input-to-frame path.
4. Start by syncing only deferrals. Keep eligibility local until the companion has complete activity and pin data. With sync disabled, preserve local behavior. During an outage, label local changes as unsynced and reconcile by revision on reconnect.

The immediate payoff is shared decisions across devices. Rendering still costs the same work per changed row unless measurements show otherwise. A module can eliminate duplicate list derivation across clients only for inputs it actually owns or reliably observes.

## How clients would benefit

Start with a self-hosted database beside one daemon. Keep raw tables private, authorize writers and expose only caller-scoped [views](https://spacetimedb.com/docs/tables/access-permissions). A workspace filter chosen by a client is never an authorization boundary. A shared deployment across hosts would also need identity mapping and a policy for which metadata may leave each host.

Use a direct Rust SDK subscription to one authorized, bounded recent-session view. [Subscriptions](https://spacetimedb.com/docs/clients/subscriptions/) populate a local client cache and deliver changes. Keep older history paged, process updates off the UI thread and retain the local startup snapshot for offline use. Gate new daemon capabilities for older peers.

Keep timeline search, compressed conversation caching and direct local reads on SQLite. Moving those would require replacing the existing read path and measuring large transcript transfers. SpacetimeDB’s [commit log and storage tiers](https://spacetimedb.com/docs/intro/faq) provide persistence. They do not replace independent backups, tested restores or an export format for leaving the service.

## Decision experiment

Compare collector-owned SQLite and SpacetimeDB using identical normalized input and two clients. Keep production writes and scheduling unchanged. Run in isolated homes with synthetic sessions.

- Test a pinned stock release and the current fork with the companion absent, connected and interrupted. Connect an upstream client concurrently. Verify ordinary commands execute once, changes appear in both clients and no companion-only data reaches Paseo. Test two TPUI clients deferring the same workspace and reconnecting after expiry.
- Capture a parent, a child, a provider switch and a CLI-only session while TPUI is closed. Delete the fixture roots, clear client caches and connect a fresh client. Require identical captured metadata, edges and totals, with no false resume promise.
- Replay duplicates, reorder updates, interrupt acknowledgments and take the database offline during cleanup. Require recovery from the queue without double counting. Verify that an unobserved session remains unknown.
- Test cross-workspace denial, explicit purge followed by replay, export and restore into a fresh instance. Verify revoked clients lose access and stale snapshots cannot repopulate forgotten records.
- Measure capture lag, cold start, reconnect bytes, p95 time to visible updates, idle and peak memory, disk growth and restore time. Count which merge, subscription and recovery paths can actually be deleted. Include deployment, schema upgrades and rollback in the comparison.

**Adopt for shared state if** both clients converge correctly, the module replaces existing server and client paths, and the measured resource and operational costs fit the desktop deployment. If maintaining two connections duplicates most of the logic, keep the independent collector and SQLite archive. Either outcome closes the retention gap for sessions captured before cleanup.
