# Could SpacetimeDB carry Paseo’s server logic and preserve hexu-ui history?

**Pilot shared session catalog + usage + lineage in 1 SpacetimeDB module.** Keep SQLite for startup, timeline reads, disposable caches. Run an independent host collector for closed-hexu-ui history (collector-owned SQLite w/ same capture policy suffices if only surviving Claude/Codex cleanup).

Why: 1 tx could accept a turn, update activity, attribute tokens to a model, link child agents, and change visible rows for connected clients. Refs: [live delivery](vellum/sync.md) (retirable sync vs remaining reconciliation), [SQLite vs SpacetimeDB](vellum/probe/native/sqlite.md) (local paths), [research index](vellum/README.md) (retention/inventory/prototype), [libSQL/Turso](turso-vs-sqlite.md).

## What survives today

If a provider dir vanishes 6 mo after last turn:
- **[Statistics store](https://github.com/hexuai/hexu-ui/blob/main/src/statistics/store.rs):** Usage by slot/context (model, session, effort, cache tokens, edits). *Limit:* aggregates cannot reconstruct turns; prompts stored separately (own retention decision).
- **[Agent graph](https://github.com/hexuai/hexu-ui/blob/main/src/agent_graph/store.rs):** Keyed by `(server, agent)` + observed history (newer snapshot without history keeps prior). *Limit:* observed graph only.
- **Paseo catalog (`hexu-paseo/packages/server/src/server/agent/agent-catalog-storage.ts`) & timeline (`hexu-paseo/packages/server/src/server/agent/timeline/internal/sqlite-backend.ts`):** Persist while daemon retains them. *Limit:* provider sessions may never enter Paseo; stored conversation != resumable.
- **[Session import](https://github.com/hexuai/hexu-ui/blob/main/src/session_import.rs) & [timeline cache](https://github.com/hexuai/hexu-ui/blob/main/src/timeline_cache.rs):** Recently viewed content. *Limit:* evicts; cannot import vanished sources.

**Gap:** creation-to-capture window. CLI-only session created+deleted while all collectors offline may leave no evidence (no DB fixes this). Track per-source last successful scan, gaps, original availability.

## What could run inside the database?

One [module](https://spacetimedb.com/docs/databases) holds tables + server functions for atomic writes (by priority; last 2 fork-only):
- **Session catalog:** *In:* provider aliases, newer field revisions, title/workspace history, recent/archived lists (replace archive filter/merge first). *Out:* `hexu-paseo/packages/server/src/server/agent/agent-manager.ts` (live processes, provider switch, resume checks; operational catalog stays authoritative during pilot).
- **Usage & graph:** *In:* event dedup, usage buckets, parent/child links, late edges, last activity (replaces per-client accumulation for covered hosts). *Out:* [provider readers](https://github.com/hexuai/hexu-ui/blob/main/src/statistics/readers.rs) decode files; hexu-ui formats costs/lays out graph; keep raw counts for price changes.
- **Live lists:** *In:* authorized workspace summaries, per-viewer unread, recent activity; subscriptions replace initial fetch + custom delta delivery. *Out:* socket ownership (`hexu-paseo/packages/server/src/server/session/owned-subscriptions/index.ts`) for legacy clients, terminals, streaming, cancellation.
- **Schedules (fork-only):** *In:* cadence, single-claim due slots, leases, completion, next wake (`claimDueRun`/`finishRun`, `hexu-paseo/packages/server/src/server/schedule/service.ts`). *Out:* workers (worktrees, launch, surviving-run checks, cleanup; keep missed-run/restart semantics first).
- **Command receipts (fork-only):** *In:* atomically validate fingerprint, reserve ID, enqueue; expose completion by ID (`hexu-paseo/packages/server/src/server/message-receipts/receipts-table.ts`). *Out:* daemon provider delivery (receipt cannot prove external exactly-once; defer until recovery tested).

[Reducers](https://spacetimedb.com/docs/functions/reducers/): transactional, retryable; keep fs/credentials/process control in daemon. [Scheduled calls](https://spacetimedb.com/docs/tables/schedule-tables): expiry, rollups, due work. [Procedures](https://spacetimedb.com/docs/functions/procedures): HTTP cannot roll back w/ DB – keep provider calls in host workers.

Example: scheduled reducer inserts `(schedule, due)` job; daemon claims w/ expiring lease + generation; completion must match generation. Post-launch crash: successor checks existing run before retrying; surface uncertain execution; never blindly resend undeduplicated commands.

## A retention contract independent of the engine

Stable archive ID linked to scoped provider IDs `(host, account, provider, native session ID)` + separate Paseo agent links (provider switch = 1 agent, multiple sessions; path rename never creates 2nd session).

1. **Host capture:** Record Paseo lifecycle live; scan provider roots read-only, watch changes, reconcile on startup/missed events. Queue normalized facts privately before advancing offsets; handle rotation, truncation, partial trailing records (filename alone useless post-delete).
2. **Bounded batch commit:** `ingest_batch` verifies writer host scope, rejects purged IDs, stores stable event IDs, atomically updates session/edges/usage/coverage. Ack post-commit only; replay unacked after reconnect; retain dedup evidence while replay possible.
3. **Overlap resolution:** Paseo owns workspace membership/user edits; provider owns measured usage; never sum both for 1 turn. Cumulative counters→per-stream deltas w/ reset handling; corrections replace prior contribution; late observations fill gaps without reverting newer fields.
4. **Absence vs erasure:** Distinguish missing/inaccessible/unknown. Keep facts across routine cleanup; show unresumable sessions read-only. Explicit forget deletes linked facts, adjusts aggregates, clears queued copies, blocks reimport via minimal suppression record (incl. backup restore).

Default fields: IDs, timestamps, provider/model settings, project links, lineage, outcomes, token/edit counts, compaction markers, provenance where available. Titles/paths are sensitive. Exclude prompts, tool payloads, diffs, attachments, transcripts by default (capture separately pre-cleanup w/ explicit retention/ACL if playback needed).

Migration: backfill surviving sources first; import graph-only w/ provenance; keep unmatched historical stats buckets separate (explicit per-source cutover); never fabricate turns or sum overlaps; keep old stores until parity proven.

## Keeping upstream Paseo compatible

Optional companion w/ own connection; hexu-ui speaks Paseo directly; stock clients see normal changes (unaware of hexu-ui prefs/archive). Links reflect this checkout; stock releases need integration tests.

- **Stock alone:** existing hexu-ui + local persistence; no shared archive/pref sync.
- **Stock + hexu-ui→SpacetimeDB:** shared UI prefs + client-captured history; may miss remote CLI-only & offline gaps.
- **Stock + host collector:** closed-hexu-ui provider capture + authenticated-client Paseo observations; needs host access; limited to provider/negotiated-API fields.
- **hexu + companion:** same + optional advertised richer events; no fork field needed for baseline reads.

Collector stays outside Paseo checkout: no triggers, `paseo.db` writes, server internals, or private SQLite schemas. One collector/source or cross-client dedup. Bind connections to verified `(host, user)` before joining; sidecar login never grants Paseo access.

- **Paseo owns live state:** messages, renames, workspace archive, permissions via Paseo only. Update projection from confirmed observations; stale projection never overrides live responses or enables commands; archive-only is read-only.
- **Independent negotiation:** [wire negotiation](https://github.com/hexuai/hexu-ui/blob/main/src/protocol.rs) & [state.features()](https://github.com/hexuai/hexu-ui/blob/main/src/state.rs) for daemon; version companion schema separately; missing config/mismatch/login failure leaves Paseo usable.
- **Single writer/rule:** w/ stock compatibility, keep schedules, receipts, operational subscriptions in Paseo (moving requires every writer to participate; else stock clients could bypass or double-execute).

## Which UI logic could move?

See [desktop inventory & migration designs](vellum/ui.md) (views, Explorer tabs, shared rules). Move multi-device shared-fact decisions; keep frame building/immediate interaction in hexu-ui. Much state lives in [session.json](https://github.com/hexuai/hexu-ui/blob/main/src/session.rs), untouched by SQLite swap alone.

- **Sidebar/history:** *Module:* per-workspace activity, model/usage summaries, archive filters, saved searches. *hexu-ui:* merge live rows by `(host, agent ID)`, freshness, selection/scroll, virtualization.
- **Workspace cleanup:** *Module:* per-user deferrals, candidates from activity/pins/deadlines. *hexu-ui:* recheck live eligibility, confirm before archiving.
- **Graph & stats:** *Module:* resolve edges, aggregate buckets, bounded neighborhoods. *hexu-ui:* layout, charts, zoom, display prefs.
- **Cross-device setup:** *Module:* opt-in saved tab groups & named layout presets by stable workspace IDs. *hexu-ui:* explicit apply, screen adapt, skip unavailable workspaces.
- **Composer/window:** *Module:* none by default. *hexu-ui:* drafts, pasted images, cursor, focus, open cards, active tabs, geometry, permission modes.

### A first UI experiment

Test via [workspace cleanup](https://github.com/hexuai/hexu-ui/blob/main/src/navigate.rs) (excludes pinned/deferred from 1-week-idle list): deferring on laptop A removes it on desktop B without changing active tabs.
1. A updates locally immediately, submits user-scoped deferral `(request ID, expected revision)`; on reject, restore confirmed value + show error; drop superseded replies.
2. Module checks ownership+revision, stores deadline, publishes; scheduled call reconsiders at expiry (checks revision before applying old timer); time passing alone needs no update.
3. B receives on worker, applies via normal state path, dirties [retained panes](https://github.com/hexuai/hexu-ui/blob/main/src/pane.rs), requests repaint; keep network/queries/full scans off input-to-frame path.
4. Sync deferrals first; keep eligibility local until companion has full activity/pin data; disabled = local behavior; outages = mark unsynced, reconcile by revision on reconnect.

Payoff: shared cross-device decisions; per-changed-row render cost unchanged unless measured; cuts duplicate derivation only for module-owned/reliably-observed inputs.

## How clients would benefit

Start self-hosted beside 1 daemon: private raw tables, authorized writers, caller-scoped [views](https://spacetimedb.com/docs/tables/access-permissions) (client workspace filter != auth boundary). Multi-host needs identity mapping + per-host export policy.

Direct Rust SDK subscription to 1 authorized bounded recent-session view ([subscriptions](https://spacetimedb.com/docs/clients/subscriptions/) populate local cache + stream deltas); page older history, process off UI thread, keep local startup snapshot for offline use, gate new daemon features for older peers.

Keep timeline search, compressed conversation cache, direct local reads on SQLite (moving requires replacing read path + measuring large transcript transfers). [Commit log/storage tiers](https://spacetimedb.com/docs/intro/faq) give persistence, not independent backups, tested restores, or export format.

## Decision experiment

Compare collector-owned SQLite vs SpacetimeDB on identical normalized input + 2 clients (production writes/schedules unchanged), isolated homes, synthetic sessions:
- Pinned stock + fork w/ companion absent/connected/interrupted + concurrent upstream client: commands run once, both clients see changes, no companion data leaks to Paseo; 2 hexu-ui clients defer same workspace + reconnect post-expiry.
- Capture parent, child, provider switch, CLI-only session while hexu-ui closed; delete roots, clear caches, connect fresh client: identical metadata/edges/totals, no false resume promise.
- Replay dupes, reorder updates, drop acks, DB offline during cleanup: recover from queue without double counting; unobserved stays unknown.
- Cross-workspace denial, purge + replay, export/restore to fresh instance: revoked clients lose access; stale snapshots cannot resurrect forgotten records.
- Measure capture lag, cold start, reconnect bytes, p95 visible-update latency, idle/peak RAM, disk growth, restore time; count deletable merge/sub/recovery paths; compare deployment, schema upgrades, rollback.

**Adopt for shared state if** clients converge, module replaces server/client paths, and resource/ops costs fit desktop; if 2 connections duplicate most logic, keep collector + SQLite. Either closes pre-cleanup retention gap.
