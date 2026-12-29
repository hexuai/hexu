# SQLite 3.55.0 vs libSQL vs Turso 0.8.4: Paseo & TurboPaseo Scale, Query & Compatibility Study

[Interactive charts and full tables, 1 → 100B](../performance/benchmarks/turso-vs-sqlite.html) · [Raw and modeled JSON](../performance/benchmarks/turso-vs-sqlite.json). They hold every measurement; this page has the verdict, defects and findings.

## Verdict

**Keep upstream SQLite 3.55.0 (`node:sqlite` in the Paseo daemon, `rusqlite` in TPUI). Do not migrate local storage to `turso 0.8.4` (`tursodatabase/turso`) or `libsql` (`tursodatabase/libsql`).**

| Criterion | SQLite `3.55.0` (Baseline) | libSQL (`0.10.0` Rust / `0.5.29` JS; SQLite `3.45.1` fork) | Turso `0.8.4` (Rust rewrite) |
| --- | --- | --- | --- |
| Architecture | Upstream C SQLite `3.55.0` | C fork of SQLite `3.45.1` (~10 minor releases behind) + Rust/NAPI wrappers | Clean-room Rust rewrite |
| 52 Paseo/TPUI Production SQL Audit | **52/52 OK** | **51/52 OK**, 0 parse errors, 0 `O(N)` plan regressions; 1 `SLOW_5X+` (`8.25×`), median `1.68×` | **26/52 OK**, **3 UNSUPPORTED**, **13 `O(N)`/`O(K·N)` plan regressions**, **10 `SLOW_5X+`** (up to **4,064×**) |
| 14 Paseo `vitest` Suites (`505` tests) | **491/505 pass** (`302.3 G` ins) | **476/505 pass** (`319.4 G` ins); 1 `SIGABRT` panic (12 tests aborted), 2 tx-commit errors, 1 3.45.1 plan diff | Strict: **15/150**; Adapted: **363/505** (`145.7 G` ins); 3 `SIGABRT` panics (103 aborted) + 38 failures |
| Bulk Insert Cost (13 objects, Rust `ins/row`) | **1.00×** (4.8K @ 1B `seen`) | **1.21×–1.45×** | **3.46×–5.64×** |
| Native Rust Reads / Writes (`ins/op`) | **1.00×** (1 alloc / 160 B) | Reads **1.20×–4.14×**, writes **1.17×–1.72×** (308 allocs / 13.3 KB) | Reads **1.81×–5,258×**, writes **3.28×–4.43×** (264 allocs / 9.7 KB) |
| WAL Contention (1 writer + 16 readers, 4 s) | **986,803 reads** + 1,960 writes (`37.6 µs` p50) | **79,029 reads** + 442 writes (`712.4 µs` p50, **12.5× lower** read throughput) | `syscall`: **296,207 reads** + 273 writes (`315.6 µs` p50); `io_uring`: **infinite livelock** |
| WAL Checkpoint (`TRUNCATE`, 100K / 259 MB) | **10.3 K** ins (`O(1)`) | **15.6 K** ins (`1.52×`, `O(1)`) | **1.40 M** ins (**135.8×**, scales linearly with DB size) |
| On-Disk Interop with SQLite | Native | **Live uncheckpointed WAL** (`-wal`/`-shm`) + checkpointed | Checkpointed only (`14/14` pass); `-tshm` breaks live WAL sharing |
| 64-Bit High Keys (`1B`–`100B`) | **100% PASS** | **100% PASS** | **100% PASS** |

- **Turso `0.8.4`** fails every fresh `openDaemonDatabase` (`PRAGMA auto_vacuum = INCREMENTAL`). Even adapted, it aborts on `ALTER TABLE ... DROP COLUMN`, lacks `WITHOUT ROWID` indexes/upserts/deletes, degrades half the audited queries, checkpoints linearly and livelocks on `io_uring`.
- **`libsql`** avoids Turso's SQL blockers but regresses every layer: JS `SIGABRT` panic, commit errors from unfinalized statements, enumerable `_metadata` on `.get()`, **1.74×–2.28×** JS process ins, an older planner (5 plan diffs, failing `sqlite-backend.test.ts:1238`), serialized Rust readers, and unprefixed `sqlite3_*` symbols colliding with `rusqlite`.

