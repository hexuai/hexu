# Turso 0.8.4 vs SQLite 3.55.0 — Paseo & TurboPaseo Scale, Query & Compatibility Study

[Interactive 1 → 100B charts & full tables](turso-vs-sqlite.html) · [Unified raw & modeled JSON](turso-vs-sqlite.json)

## Verdict

**Do not replace SQLite with Turso 0.8.4 for Paseo (`paseo.db`) or TPUI (`timeline-cache.db`, `statistics.db`).**

Across load-independent hardware-counter benchmarks (`perf_event_open` `instructions:u`), 13 real Paseo/TPUI object types swept across 10× decades up to **1,000,000,000 physical rows** (modeled through **100B**), a 52-query audit of Paseo's actual production SQL, 14 real Paseo server `vitest` suites, and simulated WAL contention:

1. **Correctness & crash blockers:** Strict drop-in Turso fails `openDaemonDatabase` on 100% of fresh databases (`PRAGMA auto_vacuum = INCREMENTAL` unsupported). Even with an adapted shim, Paseo's `accessSchema` V2 migration (`ALTER TABLE accounts DROP COLUMN kind`) triggers a **hard Rust panic (`SIGABRT`) inside Turso's VDBE** (`core/vdbe/execute.rs:17254:49`), crashing 3 of 14 Paseo test suites (`access`, `creation`, `message-receipts`). Turso's `WITHOUT ROWID` implementation lacks `CREATE INDEX`, `ON CONFLICT DO UPDATE`, `INSERT OR REPLACE`, and `DELETE`, and scans the whole table on primary-key lookups.
2. **Production query-planner regressions (`O(log N)` → `O(N)` / `O(K·N)`):** Of 52 real production Paseo/TPUI queries audited verbatim, **3 fail to prepare**, **13 suffer full-scan or wrong-index plan regressions**, and **9 more slow down ≥5×** at just 10,000 rows—reaching **2,956× slower** (`workspaces.readNearDirectories`), **2,008× slower** (`timeline.find_retained_prompt`), **644× slower** (`agents.readArchivedMidTurn`), **543× slower** (`agents.readIdsByTitle`), and **520× slower** (`timeline.hydrate_text_join_active`).
3. **Baseline engine overhead:** Even when Turso chooses the identical index plan, it retires **1.5×–3.6× more user-space instructions** on reads, **3.5×–5.6× more instructions** on bulk inserts, **20×–264× more heap allocations** per query, and **135.8× more instructions** on `PRAGMA wal_checkpoint(TRUNCATE)` at 100K rows.
4. **Concurrency regression & `io_uring` livelock:** Under simulated daemon streaming + 16 concurrent TPUI reader threads, SQLite delivered **986,803 reads + 1,960 writes** (flat 45.3 µs CPU/read) while `turso-syscall` dropped to **296,207 reads + 273 writes** (349.8 µs CPU/read, 8.4× higher median latency, 7.7× higher CPU/op). `turso-uring` with 4 readers entered an **infinite livelock** (351% CPU for >4 minutes on a 4 s test).
5. **What works well:** Checkpointed on-disk file format interoperability passed **14/14 checks** in both directions (`sqlite ↔ turso`, verified with `PRAGMA integrity_check`), 64-bit integer keys round-tripped cleanly at **1B, 10B, 50B, and 100B** across Rust, Node, and Bun, and single-table stores without `accessSchema`/partial-index quirks (`agent-messages`, `agent-subscriptions`, `provider-instances`) passed 100% of unit tests under the adapted shim.

---

## Environment & Load-Independent Methodology

| Component | Version / Spec |
| --- | --- |
| CPU / OS | AMD Ryzen 9 9950X (16C / 32T), Linux `7.4.0-6-cachyos` x86-64, NVMe SSD (868 GB free of 5.4 TB), 123 GiB RAM |
| Host load during runs | Busy shared host (load average ~65–86); all primary comparisons use load-independent retired user-space instructions |
| SQLite (Rust) | SQLite `3.55.0` bundled via `rusqlite 0.44` (matching `native/tpui/Cargo.toml`) |
| Turso (Rust) | `turso 0.8.4` (`default-features = false`, syscall & `io_uring` backends) |
| JS / TS Runtimes | Node `v26.15.1` (`node:sqlite`), Bun `1.5.0` (`bun:sqlite`), `@tursodatabase/database@0.8.4` (`./compat` sync API) |

- **Load-independent Rust instrumentation:** Direct Linux `perf_event_open` hardware counter group (`PERF_COUNT_HW_INSTRUCTIONS`, `CPU_CYCLES`, `CACHE_MISSES`, `BRANCH_MISSES`, `exclude_kernel | exclude_hv`) on the measured thread, `CLOCK_THREAD_CPUTIME_ID` (`cpu_us`), custom `#[global_allocator]` counting Rust heap allocations (`allocs`, `alloc_bytes`, `peak_extra_bytes`), and `sqlite3_memory_used()`. Independent repeat runs on `timeline_source_ranges` at 100K rows showed **0.01%–0.05% spread** in retired instructions despite host load ~72.
- **Load-independent JS/Paseo instrumentation:** `perf stat -e instructions:u,cycles:u,cache-misses:u,branch-misses:u` per child process plus `process.cpuUsage()` (`cpu_us`).
- **12-decade scaling (`1` → `100B`):** Every object type grows incrementally on disk (`1, 10, 100, 1K, 10K, 100K, 1M, 10M, 100M, 1B`) up to per-step time/disk budgets, measuring bulk insert, checkpointed DB bytes, and read/write operations at each decade. Unmeasured upper decades through **10B** and **100B** are projected (`P`) only when a candidate model (`log10`, `power`, `linear`) fitted on the two prior decades predicts the largest measured decade within 20% held-out error, annotated with exact single-file storage requirements vs SQLite's 4 KiB-page (`17.59 TB`) and 64 KiB-page (`281.47 TB`) limits.

