# Does live synchronization justify another database?

**Keep local archive in SQLite; existing daemon for agent updates.** Pilot SpacetimeDB only for multi-client decisions a host acts on post-UI-close – start with shared deferrals, move workflows only after proving recovery from missed events/ambiguous commands. Unlike [sqlite.md](probe/native/sqlite.md) (opening content), this measures connected-viewer wait for next committed row (no rendered frames).

## What hexu-ui could remove

`hexu-paseo/packages/server/src/server/session/agent-updates/agent-updates-service.ts` already provides filtered snapshots+live updates (membership/timestamp checks); replacing it for agent status duplicates an upstream interface hexu-ui still needs for execution.

SQLite+host service vs SpacetimeDB+host adapter: **Shared inbox/unreads** commit decisions/revs/counts+publish scoped changes post-commit vs [reducer](https://spacetimedb.com/docs/functions/reducers/) checking expected rev/updating both atomically; **Initial+live** serialize snapshot reg with writes or replay numbered change log from snapshot boundary+handle slow readers/gaps vs [subscriptions](https://spacetimedb.com/docs/clients/subscriptions/) maintaining SDK cache (hexu-ui owns scope/disposal/stale replies); **Workspace isolation** auth sockets, filter snapshots/updates, invalidate on membership change vs private base tables, [caller-aware views](https://spacetimedb.com/docs/functions/views/), membership check/write (verify live revocation); **Deferral deadlines** persist due times, scan overdue on boot, arm host timer for next due vs [schedules](https://spacetimedb.com/docs/tables/schedule-tables/) firing expiry while running (recheck rev pre-wake); **Long-term evidence** collector writes local tx+independent export vs collector still parsing providers, detecting gaps, redacting, retrying (live projection rebuildable).

[SQLite WAL](https://sqlite.org/wal.html) allows readers alongside a writer on 1 host; 2nd device needs service/replication. [PRAGMA data_version](https://sqlite.org/pragma.html#pragma_data_version) signals external commits without changed row IDs/resume positions; if 1 service owns all writes, post-commit notice+reconnect refresh may suffice.

## From shared deferrals to Spydr

Production pilot of [deferral prototype](README.md#workspace-deferral-prototype) (Rust module+generated Rust bindings, execution protocol unchanged, behind hexu-ui capability switch): (1) worker subs active workspace inbox/counts, sends revisioned patches while UI keeps focus/scroll/filters/pending edits locally (drop prior-gen results); (2) submit `(op_id,obj_id,expected_rev,change)` in 1 tx checking identity, deduping op, comparing rev, recording outcome, updating visible rows (conflict→show current, preserve edit); (3) reconnect opens new sub, initial snapshot replaces scope (drops absent rows), resolves uncertain ops by ID, keeping separate event log for audit/replay since offline create+delete vanishes from fresh snapshots; (4) disconnected allows cached history reads, marks shared decisions stale, never creates 2nd local authority (deployments without service keep local workflow).

[spydr.rs](https://github.com/hexuai/hexu-ui/blob/main/src/spydr.rs) saves task trees locally. 2nd pilot: transact child state, review outcomes, retry limits, subtree counts, parent readiness; last closed child emits 1 `(parent,gen)` item; racing hosts get 1 lease; reject superseded-lease completions. Host workers still launch agents, read files, run reviews; crash post-launch pre-ID-store leaves startup uncertain (reconcile vs execution records or ask user; auto-resend only daemon-deduped commands). Leases can’t guarantee exactly-once external effects; queued work needs online execution host.

## Live delivery experiment

[sync.rs](probe/native/src/bin/sync.rs): 1 writer+1 or 4 independent loopback readers (Linux); seed 20 rows, connect viewers, append 70 seq, disconnect all, write 10 more, open 1 fresh viewer; 1,024 B bodies on 1 indexed page of [module.ts](probe/module.ts) (isolated from [workload.md](probe/native/workload.md)). Duration: pre-write→last viewer insert callback/cache insert; next write awaits writer ack+all viewer notices. Both passed ordered-ID and exact every-cached-ID/body checks at 90/100 rows in both runs. Tests clean-disconnect recovery only (not replay, concurrent bootstrap, updates, deletes, crash durability).

|Path/run|1 viewer p50/p95/max (ms)|4 viewers p50/p95/max (ms)|Fresh 100-row after gap, 1/4 (ms)|
|---|---:|---:|---:|
|SQLite A|35.172/89.262/150.581|48.564/123.064/216.939|0.506/0.423|
|SpacetimeDB A|51.167/168.385/377.082|13.287/25.682/45.802|55.901/28.861|
|SQLite memory B|0.007/0.015/0.051|0.013/0.025/0.039|0.271/0.238|
|SpacetimeDB B|117.311/1,013.141/2,232.569|51.347/542.492/718.731|132.560/25.824|
|SQLite B|21.968/350.402/763.336|10.227/122.331/187.261|0.640/0.523|

Order top→bottom; ranks 35/67/70 of 70; snapshots=single runs incl. setup. Initial 20-row connects: 0.172–0.442 ms (disk SQLite), 21.725–415.076 ms (SpacetimeDB). Server peak RSS: 435,448 KiB (A), 437,180 KiB (B) (incl. runtime overhead; not per-viewer RAM).

**4-viewer winner flipped with order.** Run A 1-min load 48.56 on 30 CPUs; cases ran sequentially on busy shared disk; memory control shows cheap non-durable relay without attributing stalls to storage (don’t infer concurrency speedups/subtract from history run). **SQLite:** WAL+`synchronous=FULL`, fixed binary TCP frame, shared writer/relay thread, 1 thread/reader, post-commit send, 1 page, writes pause during reg; no auth/multiplexing/ACLs/slow-client recovery (not daemon benchmark). **SpacetimeDB 2.19.0:** separate process, Rust SDK uncompressed WS, confirmed reads, generated bindings, fresh conn/viewer, TS reducer (not Rust). **Both omit:** WAN latency, prod auth, compaction, rendering, write backlogs. Power-loss commit equivalence unproven.

## Reproduction

[Setup](probe/native/README.md#reproduction) in fresh disposable dir/run (build all binaries with locked release command, substitute port 19880 for 19877 in both standalone and publish commands, empty DB):

```sh
probe=./native/target/release/sync
# Run A
"$probe" sqlite
"$probe" spacetime
grep VmHWM /proc/$server/status
kill -TERM "$server"
```

Repeat in fresh dir with order `memory`, `spacetime`, `sqlite`. Disk mode needs new private `relay.db`; SpacetimeDB uses fixed IDs (empty DB). Each prints 2 percentile lines, exits 0.

## Decision criteria

Keep SQLite alone if 1 host owns all decisions and clients only need a refreshed list (host timer+scoped refresh). Shared service: shadow projection first (compare every rev, side effects off); switch 1 workspace→1 writer only after passing: (1) 2-device race on 1 rev (1 winner, visible conflict, zero disclosure post-revocation); (2) mid-write disconnect, offline deferral expiry, restart, backup restore (verify pending ops, missing rows, counts, audit vs archive); (3) isolated-host benchmark of real auth relay vs proposed module (same WAN delay/write mix/slow reader, alternating order; report p95 delivery, reconnect bytes, peak RAM, fsync, event-to-frame separately); (4) concrete deletion of custom sub/reconcile/scheduler code weighing identity, schema rollout, backups, recovery (if both sync paths stay for same state, keep simpler deployment).