---

## Environment & Load-Independent Methodology

- **Host:** AMD Ryzen 9 9950X (16C / 32T), Linux `7.4.0-6-cachyos` x86-64, NVMe SSD (868 GB free of 5.4 TB), 123 GiB RAM, shared, load ~65–86. Primary comparisons therefore use retired user-space instructions.
- **Rust:** SQLite `3.55.0` bundled via `rusqlite 0.44` (as in `native/tpui/Cargo.toml`); `libsql 0.10.0` (`default-features = false, features = ["core"]`, a standalone binary due to the symbol collision); `turso 0.8.4` (`default-features = false`, syscall & `io_uring` backends).
- **JS:** Node `v26.15.1` (`node:sqlite`), Bun `1.5.0` (`bun:sqlite`), `libsql@0.5.29` (sync API), `@tursodatabase/database@0.8.4` (`./compat` sync API).
- **Rust counters:** Linux `perf_event_open` (`PERF_COUNT_HW_INSTRUCTIONS`, `CPU_CYCLES`, `CACHE_MISSES`, `BRANCH_MISSES`, `exclude_kernel | exclude_hv`) on the measured thread, `CLOCK_THREAD_CPUTIME_ID` (`cpu_us`), a custom `#[global_allocator]` (`allocs`, `alloc_bytes`, `peak_extra_bytes`), `sqlite3_memory_used()`. Repeated `timeline_source_ranges` @ 100K spread **0.01%–0.05%** at load ~72.
- **JS counters:** `perf stat -e instructions:u,cycles:u,cache-misses:u,branch-misses:u` per subprocess + `process.cpuUsage()` (`cpu_us`).
- **Scaling (`1` → `100B`):** Incremental growth to `1B` within time/disk budgets, measuring bulk insert, DB size, reads and writes per decade. `10B`/`100B` are projected (`P`) only when a model (`log10`/`power`/`linear`) fit on the prior two decades predicts the top measured one within 20%, checked against SQLite's 4 KiB (`17.59 TB`) and 64 KiB (`281.47 TB`) single-file limits.

---

## Blocking Bugs, Crashes & Compatibility Gaps

Reproduced against Paseo schemas, queries or test suites:

### Turso `0.8.4` (`tursodatabase/turso`)

| Severity | Defect / Gap | Exact Error / Symptom | Affected Surface |
| --- | --- | --- | --- |
| **Critical (Crash)** | VDBE panic on `ALTER TABLE ... DROP COLUMN` with >1 strong index `Arc` ref | `thread '<unnamed>' panicked at core/vdbe/execute.rs:17254:49: this should be the only strong reference` (`SIGABRT`) | `accessSchema` V2 (`ALTER TABLE accounts DROP COLUMN kind`); crashed `access.test.ts`, `creation/index.test.ts`, `message-receipts/index.test.ts` |
| **Critical (Hang)** | `IoBackend::IoUring` livelock under concurrent WAL readers | 351% CPU spin >4 min on 4 s test (1 writer + 4 readers, `experimental_multiprocess_wal`) | TPUI read-only access alongside daemon writer |
| **Blocker** | `PRAGMA auto_vacuum = INCREMENTAL` unsupported | Default: `Autovacuum is not enabled`; `experimental: ['autovacuum']`: `Internal error: Incremental auto-vacuum is not supported` | `openDaemonDatabase` (`daemon-database.ts:124`) fails on 100% of fresh `paseo.db` opens |
| **Blocker** | `WITHOUT ROWID` append-only & full-scans on PK | Experimental flag required; `CREATE INDEX`, `ON CONFLICT DO UPDATE`, `INSERT OR REPLACE`, `DELETE` fail (`Parse error`); PK lookups full-scan (**5,258×** @ 100K) | Paseo `timeline_search_pages`; TPUI `statistics.db` (`files`, `usage`); `agent-catalog-storage.test.ts` |
| **Blocker** | `INDEXED BY` fails on partial indexes | `prepare failed: Parse error: no query solution` | `timeline/internal/sqlite-backend.ts` (`FIND_SUBMITTED_PROMPT_RECORD_SQL`, `timeline_rows_client_message`) |
| **Blocker (Security)** | WAL shm sidecar named `-tshm`, not `-shm` | `ensurePrivateDatabaseFiles` checks `paseo.db-shm`, leaving `paseo.db-tshm` unhardened; breaks mode/sidecar tests | `daemon-database.ts`, `daemon-database.test.ts`, `credential-store.test.ts` |
| **High** | Missing PRAGMA query results | `PRAGMA checkpoint_fullfsync` and `PRAGMA data_version` return `undefined` (0 rows) | `daemon-database.test.ts`, `workspace-registry.test.ts` |
| **High (Perf)** | 5 planner regressions (`O(log N)` → `O(N)`/`O(K·N)`) | Up to **4,064×** slowdown @ 10K (below) | `timeline`, `agents`, `workspaces`, `agent_message_queue` |
| **Medium** | `multiprocess_wal` rejects `:memory:` | `experimental multiprocess WAL is not supported for in-memory database path ':memory:'` | In-memory Paseo tests & callers |
| **Medium** | Rust `execute_batch` rejects row-returning PRAGMAs | `PRAGMA journal_mode = WAL` fails with `unexpected row during execution` | Rust callers porting `rusqlite::Connection::execute_batch` |
| **Medium** | Default `fts` feature fails on Rust 1.101 | `turso_core-0.8.4/index_method/fts/directory.rs:345`: `DynVec::new_in` allocator type mismatch | Native Rust builds (`native/tpui` uses rustc 1.101) |