---

## Blocking Bugs, Crashes & Compatibility Gaps in Turso 0.8.4

Every defect below was reproduced directly against Paseo's schemas, queries, or test suites:

| # | Severity | Defect / Gap | Exact Error / Symptom | Affected Paseo / TPUI Surface |
| --- | --- | --- | --- | --- |
| 1 | **Critical (Crash)** | Rust VDBE panic on `ALTER TABLE ... DROP COLUMN` when an index `Arc` has >1 strong ref | `thread '<unnamed>' panicked at core/vdbe/execute.rs:17254:49: this should be the only strong reference` (`SIGABRT`) | `accessSchema` V2 (`ALTER TABLE accounts DROP COLUMN kind`); crashed `access.test.ts`, `creation/index.test.ts`, `message-receipts/index.test.ts` |
| 2 | **Critical (Hang)** | `IoBackend::IoUring` livelock under concurrent WAL readers | 351% CPU spin for >4 min on a 4 s test with 1 writer + 4 readers (`experimental_multiprocess_wal`) | TPUI direct read-only access alongside daemon writer |
| 3 | **Blocker** | `PRAGMA auto_vacuum = INCREMENTAL` unsupported | Default: `Autovacuum is not enabled`; with `experimental: ['autovacuum']`: `Internal error: Incremental auto-vacuum is not supported` | `openDaemonDatabase` (`daemon-database.ts:124`) fails on 100% of fresh `paseo.db` opens |
| 4 | **Blocker** | `WITHOUT ROWID` is append-only & scans full table on PK | Experimental flag required; `CREATE INDEX`, `ON CONFLICT DO UPDATE`, `INSERT OR REPLACE`, and `DELETE` all fail with `Parse error`; PK point lookups scan the entire table (**5,258×** slower at 100K rows) | Paseo `timeline_search_pages`; TPUI `statistics.db` (`files`, `usage`); legacy `agent-catalog-storage.test.ts` |
| 5 | **Blocker** | `INDEXED BY` fails on partial indexes | `prepare failed: Parse error: no query solution` | `timeline/internal/sqlite-backend.ts` (`FIND_SUBMITTED_PROMPT_RECORD_SQL`, `timeline_rows_client_message`) |
| 6 | **Blocker (Security)** | WAL shared-memory sidecar named `-tshm`, not `-shm` | `ensurePrivateDatabaseFiles` checks `paseo.db-shm`, leaving `paseo.db-tshm` unhardened; breaks file-mode & sidecar cleanliness tests | `daemon-database.ts`, `daemon-database.test.ts`, `credential-store.test.ts` |
| 7 | **High** | Missing PRAGMA query results | `PRAGMA checkpoint_fullfsync` and `PRAGMA data_version` return `undefined` (0 rows) | `daemon-database.test.ts`, `workspace-registry.test.ts` |
| 8 | **High (Perf)** | 5 distinct query-planner regressions turning `O(log N)` into `O(N)` / `O(K·N)` | Up to **2,956×** slowdown at 10K rows (detailed below) | `timeline`, `agents`, `workspaces`, `agent_message_queue` |
| 9 | **Medium** | `multiprocess_wal` rejects `:memory:` | `experimental multiprocess WAL is not supported for in-memory database path ':memory:'` | In-memory Paseo tests & callers |
| 10 | **Medium** | Rust `execute_batch` rejects row-returning PRAGMAs | `PRAGMA journal_mode = WAL` inside `execute_batch` fails with `unexpected row during execution` | Any Rust caller porting `rusqlite::Connection::execute_batch` |
| 11 | **Medium** | `turso 0.8.4` default `fts` feature fails to build on Rust 1.101 | `turso_core-0.8.4/index_method/fts/directory.rs:345`: `DynVec::new_in` allocator type mismatch | Native Rust builds (`native/tpui` uses rustc 1.101) |

---

## Exhaustive 52-Query Paseo & TPUI Production SQL Audit

We extracted 52 actual SQL statements verbatim from Paseo's production stores (`timeline`, `agents`, `workspaces`, `agent-messages`, `agent-subscriptions`, `creation`, `message-receipts`, `access`) and TPUI (`timeline_cache.rs`, `statistics/store.rs`), compared `EXPLAIN QUERY PLAN`, and measured CPU time at `N = 100`, `1,000`, and `10,000` rows on `node:sqlite` (SQLite 3.55.0) vs `@tursodatabase/database/compat` (Turso 0.8.4, `experimental: ['without_rowid']`).

**Outcome:** **27 OK**, **3 UNSUPPORTED (parse error)**, **13 `O(N)` / `O(K·N)` PLAN REGRESSIONS**, and **9 additional ≥5× SLOWDOWNS**.

