# Does live synchronization justify another database?

**Keep the local archive in SQLite. Use the existing daemon for agent updates.** The strongest reason to pilot SpacetimeDB is a decision that several clients can change and a host must act on after the last UI closes. Start with shared deferrals. Move a workflow only after the pilot demonstrates recovery from missed events and ambiguous commands.

The [local history comparison](probe/native/sqlite.md) measures opening content. This experiment asks how long an already connected viewer waits for the next committed row. Neither test measures a rendered frame.

## What TPUI could remove

The checkout already has a filtered snapshot and live update service (`paseo/packages/server/src/server/session/agent-updates/agent-updates-service.ts`). It checks snapshot membership and update timestamps when delivering queued changes. Replacing this for agent status alone would duplicate a working upstream interface. TPUI would still need to consume that interface for agent execution.

| Capability | SQLite with a host service | SpacetimeDB with a host adapter |
| --- | --- | --- |
| Shared inbox and unread totals | Commit decisions, revisions and counts together. Publish scoped changes after commit. | A [reducer](https://spacetimedb.com/docs/functions/reducers/) checks the expected revision and updates both tables in one transaction. |
| Initial state and subsequent changes | Serialize snapshot registration with writes or replay a numbered change log from the snapshot boundary. Handle slow readers and gaps. | [Subscriptions](https://spacetimedb.com/docs/clients/subscriptions/) populate the SDK cache and maintain matching rows. TPUI still owns subscription scope, disposal and stale UI responses. |
| Workspace isolation | Authenticate each socket, filter every snapshot and update, and invalidate access on membership changes. | Keep base tables private. Use [caller-aware views](https://spacetimedb.com/docs/functions/views/) for reads and check membership again in every write. Verify revocation while connected. |
| Deferral deadlines | Persist due times. On startup scan overdue rows and arm a host timer for the next one. | [Schedule tables](https://spacetimedb.com/docs/tables/schedule-tables/) can trigger expiry while the service runs. Compare the saved revision before waking a deferred item. |
| Long-term evidence | A collector can write directly to a local transaction and retain an export independently. | The collector still reads provider files, detects gaps, applies redaction and retries delivery. A live projection can be rebuilt from the archive. |

[SQLite WAL](https://sqlite.org/wal.html) allows readers alongside a writer on one host. A second device needs a service or replication protocol. [PRAGMA data_version](https://sqlite.org/pragma.html#pragma_data_version) can signal that another connection committed changes. It supplies neither changed row IDs nor a per-client resume position. If all writes already flow through one service, a post-commit notification plus refresh on reconnect may suffice.

## From shared deferrals to Spydr

The [two-client prototype](README.md#workspace-deferral-prototype) exercises shared decisions. A production pilot should use a Rust module and generated Rust bindings. Keep the execution protocol unchanged and put the optional service behind a TPUI capability switch.

1. A worker subscribes to the active workspace's small inbox and counts. It sends revisioned patches to the UI. The UI keeps focus, scroll position, filtering text and pending edits locally. Discard results from an earlier workspace generation.
2. A device submits an operation ID, object ID, expected revision and intended change. In one transaction check identity, deduplicate the operation, compare the revision, record the outcome and update the visible rows. On conflict show the current value and preserve the edit.
3. On reconnect create a new subscription. Replace the old scope when the initial snapshot applies, including removal of absent rows. Resolve uncertain submissions by operation ID. A row created and removed while offline disappears from a fresh snapshot. Retain a separate event log for audit and replay.
4. When disconnected, allow cached history reads and label shared decisions stale. Do not create a second local authority. A deployment without this service keeps its existing local workflow.

[Spydr](../../../native/tpui/src/spydr.rs) currently saves a task tree locally. A second pilot could move child state, review outcomes, retry limits, subtree counts and parent readiness into transactions. When the last child closes, create one work item keyed by parent and generation. Two hosts racing to claim it must produce one lease. Reject a completion carrying a superseded lease.

A host worker must still launch agents, read files and run reviews. A crash after an agent starts but before its ID is stored leaves the start uncertain. Reconcile against execution records or ask for resolution. Automatically resend only commands the daemon deduplicates. A lease cannot guarantee exactly one external effect. Without an available execution host the service can queue work, but the agent cannot run.

## Live delivery experiment

The [Rust driver](probe/native/src/bin/sync.rs) uses one writer and one or four independent loopback readers on Linux. Each case seeds 20 rows, connects the viewers, appends 70 rows one at a time, disconnects everyone, writes ten more and opens one fresh viewer. Each body is 1,024 bytes. Each case occupies one indexed page of the [synthetic module](probe/module.ts). This small test isolates delivery from the [10× history workload](probe/native/workload.md).

The driver timestamps each viewer's insert callback or cache insertion. The duration starts before sending the write and ends at the last observed viewer timestamp. The next write waits for the writer acknowledgement and all expected notifications. Both paths passed ordered ID checks and exact comparisons of every cached ID and body at 90 and 100 rows in both runs. This tests recovery of current contents after a clean disconnect. It does not test replay, concurrent changes during bootstrap, updates, deletes or crash durability.

| Path and run | One viewer p50 / p95 / max (ms) | Four viewers p50 / p95 / max (ms) | Fresh 100-row snapshot after gap, one / four case (ms) |
| --- | ---: | ---: | ---: |
| SQLite A | 35.172 / 89.262 / 150.581 | 48.564 / 123.064 / 216.939 | 0.506 / 0.423 |
| SpacetimeDB A | 51.167 / 168.385 / 377.082 | 13.287 / 25.682 / 45.802 | 55.901 / 28.861 |
| SQLite in memory B | 0.007 / 0.015 / 0.051 | 0.013 / 0.025 / 0.039 | 0.271 / 0.238 |
| SpacetimeDB B | 117.311 / 1,013.141 / 2,232.569 | 51.347 / 542.492 / 718.731 | 132.560 / 25.824 |
| SQLite B | 21.968 / 350.402 / 763.336 | 10.227 / 122.331 / 187.261 | 0.640 / 0.523 |

Rows follow execution order. Each latency cell uses ranks 35, 67 and 70 of 70 observations. Snapshot cells contain single observations including setup. The first 20-row connections took 0.172–0.442 ms for disk SQLite and 21.725–415.076 ms for SpacetimeDB. Standalone server peak RSS after publication and testing was 435,448 KiB in A and 437,180 KiB in B. This includes runtime overhead. It cannot predict per-viewer memory.

**The four-viewer winner changed when the order changed.** The workstation showed a one-minute load average of 48.56 with 30 available CPUs during A. The cases ran sequentially and shared a busy disk. The memory control shows how cheap this particular relay can be without persistent writes. It cannot attribute individual stalls to storage. Do not infer a concurrency speedup or subtract these numbers from the separate history run.

The implementations also have different costs.

- SQLite uses WAL and FULL synchronization, a fixed binary TCP frame, a writer and relay sharing a thread, and a thread per reader. It sends rows only after commit. All viewers follow the same page and writes pause during registration. This deliberately minimal relay lacks authentication, multiplexing, access checks and slow-client recovery. It is a proxy for a possible service, not a benchmark of the running daemon.
- SpacetimeDB 2.19.0 runs separately. The Rust SDK uses uncompressed WebSockets, confirmed reads, generated bindings and a fresh connection per viewer. The existing synthetic server fixture uses TypeScript. These timings include its reducer and do not measure a Rust module.
- Neither path includes WAN latency, production authorization, background compaction, rendering or a backlog of writes. The two commit configurations have not been proved equivalent under power loss.

## Reproduction

Use the [native setup](probe/native/README.md#reproduction) in a fresh disposable directory per run. Build all binaries with the locked release command there. Substitute port 19880 for 19877 in both the standalone and publish commands. Leave the published database empty. Run the following instead of the fill commands.

```sh
probe=./native/target/release/sync
# Run A
"$probe" sqlite
"$probe" spacetime
grep VmHWM /proc/$server/status
kill -TERM "$server"
```

Repeat setup in another fresh directory. Run the same commands with the modes in order `memory`, `spacetime`, `sqlite`. The disk mode requires a new private `relay.db`. The two SpacetimeDB cases use fixed IDs and require an empty fixture. Each mode should print two percentile lines and exit successfully.

## Decision criteria

Keep SQLite alone if one host owns all decisions and clients only need a refreshed list. A host timer and a scoped refresh can cover that case. For a shared service, run a shadow projection first. Compare every revision with the existing result and keep side effects disabled. Switch one workspace to one writer only after the following checks pass.

- Race two devices on one revision. Verify one accepted outcome, visible conflict handling and no cross-workspace disclosure after revocation.
- Disconnect during a write, expire a deferral while both clients are away, restart the service and restore a backup. Check pending commands, missing rows, counts and the audit trail against the archive.
- Benchmark the real authenticated relay and the proposed module on isolated hosts with the same network delay, write mix and slow reader. Alternate order and record p95 delivery, reconnect bytes, peak memory, disk synchronization time and event-to-frame latency separately.
- Identify an actual custom subscription, reconciliation path or scheduler that can be deleted. Include identity provisioning, schema rollout, backups and recovery in the maintenance comparison. If both synchronization paths must stay active for the same state, keep the simpler deployment.
