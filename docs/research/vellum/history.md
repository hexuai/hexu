# Vellum history, compaction and the UI

**Capture once/host; keep durable facts+replaceable per-screen summaries.** Expand earlier turns post-compaction; revisit turns in new analyses without reopening session folders. Proposed design: [probe](probe/README.md) tests narrow path; [deferral prototype](README.md) tests shared UI state; neither implements archive.

[Capture](#capture-and-storage) · [Correlations](#what-can-be-derived) · [Compaction](#how-compaction-works) · [UI](#how-the-ui-reads-history) · [Backfill](#adding-a-feature-after-six-months)

## Capture and storage

UI-independent host collector indexes provider-native sessions without Paseo; connecting to unmodified Paseo daemon adds workspace membership, agent lifecycle, command outcomes where exposed. [Retention contract](../spacetimedb.md#a-retention-contract-independent-of-the-engine) defines identity, precedence, replay, purge, default privacy.

```mermaid
flowchart LR
    P[Provider files] --> C[Host collector]
    D[Paseo events] --> C
    G[Optional Git and host observations] --> C
    C --> Q[Private durable queue]
    Q --> B[Compressed content archive]
    Q --> I[Ingestion reducer]
    I --> F[Private fact tables]
    F --> R[Derived tables and views]
    B --> W[Authorized analysis worker]
    F --> W
    W --> R
    R --> U[Client subscriptions]
    U --> T[hexu-ui local state]
    B -->|Authorized detail fetch| T
    D -->|Live commands and streams| T
```

Start with [readers.rs](https://github.com/hexuai/hexu-ui/blob/main/src/statistics/readers.rs), [session_import.rs](https://github.com/hexuai/hexu-ui/blob/main/src/session_import.rs), [store.rs](https://github.com/hexuai/hexu-ui/blob/main/src/agent_graph/store.rs) (distinct subsets; usage buckets≠conversations; pre-collection deletes unrecoverable). Layers: **Content archive** opt-in originals (prompts/answers/tool I/O/patches/attachments/provider summaries), compressed/digest-addressed per access boundary (tiers payloads cheaply without changing session IDs/loading everywhere); **Durable facts** private SpacetimeDB rows (sessions/source links/turns/events/revisions/relations/coverage/content refs) answering queries/rerunning deterministic rules without scanning all bytes; **Derived data** workspace cards/counts/graph edges/usage buckets/search refs/summaries/analysis versions (rebuildable independently; sub visible slices only). Store facts in persistent tables ([events](https://spacetimedb.com/docs/tables/event-tables/) transient, no replay); content chunks could live in private tables too - compare vs external blobs on real sizes/backup time/recovery cost.

### What one observation contains

See [evidence.md](evidence.md) for quotas/refusals/errors/plugins. Unknown stays unknown; store capture policy+parser ver to separate withheld data/parser gaps: **Identity** (archive session ID, host, provider, account scope, provider session, daemon agent, project, workspace, repo, worktree IDs); **Ordering** (stable event ID, source gen/pos/rev, observed/reported times, ingestion seq, opt. superseded event); **Conversation** (turn ID, speaker, message/parent IDs, tool call/result link, command outcome, retry, perm request/answer, compaction/provider switch); **Work** (task transitions, agent create/parent links, file ops, opt. paths/scoped file IDs, Git base/resulting commits, branch changes); **Usage** (provider, model, reasoning effort, input/output/cache counters, cumulative vs incremental, reported cost, timing, opt. resource samples); **Evidence** (content manifest ID, available fields, source availability, capture gaps, access scope).

Coalesce stream fragments→stable revisions unless exact streaming playback explicitly required; keep source pos+incomplete tail in queue; preserve fork/rewind branches (cross-machine wall clocks don’t prove causality). Stage retained bytes durably pre-ack; write+verify each chunk pre-manifest-ref publish in bounded ingestion tx; keep queue entry until DB commit confirms; reclaim unreferenced crash-orphan chunks post-check of pending uploads/refs. Disk full→log coverage gap, stop advancing affected cursor. Saved filename≠complete capture.

## What can be derived

Reducers update indexed facts/batch; authorized workers parse large content, FTS-index, embed, summarize (versioned results+supporting event IDs). Separate inferred links/direct evidence; require access to all contributing sources: **Spawned/spoke** explicit parent IDs, addressed messages, delivery records (shared workspace proves neither); **Concurrent edits** repo, worktree, file ID, overlapping edit intervals, patch ranges when retained (possible conflict; separate branches may be intentional); **Commit attribution** join task/run IDs to tool writes/commit metadata (temporal proximity=candidate only); **Failing commands** group by normalized op/error class, count distinct attempts/recovery (don’t collapse retries into dup deliveries); **Unfinished work** task transitions, unresolved reviews, unanswered perms, handoffs (missing completion in partial history=unknown); **Time breakdown** request-to-answer, tool spans, resource samples (don’t sum overlapping spans as wall time); **Model comparison** comparable task classes by provider, model, cost, retries, outcomes (report coverage/n; differing mixes non-comparable); **Context fill** model/window settings, observed auto-compactions, recent token growth (show estimate+evidence separate from provider limit); **Leftover files** extend [scratch.rs](https://github.com/hexuai/hexu-ui/blob/main/src/scratch.rs) with command, path, creation evidence (recheck live ownership pre-cleanup; paths reuse); **Solved before** search permitted text, files, failure signatures, fixes, commits (similarity proposes; show original evidence); **Project evolution** order milestones, decisions, handovers, agents by project for grouping/memory/replay (summary=interpretation; metadata-only can’t reproduce answers).

## How compaction works

**Provider context compaction:** provider selects/summarizes later model input (captured turns, token usage, boundary survive). **UI collapse:** client renders range as 1 row (all records survive; expand fetches page). **Archive compaction:** worker compresses sealed ranges, tiers cold payloads, builds smaller indexes/rollups (exact content if lossless, IDs, order, refs survive). **DB maintenance:** engine manages recovery/disk space (app retention separate).

### A compacted conversation

Turns 1-80 pre-compaction+turn 81 post: store marker (source pos, status, opt. trigger/pre-compaction token count; [protocol.rs](https://github.com/hexuai/hexu-ui/blob/main/src/protocol.rs) makes last two opt.); marker doesn’t reveal kept turns; link provider summary only if captured. Collapse 1-80 under range label; live context meter tracks provider snapshot; historical cost includes earlier turns; keep [compaction.rs](https://github.com/hexuai/hexu-ui/blob/main/src/compaction.rs) auto vs manual distinction when learning thresholds. Rewritten source files start new source gen - match surviving IDs pre-counting new usage. Handoffs fetch bounded package (approved decisions, open tasks, excerpts, source links) scoped to recipient access/token budget, reviewed pre-send; can’t restore hidden model state/guarantee native resume.

### Compacting archived data safely

(1) Pick closed ingestion-seq range, record manifest ver, keep accepting new events; (2) build compressed independently readable chunks indexed by stable turn ID (keep in citations/bookmarks); (3) verify counts/order/digests/round-trip read, publish replacement manifest only if input ver and access policy match; (4) serve new readers from replacement, keep prior copy until active readers finish and recovery copy is verified, reclaim unreferenced chunks only; (5) store late events/corrections as new revisions, recompute summaries, merge later (never drop behind old cutoff).

**Summarizing+deleting originals is irreversible.** Separate metadata-only, retained content, explicit expiry policies; label full-text/summary-only/gap ranges; daily rollups lose per-turn queries. Expiry/forgetting covers FTS, embeddings, summaries, cached pages, backups under 1 policy; rebuild mixed chunks pre-removing old copies. SpacetimeDB [commit log](https://spacetimedb.com/docs/reference/internals/commitlog/) handles recovery/[standalone config](https://spacetimedb.com/docs/cli-reference/standalone-config/) controls engine - never trim logs manually/assume deletes free disk immediately; measure physical storage post-maintenance, restore DB+archive chunks in recovery tests. hexu-ui’s [storage.rs](https://github.com/hexuai/hexu-ui/blob/main/src/ui/storage.rs) SQLite maintenance stays separate.

## How the UI reads history

Daemon handles live streams/commands; 2nd worker handles subs/archive fetches; hexu-ui paints local state per [subscription lifetimes](ui.md#subscription-lifetime-and-recovery): **Open workspace** paint local snapshot (last sync if stale), Vellum sends authorized session cards (last activity, outcome, counts, coverage); **Open conversation** show cached tail+reconcile live turn, Vellum subs recent range+fetches bounded 1st page; **Scroll backward** keep top visible turn ID/pixel offset, Vellum fetches page before `(order_key,id)` under fixed cutoff; **Expand compaction** show detail in place (label expired/missing/withheld), Vellum resolves authorized manifest+reads requested chunks only; **Live answer** render stream directly+match committed row by ID (no dup), Vellum publishes finalized rev/usage delta/workspace summary; **Search history** merge authorized archive+daemon hits by ID (drop obsolete queries), Vellum returns bounded refs+availability (resolves text if permitted); **Reconnect** keep scroll/unsent input, refresh scope, reconcile live pre-dropping stale, Vellum sends fresh snapshot+coverage, client drops prior-conn callbacks.

81-turn example:

```text
Project Atlas / parser investigation                  Live
▸ Turns 1-80 · archived · full text available
  Context compacted automatically · 118,420 tokens before
  Turn 81 · continuing investigation                 Streaming
```

Post-cleanup, header becomes **History only** if non-resumable; archived ranges still expand/start new sessions from reviewed handoffs. Daemon down: separate "availability unknown"/confirmed deletion. Vellum down: live daemon continues.

## Adding a feature after six months

Example (repeated bug investigations via versioned analysis of error signatures, file IDs, linked fixes): (1) pick ingestion-seq high-water mark, register new analysis ver for subsequent changes; (2) backfill earlier authorized evidence in bounded batches to separate result tables, checkpointing progress, keyed `(rule_ver,event_revs)` for safe retries; (3) apply all subsequent changes (incl. corrections/purges) in order, blocking older results overwriting newer (never replay historical facts into live notification/approval/launch/payment handlers); (4) spot-check vs source turns/fixes, report sessions lacking evidence, publish post-catch-up keeping prior ver for rollback. Works where evidence survived: metadata-only spots repeated failures by code/repo, not 6-month-old explanations.

## What to prove next

Run [decision tests](ui.md#decision-and-verification-plan) on synthetic histories+forced crashes pre/post manifest switch, late corrections, purges during backfill, provider rewrites during collection; require exact turn/total recovery, no resurrection, no dup effects, clear gap indicators. Measure raw/compressed bytes, indexes, DB, recovery logs, peak compaction temp space, first visible frame, cold turn open, scroll stability during import ([probe](probe/README.md) proves none of these end-to-end costs).