### Five Root Causes of Turso 0.8.4 Planner Regressions on Paseo SQL

1. **No `col IS NOT NULL` implication from `col = ?` for partial indexes:** SQLite proves `title = ?` implies `title IS NOT NULL` and seeks `idx_agents_title`. Turso does not, falling back to full scans on `agents.readIdsByTitle` (**543×**), `agents.readByDaemonExecution` (**178×**), `timeline.turn_footer_by_turn_id` (**213×**), `timeline.retire_turn_not_exists` (**452×**, nested loop over entire scope), `timeline.findScope_child` (`SCAN timeline_scopes`), and rejecting `INDEXED BY timeline_rows_client_message` with `no query solution`.
2. **Partial indexes with `json_extract(...) IS NOT NULL`, `coalesce(json_extract(...))`, or `IN (...)` predicates are ignored:** Causes full scans on `timeline.find_retained_prompt_coalesce_expr` (**2,008×**), `agents.readArchivedMidTurn` (**644×**), `workspaces.readUntrusted` (**236×**), and `workspaces.readLabeled` (**40×**).
3. **`col IN (SELECT value FROM json_each(?))` never uses an index:** Paseo uses `json_each(?)` for array parameters across stores. SQLite converts `IN (SELECT value FROM json_each(?))` into indexed seeks (including `MULTI-INDEX OR`); Turso falls back to full table or full covering-index scans on `workspaces.readNearDirectories_or_json_each` (**2,956×**), `timeline.find_delivered_prompts_json_each` (**332×**), `agents.readLastUserMessageTimes_groupby` (**90×**), `agents.readByProviderSession_json_each` (**72×**), `agents.readByWorkspaces_json_each` (**16.9×**), and `agents.readHeadsByWorkspaces_json_each` (**9.9×**).
4. **Wrong index selection on multi-index tables:**
   - On `timeline.hydrate_text_join_active` (`timeline_text JOIN timeline_rows ON scope_id, seq_start`), Turso selects `COVERING INDEX timeline_rows_type (scope_id=?)`—which has `item_type` between `scope_id` and `seq_start`—turning an `O(K log N)` join into an **`O(K × N)` full scope scan per text chunk** (**520× slower** at 10K rows; ~42 minutes projected per page fetch at 1B rows).
   - On `queue.markDispatching_returning`, Turso picks `UNIQUE (recipient_id, seq)` using only `(recipient_id=?)` instead of the PK `(recipient_id, id_json)` (**11.1× slower**).
5. **No primary-key range/order seek on `WITHOUT ROWID` and descending seek regression:** `timeline.search_pages_without_rowid_window` runs `SCAN timeline_search_pages | USE SORTER FOR ORDER BY` instead of seeking the PK `(scope_id, end_seq)`, and `timeline.source_ranges_anchor` (`ORDER BY start_seq DESC LIMIT 1`) grows **8.31×** from 1K → 10K rows (**13.5× slower** at 10K).

### All 25 Failing, Regressed, or ≥5× Slower Production Queries (at N = 10,000)