### libSQL (`tursodatabase/libsql`: `libsql 0.10.0` Rust, `libsql@0.5.29` JS)

| Severity | Defect / Gap | Exact Error / Symptom | Affected Surface |
| --- | --- | --- | --- |
| **Critical (Crash)** | Rust NAPI panic in `libsql@0.5.29` statement wrapper | `panicked at src/statement.rs:396:62: called Option::unwrap() on a None value` (`SIGABRT`) | `daemon-database.test.ts` test #22 (aborts 12 tests) |
| **High** | Unfinalized statement blocks `COMMIT` in JS sync wrapper | `SqliteError: cannot commit transaction - SQL statements in progress` | `creation/index.test.ts` (`22/23`), `message-receipts/index.test.ts` (`9/10`) in index-plan tests |
| **High (Perf)** | Rust `0.10.0` multi-reader WAL lock serialization + per-row heap churn | **12.5× lower** 16-reader throughput vs `rusqlite` (`79K` vs `987K` reads/4 s); `308` allocs / `13.3 KB` per 50-row query (`async_trait` + owned `Value`) | TPUI concurrent readers alongside daemon writer; wide reads (`agents.point_get` **4.14×** ins) |
| **High (Linking)** | Unprefixed `sqlite3_*` C symbol collision in `libsql-ffi` | Duplicate `sqlite3_*` linker symbols alongside bundled `rusqlite` (`libsqlite3-sys`) | Blocks side-by-side or incremental migration in `native/tpui` |
| **Medium (Version)** | Forked at SQLite `3.45.1` (~10 minor releases behind `3.55.0`) | Misses index-selection, Bloom-filter, and `EXISTS`-flattening fixes; `span_start_at_or_before` **8.25×** slower; `rows_before_cursor` picks `search_cover` over `active` | `sqlite-backend.test.ts:1238` fails index assertion; `timeline` span lookups |
| **Low (API)** | `.get()` adds enumerable `_metadata` property to rows | Every row includes `_metadata: { duration }` unless stripped by a shim | Strict deep-equality / JSON serialization in JS |

---

## Exhaustive 52-Query Paseo & TPUI Production SQL Audit

