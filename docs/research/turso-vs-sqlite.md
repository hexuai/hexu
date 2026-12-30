# SQLite 3.55.0 vs libSQL vs Turso 0.8.4: Paseo & TurboPaseo Scale, Query & Compatibility Study

[Charts & full tables, 1 → 100B](../performance/benchmarks/turso-vs-sqlite.html) · [JSON](../performance/benchmarks/turso-vs-sqlite.json).

[All documentation](../README.md) · [Verdict](#verdict) · [Compatibility](#blocking-bugs-crashes--compatibility-gaps) · [Queries](#exhaustive-52-query-paseo--tpui-production-sql-audit) · [Server tests](#real-paseo-server-test-suite-matrix-14-suites-48-runs) · [Scaling](#12-decade-scaling-study-1--100b-objects-across-all-13-object-types) · [Recommendations](#recommendations) · [Reproduction](#reproduction)

## Verdict

**Keep upstream SQLite 3.55.0 (`node:sqlite` in daemon, `rusqlite` in TPUI). Do not migrate to `turso 0.8.4` (`tursodatabase/turso`) or `libsql` (`tursodatabase/libsql`).**

- **SQLite `3.55.0`:** 52/52 queries OK; 491/505 `vitest` (302.3G ins); 1.00× Rust bulk/read/write (1 alloc / 160 B); 986,803R / 1,960W WAL 1W+16R (37.6 µs p50); O(1) 10.3K-ins `TRUNCATE` ckpt; 100% 64-bit keys.
- **libSQL (`0.10.0` Rust / `0.5.29` JS; SQLite `3.45.1` fork):** 51/52 queries (1 `SLOW_5X+` 8.25×, med 1.68×); 476/505 `vitest` (319.4G; 1 `SIGABRT`/12 aborted, 2 tx, 1 plan); bulk 1.21-1.45×, reads 1.20-4.14×, writes 1.17-1.72× (308 allocs / 13.3 KB); 79,029R / 442W WAL (712.4 µs, 12.5× fewer reads); 15.6K-ins ckpt (1.52× O(1)); live WAL interop & 100% 64-bit.
- **Turso `0.8.4` (Rust rewrite):** 26/52 OK, 3 UNSUPPORTED, 13 O(N)/O(K·N) plan regressions, 10 `SLOW_5X+` (<=4,064×); strict `vitest` 15/150 (3 suites), adapted 363/505 (145.7G; 3 `SIGABRT`/103 aborted, 38 fail); bulk 3.46-5.64×, reads 1.81-5,258×, writes 3.28-4.43× (264 allocs / 9.7 KB); syscall 296,207R / 273W (315.6 µs), `io_uring` livelocks; 1.40M-ins ckpt (135.8×, linear); checkpointed-only interop (14/14 checks across 7 tables × 2 directions; `-tshm` breaks WAL); 100% 64-bit.

## Environment & Load-Independent Methodology

Shared Ryzen 9 9950X (16C/32T), Linux `7.4.0-6-cachyos`, NVMe (868 GB free / 5.4 TB), 123 GiB RAM, load ~65-86 (user-space ins primary). Rust: `rusqlite 0.44` (`3.55.0`), `libsql 0.10.0` (`core`, standalone due to symbol clash), `turso 0.8.4` (`default-features=false`, syscall & `io_uring`). JS: Node `26.15.1`, Bun `1.5.0`, `libsql@0.5.29` sync, `@tursodatabase/database@0.8.4` `./compat` sync. Counters: thread `perf_event_open` (`instructions`/`cycles`/`cache-misses`/`branch-misses`, `exclude_kernel|exclude_hv`), `CLOCK_THREAD_CPUTIME_ID`, custom `#[global_allocator]`, `sqlite3_memory_used()` (`timeline_source_ranges` @ 100K spread 0.01-0.05%); JS subprocess `perf stat` + `process.cpuUsage()`. Scaling `1..100B`: incremental growth up to `1B` within time/disk budgets; `10B`/`100B` projected (`P`) only if prior-2-decade fit predicts top measured decade within 20%, checked vs SQLite 4 KiB (`17.59 TB`) and 64 KiB (`281.47 TB`) caps.

## Blocking Bugs, Crashes & Compatibility Gaps

- **Turso `0.8.4`:**
  - *Critical:* `ALTER TABLE ... DROP COLUMN` w/ >1 index `Arc` panics `core/vdbe/execute.rs:17254:49` (`this should be the only strong reference`, `SIGABRT`; `accessSchema` V2 `accounts.kind` crashes `access`, `creation`, `message-receipts`); `IoBackend::IoUring` livelocks on concurrent WAL readers (1W+4R `experimental_multiprocess_wal`: 351% CPU >4 min).
  - *Blockers:* `PRAGMA auto_vacuum = INCREMENTAL` breaks 100% of fresh `openDaemonDatabase` (`daemon-database.ts:124`: `Autovacuum is not enabled`; with `experimental: ['autovacuum']`, `Incremental auto-vacuum is not supported`); `WITHOUT ROWID` needs experimental flag, rejects `CREATE INDEX`/`ON CONFLICT DO UPDATE`/`INSERT OR REPLACE`/`DELETE` (`Parse error`), PK full-scans 5,258× @ 100K (`timeline_search_pages`, TPUI `statistics.db`, `agent-catalog-storage.test.ts`); `INDEXED BY` fails on partial indexes (`Parse error: no query solution`, `FIND_SUBMITTED_PROMPT_RECORD_SQL`, `timeline_rows_client_message`); WAL sidecar `-tshm` bypasses `ensurePrivateDatabaseFiles` (`daemon-database.test.ts`, `credential-store.test.ts`).
  - *High/Med:* `checkpoint_fullfsync`/`data_version` return `undefined`; 5 planner regressions <=4,064×; `multiprocess_wal` rejects `:memory:`; Rust `execute_batch` rejects row-returning PRAGMAs (`journal_mode=WAL` → `unexpected row during execution`); default `fts` fails rustc 1.101 (`turso_core-0.8.4/index_method/fts/directory.rs:345` `DynVec::new_in`).
- **libSQL (`0.10.0` / `0.5.29`):**
  - *Critical:* JS NAPI panic `src/statement.rs:396:62` (`Option::unwrap() on None`, `SIGABRT`; aborts 12 tests in `daemon-database.test.ts` #22).
  - *High/Med/Low:* unfinalized stmts block `COMMIT` (`cannot commit transaction - SQL statements in progress` in `creation` 22/23, `message-receipts` 9/10); Rust 16-reader WAL lock serialization (12.5× fewer reads) + `async_trait`/`Value` alloc churn (`agents.point_get` 4.14×); unprefixed `sqlite3_*` collides with `rusqlite`; SQLite `3.45.1` planner (5 diffs, `span_start_at_or_before` 8.25×, fails `sqlite-backend.test.ts:1238`); `.get()` adds enumerable `_metadata: { duration }`.

## Exhaustive 52-Query Paseo & TPUI Production SQL Audit

52 verbatim queries (`EXPLAIN QUERY PLAN` + CPU @ `100/1K/10K`, JSON `paseo_actual_queries`):
- **libSQL `0.5.29`:** 10K CPU `0.62-8.25×` (med 1.68×, p90 2.35×; 4 <1×); 5 plan diffs: `search_cover` over `span` (`span_start_at_or_before` 17.1 vs 2.1 µs) or `active` (`rows_before_cursor` 1.97×, `shapes_row_bytes_correlated` 1.88×), no Bloom filter (`find_delivered_tool_calls_json_each` 1.85×), correlated `EXISTS` (`readOrdered_label_exists` 1.50×).
- **Turso `0.8.4`:** 0 faster @ 10K; 3 parse errors (`find_submitted_prompt_indexed_by`, `statistics_usage_upsert_without_rowid`, `statistics_files_replace_without_rowid`); 5 planner root causes (10K slowdown):
  1. No `col IS NOT NULL` from `col = ?` on partial indexes: `readIdsByTitle` (1,123×), `retire_turn_not_exists` (739×), `readByDaemonExecution` (498×), `turn_footer_by_turn_id` (346×), `findScope_child` (2.96×, 5 rows); rejects `INDEXED BY timeline_rows_client_message`.
  2. Ignores `json_extract IS NOT NULL`/`coalesce`/`IN` partial indexes: `find_retained_prompt_coalesce_expr` (2,435×), `readArchivedMidTurn` (1,756×), `readUntrusted` (493×), `readLabeled` (124×).
  3. `col IN (SELECT value FROM json_each(?))` never seeks (incl. `MULTI-INDEX OR`): `readNearDirectories_or_json_each` (4,064×), `find_delivered_prompts_json_each` (436×), `readLastUserMessageTimes_groupby` (101×), `readByProviderSession_json_each` (93.1×), `readByWorkspaces_json_each` (32.5×), `readHeadsByWorkspaces_json_each` (21.0×).
  4. Wrong multi-index choice: `hydrate_text_join_active` (618×, O(K·N) via `timeline_rows_type`), `markDispatching_returning` (56.1×, `UNIQUE (recipient_id, seq)` over PK `(recipient_id, id_json)`).
  5. No `WITHOUT ROWID` PK range/order seek: `search_pages_without_rowid_window` (2.18×; 538× Rust @ 100K, `SCAN+SORTER`).
  - Comparable-plan slow queries: `removeParentBound_returning` (51.6×), `creation.pruneExpired_subquery` (22.3×), `messageReceipts.pruneCompleted_subquery` (13.6×), `readActive_plus_rowid` (6.34×), `find_delivered_tool_calls_json_each` (6.06×), `span_start_at_or_before` (3.54×, OK).

## Real Paseo Server Test Suite Matrix (14 Suites, 48 Runs)

`vitest --pool=forks --maxWorkers=1` under `perf stat` via `process.getBuiltinModule("node:sqlite")` shim (JSON `paseo_suite`). `libsql-clean` strips `_metadata` (`libsql-strict` 136/150 matched); `turso-adapted` enables `without_rowid`/`multiprocess_wal` (not `:memory:`), skips `auto_vacuum=INCREMENTAL`. Differing suites (`SQ / LS / TU-adapted`):
- `daemon-database`: `33/33` / **21/33 CRASH** / **25/33**; `sqlite-backend`: `38/39`¹ / **37/39** / **29/39**; `provider-switch`: `8/8` / `8/8` / **5/8** (`INDEXED BY`); `agent-storage`: `50/50` / `50/50` / **49/50** (plan test caught `SCAN`); `agent-catalog-storage`: `1/13`² / `1/13`² / **0/13**; `workspace-registry`: `78/78` / `78/78` / **76/78**; `credential-store`: `9/9` / `9/9` / **8/9**; `creation`: `23/23` / **22/23** / **0/23 CRASH**; `message-receipts`: `10/10` / **9/10** / **0/10 CRASH**; `access`: `70/70` / `70/70` / **0/70 CRASH**.
- Equal: `store-contract` (36/36), `durability` (25/25), `agent-subscriptions/sqlite-store` (4/4), `provider-instances` (106/107, 1 skip). ¹Pre-existing `:1158` (`expected 31 to be +0`). ²12 pre-existing fails; Turso fails all 13 at migration.

## 12-Decade Scaling Study (`1` → `100B` Objects Across All 13 Object Types)

Rust, Turso syscall, PRAGMAs `WAL`, `synchronous=NORMAL`, `foreign_keys=ON`, `cache_size=-65536`, `temp_store=MEMORY`. Ratios to SQLite at max shared scale (`Max SQ/LS/TU | Ins LS/TU | Read LS/TU | Write LS/TU | B/row¹`):
- `seen` (`1B/10M/10M`): `1.45/4.14×` | `point_get` `2.13/2.83×` | `insert_tx` `1.54/4.42×` | `11`
- `timeline_source_ranges` (`10M/10M/10M`): `1.28/5.64×` | `point_lookup` `2.13/3.63×` | `insert_tx` `1.25/4.13×` | `37`
- `timeline_search_pages`² (`1M/10M/100K`): `1.32/4.13×` | `point_get` `1.86/5,258×` | `upsert_blob` `1.34/3.92×` | `88`
- `timeline_text` (`10M/10M/1M`): `1.32/4.92×` | `hydrate_50` `1.73/1.84×` | `chunk_append` `1.22/3.28×` | `116`
- `message_receipts` (`10M/10M/1M`): `1.27/4.03×` | `point_get` `1.82/3.32×` | `upsert_tx` `1.26/4.12×` | `127`
- `agent_message_queue` (`1M/1M/1M`): `1.31/4.03×` | `list_50` `3.15/2.33×` | `update_ret` `1.55/3.50×` | `216³`
- `agent_subscriptions` (`1M/1M/1M`): `1.21/3.99×` | `by_target` `2.45/1.81×` | `upsert_edge` `1.21/3.62×` | `239³`
- `creation_receipts` (`1M/1M/1M`): `1.29/4.07×` | `point_get` `2.14/3.35×` | `save_claim` `1.37/4.24×` | `304³`
- `timeline_rows` (`1M/1M/100K⁴`): `1.25/4.81×` | `tail_page_50` `1.79/1.95×` | `stream_app` `1.17/3.88×` | `343³`
- `tpui_stores`² (`100K/10M/100K`): `1.23/4.17×` | `blob_get` `1.48/3.13×` | `cache_upsert` `1.27/3.87×` | `412³`
- `access_mcp_secrets` (`1M/1M/1M`): `1.31/3.46×` | `pubkey` `2.61/3.07×` | `secret_ups` `1.55/4.25×` | `524³`
- `workspaces` (`1M/1M/1M`): `1.22/4.04×` | `active_50` `1.20/7.75×` | `upsert_tx` `1.69/4.43×` | `944³`
- `agents`+sessions (`1M/1M/1M`): `1.37/4.02×` | `point_get` `4.14/3.23×` | `upsert_tx` `1.49/3.29×` | `1,429³`

¹Checkpointed B-tree density (libSQL/Turso within ~0.2%; cached `libsql` stmts held WAL marks across decades). ²Turso append-only `INSERT` for `WITHOUT ROWID`; SQLite also ran 10M. ³Exceeds 4 KiB-page cap @ 100B (needs 64 KiB/sharding). ⁴`uring_comparison` ran 1M on both Turso backends ([below](#3-iobackendiouring-vs-iobackendsyscall-single-threaded-1m-rows)).

**1B `seen` progression** (+320-430 ins/decade SQLite; libSQL +340/decade, 1.9% err @ 10M, +1,700 overhead):

| Rows | SQLite ins/row | Wall / DB | libSQL | Turso |
| --- | ---: | ---: | ---: | ---: |
| 1 | 26,234 | <0.01 s / 0.04 MB | 1.06× | 89.3× (cold) |
| 1M | 3,767 | 0.50 s / 8.77 MB | 1.45× | 4.14× |
| 10M | 4,095 | 7.00 s / 96.13 MB | 1.42× | 3.94× |
| 100M | 4,378 | 72.91 s / 981.93 MB | 1.41× (P) | 3.82× (P) |
| 1B | 4,808 | 719.16 s / 10.65 GB (~1.25M/s) | 1.35× (P) | 3.61× (P) |
| 100B | 5,799 (P) | ~1.12 TB | 1.24× (P) | 3.21× (P) |

**64-bit keys (`1B..100B`):** 100% pass (3 Rust, 6 JS); 100B 50-row cursor: `rusqlite` 133,501 ins, `libsql` 1.76×, `turso` 1.92×.

## Simulated Load, Cold Open, `io_uring`, Multi-Runtime JS & Interop

### 1. Simulated WAL Contention (1W + `N` Readers, 100K Rows, 4 s)

Reads/writes (`rusqlite / libsql / turso-syscall`; 0 errors; JSON `concurrency`): 1R `95,794/2,998` / `67,525/669` / `37,371/2,455`; 4R `367,964/296` / `81,374/843` / `65,967/2,523`; 8R `700,992/906` / `89,367/272` / `98,690/1,228`; 16R `986,803/1,960` / `79,029/442` / `296,207/273`. `rusqlite` linear (p50 36.9-37.7 µs, 16R p99 732.5 µs); `libsql` ~20K R/s cap (19× p50); `turso-syscall` 45.7× p99 @ 4R, overshot 4→7.35 s @ 16R and starved the writer; `turso-uring` livelocked @ 4R.

### 2. Daemon Cold Open, 100:1 Active Hydration & WAL Checkpoint (`TRUNCATE`)

1% active / 99% archived, 100 dirty updates (agents+workspaces / timeline rows; instructions `LS/TU` relative to SQLite; JSON `cold_open`): `1K/10K (2.6 MB)` open `1.05/2.75×`, agents `1.21/3.91×`, ws `1.18/3.39×`, ckpt `1.52/4.66×`; `10K/100K (25.3 MB)` `1.05/2.77×`, `1.65/3.44×`, `1.44/2.77×`, `1.51/15.1×`; `100K/1M (259.4 MB)` `1.05/2.79×`, `1.63/2.98×`, `1.42/2.63×`, `1.52/135.8×`.

### 3. `IoBackend::IoUring` vs `IoBackend::Syscall` (Single-Threaded, 1M Rows)

`io_uring` does not close Turso's 4-5× gap, which is VDBE/B-tree/allocs, not I/O. Insert ins/row (syscall vs `io_uring`): `timeline_rows` `236,842` vs `236,965` (SQ `47,662`, LS `61,621`); `message_receipts` `58,948` vs `58,945` (SQ `14,613`, LS `18,525`).

### 4. Six-Way JS Runtime Matrix & Real Paseo TS Stores

`N=100K`, 500 mixed queries (40.65 MB DB; query / seed µs / process ins / ratio): `bun:sqlite` (Bun 1.5.0) `77.4 / 6.1 / 3.29G (1.00×)`; `node:sqlite` (Node 26.15.1) `81.5 / 4.7 / 3.67G (1.00×)`; `libsql@0.5.29` Bun `93.9 / 7.4 / 5.74G (1.74×)`, Node `142.4 / 7.7 / 8.36G (2.28×)`; `@tursodatabase/database@0.8.4` Bun `155.3 / 18.5 / 14.07G (4.27×)`, Node `202.5 / 13.6 / 16.74G (4.56×)`.

Compiled Paseo TS stores (8 stores: `WorkspaceRegistryTable`, `AgentStorageTable`, `SqliteTimelineBackend`, `AgentMessageQueueStore`, `AgentSubscriptionStore`, `CreationReceiptsTable`, `MessageReceiptsTable`, `InstanceSecrets`) @ 10K: `node:sqlite` `6.85G` vs `turso-adapted` `35.34G` (`5.16×`), led by `timeline.fetchTail_50` (`62.0×`) and `agents.readByProviderSession` (`18.9-83.1×`).

### 5. Cross-Engine On-Disk & Live WAL Interoperability

`libsql ↔ sqlite`: bidirectional live WAL + checkpointed (`integrity_check=ok`). `turso ↔ sqlite`: checkpointed `TRUNCATE` only (14/14 checks: 7 Paseo/TPUI tables × 2 directions); `-tshm` breaks live WAL.

## Recommendations

1. Keep SQLite `3.55.0`.
2. Consider `libsql` only for Turso Cloud/sqld sync once `statement.rs:396`, commit errors, and `sqlite3_*` clashes are fixed.
3. Shard cold/archived timelines >10B rows (wide tables hit 3.4-143 TB, exceeding 4 KiB-page cap); keep 64-bit cursors.
4. Re-evaluate Turso >=0.9/1.0 only after fixes for `DROP COLUMN` panic, `auto_vacuum=INCREMENTAL`, `WITHOUT ROWID` seeks/DML/indexes, planner bugs, `-shm` + `io_uring` livelock, and checkpoints costing O(dirty pages) instead of O(DB size).

## Reproduction

The [report script](../../scripts/turso-vs-sqlite-report.ts) needs local measurements that the repository does not include. Use the linked JSON for the recorded results. To regenerate the report, run `bun scripts/turso-vs-sqlite-report.ts` only after collecting data with the scratch harnesses in `.scratch/turso-bench/`: `rs/`, `rs-libsql/`, `js/{turso,libsql}-node-sqlite-shim.mjs`, `js/run-paseo-suite{,-libsql}.ts`, `js/paseo-actual-queries-audit.ts`, `js/paseo-js-scale.ts`, `js/paseo-real-stores-scale.ts`.