| Production Query | Status | SQLite @ 10K | Turso @ 10K | Ratio | Turso 1K→10K | Plan Regression Summary |
| --- | --- | ---: | ---: | ---: | ---: | --- |
| `timeline.find_submitted_prompt_indexed_by` | UNSUPPORTED | 2.3 µs | ERR | — | — | `Parse error: no query solution` (`INDEXED BY` partial idx) |
| `tpui.statistics_usage_upsert_without_rowid` | UNSUPPORTED | 5.2 µs | ERR | — | — | `ON CONFLICT` rejected on `WITHOUT ROWID` |
| `tpui.statistics_files_replace_without_rowid` | UNSUPPORTED | 4.8 µs | ERR | — | — | `INSERT OR REPLACE` rejected on `WITHOUT ROWID` |
| `workspaces.readNearDirectories_or_json_each` | PLAN_REGR | 5.6 µs | 16,554.2 µs | **2,956×** | 6.7× | `MULTI-INDEX OR` → `SCAN workspaces + SORTER` |
| `timeline.find_retained_prompt_coalesce_expr` | PLAN_REGR | 2.5 µs | 4,958.9 µs | **2,008×** | 8.8× | Missed `timeline_rows_retained_prompt` → scanned `active` |
| `agents.readArchivedMidTurn` | PLAN_REGR | 1.4 µs | 901.3 µs | **644×** | 8.8× | Missed `idx_agents_archived_mid_turn` → `SCAN agents` |
| `agents.readIdsByTitle` | PLAN_REGR | 2.5 µs | 1,341.7 µs | **543×** | 8.0× | Missed `idx_agents_title` → `SCAN idx_agents_history` |
| `timeline.hydrate_text_join_active` | PLAN_REGR | 21.3 µs | 11,086.1 µs | **520×** | 6.9× | PK `(scope_id, seq_start)` → `timeline_rows_type (scope_id=?)` (`O(K·N)`) |
| `timeline.retire_turn_not_exists` | PLAN_REGR | 2.7 µs | 1,234.0 µs | **452×** | 8.4× | Missed `retired` + `turn` partial indexes → nested scope scans |
| `timeline.find_delivered_prompts_json_each` | PLAN_REGR | 5.7 µs | 1,903.8 µs | **332×** | 8.9× | Missed `client_message` index (`json_each`) → scope scan |
| `workspaces.readUntrusted` | SLOW_5X+ | 31.9 µs | 7,547.4 µs | **236×** | 9.5× | Missed `idx_workspaces_untrusted` → `SCAN workspaces` |
| `timeline.turn_footer_by_turn_id` | PLAN_REGR | 3.1 µs | 666.5 µs | **213×** | 6.5× | Missed `timeline_rows_turn` → scanned `active` |
| `agents.readByDaemonExecution` | PLAN_REGR | 3.9 µs | 700.1 µs | **178×** | 7.3× | Missed `idx_agents_daemon_execution` → `SCAN agents` |
| `agents.readLastUserMessageTimes_groupby` | SLOW_5X+ | 30.9 µs | 2,791.3 µs | **90×** | 7.8× | `SEARCH idx_agents_workspace_prompt` → full `SCAN` (`json_each`) |
| `agents.readByProviderSession_json_each` | PLAN_REGR | 5.5 µs | 395.2 µs | **72×** | 7.7× | `SEARCH lookup` → full `SCAN` of `agent_provider_sessions` |
| `workspaces.readLabeled` | SLOW_5X+ | 161.9 µs | 6,530.8 µs | **40×** | 7.9× | Missed `idx_workspaces_labeled` → `SCAN workspaces` |
| `subscriptions.removeParentBound_returning` | SLOW_5X+ | 4.6 µs | 101.7 µs | **22×** | 1.0× | Same plan; high `DELETE ... RETURNING` VDBE/tx overhead |
| `agents.readByWorkspaces_json_each` | SLOW_5X+ | 233.2 µs | 3,931.7 µs | **16.9×** | 10.1× | `SEARCH workspace_archived` → `SCAN agents` (`json_each`) |
| `timeline.source_ranges_anchor` | PLAN_REGR | 2.3 µs | 31.3 µs | **13.5×** | 8.3× | Linear forward scan on `start_seq <= ? ORDER BY DESC LIMIT 1` |
| `creation.pruneExpired_subquery` | SLOW_5X+ | 4.4 µs | 57.7 µs | **13.1×** | 0.8× | Same indexes; higher subquery-delete overhead |
| `queue.markDispatching_returning` | SLOW_5X+ | 11.6 µs | 128.3 µs | **11.1×** | 1.1× | Picked `UNIQUE (recipient_id, seq)` over PK `(recipient_id, id_json)` |
| `agents.readHeadsByWorkspaces_json_each` | SLOW_5X+ | 464.1 µs | 4,587.2 µs | **9.9×** | 9.7× | `SEARCH workspace_archived` → `SCAN agents + SORTER` |
| `messageReceipts.pruneCompleted_subquery` | SLOW_5X+ | 4.3 µs | 37.0 µs | **8.6×** | 0.7× | Same indexes; higher subquery-delete overhead |
| `timeline.search_pages_without_rowid_window` | PLAN_REGR | 4.3 µs | 12.7 µs | **2.9×** | 1.4× | `SEARCH PK` → `SCAN timeline_search_pages + SORTER` (538× at 100K) |
| `timeline.findScope_child` | PLAN_REGR | 2.5 µs | 2.8 µs | 1.1× | 0.7× | `SEARCH timeline_scopes_child` → `SCAN timeline_scopes` (5 rows seeded) |

Only two queries were faster in Turso in the 10K JS audit (`timeline.rows_before_unbounded` 0.49× and `timeline.rows_before_cursor` 0.82×), both returning 50 rows through `node:sqlite` vs Turso NAPI row materialization—whereas in native Rust (`instructions:u`) without JS binding noise, SQLite was **1.95×–2.03× faster** on the exact same two queries.

---

## Real Paseo Server Test Suite Matrix (14 Suites, 31 Runs)

Each suite ran via `vitest --pool=forks --maxWorkers=1` under `perf stat -e instructions:u` using a non-invasive `process.getBuiltinModule("node:sqlite")` preload shim:

- **`turso-strict`:** Drop-in `@tursodatabase/database/compat`, no workarounds.
- **`turso-adapted`:** Enables `experimental: ['without_rowid', 'multiprocess_wal']` (omitting `multiprocess_wal` on `:memory:`) and skips `PRAGMA auto_vacuum = INCREMENTAL`.