52 verbatim statements from Paseo (`timeline`, `agents`, `workspaces`, `agent-messages`, `agent-subscriptions`, `creation`, `message-receipts`, `access`) and TPUI (`timeline_cache.rs`, `statistics/store.rs`), comparing `EXPLAIN QUERY PLAN` and CPU time at `N = 100`, `1K`, `10K` across `node:sqlite`, `libsql@0.5.29` and `@tursodatabase/database/compat` (`experimental: ['without_rowid']`). Status counts are in the [verdict](#verdict); plans, times and ratios per query are in the [JSON](../performance/benchmarks/turso-vs-sqlite.json) (`paseo_actual_queries`).

- **libSQL `0.5.29`:** CPU ratio @ 10K **0.62×–8.25×** (median **1.68×**, p90 **2.35×**; 4 queries below 1×). 5 SQLite `3.45.1` plan diffs: `timeline_rows_search_cover` over `timeline_rows_span` (`span_start_at_or_before`, `17.1` vs `2.1 µs`, the 1 `SLOW_5X+`) or `timeline_rows_active` (`rows_before_cursor`, `1.97×`; `shapes_row_bytes_correlated`, `1.88×`), no Bloom filter (`find_delivered_tool_calls_json_each`, `1.85×`), correlated `EXISTS` (`readOrdered_label_exists`, `1.50×`).
- **Turso `0.8.4`:** **0** queries faster than SQLite @ 10K. 3 fail with parse errors: `timeline.find_submitted_prompt_indexed_by` (`INDEXED BY` partial index), `tpui.statistics_usage_upsert_without_rowid` (`ON CONFLICT`) and `tpui.statistics_files_replace_without_rowid` (`INSERT OR REPLACE`).

### Five Root Causes of Turso `0.8.4` Planner Regressions

Slowdown vs SQLite @ 10K in parentheses.

1. **No `col IS NOT NULL` implication from `col = ?` on partial indexes:** Full scans on `readIdsByTitle` (1,123×), `retire_turn_not_exists` (739×), `readByDaemonExecution` (498×), `turn_footer_by_turn_id` (346×), `findScope_child` (2.96×, 5 rows); rejects `INDEXED BY timeline_rows_client_message`.
2. **Ignores partial indexes with `json_extract(...) IS NOT NULL`, `coalesce(json_extract(...))` or `IN (...)`:** Full scans on `find_retained_prompt_coalesce_expr` (2,435×), `readArchivedMidTurn` (1,756×), `readUntrusted` (493×), `readLabeled` (124×).
3. **`col IN (SELECT value FROM json_each(?))` never seeks indexes (incl. `MULTI-INDEX OR`):** Full scans on `readNearDirectories_or_json_each` (4,064×), `find_delivered_prompts_json_each` (436×), `readLastUserMessageTimes_groupby` (101×), `readByProviderSession_json_each` (93.1×), `readByWorkspaces_json_each` (32.5×), `readHeadsByWorkspaces_json_each` (21.0×).
4. **Wrong index on multi-index tables:** `hydrate_text_join_active` (618×) picks `timeline_rows_type (scope_id=?)` (`item_type` sits between `scope_id` and `seq_start`), degrading `O(K log N)` → **`O(K·N)`**; `markDispatching_returning` (56.1×) picks `UNIQUE (recipient_id, seq)` over PK `(recipient_id, id_json)`.
5. **No PK range/order seek on `WITHOUT ROWID`:** `search_pages_without_rowid_window` (2.18×; **538×** in Rust @ 100K) runs `SCAN + SORTER` instead of PK `(scope_id, end_seq)`.

### All 27 Failing, Regressed, or ≥5× Slower Production Queries (N = 10,000)

Besides those above, six Turso queries are slow with comparable plans: `subscriptions.removeParentBound_returning` (51.6×, `DELETE ... RETURNING` VDBE/tx overhead), `creation.pruneExpired_subquery` (22.3×) and `messageReceipts.pruneCompleted_subquery` (13.6×, both subquery-delete overhead), `workspaces.readActive_plus_rowid` (6.34×, multi-row scan and materialization), `timeline.find_delivered_tool_calls_json_each` (6.06×) and `timeline.span_start_at_or_before` (3.54×, `OK`).

---

## Real Paseo Server Test Suite Matrix (14 Suites, 48 Runs)

Each suite ran via `vitest --pool=forks --maxWorkers=1` under `perf stat -e instructions:u` with a non-invasive `process.getBuiltinModule("node:sqlite")` preload shim. Totals are in the [verdict](#verdict), instructions per suite in the JSON (`paseo_suite`).

- **`libsql-clean`:** strips the enumerable `_metadata` row property (`libsql-strict` had the same pass counts across all 3 tested suites: `136/150`).
- **`turso-strict`:** drop-in `@tursodatabase/database/compat` (`15/150` across 3 suites).
- **`turso-adapted`:** enables `experimental: ['without_rowid', 'multiprocess_wal']` (no `multiprocess_wal` on `:memory:`) and skips `PRAGMA auto_vacuum = INCREMENTAL`.

Suites where an engine differs from SQLite:

| Test Suite | SQLite | libSQL-Clean | Turso-Adapted | Cause |
| --- | ---: | ---: | ---: | --- |
| `database/daemon-database.test.ts` | 33/33 | **21/33 (CRASH)** | **25/33** | **libSQL:** panic at `src/statement.rs:396:62` (12 aborted); **Turso:** `-tshm`, `checkpoint_fullfsync` undefined |
| `agent/timeline/sqlite-backend.test.ts` | 38/39¹ | **37/39** | **29/39** | **libSQL:** picked `search_cover` over `active` (`:1238`); **Turso:** `INDEXED BY` error, wrong join index |
| `agent/timeline/provider-switch.test.ts` | 8/8 | 8/8 | **5/8** | `INDEXED BY` parse error |
| `agent/agent-storage.test.ts` | 50/50 | 50/50 | **49/50** | query-plan test caught `SCAN` |
| `agent/agent-catalog-storage.test.ts` | 1/13² | 1/13² | **0/13** | `CREATE INDEX on WITHOUT ROWID` |
| `workspace-registry.test.ts` | 78/78 | 78/78 | **76/78** | `data_version` undefined, `SCAN workspaces` |
| `creation/index.test.ts` | 23/23 | **22/23** | **0/23 (CRASH)** | **libSQL:** `cannot commit transaction - SQL statements in progress`; **Turso:** `SIGABRT` (`DROP COLUMN`) |
| `message-receipts/index.test.ts` | 10/10 | **9/10** | **0/10 (CRASH)** | as above |
| `mcp-server/internal/credential-store.test.ts` | 9/9 | 9/9 | **8/9** | missing `paseo.db-shm` (`ENOENT`) |
| `access/access.test.ts` | 70/70 | 70/70 | **0/70 (CRASH)** | `SIGABRT` (`DROP COLUMN`) |

Equal on all engines: `agent-messages/internal/store-contract.test.ts` (36/36), `agent-messages/durability.test.ts` (25/25), `agent-subscriptions/internal/sqlite-store.test.ts` (4/4), `agent/provider-instances/provider-instances.test.ts` (106/107, 1 skipped).

¹ A pre-existing count assertion at `sqlite-backend.test.ts:1158` (`expected 31 to be +0`) failed on all engines on this dirty working tree.
² 12 pre-existing failures on this tree under SQLite and libSQL; under Turso all 13 fail at schema migration.

---

## 12-Decade Scaling Study (`1` → `100B` Objects Across All 13 Object Types)

Native Rust harnesses, Turso on syscall I/O, identical PRAGMAs (`WAL`, `synchronous = NORMAL`, `foreign_keys = ON`, `cache_size = -65536`, `temp_store = MEMORY`).

### All 13 Paseo & TPUI Object Types: Largest Shared Measured Scale & Storage Limits

Ratios to SQLite at the largest shared scale; absolute instructions are in the report.

| Object Type | Max Measured (SQ / LS / TU) | Insert (LS / TU) | Read (LS / TU) | Write (LS / TU) | B/row¹ |
| --- | --- | ---: | ---: | ---: | ---: |
| `seen` (TPUI stats) | **1B** / 10M / 10M | 1.45× / 4.14× | `point_get` 2.13× / 2.83× | `insert_tx` 1.54× / 4.42× | 11 |
| `timeline_source_ranges` | 10M / 10M / 10M | 1.28× / 5.64× | `point_lookup` 2.13× / 3.63× | `insert_tx` 1.25× / 4.13× | 37 |
| `timeline_search_pages`² | 1M / 10M / 100K | 1.32× / 4.13× | `point_get` 1.86× / **5,258×** | `upsert_blob` 1.34× / 3.92× | 88 |
| `timeline_text` | 10M / 10M / 1M | 1.32× / 4.92× | `hydrate_50` 1.73× / 1.84× | `chunk_append` 1.22× / 3.28× | 116 |
| `message_receipts` | 10M / 10M / 1M | 1.27× / 4.03× | `point_get` 1.82× / 3.32× | `upsert_tx` 1.26× / 4.12× | 127 |
| `agent_message_queue` | 1M / 1M / 1M | 1.31× / 4.03× | `list_50` 3.15× / 2.33× | `update_ret` 1.55× / 3.50× | 216³ |
| `agent_subscriptions` | 1M / 1M / 1M | 1.21× / 3.99× | `by_target` 2.45× / 1.81× | `upsert_edge` 1.21× / 3.62× | 239³ |
| `creation_receipts` | 1M / 1M / 1M | 1.29× / 4.07× | `point_get` 2.14× / 3.35× | `save_claim` 1.37× / 4.24× | 304³ |
| `timeline_rows` | 1M / 1M / 100K⁴ | 1.25× / 4.81× | `tail_page_50` 1.79× / 1.95× | `stream_app` 1.17× / 3.88× | 343³ |
| `tpui_stores`² | 100K / 10M / 100K | 1.23× / 4.17× | `blob_get` 1.48× / 3.13× | `cache_upsert` 1.27× / 3.87× | 412³ |
| `access_mcp_secrets` | 1M / 1M / 1M | 1.31× / 3.46× | `pubkey` 2.61× / 3.07× | `secret_ups` 1.55× / 4.25× | 524³ |
| `workspaces` | 1M / 1M / 1M | 1.22× / 4.04× | `active_50` 1.20× / 7.75× | `upsert_tx` 1.69× / 4.43× | 944³ |
| `agents` (+sessions) | 1M / 1M / 1M | 1.37× / 4.02× | `point_get` **4.14×** / 3.23× | `upsert_tx` 1.49× / 3.29× | 1,429³ |

On wide/multi-row Rust reads (`agents`, `agent_message_queue`, `agent_subscriptions`), `libsql 0.10.0` retires more instructions than Turso because `async_trait` heap-clones every column value, while `rusqlite` borrows C slices.

¹ Checkpointed SQLite B-tree density; libSQL/Turso match within ~0.2% (e.g. `40,648,656 B` @ 100K JS, `259.4 MB` `cold-open`; in incremental Rust `libsql`, cached stmts held WAL read marks between decades).
² `timeline_search_pages` & `tpui_stores.usage` (`WITHOUT ROWID`) used append-only `INSERT` on Turso instead of `ON CONFLICT DO UPDATE`. SQLite also completed 10M runs.
³ Exceeds SQLite's 4 KiB-page limit @ 100B: needs 64 KiB pages or sharding.
⁴ `uring_comparison` completed `1M` `timeline_rows` on both Turso backends ([below](#3-iobackendiouring-vs-iobackendsyscall-single-threaded-1m-rows)).

### Physical 1,000,000,000-Row (`1B`) Progression on `seen` (Measured `1` → `1B`, Projected `10B`–`100B`)

| Rows | SQLite Ins/row | SQLite Wall / DB | libSQL (vs SQ) | Turso (vs SQ) |
| --- | ---: | ---: | ---: | ---: |
| 1 | 26,234 | <0.01 s / 0.04 MB | 1.06× | 89.3× (cold) |
| 1M | 3,767 | 0.50 s / 8.77 MB | 1.45× | 4.14× |
| 10M | 4,095 | 7.00 s / 96.13 MB | 1.42× | 3.94× |
| 100M | 4,378 | 72.91 s / 981.93 MB | 1.41× (P) | 3.82× (P) |
| **1B** | **4,808** | **719.16 s / 10.65 GB** | 1.35× (P) | 3.61× (P) |
| 100B | 5,799 (P) | ~1.12 TB | 1.24× (P) | 3.21× (P) |

SQLite insertion grows logarithmically (`+320–430` ins/decade = ~1 B-tree level) through `1B` rows (~1.25M inserts/s in the final decade). libSQL has the same slope (`+340` ins/decade, 1.9% error @ 10M) plus `+1,700` ins/row Rust overhead.

### 64-Bit High-Key Semantic & Cursor Check (`1B`, `10B`, `50B`, `100B`)

Keys `>2^32` (`10^9`–`10^11`) in `timeline_rows.seq_start`, `seen.id` and `message_receipts.updated_at_ms`: **100% PASS** on all 3 Rust engines and 6 JS combos. Cursor @ 100B (`timeline_cursor_64bit`, 50 rows, Rust): `rusqlite` `133,501` ins, `libsql` `1.76×`, `turso` `1.92×`.

---

## Simulated Load, Cold Open, `io_uring`, Multi-Runtime JS & Interop

### 1. Simulated WAL Contention (1 Streaming Writer + `N` Concurrent TPUI Readers, 100K Rows, 4 s)

Read ops, then write ops; latencies and instructions are in the JSON (`concurrency`). No errors.

| Readers | `rusqlite` | `libsql` (`0.10.0`) | `turso-syscall` |
| ---: | ---: | ---: | ---: |
| 1 | 95,794 / 2,998 | 67,525 / 669 | 37,371 / 2,455 |
| 4 | 367,964 / 296 | 81,374 / 843 | 65,967 / 2,523 |
| 8 | 700,992 / 906 | 89,367 / 272 | 98,690 / 1,228 |
| 16 | **986,803 / 1,960** | **79,029 / 442** | **296,207 / 273** |

- `rusqlite` scales linearly with a flat p50 (36.9–37.7 µs; p99 at 16 readers 732.5 µs).
- `libsql` saturates at ~20K reads/s from lock serialization: 19× the p50 of `rusqlite` at 16 readers, and 3.7× fewer reads than `turso-syscall`.
- `turso-syscall` has heavy lock contention: 45.7× higher p99 at 4 readers; at 16 it overshot 4 s to 7.35 s and starved the writer.
- `turso-uring` livelocked with 4 readers (351% CPU >4 min).

### 2. Daemon Cold Open, 100:1 Active Hydration & WAL Checkpoint (`TRUNCATE`)

Combined `paseo.db` (`agents` + `workspaces` + 10× `timeline_rows`, 1% active / 99% archived; checkpoint after 100 dirty updates). Instructions relative to SQLite, libSQL / Turso (absolute: JSON `cold_open`):

| Agents/WS (timeline), DB | Open + Schema | Hydrate Agents | Hydrate WS | `wal_checkpoint(TRUNCATE)` |
| --- | ---: | ---: | ---: | ---: |
| 1K (10K), 2.6 MB | 1.05× / 2.75× | 1.21× / 3.91× | 1.18× / 3.39× | 1.52× / 4.66× |
| 10K (100K), 25.3 MB | 1.05× / 2.77× | 1.65× / 3.44× | 1.44× / 2.77× | 1.51× / 15.1× |
| 100K (1M), 259.4 MB | 1.05× / 2.79× | 1.63× / 2.98× | 1.42× / 2.63× | 1.52× / **135.8×** |

### 3. `IoBackend::IoUring` vs `IoBackend::Syscall` (Single-Threaded, 1M Rows)

`io_uring` does not close Turso's 4×–5× gap, which lies in VDBE/B-tree/allocs, not I/O syscalls. Bulk insert ins/row, syscall vs `io_uring`: `timeline_rows` 236,842 vs 236,965 (SQLite 47,662, libSQL 61,621); `message_receipts` 58,948 vs 58,945 (SQLite 14,613, libSQL 18,525).

### 4. Six-Way JS Runtime Matrix & Real Paseo TS Stores

At `N = 100,000` (`timeline_rows` + `agents`, 500 mixed queries, checkpointed DB size `40.65 MB` for SQLite & libSQL):

| Runtime / Engine | Query CPU/op | Seed CPU/row | Total Process Instructions (`perf stat`) | Ratio vs Native Builtin |
| --- | ---: | ---: | ---: | ---: |
| `bun:sqlite` (Bun `1.5.0`) | **77.4 µs** | 6.1 µs | **3.29 G** | 1.00× (Bun) |
| `node:sqlite` (Node `26.15.1`) | 81.5 µs | **4.7 µs** | **3.67 G** | 1.00× (Node) |
| `libsql@0.5.29` (Bun `1.5.0`) | 93.9 µs | 7.4 µs | 5.74 G | **1.74×** vs `bun:sqlite` |
| `libsql@0.5.29` (Node `26.15.1`) | 142.4 µs | 7.7 µs | 8.36 G | **2.28×** vs `node:sqlite` |
| `@tursodatabase/database@0.8.4` (Bun `1.5.0`) | 155.3 µs | 18.5 µs | 14.07 G | **4.27×** vs `bun:sqlite` |
| `@tursodatabase/database@0.8.4` (Node `26.15.1`) | 202.5 µs | 13.6 µs | 16.74 G | **4.56×** vs `node:sqlite` |

Compiled Paseo TS stores (`WorkspaceRegistryTable`, `AgentStorageTable`, `SqliteTimelineBackend`, `AgentMessageQueueStore`, `AgentSubscriptionStore`, `CreationReceiptsTable`, `MessageReceiptsTable`, `InstanceSecrets`) @ `N = 10K`: **6.85 G** ins on `node:sqlite` vs **35.34 G** (**5.16×**) on `turso-adapted`, dominated by `timeline.fetchTail_50` (**62.0×**, `timeline_rows_type` join bug) and `agents.readByProviderSession` (**18.9×–83.1×**, `json_each` scan bug).

### 5. Cross-Engine On-Disk & Live WAL Interoperability

- **`libsql ↔ sqlite`:** Bidirectional R/W on live uncheckpointed WAL and checkpointed files (`PRAGMA integrity_check = ok`).
- **`turso ↔ sqlite`:** Only after `PRAGMA wal_checkpoint(TRUNCATE)`: **14/14** passed across `workspaces`, `agents`, `timeline_rows`, `timeline_search_pages`, `agent_subscriptions`, `creation_receipts`, and TPUI `cached_timelines`/`usage`. Live WAL incompatible (`-tshm` vs `-shm`).

---

## Recommendations

1. **Stay on upstream SQLite `3.55.0`.**
2. **Consider `libsql` only for Turso Cloud / sqld embedded-replica sync**, after fixes for the `src/statement.rs:396` panic, unfinalized-statement commit errors and `sqlite3_*` linker conflicts.
3. **Shard above 10B rows instead of swapping engines:** Wide tables reach **3.4–143 TB** at 10B–100B, exceeding SQLite's 4 KiB-page limit before B-tree depth matters. Shard cold/archived timelines per agent/time window; keep 64-bit cursors.
4. **Re-evaluate Turso 0.9+/1.0 only with upstream fixes for** (a) the `core/vdbe/execute.rs:17254` `DROP COLUMN` panic, (b) `PRAGMA auto_vacuum = INCREMENTAL`, (c) `WITHOUT ROWID` PK seeks + `UPSERT`/`REPLACE`/`DELETE`/`CREATE INDEX`, (d) `col = ?` partial-index implication + `json_each` seeks + `timeline_text JOIN timeline_rows` plan, (e) `-shm` sidecar + `io_uring` multi-reader livelock, and (f) `O(dirty pages)` WAL checkpoints.

## Reproduction

```sh
bun scripts/turso-vs-sqlite-report.ts
```

Gitignored scratch harnesses in `.scratch/turso-bench/`: `rs/` (`rusqlite 0.44` + `turso 0.8.4`), `rs-libsql/` (`libsql 0.10.0` `core`), `js/{turso,libsql}-node-sqlite-shim.mjs` (preload shims), `js/run-paseo-suite{,-libsql}.ts` (14-suite runners), `js/paseo-actual-queries-audit.ts` (52-query audit), `js/paseo-js-scale.ts` (6-way JS bench), `js/paseo-real-stores-scale.ts` (compiled TS stores).