| Test Suite | SQLite Pass | SQLite Ins | Turso-Adapted Pass | Turso Ins | Turso-Strict Pass | Primary Turso Failure Cause |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `database/daemon-database.test.ts` | 33/33 | 5.05 G | **25/33** | 5.50 G | 6/33 | Missing `-shm` (`-tshm`), `checkpoint_fullfsync` returns `undefined` |
| `agent/timeline/sqlite-backend.test.ts` | 38/39¹ | 44.48 G | **29/39** | 23.79 G | 1/39 | `INDEXED BY` parse error; wrong index (`timeline_rows_type` vs `active`) |
| `agent/timeline/provider-switch.test.ts` | 8/8 | 4.88 G | **5/8** | 5.08 G | — | `INDEXED BY` parse error (`no query solution`) |
| `agent/agent-storage.test.ts` | 50/50 | 9.71 G | **49/50** | 11.84 G | — | Query-plan contract test caught `SCAN` regression |
| `agent/agent-catalog-storage.test.ts` | 1/13² | 9.21 G | **0/13** | 8.56 G | — | `CREATE INDEX on WITHOUT ROWID tables is not supported` |
| `workspace-registry.test.ts` | 78/78 | 9.14 G | **76/78** | 10.84 G | 8/78 | `PRAGMA data_version` undefined; query-plan test caught `SCAN workspaces` |
| `agent-messages/internal/store-contract.test.ts` | 36/36 | 10.84 G | **36/36** | 11.28 G | — | Passed |
| `agent-messages/durability.test.ts` | 25/25 | 13.47 G | **25/25** | 13.74 G | — | Passed |
| `agent-subscriptions/internal/sqlite-store.test.ts` | 4/4 | 8.33 G | **4/4** | 8.72 G | — | Passed |
| `creation/index.test.ts` | 23/23 | 11.03 G | **0/23 (CRASH)** | 8.01 G | — | **SIGABRT panic** at `core/vdbe/execute.rs:17254:49` (`DROP COLUMN`) |
| `message-receipts/index.test.ts` | 10/10 | 8.72 G | **0/10 (CRASH)** | 8.24 G | — | **SIGABRT panic** at `core/vdbe/execute.rs:17254:49` (`DROP COLUMN`) |
| `mcp-server/internal/credential-store.test.ts` | 9/9 | 7.76 G | **8/9** | 7.75 G | — | Missing `paseo.db-shm` (`ENOENT`; Turso wrote `-tshm`) |
| `access/access.test.ts` | 70/70 | 147.28 G | **0/70 (CRASH)** | 8.50 G | — | **SIGABRT panic** at `core/vdbe/execute.rs:17254:49` (`DROP COLUMN`) |
| `agent/provider-instances/provider-instances.test.ts` | 106/107³ | 12.37 G | **106/107³** | 13.83 G | — | Passed |
| **Total (14 suites)** | **491/505** | **302.3 G** | **363/505** | **145.7 G** | **15/150** | **3 SIGABRT panics (103 tests aborted) + 38 failed assertions + 1 skipped** |

¹ One pre-existing count assertion in `sqlite-backend.test.ts` (`expected 31 to be +0`) failed on both SQLite and Turso on this dirty working tree.
² `agent-catalog-storage.test.ts` has 12 pre-existing failures on this dirty working tree under SQLite; under Turso all 13 fail immediately at schema migration (`CREATE INDEX on WITHOUT ROWID`).
³ 1 skipped test in `provider-instances.test.ts` on both engines.

---

## 12-Decade Scaling Study (`1` → `100B` Objects Across All 13 Object Types)

Native Rust harness (`rusqlite 0.44` / SQLite 3.55.0 vs `turso 0.8.4` syscall I/O, identical PRAGMAs: `WAL`, `synchronous = NORMAL`, `foreign_keys = ON`, `cache_size = -65536`, `temp_store = MEMORY`). Full 12-decade (`1` → `100B`) measured (`M`) and held-out validated projected (`P`) curves are in [turso-vs-sqlite.html](turso-vs-sqlite.html) and [turso-vs-sqlite.json](turso-vs-sqlite.json).

### All 13 Paseo & TPUI Object Types — Largest Shared Measured Scale & Storage Limits

| Object Type | Max Measured (SQ / TU) | Bulk Insert Ins/row (SQ → TU, Ratio) | Key Read Ins/op (SQ → TU, Ratio) | Key Write Ins/op (SQ → TU, Ratio) | B/row | Est. DB @ 1B / 10B / 100B |
| --- | --- | ---: | ---: | ---: | ---: | --- |
| `seen` (TPUI stats) | **1B** / **10M** | 3.77K → 15.6K (**4.14×**) @ 1M | `point_get`: 5.5K → 15.6K (**2.83×**) | `insert_tx`: 11.0K → 48.5K (**4.42×**) | 11 B | 10.6 GB / 112 GB / 1.12 TB |
| `timeline_source_ranges` | **10M** / **10M** | 8.08K → 45.6K (**5.64×**) @ 10M | `point_lookup`: 11.1K → 40.3K (**3.63×**) | `insert_tx`: 32.4K → 133.5K (**4.13×**) | 37 B | 37 GB / 370 GB / 3.7 TB |
| `timeline_search_pages`¹ | **1M** / **100K** | 6.87K → 28.4K (**4.13×**) @ 100K | `point_get`: 7.56K → **39.7M** (**5,258×**) | `append_tx`: 19.2K → 75.5K (**3.92×**) | 88 B | 88 GB / 880 GB / 8.8 TB |
| `timeline_text` | **10M** / **1M** | 9.65K → 47.5K (**4.92×**) @ 1M | `hydrate_50`: 1.17M → 2.14M (**1.84×**) | `chunk_append`: 38.9K → 127.8K (**3.28×**) | 114 B | 114 GB / 1.14 TB / 11.4 TB |
| `message_receipts` | **10M** / **1M** | 14.6K → 58.9K (**4.03×**) @ 1M | `point_get`: 11.4K → 38.0K (**3.32×**) | `upsert_tx`: 33.7K → 138.6K (**4.12×**) | 126 B | 126 GB / 1.26 TB / 12.6 TB |
| `agent_message_queue` | **1M** / **1M** | 27.6K → 111.1K (**4.03×**) @ 1M | `list_50`: 210K → 489K (**2.33×**) | `update_ret`: 35.6K → 124.4K (**3.50×**) | 216 B | 216 GB / 2.16 TB / **21.6 TB**² |
| `agent_subscriptions` | **1M** / **1M** | 33.4K → 133.2K (**3.99×**) @ 1M | `by_target`: 1.79M → 3.23M (**1.81×**) | `upsert_edge`: 69.9K → 252.9K (**3.62×**) | 239 B | 239 GB / 2.39 TB / **23.9 TB**² |
| `creation_receipts` | **1M** / **1M** | 32.1K → 130.7K (**4.07×**) @ 1M | `point_get`: 11.3K → 37.8K (**3.35×**) | `save_claim`: 42.9K → 181.7K (**4.24×**) | 304 B | 304 GB / 3.04 TB / **30.4 TB**² |
| `timeline_rows` | **1M** / **100K**³ | 45.8K → 220.1K (**4.81×**) @ 100K | `tail_page_50`: 166K → 322K (**1.95×**) | `stream_app`: 121K → 470K (**3.88×**) | 339 B | 339 GB / 3.39 TB / **33.9 TB**² |
| `tpui_stores`¹ | **100K** / **100K** | 22.0K → 91.5K (**4.17×**) @ 100K | `blob_get`: 12.7K → 39.7K (**3.13×**) | `cache_upsert`: 34.7K → 134.5K (**3.87×**) | 413 B | 413 GB / 4.13 TB / **41.3 TB**² |
| `access_mcp_secrets` | **1M** / **1M** | 59.7K → 206.8K (**3.46×**) @ 1M | `pubkey`: 13.1K → 40.1K (**3.07×**) | `secret_ups`: 18.3K → 77.9K (**4.25×**) | 524 B | 524 GB / 5.24 TB / **52.4 TB**² |
| `workspaces` | **1M** / **1M** | 61.2K → 247.3K (**4.04×**) @ 1M | `active_50`: 5.66M → 43.8M (**7.75×**) | `upsert_tx`: 66.4K → 294.1K (**4.43×**) | 944 B | 944 GB / 9.44 TB / **94.4 TB**² |
| `agents` (+sessions) | **1M** / **1M** | 85.3K → 342.6K (**4.02×**) @ 1M | `point_get`: 12.9K → 41.6K (**3.23×**) | `upsert_tx`: 62.6K → 206.1K (**3.29×**) | 1,429 B | **1.43 TB** / **14.3 TB** / **143 TB**² |

¹ `timeline_search_pages` and `tpui_stores.usage` (`WITHOUT ROWID`) required replacing `ON CONFLICT DO UPDATE` with append-only `INSERT` to run on Turso 0.8.4 (SQLite also completed 10M-row sweeps on both tables in separate `WITHOUT ROWID` runs).
² Exceeds SQLite's default 4 KiB page-size single-file limit (`4,294,967,294 × 4 KiB = 17.59 TB`) at 100B rows (requires 64 KiB pages for up to 281.47 TB, or horizontal sharding).
³ In the separate `io_uring` comparison (`uring_comparison` in the JSON), both `turso-syscall` and `turso-uring` also completed `1M` rows on `timeline_rows` (`47.7K` SQLite vs `236.8K` Turso, **4.97×**).

### Physical 1,000,000,000-Row (`1B`) Progression on `seen` (Measured `1` → `1B`, Projected `10B`–`100B`)

| Rows (`N`) | SQLite Ins/row | SQLite Wall | SQLite DB Size | Turso Ins/row | Turso Wall | Turso DB Size | Turso / SQLite |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 26,234 (M) | <0.01 s | 0.04 MB | 2,342,794 (M) | 0.01 s | 0.01 MB | 89.3× (cold init) |
| 10 | 3,793 (M) | <0.01 s | 0.04 MB | 18,729 (M) | <0.01 s | 0.01 MB | 4.94× |
| 100 | 2,405 (M) | 0.01 s | 0.04 MB | 10,708 (M) | <0.01 s | 0.01 MB | 4.45× |
| 1K | 2,695 (M) | 0.01 s | 0.05 MB | 11,336 (M) | <0.01 s | 0.02 MB | 4.21× |
| 10K | 3,223 (M) | 0.02 s | 0.12 MB | 15,008 (M) | 0.02 s | 0.09 MB | 4.66× |
| 100K | 3,448 (M) | 0.04 s | 0.89 MB | 15,136 (M) | 0.14 s | 0.86 MB | 4.39× |
| 1M | 3,767 (M) | 0.50 s | 8.77 MB | 15,587 (M) | 1.54 s | 8.73 MB | 4.14× |
| 10M | 4,095 (M) | 7.00 s | 96.13 MB | 16,154 (M) | 18.08 s | 96.10 MB | 3.94× |
| 100M | 4,378 (M) | 72.91 s | 981.93 MB | 16,743 (P) | ~190 s | ~982 MB | 3.82× |
| **1B** | **4,808 (M)** | **719.16 s** | **10.65 GB** | 17,351 (P) | ~1,900 s | ~10.6 GB | **3.61×** |
| 10B | 5,280 (P) | — | ~112 GB | 17,982 (P) | — | ~112 GB | 3.41× |
| 100B | 5,799 (P) | — | ~1.12 TB | 18,636 (P) | — | ~1.12 TB | 3.21× |

Notice SQLite's B-tree insertion cost grows strictly logarithmically (`+~320–430` instructions per 10× decade = ~1 B-tree level) all the way from `100` to **`1,000,000,000` physical rows**, holding **~1.25 million inserts/s** across the 900M-row final decade (`10.65 GB` final file). Both engines produce nearly identical B-tree densities on disk (within 0.1%).

### 64-Bit High-Key Semantic & Cursor Check (`1B`, `10B`, `50B`, `100B`)

Testing keys above `2^31` and `2^32` (`10^9`, `10^10`, `5×10^10`, `10^11`) in `timeline_rows.seq_start`, `seen.id`, and `message_receipts.updated_at_ms`:

- **Round-trip fidelity:** **100% PASS** on Rust (`rusqlite`, `turso 0.8.4`) and JS (`node:sqlite`, `bun:sqlite`, `@tursodatabase/database/compat` on Node and Bun). No 32-bit integer truncation occurs.
- **Cursor cost at 100B (`timeline_cursor_64bit`, 50 rows):** SQLite retired **`133,501` instructions** (`1` Rust alloc, `160 B`) vs Turso **`256,618` instructions** (**1.92×**) and **`264` heap allocs / `9,707 B`** (**264×** more allocations).

---

## Simulated Load, Cold Open, `io_uring`, Multi-Runtime JS & Interop

### 1. Simulated WAL Contention (1 Streaming Writer + `N` Concurrent TPUI Readers, 100K Rows, 4 s)

| Engine | Readers | Read Ops | Write Ops | Read Ins/op | Read CPU/op | Read Wall p50 / p99 | Write Ins/op | Notes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| `sqlite` | 1 | 95,794 | 2,998 | 289.9 K | 40.1 µs | 36.9 / 78.4 µs | 95.7 K | 0 errors |
| `sqlite` | 4 | 367,964 | 296 | 288.4 K | 40.6 µs | 37.7 / 86.2 µs | 91.6 K | 0 errors |
| `sqlite` | 8 | 700,992 | 906 | 288.7 K | 41.5 µs | 37.4 / 124.1 µs | 102.8 K | 0 errors |
| `sqlite` | 16 | **986,803** | **1,960** | **289.5 K** | **45.3 µs** | **37.6 / 732.5 µs** | **125.1 K** | Linear read scaling, flat p50 |
| `turso-syscall` | 1 | 37,371 | 2,455 | 490.6 K | 71.0 µs | 65.9 / 231.1 µs | 399.2 K | 0 errors |
| `turso-syscall` | 4 | 65,967 | 2,523 | 501.6 K | 100.1 µs | 87.4 / 3,935.4 µs | 411.4 K | 45.7× higher p99 |
| `turso-syscall` | 8 | 98,690 | 1,228 | 491.9 K | 186.0 µs | 183.8 / 3,689.3 µs | 397.8 K | Heavy lock contention |
| `turso-syscall` | 16 | **296,207** | **273** | **483.6 K** | **349.8 µs** | **315.6 / 958.9 µs** | **382.1 K** | Overshot 4 s to 7.35 s; writer starved |
| `turso-uring` | 4 | — | — | — | — | — | — | **Infinite livelock (351% CPU >4 min)** |

### 2. Daemon Cold Open, 100:1 Active Hydration & WAL Checkpoint (`TRUNCATE`)

Combined `paseo.db` (`agents` + `workspaces` + 10× `timeline_rows`, 1% active / 99% archived):

| Scale (Agents/WS) | DB Size | Open + Schema (SQ → TU) | Hydrate Active Agents (SQ → TU) | Hydrate Active WS (SQ → TU) | `wal_checkpoint(TRUNCATE)` (SQ → TU) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1K (10K tl) | 2.5 MB | 1.05M → 2.89M (**2.75×**) | 58.0K → 226.7K (**3.91×**) | 65.2K → 220.9K (**3.39×**) | 10.3K → 47.9K (**4.66×**) |
| 10K (100K tl) | 24.1 MB | 1.04M → 2.89M (**2.77×**) | 263.2K → 906.1K (**3.44×**) | 348.9K → 964.7K (**2.77×**) | 10.4K → 156.6K (**15.1×**) |
| 100K (1M tl) | 247.4 MB | 1.04M → 2.91M (**2.79×**) | 2.86M → 8.52M (**2.98×**) | 3.85M → 10.13M (**2.63×**) | 10.3K → **1.40M** (**135.8×**) |

Notice Turso's `PRAGMA wal_checkpoint(TRUNCATE)` instruction count grows **linearly with total DB size** (even after only 100 dirty updates), whereas SQLite stays constant at `10.3K` instructions.

### 3. `IoBackend::IoUring` vs `IoBackend::Syscall` (Single-Threaded, 1M Rows)

| Workload @ 1M Rows | SQLite 3.55.0 | Turso `Syscall` | Turso `IoUring` | `IoUring` vs `Syscall` |
| --- | ---: | ---: | ---: | ---: |
| `timeline_rows` bulk insert (ins/row) | 47,662 | 236,842 | 236,965 | +0.05% (identical CPU work) |
| `message_receipts` bulk insert (ins/row) | 14,613 | 58,948 | 58,945 | −0.01% (identical CPU work) |

Switching Turso from syscall I/O to Linux `io_uring` does **not** close the 4×–5× instruction gap; the overhead sits in Turso's VDBE execution, B-tree traversal, and heap allocations rather than kernel I/O syscalls.

### 4. Multi-Runtime JS (`node:sqlite`, `bun:sqlite`, `@tursodatabase/database/compat`) & Real Paseo TS Stores

At `N = 100,000` (`timeline_rows` + `agents`, 500 mixed queries):

| Runtime / Engine | Query CPU/op | Seed CPU/row | Total Process Instructions (`perf stat`) |
| --- | ---: | ---: | ---: |
| `bun:sqlite` (Bun 1.5.0) | **74.7 µs** | 6.3 µs | **3.30 G** |
| `node:sqlite` (Node 26.15.1) | 82.5 µs | **5.2 µs** | 3.65 G |
| `@tursodatabase/database/compat` (Bun 1.5.0) | 245.6 µs (3.3×) | 22.7 µs (3.6×) | 14.06 G (**4.26×**) |
| `@tursodatabase/database/compat` (Node 26.15.1) | 271.1 µs (3.3×) | 21.4 µs (4.1×) | 16.74 G (**4.58×**) |

Running Paseo's actual compiled TypeScript store classes (`WorkspaceRegistryTable`, `AgentStorageTable`, `SqliteTimelineBackend`, `AgentMessageQueueStore`, `AgentSubscriptionStore`, `CreationReceiptsTable`, `MessageReceiptsTable`, `InstanceSecrets`) simultaneously at `N = 10,000` rows per store took **6.85 G** instructions on `node:sqlite` vs **35.34 G** (**5.16×**) on `turso-adapted`, dominated by `timeline.fetchTail_50` (**62.0×** slower due to the `timeline_rows_type` join bug) and `agents.readByProviderSession` (**18.9×–83.1×** slower due to the `json_each` scan bug).

### 5. Cross-Engine On-Disk File Interoperability (`sqlite ↔ turso`)

After `PRAGMA wal_checkpoint(TRUNCATE)`, **14/14 checks passed** (`sqlite → turso` and `turso → sqlite` across `workspaces`, `agents`, `timeline_rows`, `timeline_search_pages` `WITHOUT ROWID`, `agent_subscriptions`, `creation_receipts`, and TPUI `cached_timelines`/`usage`), with SQLite `PRAGMA integrity_check` succeeding on every Turso-created database. Live uncheckpointed WAL sharing across engines is **not** interoperable because Turso's `multiprocess_wal` uses `-tshm` rather than SQLite's `-shm`.

---

## Recommendations

1. **Stay on SQLite (`node:sqlite` in Paseo daemon, `rusqlite` in TPUI).** SQLite 3.55.0 is 1.5×–5.6× more instruction-efficient across every baseline operation, scales cleanly to 16 concurrent readers without contention, handles 1B physical rows on a single NVMe SSD in 12 minutes with strict `O(log N)` insert scaling, and satisfies 100% of Paseo's partial-index, `WITHOUT ROWID`, `json_each`, `INDEXED BY`, `ALTER TABLE DROP COLUMN`, and WAL-checkpoint requirements.
2. **Design for >10B scale by sharding, not by swapping SQLite engines.** At 10B–100B rows, heavy Paseo tables (`agents` at 1.43 KB/row, `workspaces` at 944 B/row, `timeline_rows` at 339 B/row) require **3.4 TB–143 TB** per table—crossing SQLite's default 4 KiB-page `17.59 TB` single-file limit (and single-host NVMe capacity) long before B-tree lookup depth becomes a bottleneck. If Paseo ever targets multi-billion-row archives, shard cold/archived timelines per agent or time window (and retain 64-bit integer cursors, which already work cleanly through `100B`).
3. **Re-evaluation gate for future Turso releases (0.9+ / 1.0):** Before re-testing Turso, verify upstream fixes for: (a) the `core/vdbe/execute.rs:17254` `DROP COLUMN` panic, (b) `PRAGMA auto_vacuum = INCREMENTAL`, (c) `WITHOUT ROWID` PK seeks + `UPSERT`/`REPLACE`/`DELETE`/`CREATE INDEX`, (d) `col = ?` partial-index implication + `json_each` index seeks + `timeline_text JOIN timeline_rows` index selection, (e) SQLite-compatible `-shm` WAL sidecar + `io_uring` multi-reader livelock, and (f) `O(dirty pages)` WAL checkpointing.

## Reproduction

Report regeneration from saved scratch measurements (no Python required; runs on `bun`):

```sh
bun scripts/turso-vs-sqlite-report.ts
```

The scratch harnesses under `.scratch/turso-bench/` (gitignored) contain the Rust `turso-vs-sqlite-bench` crate (`rs/`), the `node:sqlite` Turso shim (`js/turso-node-sqlite-shim.mjs`), the 14-suite Paseo `vitest` runner (`js/run-paseo-suite.ts`), the 52-query production audit (`js/paseo-actual-queries-audit.ts`), the multi-runtime JS benchmark (`js/paseo-js-scale.ts`), and the real Paseo TS store benchmark (`js/paseo-real-stores-scale.ts`).
