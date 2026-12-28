# SQLite 3.55.0 vs libSQL vs Turso 0.8.4 — Paseo & TurboPaseo Scale, Query & Compatibility Study

[Interactive 1 → 100B 3-way charts & full tables](turso-vs-sqlite.html) · [Unified raw & modeled JSON](turso-vs-sqlite.json)

## Verdict

**Keep upstream SQLite 3.55.0 (`node:sqlite` in Paseo daemon, `rusqlite` in TPUI). Do not migrate local storage to either `turso 0.8.4` (`tursodatabase/turso`) or `libsql` (`tursodatabase/libsql`).**

Across load-independent hardware-counter benchmarks (`perf_event_open` `instructions:u`), 13 real Paseo/TPUI object types swept across 10× decades up to **1,000,000,000 physical rows** (modeled through **100B**), a 52-query audit of Paseo's production SQL, 14 real Paseo server `vitest` suites, 6 JS runtime/engine pairings, and simulated WAL contention, the two Turso-ecosystem engines fail for different reasons:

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

1. **Why not Turso `0.8.4`:** Strict drop-in fails `openDaemonDatabase` on 100% of fresh databases (`PRAGMA auto_vacuum = INCREMENTAL` unsupported). Even with an adapted shim, Paseo's `accessSchema` V2 migration (`ALTER TABLE accounts DROP COLUMN kind`) triggers a **hard Rust VDBE panic (`SIGABRT`)** (`core/vdbe/execute.rs:17254:49`), crashing 3 of 14 test suites. `WITHOUT ROWID` lacks `CREATE INDEX`, `ON CONFLICT DO UPDATE`, `INSERT OR REPLACE`, and `DELETE`, and full-scans on PK lookups (**5,258×** at 100K rows). Half of Paseo's audited production SQL (**26/52**) fails or degrades sharply (up to **4,064×**), baseline instructions are **1.8×–5.6×** higher, WAL checkpoints scale linearly with DB size (**135.8×** at 100K), and `io_uring` livelocks under 4 readers.
2. **Why not `libsql` (`tursodatabase/libsql`):** Because `libsql` is a C fork of SQLite `3.45.1`, it avoids Turso's SQL/planner blockers and stays close on single-threaded bulk inserts (`1.21×–1.45×`) and `O(1)` WAL checkpoints (`1.52×`), with live uncheckpointed WAL interop. However, it is strictly worse than upstream SQLite `3.55.0` for local Paseo/TPUI storage:
   - **JS crash & statement-lifecycle bugs (`libsql@0.5.29`):** Hard Rust `SIGABRT` panic at `src/statement.rs:396:62` (`Option::unwrap()` on `None`) during `daemon-database.test.ts` test #22; `SqliteError: cannot commit transaction - SQL statements in progress` in `creation` and `message-receipts`; attaches an enumerable `_metadata: { duration }` property to every `.get()` row; uses **1.74×–2.28×** total process instructions vs `bun:sqlite`/`node:sqlite`.
   - **SQLite `3.45.1` planner lag:** Missing ~10 minor SQLite releases causes 5 plan differences on Paseo's production SQL—including `timeline.span_start_at_or_before` slowing **8.25×** (`timeline_rows_search_cover` instead of `timeline_rows_span`) and `timeline.rows_before_cursor` picking `timeline_rows_search_cover` over `timeline_rows_active` (failing `sqlite-backend.test.ts:1238`).
   - **Rust `libsql 0.10.0` contention, allocations & linking conflict:** Internal mutex/locking serialization plus `async_trait` owned-`Value` cloning (`308` heap allocs / `13.3 KB` per 50-row query vs `rusqlite`'s `1` alloc / `160 B`) drop 16-reader WAL throughput **12.5×** below `rusqlite` (even 3.7× below `turso-syscall`) and push wide-row point reads (`agents`) to **4.14×** SQLite's instructions. `libsql-ffi` also exports unprefixed `sqlite3_*` symbols that collide at link time with bundled `rusqlite` (`libsqlite3-sys`), preventing incremental side-by-side migration in `native/tpui`.

---

## Environment & Load-Independent Methodology

| Component | Version / Spec |
| --- | --- |
| CPU / OS | AMD Ryzen 9 9950X (16C / 32T), Linux `7.4.0-6-cachyos` x86-64, NVMe SSD (868 GB free of 5.4 TB), 123 GiB RAM |
| Host load during runs | Busy shared host (load average ~65–86); primary comparisons use load-independent retired user-space instructions |
| SQLite (Rust) | SQLite `3.55.0` bundled via `rusqlite 0.44` (matching `native/tpui/Cargo.toml`) |
| libSQL (Rust) | `libsql 0.10.0` (`default-features = false, features = ["core"]`, bundled SQLite `3.45.1` fork; standalone binary due to `sqlite3_*` symbol collision) |
| Turso (Rust) | `turso 0.8.4` (`default-features = false`, syscall & `io_uring` backends) |
| JS / TS Runtimes | Node `v26.15.1` (`node:sqlite`), Bun `1.5.0` (`bun:sqlite`), `libsql@0.5.29` (sync API), `@tursodatabase/database@0.8.4` (`./compat` sync API) |

- **Load-independent Rust instrumentation:** Direct Linux `perf_event_open` hardware counter group (`PERF_COUNT_HW_INSTRUCTIONS`, `CPU_CYCLES`, `CACHE_MISSES`, `BRANCH_MISSES`, `exclude_kernel | exclude_hv`) on the measured thread, `CLOCK_THREAD_CPUTIME_ID` (`cpu_us`), custom `#[global_allocator]` counting Rust heap allocations (`allocs`, `alloc_bytes`, `peak_extra_bytes`), and `sqlite3_memory_used()`. Independent repeat runs on `timeline_source_ranges` at 100K rows showed **0.01%–0.05% spread** in retired instructions despite host load ~72.
- **Load-independent JS/Paseo instrumentation:** `perf stat -e instructions:u,cycles:u,cache-misses:u,branch-misses:u` per child process plus `process.cpuUsage()` (`cpu_us`).
- **12-decade scaling (`1` → `100B`):** Every object type grows incrementally on disk (`1, 10, 100, 1K, 10K, 100K, 1M, 10M, 100M, 1B`) up to per-step time/disk budgets, measuring bulk insert, DB size, and read/write operations at each decade. Unmeasured upper decades through **10B** and **100B** are projected (`P`) only when a candidate model (`log10`, `power`, `linear`) fitted on the two prior decades predicts the largest measured decade within 20% held-out error, annotated with single-file storage requirements vs SQLite's 4 KiB-page (`17.59 TB`) and 64 KiB-page (`281.47 TB`) limits.

---

## Blocking Bugs, Crashes & Compatibility Gaps

Every defect below was reproduced directly against Paseo's schemas, queries, or test suites:

### Turso `0.8.4` (`tursodatabase/turso`)

| # | Severity | Defect / Gap | Exact Error / Symptom | Affected Paseo / TPUI Surface |
| --- | --- | --- | --- | --- |
| 1 | **Critical (Crash)** | Rust VDBE panic on `ALTER TABLE ... DROP COLUMN` when an index `Arc` has >1 strong ref | `thread '<unnamed>' panicked at core/vdbe/execute.rs:17254:49: this should be the only strong reference` (`SIGABRT`) | `accessSchema` V2 (`ALTER TABLE accounts DROP COLUMN kind`); crashed `access.test.ts`, `creation/index.test.ts`, `message-receipts/index.test.ts` |
| 2 | **Critical (Hang)** | `IoBackend::IoUring` livelock under concurrent WAL readers | 351% CPU spin for >4 min on a 4 s test with 1 writer + 4 readers (`experimental_multiprocess_wal`) | TPUI direct read-only access alongside daemon writer |
| 3 | **Blocker** | `PRAGMA auto_vacuum = INCREMENTAL` unsupported | Default: `Autovacuum is not enabled`; with `experimental: ['autovacuum']`: `Internal error: Incremental auto-vacuum is not supported` | `openDaemonDatabase` (`daemon-database.ts:124`) fails on 100% of fresh `paseo.db` opens |
| 4 | **Blocker** | `WITHOUT ROWID` is append-only & scans full table on PK | Experimental flag required; `CREATE INDEX`, `ON CONFLICT DO UPDATE`, `INSERT OR REPLACE`, and `DELETE` fail with `Parse error`; PK point lookups full-scan (**5,258×** at 100K) | Paseo `timeline_search_pages`; TPUI `statistics.db` (`files`, `usage`); `agent-catalog-storage.test.ts` |
| 5 | **Blocker** | `INDEXED BY` fails on partial indexes | `prepare failed: Parse error: no query solution` | `timeline/internal/sqlite-backend.ts` (`FIND_SUBMITTED_PROMPT_RECORD_SQL`, `timeline_rows_client_message`) |
| 6 | **Blocker (Security)** | WAL shared-memory sidecar named `-tshm`, not `-shm` | `ensurePrivateDatabaseFiles` checks `paseo.db-shm`, leaving `paseo.db-tshm` unhardened; breaks file-mode & sidecar cleanliness tests | `daemon-database.ts`, `daemon-database.test.ts`, `credential-store.test.ts` |
| 7 | **High** | Missing PRAGMA query results | `PRAGMA checkpoint_fullfsync` and `PRAGMA data_version` return `undefined` (0 rows) | `daemon-database.test.ts`, `workspace-registry.test.ts` |
| 8 | **High (Perf)** | 5 query-planner regressions turning `O(log N)` into `O(N)` / `O(K·N)` | Up to **4,064×** slowdown at 10K rows (detailed below) | `timeline`, `agents`, `workspaces`, `agent_message_queue` |
| 9 | **Medium** | `multiprocess_wal` rejects `:memory:` | `experimental multiprocess WAL is not supported for in-memory database path ':memory:'` | In-memory Paseo tests & callers |
| 10 | **Medium** | Rust `execute_batch` rejects row-returning PRAGMAs | `PRAGMA journal_mode = WAL` inside `execute_batch` fails with `unexpected row during execution` | Rust callers porting `rusqlite::Connection::execute_batch` |
| 11 | **Medium** | `turso 0.8.4` default `fts` feature fails to build on Rust 1.101 | `turso_core-0.8.4/index_method/fts/directory.rs:345`: `DynVec::new_in` allocator type mismatch | Native Rust builds (`native/tpui` uses rustc 1.101) |

### libSQL (`tursodatabase/libsql` — `libsql 0.10.0` Rust / `libsql@0.5.29` JS)

| # | Severity | Defect / Gap | Exact Error / Symptom | Affected Paseo / TPUI Surface |
| --- | --- | --- | --- | --- |
| 1 | **Critical (Crash)** | Rust NAPI panic in `libsql@0.5.29` statement wrapper | `panicked at src/statement.rs:396:62: called Option::unwrap() on a None value` (`SIGABRT`) | `daemon-database.test.ts` test #22 (aborts remaining 12 tests) |
| 2 | **High** | Unfinalized statement blocks `COMMIT` in JS sync wrapper | `SqliteError: cannot commit transaction - SQL statements in progress` | `creation/index.test.ts` (`22/23`), `message-receipts/index.test.ts` (`9/10`) during index-plan tests |
| 3 | **High (Perf)** | Rust `libsql 0.10.0` severe multi-reader WAL contention + per-row heap churn | **12.5× lower** 16-reader WAL throughput than `rusqlite` (`79K` vs `987K` reads/4 s); `308` heap allocs / `13.3 KB` per 50-row query (`async_trait` + owned `Value`) | TPUI concurrent readers alongside daemon writer; wide-row reads (`agents.point_get` **4.14×** ins) |
| 4 | **High (Linking)** | Unprefixed `sqlite3_*` C symbol collision in `libsql-ffi` | Duplicate `sqlite3_*` linker symbols when compiled alongside bundled `rusqlite` (`libsqlite3-sys`) | Prevents side-by-side or incremental migration in `native/tpui` |
| 5 | **Medium (Version)** | Forked at SQLite `3.45.1` (~10 minor releases behind `3.55.0`) | Misses newer index-selection, Bloom-filter, and `EXISTS`-flattening improvements; `timeline.span_start_at_or_before` slows **8.25×**; `rows_before_cursor` picks `timeline_rows_search_cover` over `timeline_rows_active` | `sqlite-backend.test.ts:1238` fails index assertion; `timeline` span lookups |
| 6 | **Low (API)** | `.get()` attaches enumerable `_metadata` property to returned rows | Every row object includes `_metadata: { duration }` unless stripped by a shim | Strict deep-equality assertions / JSON serialization in JS callers |

---

## Exhaustive 52-Query Paseo & TPUI Production SQL Audit

We extracted 52 actual SQL statements verbatim from Paseo's production stores (`timeline`, `agents`, `workspaces`, `agent-messages`, `agent-subscriptions`, `creation`, `message-receipts`, `access`) and TPUI (`timeline_cache.rs`, `statistics/store.rs`), compared `EXPLAIN QUERY PLAN`, and measured CPU time at `N = 100`, `1,000`, and `10,000` rows across `node:sqlite` (SQLite `3.55.0`), `libsql@0.5.29` (SQLite `3.45.1` fork), and `@tursodatabase/database/compat` (Turso `0.8.4`, `experimental: ['without_rowid']`).

- **SQLite `3.55.0`:** **52/52 OK** (baseline).
- **libSQL `0.5.29`:** **51/52 OK**, **0 UNSUPPORTED**, **0 `O(N)` plan regressions**, **1 `SLOW_5X+`** (`timeline.span_start_at_or_before` at **8.25×**, `17.1 µs` vs `2.1 µs`). Across all 52 queries at 10K rows, libSQL CPU ratio ranged from **0.62×** to **8.25×** (median **1.68×**, p90 **2.35×**; 4 queries marginally faster than `node:sqlite` at 0.62×–0.99×). Its SQLite `3.45.1` planner differed from `3.55.0` on 5 queries: picking `timeline_rows_search_cover` instead of `timeline_rows_span` (`timeline.span_start_at_or_before`, **8.25×**) or `timeline_rows_active` (`timeline.rows_before_cursor`, `1.97×`; `timeline.shapes_row_bytes_correlated`, `1.88×`), omitting a Bloom filter (`timeline.find_delivered_tool_calls_json_each`, `1.85×`), and keeping a correlated subquery for `EXISTS` (`agents.readOrdered_label_exists`, `1.50×`).
- **Turso `0.8.4`:** **26/52 OK**, **3 UNSUPPORTED (parse error)**, **13 `O(N)` / `O(K·N)` PLAN REGRESSIONS**, and **10 additional `SLOW_5X+`** (26/52 broken or degraded; **0** queries faster than SQLite at 10K).

### Five Root Causes of Turso `0.8.4` Planner Regressions on Paseo SQL

1. **No `col IS NOT NULL` implication from `col = ?` for partial indexes:** SQLite and libSQL prove `title = ?` implies `title IS NOT NULL` and seek `idx_agents_title`. Turso falls back to full scans on `agents.readIdsByTitle` (**1,123×**), `agents.readByDaemonExecution` (**498×**), `timeline.turn_footer_by_turn_id` (**346×**), `timeline.retire_turn_not_exists` (**739×**, nested scope scans), `timeline.findScope_child` (`SCAN timeline_scopes`), and rejects `INDEXED BY timeline_rows_client_message` with `no query solution`.
2. **Partial indexes with `json_extract(...) IS NOT NULL`, `coalesce(json_extract(...))`, or `IN (...)` predicates are ignored:** Full scans on `timeline.find_retained_prompt_coalesce_expr` (**2,435×**), `agents.readArchivedMidTurn` (**1,756×**), `workspaces.readUntrusted` (**493×**), and `workspaces.readLabeled` (**124×**).
3. **`col IN (SELECT value FROM json_each(?))` never uses an index:** SQLite and libSQL convert `IN (SELECT value FROM json_each(?))` into indexed seeks (including `MULTI-INDEX OR`); Turso falls back to full table or full covering-index scans on `workspaces.readNearDirectories_or_json_each` (**4,064×**), `timeline.find_delivered_prompts_json_each` (**436×**), `agents.readLastUserMessageTimes_groupby` (**101×**), `agents.readByProviderSession_json_each` (**93×**), `agents.readByWorkspaces_json_each` (**32.5×**), and `agents.readHeadsByWorkspaces_json_each` (**21.0×**).
4. **Wrong index selection on multi-index tables:**
   - On `timeline.hydrate_text_join_active` (`timeline_text JOIN timeline_rows ON scope_id, seq_start`), Turso selects `COVERING INDEX timeline_rows_type (scope_id=?)`—whose key has `item_type` between `scope_id` and `seq_start`—turning an `O(K log N)` join into an **`O(K × N)` full scope scan per text chunk** (**618×** at 10K rows).
   - On `queue.markDispatching_returning`, Turso picks `UNIQUE (recipient_id, seq)` using only `(recipient_id=?)` instead of the PK `(recipient_id, id_json)` (**56.1×**).
5. **No primary-key range/order seek on `WITHOUT ROWID`:** `timeline.search_pages_without_rowid_window` runs `SCAN timeline_search_pages | USE SORTER FOR ORDER BY` instead of seeking the PK `(scope_id, end_seq)` (**538×** in Rust at 100K rows).

### All 27 Failing, Regressed, or ≥5× Slower Production Queries on Either Engine (at N = 10,000)

| Production Query | Turso Status | SQLite @ 10K | libSQL @ 10K (Ratio) | Turso @ 10K (Ratio) | Turso 1K→10K | Plan / Engine Note |
| --- | --- | ---: | ---: | ---: | ---: | --- |
| `timeline.find_submitted_prompt_indexed_by` | UNSUPPORTED | 2.2 µs | 5.1 µs (2.30×) | ERR | — | Turso: `Parse error: no query solution` (`INDEXED BY` partial idx) |
| `tpui.statistics_usage_upsert_without_rowid` | UNSUPPORTED | 3.9 µs | 6.3 µs (1.62×) | ERR | — | Turso: `ON CONFLICT` rejected on `WITHOUT ROWID` |
| `tpui.statistics_files_replace_without_rowid` | UNSUPPORTED | 3.3 µs | 5.9 µs (1.81×) | ERR | — | Turso: `INSERT OR REPLACE` rejected on `WITHOUT ROWID` |
| `workspaces.readNearDirectories_or_json_each` | PLAN_REGR | 5.8 µs | 8.1 µs (1.39×) | 23,572.7 µs (**4,064×**) | 11.0× | Turso: `MULTI-INDEX OR` → `SCAN workspaces + SORTER` |
| `timeline.find_retained_prompt_coalesce_expr` | PLAN_REGR | 2.5 µs | 5.5 µs (2.21×) | 6,014.5 µs (**2,435×**) | 11.0× | Turso: missed `timeline_rows_retained_prompt` → scanned `active` |
| `agents.readArchivedMidTurn` | PLAN_REGR | 1.5 µs | 3.0 µs (2.04×) | 2,580.9 µs (**1,756×**) | 28.6× | Turso: missed `idx_agents_archived_mid_turn` → `SCAN agents` |
| `agents.readIdsByTitle` | PLAN_REGR | 2.1 µs | 4.6 µs (2.16×) | 2,392.1 µs (**1,123×**) | 10.8× | Turso: missed `idx_agents_title` → `SCAN idx_agents_history` |
| `timeline.retire_turn_not_exists` | PLAN_REGR | 2.4 µs | 4.7 µs (1.97×) | 1,773.8 µs (**739×**) | 15.0× | Turso: missed `retired` + `turn` partial indexes → nested scans |
| `timeline.hydrate_text_join_active` | PLAN_REGR | 20.7 µs | 31.8 µs (1.54×) | 12,767.7 µs (**618×**) | 9.8× | Turso: PK `(scope_id, seq_start)` → `timeline_rows_type` (`O(K·N)`) |
| `agents.readByDaemonExecution` | PLAN_REGR | 4.4 µs | 5.0 µs (1.14×) | 2,193.1 µs (**498×**) | 29.6× | Turso: missed `idx_agents_daemon_execution` → `SCAN agents` |
| `workspaces.readUntrusted` | SLOW_5X+ | 18.8 µs | 33.5 µs (1.78×) | 9,261.7 µs (**493×**) | 13.6× | Turso: missed `idx_workspaces_untrusted` → `SCAN workspaces` |
| `timeline.find_delivered_prompts_json_each` | PLAN_REGR | 5.9 µs | 6.7 µs (1.13×) | 2,587.5 µs (**436×**) | 11.8× | Turso: missed `client_message` index (`json_each`) → scope scan |
| `timeline.turn_footer_by_turn_id` | PLAN_REGR | 2.7 µs | 5.4 µs (1.98×) | 944.9 µs (**346×**) | 10.5× | Turso: missed `timeline_rows_turn` → scanned `active` |
| `workspaces.readLabeled` | SLOW_5X+ | 82.5 µs | 142.3 µs (1.72×) | 10,201.5 µs (**124×**) | 14.6× | Turso: missed `idx_workspaces_labeled` → `SCAN workspaces` |
| `agents.readLastUserMessageTimes_groupby` | SLOW_5X+ | 35.6 µs | 22.1 µs (0.62×) | 3,601.7 µs (**101×**) | 8.2× | Turso: `SEARCH idx_agents_workspace_prompt` → full `SCAN` |
| `agents.readByProviderSession_json_each` | PLAN_REGR | 5.5 µs | 6.9 µs (1.27×) | 509.1 µs (**93.1×**) | 8.3× | Turso: `SEARCH lookup` → full `SCAN` of `agent_provider_sessions` |
| `queue.markDispatching_returning` | PLAN_REGR | 13.3 µs | 21.4 µs (1.61×) | 747.3 µs (**56.1×**) | 4.3× | Turso: picked `UNIQUE (recipient_id, seq)` over PK `(recipient_id, id_json)` |
| `subscriptions.removeParentBound_returning` | SLOW_5X+ | 4.1 µs | 8.3 µs (2.00×) | 213.0 µs (**51.6×**) | 2.7× | Turso: same plan; high `DELETE ... RETURNING` VDBE/tx overhead |
| `agents.readByWorkspaces_json_each` | SLOW_5X+ | 179.3 µs | 479.8 µs (2.68×) | 5,823.1 µs (**32.5×**) | 12.2× | Turso: `SEARCH workspace_archived` → `SCAN agents` (`json_each`) |
| `creation.pruneExpired_subquery` | SLOW_5X+ | 4.1 µs | 5.0 µs (1.23×) | 90.9 µs (**22.3×**) | 1.6× | Turso: same indexes; higher subquery-delete overhead |
| `agents.readHeadsByWorkspaces_json_each` | SLOW_5X+ | 304.2 µs | 792.5 µs (2.61×) | 6,383.9 µs (**21.0×**) | 11.3× | Turso: `SEARCH workspace_archived` → `SCAN agents + SORTER` |
| `messageReceipts.pruneCompleted_subquery` | SLOW_5X+ | 4.3 µs | 4.3 µs (0.99×) | 58.8 µs (**13.6×**) | 1.1× | Turso: same indexes; higher subquery-delete overhead |
| `workspaces.readActive_plus_rowid` | SLOW_5X+ | 37.9 µs | 115.9 µs (3.06×) | 240.0 µs (**6.34×**) | 15.1× | Turso: higher multi-row scan & materialization cost |
| `timeline.find_delivered_tool_calls_json_each` | SLOW_5X+ | 429.1 µs | 791.9 µs (1.85×) | 2,602.0 µs (**6.06×**) | 12.9× | Turso: `json_each` scan; libSQL: no 3.55 Bloom filter |
| `timeline.span_start_at_or_before` | OK *(libSQL SLOW_5X+)* | 2.1 µs | **17.1 µs (8.25×)** | 7.3 µs (3.54×) | 1.8× | **libSQL (3.45.1):** picked `timeline_rows_search_cover` over `timeline_rows_span` |
| `timeline.findScope_child` | PLAN_REGR | 2.1 µs | 4.9 µs (2.35×) | 6.1 µs (2.96×) | 2.3× | Turso: `SEARCH timeline_scopes_child` → `SCAN timeline_scopes` (5 rows) |
| `timeline.search_pages_without_rowid_window` | PLAN_REGR | 6.9 µs | 8.4 µs (1.21×) | 15.1 µs (2.18×) | 1.8× | Turso: `SEARCH PK` → `SCAN timeline_search_pages + SORTER` (538× @ 100K) |

---

## Real Paseo Server Test Suite Matrix (14 Suites, 48 Runs)

Each suite ran via `vitest --pool=forks --maxWorkers=1` under `perf stat -e instructions:u` using a non-invasive `process.getBuiltinModule("node:sqlite")` preload shim:

- **`libsql-clean`:** `libsql@0.5.29` stripping its non-standard enumerable `_metadata` row property (`libsql-strict` without stripping matched `libsql-clean` pass counts across all 3 tested suites: `136/150`).
- **`turso-strict`:** Drop-in `@tursodatabase/database/compat`, no workarounds (`15/150` across 3 suites).
- **`turso-adapted`:** Enables `experimental: ['without_rowid', 'multiprocess_wal']` (omitting `multiprocess_wal` on `:memory:`) and skips `PRAGMA auto_vacuum = INCREMENTAL`.

| Test Suite | SQLite Pass (Ins) | libSQL-Clean Pass (Ins) | Turso-Adapted Pass (Ins) | libSQL / Turso Failure Cause |
| --- | ---: | ---: | ---: | --- |
| `database/daemon-database.test.ts` | 33/33 (5.05 G) | **21/33 (CRASH)** (3.99 G) | **25/33** (5.50 G) | **libSQL:** `SIGABRT` panic at `src/statement.rs:396:62` (12 aborted); **Turso:** `-tshm`, `checkpoint_fullfsync` undefined |
| `agent/timeline/sqlite-backend.test.ts` | 38/39¹ (44.48 G) | **37/39** (61.39 G) | **29/39** (23.79 G) | **libSQL:** 3.45.1 picked `search_cover` over `active` (`:1238`); **Turso:** `INDEXED BY` error, wrong join index |
| `agent/timeline/provider-switch.test.ts` | 8/8 (4.88 G) | **8/8** (4.93 G) | **5/8** (5.08 G) | **libSQL:** Passed; **Turso:** `INDEXED BY` parse error |
| `agent/agent-storage.test.ts` | 50/50 (9.71 G) | **50/50** (10.01 G) | **49/50** (11.84 G) | **libSQL:** Passed; **Turso:** query-plan test caught `SCAN` |
| `agent/agent-catalog-storage.test.ts` | 1/13² (9.21 G) | **1/13²** (9.59 G) | **0/13** (8.56 G) | **libSQL:** matches SQLite; **Turso:** `CREATE INDEX on WITHOUT ROWID` |
| `workspace-registry.test.ts` | 78/78 (9.14 G) | **78/78** (9.60 G) | **76/78** (10.84 G) | **libSQL:** Passed; **Turso:** `data_version` undefined, `SCAN workspaces` |
| `agent-messages/internal/store-contract.test.ts` | 36/36 (10.84 G) | **36/36** (10.82 G) | **36/36** (11.28 G) | Both passed |
| `agent-messages/durability.test.ts` | 25/25 (13.47 G) | **25/25** (13.32 G) | **25/25** (13.74 G) | Both passed |
| `agent-subscriptions/internal/sqlite-store.test.ts` | 4/4 (8.33 G) | **4/4** (8.09 G) | **4/4** (8.72 G) | Both passed |
| `creation/index.test.ts` | 23/23 (11.03 G) | **22/23** (11.54 G) | **0/23 (CRASH)** (8.01 G) | **libSQL:** `cannot commit transaction - SQL statements in progress`; **Turso:** `SIGABRT` (`DROP COLUMN`) |
| `message-receipts/index.test.ts` | 10/10 (8.72 G) | **9/10** (8.74 G) | **0/10 (CRASH)** (8.24 G) | **libSQL:** `cannot commit transaction - SQL statements in progress`; **Turso:** `SIGABRT` (`DROP COLUMN`) |
| `mcp-server/internal/credential-store.test.ts` | 9/9 (7.76 G) | **9/9** (7.68 G) | **8/9** (7.75 G) | **libSQL:** Passed; **Turso:** missing `paseo.db-shm` (`ENOENT`) |
| `access/access.test.ts` | 70/70 (147.28 G) | **70/70** (147.18 G) | **0/70 (CRASH)** (8.50 G) | **libSQL:** Passed; **Turso:** `SIGABRT` (`DROP COLUMN`) |
| `agent/provider-instances/provider-instances.test.ts` | 106/107³ (12.37 G) | **106/107³** (12.57 G) | **106/107³** (13.83 G) | Both passed |
| **Total (14 suites)** | **491/505 (302.3 G)** | **476/505 (319.4 G)** | **363/505 (145.7 G)** | **libSQL:** 1 panic (12 aborted) + 3 new fails; **Turso:** 3 panics (103 aborted) + 38 fails |

¹ One pre-existing count assertion in `sqlite-backend.test.ts:1158` (`expected 31 to be +0`) failed on all three engines on this dirty working tree.
² `agent-catalog-storage.test.ts` has 12 pre-existing failures on this dirty working tree under SQLite and libSQL; under Turso all 13 fail immediately at schema migration (`CREATE INDEX on WITHOUT ROWID`).
³ 1 skipped test in `provider-instances.test.ts` on all three engines.

---

## 12-Decade Scaling Study (`1` → `100B` Objects Across All 13 Object Types)

Native Rust harnesses (`rusqlite 0.44` / SQLite `3.55.0`, `libsql 0.10.0` `core` feature, and `turso 0.8.4` syscall I/O; identical PRAGMAs: `WAL`, `synchronous = NORMAL`, `foreign_keys = ON`, `cache_size = -65536`, `temp_store = MEMORY`). Full 12-decade (`1` → `100B`) 3-way measured (`M`) and held-out validated projected (`P`) curves are in [turso-vs-sqlite.html](turso-vs-sqlite.html) and [turso-vs-sqlite.json](turso-vs-sqlite.json).

### All 13 Paseo & TPUI Object Types — Largest Shared Measured Scale & Storage Limits

| Object Type | Max Measured (SQ / LS / TU) | Bulk Insert Ins/row (SQ / LS / TU) | Key Read Ins/op (SQ / LS / TU) | Key Write Ins/op (SQ / LS / TU) | B/row¹ | Est. DB @ 1B / 10B / 100B |
| --- | --- | ---: | ---: | ---: | ---: | --- |
| `seen` (TPUI stats) | **1B** / 10M / 10M | 3.77K / 5.48K (**1.45×**) / 15.6K (**4.14×**) @ 1M | `point_get`: 5.52K / 11.8K (**2.13×**) / 15.6K (**2.83×**) | `insert_tx`: 11.0K / 16.9K (**1.54×**) / 48.5K (**4.42×**) | 11 B | 10.6 GB / 112 GB / 1.12 TB |
| `timeline_source_ranges` | 10M / 10M / 10M | 8.08K / 10.3K (**1.28×**) / 45.6K (**5.64×**) @ 10M | `point_lookup`: 11.1K / 23.6K (**2.13×**) / 40.3K (**3.63×**) | `insert_tx`: 32.4K / 40.5K (**1.25×**) / 133.5K (**4.13×**) | 37 B | 37 GB / 370 GB / 3.7 TB |
| `timeline_search_pages`² | 1M / 10M / 100K | 6.87K / 9.05K (**1.32×**) / 28.4K (**4.13×**) @ 100K | `point_get`: 7.56K / 14.1K (**1.86×**) / **39.7M** (**5,258×**) | `upsert_blob`: 19.2K / 25.7K (**1.34×**) / 75.5K (**3.92×**) | 88 B | 88 GB / 880 GB / 8.8 TB |
| `timeline_text` | 10M / 10M / 1M | 9.65K / 12.7K (**1.32×**) / 47.5K (**4.92×**) @ 1M | `hydrate_50`: 1.17M / 2.02M (**1.73×**) / 2.14M (**1.84×**) | `chunk_append`: 38.9K / 47.6K (**1.22×**) / 127.8K (**3.28×**) | 116 B | 116 GB / 1.16 TB / 11.6 TB |
| `message_receipts` | 10M / 10M / 1M | 14.6K / 18.5K (**1.27×**) / 58.9K (**4.03×**) @ 1M | `point_get`: 11.4K / 20.8K (**1.82×**) / 38.0K (**3.32×**) | `upsert_tx`: 33.7K / 42.4K (**1.26×**) / 138.6K (**4.12×**) | 127 B | 127 GB / 1.27 TB / 12.7 TB |
| `agent_message_queue` | 1M / 1M / 1M | 27.6K / 36.2K (**1.31×**) / 111.1K (**4.03×**) @ 1M | `list_50`: 210K / 663K (**3.15×**) / 489K (**2.33×**) | `update_ret`: 35.6K / 55.2K (**1.55×**) / 124.4K (**3.50×**) | 216 B | 216 GB / 2.16 TB / **21.6 TB**³ |
| `agent_subscriptions` | 1M / 1M / 1M | 33.4K / 40.3K (**1.21×**) / 133.2K (**3.99×**) @ 1M | `by_target`: 1.79M / 4.38M (**2.45×**) / 3.23M (**1.81×**) | `upsert_edge`: 69.9K / 84.8K (**1.21×**) / 252.9K (**3.62×**) | 239 B | 239 GB / 2.39 TB / **23.9 TB**³ |
| `creation_receipts` | 1M / 1M / 1M | 32.1K / 41.6K (**1.29×**) / 130.7K (**4.07×**) @ 1M | `point_get`: 11.3K / 24.1K (**2.14×**) / 37.8K (**3.35×**) | `save_claim`: 42.9K / 58.8K (**1.37×**) / 181.7K (**4.24×**) | 304 B | 304 GB / 3.04 TB / **30.4 TB**³ |
| `timeline_rows` | 1M / 1M / 100K⁴ | 45.8K / 57.1K (**1.25×**) / 220.1K (**4.81×**) @ 100K | `tail_page_50`: 166K / 296K (**1.79×**) / 322K (**1.95×**) | `stream_app`: 121K / 142K (**1.17×**) / 470K (**3.88×**) | 343 B | 343 GB / 3.43 TB / **34.3 TB**³ |
| `tpui_stores`² | 100K / 10M / 100K | 22.0K / 27.0K (**1.23×**) / 91.5K (**4.17×**) @ 100K | `blob_get`: 12.7K / 18.7K (**1.48×**) / 39.7K (**3.13×**) | `cache_upsert`: 34.7K / 44.3K (**1.27×**) / 134.5K (**3.87×**) | 412 B | 412 GB / 4.12 TB / **41.2 TB**³ |
| `access_mcp_secrets` | 1M / 1M / 1M | 59.7K / 77.9K (**1.31×**) / 206.8K (**3.46×**) @ 1M | `pubkey`: 13.1K / 34.1K (**2.61×**) / 40.1K (**3.07×**) | `secret_ups`: 18.3K / 28.3K (**1.55×**) / 77.9K (**4.25×**) | 524 B | 524 GB / 5.24 TB / **52.4 TB**³ |
| `workspaces` | 1M / 1M / 1M | 61.2K / 74.8K (**1.22×**) / 247.3K (**4.04×**) @ 1M | `active_50`: 5.66M / 6.81M (**1.20×**) / 43.8M (**7.75×**) | `upsert_tx`: 66.4K / 112.0K (**1.69×**) / 294.1K (**4.43×**) | 944 B | 944 GB / 9.44 TB / **94.4 TB**³ |
| `agents` (+sessions) | 1M / 1M / 1M | 85.3K / 116.6K (**1.37×**) / 342.6K (**4.02×**) @ 1M | `point_get`: 12.9K / **53.2K (4.14×)** / 41.6K (**3.23×**) | `upsert_tx`: 62.6K / 93.4K (**1.49×**) / 206.1K (**3.29×**) | 1,429 B | **1.43 TB** / **14.3 TB** / **143 TB**³ |

Notice that on wide-row or multi-row native Rust reads (`agents.point_get`, `agent_message_queue.list_50`, `agent_subscriptions.by_target`), `libsql 0.10.0` retires **more instructions than Turso `0.8.4`** (`4.14×` vs `3.23×`, `3.15×` vs `2.33×`, `2.45×` vs `1.81×`) because its `async_trait` row iterator allocates and clones every column value on the Rust heap, whereas `rusqlite` borrows column slices directly from SQLite's C memory.

¹ Checkpointed SQLite B-tree density (`sqlite_bytes_per_row`). Checkpointed libSQL and Turso densities match SQLite within ~0.2% (e.g., identical `40,648,656` bytes in the 100K JS benchmark and `259.4 MB` in `cold-open`). In the incremental Rust `libsql` sweep JSON (`libsql_bytes_per_row`), cached prepared statements held a WAL read mark between decades, leaving newly written pages in `-wal` rather than truncating into the main file.
² `timeline_search_pages` and `tpui_stores.usage` (`WITHOUT ROWID`) required replacing `ON CONFLICT DO UPDATE` with append-only `INSERT` to run on Turso `0.8.4`; SQLite and libSQL ran standard `WITHOUT ROWID` upserts cleanly (SQLite also completed 10M-row sweeps in separate `WITHOUT ROWID` runs).
³ Exceeds SQLite's default 4 KiB page-size single-file limit (`4,294,967,294 × 4 KiB = 17.59 TB`) at 100B rows (requires 64 KiB pages for up to 281.47 TB, or horizontal sharding).
⁴ In the separate `io_uring` comparison (`uring_comparison` in the JSON), both `turso-syscall` and `turso-uring` also completed `1M` rows on `timeline_rows` (`47.7K` SQLite vs `236.8K` Turso, **4.97×**).

### Physical 1,000,000,000-Row (`1B`) Progression on `seen` (Measured `1` → `1B`, Projected `10B`–`100B`)

| Rows (`N`) | SQLite Ins/row | SQLite Wall / DB | libSQL Ins/row (vs SQ) | Turso Ins/row (vs SQ) |
| --- | ---: | ---: | ---: | ---: |
| 1 | 26,234 (M) | <0.01 s / 0.04 MB | 27,888 (M) (1.06×) | 2,342,794 (M) (89.3× cold) |
| 10 | 3,793 (M) | <0.01 s / 0.04 MB | 5,440 (M) (1.43×) | 18,729 (M) (4.94×) |
| 100 | 2,405 (M) | 0.01 s / 0.04 MB | 3,838 (M) (1.60×) | 10,708 (M) (4.45×) |
| 1K | 2,695 (M) | 0.01 s / 0.05 MB | 4,181 (M) (1.55×) | 11,336 (M) (4.21×) |
| 10K | 3,223 (M) | 0.02 s / 0.12 MB | 4,775 (M) (1.48×) | 15,008 (M) (4.66×) |
| 100K | 3,448 (M) | 0.04 s / 0.89 MB | 5,027 (M) (1.46×) | 15,136 (M) (4.39×) |
| 1M | 3,767 (M) | 0.50 s / 8.77 MB | 5,480 (M) (1.45×) | 15,587 (M) (4.14×) |
| 10M | 4,095 (M) | 7.00 s / 96.13 MB | 5,822 (M) (1.42×) | 16,154 (M) (3.94×) |
| 100M | 4,378 (M) | 72.91 s / 981.93 MB | 6,165 (P) (1.41×) | 16,743 (P) (3.82×) |
| **1B** | **4,808 (M)** | **719.16 s / 10.65 GB** | **6,507 (P) (1.35×)** | **17,351 (P) (3.61×)** |
| 10B | 5,280 (P) | — / ~112 GB | 6,850 (P) (1.30×) | 17,982 (P) (3.41×) |
| 100B | 5,799 (P) | — / ~1.12 TB | 7,193 (P) (1.24×) | 18,636 (P) (3.21×) |

SQLite's B-tree insertion cost grows strictly logarithmically (`+~320–430` instructions per 10× decade = ~1 B-tree level) from `100` to **`1,000,000,000` physical rows**, sustaining **~1.25M inserts/s** across the 900M-row final decade (`10.65 GB` final file). libSQL follows the same logarithmic slope (`+~340` ins/decade, 1.9% held-out error at 10M) offset by `+~1,700` instructions/row of Rust wrapper overhead.

### 64-Bit High-Key Semantic & Cursor Check (`1B`, `10B`, `50B`, `100B`)

Testing keys above `2^31` and `2^32` (`10^9`, `10^10`, `5×10^10`, `10^11`) in `timeline_rows.seq_start`, `seen.id`, and `message_receipts.updated_at_ms`:

- **Round-trip fidelity:** **100% PASS** across all 3 engines in Rust (`rusqlite`, `libsql 0.10.0`, `turso 0.8.4`) and all 6 JS engine/runtime combinations (`node:sqlite`, `bun:sqlite`, `libsql@0.5.29`, `@tursodatabase/database/compat` on Node and Bun).
- **Cursor cost at 100B (`timeline_cursor_64bit`, 50 rows, Rust):**
  - `rusqlite` (SQLite `3.55.0`): **`133,501` ins**, **`1` heap alloc / `160 B`**
  - `libsql 0.10.0`: **`235,409` ins (1.76×)**, **`308` heap allocs / `13,310 B`** (**308×** allocs, **83×** bytes)
  - `turso 0.8.4`: **`256,618` ins (1.92×)**, **`264` heap allocs / `9,707 B`** (**264×** allocs, **61×** bytes)

---

## Simulated Load, Cold Open, `io_uring`, Multi-Runtime JS & Interop

### 1. Simulated WAL Contention (1 Streaming Writer + `N` Concurrent TPUI Readers, 100K Rows, 4 s)

| Engine | Readers | Read Ops | Write Ops | Read Ins/op | Read CPU/op | Read Wall p50 / p99 | Write Ins/op | Notes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| `sqlite` (`rusqlite`) | 1 | 95,794 | 2,998 | 289.9 K | 40.1 µs | 36.9 / 78.4 µs | 95.7 K | 0 errors |
| `sqlite` (`rusqlite`) | 4 | 367,964 | 296 | 288.4 K | 40.6 µs | 37.7 / 86.2 µs | 91.6 K | 0 errors |
| `sqlite` (`rusqlite`) | 8 | 700,992 | 906 | 288.7 K | 41.5 µs | 37.4 / 124.1 µs | 102.8 K | 0 errors |
| `sqlite` (`rusqlite`) | 16 | **986,803** | **1,960** | **289.5 K** | **45.3 µs** | **37.6 / 732.5 µs** | **125.1 K** | Linear read scaling, flat p50 |
| `libsql` (`0.10.0`) | 1 | 67,525 | 669 | 492.8 K | 58.6 µs | 60.2 / 91.5 µs | 113.0 K | 0 errors |
| `libsql` (`0.10.0`) | 4 | 81,374 | 843 | 496.5 K | 165.4 µs | 152.8 / 760.4 µs | 141.6 K | Saturates at ~20K reads/s |
| `libsql` (`0.10.0`) | 8 | 89,367 | 272 | 498.3 K | 289.4 µs | 318.4 / 1,195.2 µs | 204.1 K | Severe lock serialization |
| `libsql` (`0.10.0`) | 16 | **79,029** | **442** | **502.9 K** | **419.7 µs** | **712.4 / 2,781.9 µs** | **384.0 K** | **12.5× lower** reads vs `rusqlite`; 19× p50 |
| `turso-syscall` | 1 | 37,371 | 2,455 | 490.6 K | 71.0 µs | 65.9 / 231.1 µs | 399.2 K | 0 errors |
| `turso-syscall` | 4 | 65,967 | 2,523 | 501.6 K | 100.1 µs | 87.4 / 3,935.4 µs | 411.4 K | 45.7× higher p99 |
| `turso-syscall` | 8 | 98,690 | 1,228 | 491.9 K | 186.0 µs | 183.8 / 3,689.3 µs | 397.8 K | Heavy lock contention |
| `turso-syscall` | 16 | **296,207** | **273** | **483.6 K** | **349.8 µs** | **315.6 / 958.9 µs** | **382.1 K** | Overshot 4 s to 7.35 s; writer starved |
| `turso-uring` | 4 | — | — | — | — | — | — | **Infinite livelock (351% CPU >4 min)** |

Even though `libsql` uses SQLite's C WAL engine underneath, its Rust `libsql 0.10.0` wrapper serializes concurrent reader threads so heavily that total read throughput flatlines around ~80K ops / 4 s from 4 through 16 threads (12.5× below `rusqlite`, and 3.7× below `turso-syscall`).

### 2. Daemon Cold Open, 100:1 Active Hydration & WAL Checkpoint (`TRUNCATE`)

Combined `paseo.db` (`agents` + `workspaces` + 10× `timeline_rows`, 1% active / 99% archived):

| Scale (Agents/WS) | DB Size | Open + Schema (SQ / LS / TU) | Hydrate Active Agents (SQ / LS / TU) | Hydrate Active WS (SQ / LS / TU) | `wal_checkpoint(TRUNCATE)` (SQ / LS / TU) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1K (10K tl) | 2.6 MB | 1.05M / 1.10M (1.05×) / 2.89M (2.75×) | 58.0K / 70.2K (1.21×) / 226.7K (3.91×) | 65.2K / 77.0K (1.18×) / 220.9K (3.39×) | 10.3K / 15.6K (1.52×) / 47.9K (4.66×) |
| 10K (100K tl) | 25.3 MB | 1.04M / 1.10M (1.05×) / 2.89M (2.77×) | 263.2K / 435.4K (1.65×) / 906.1K (3.44×) | 348.9K / 503.5K (1.44×) / 964.7K (2.77×) | 10.4K / 15.6K (1.51×) / 156.6K (15.1×) |
| 100K (1M tl) | 259.4 MB | 1.04M / 1.10M (1.05×) / 2.91M (2.79×) | 2.86M / 4.66M (1.63×) / 8.52M (2.98×) | 3.85M / 5.47M (1.42×) / 10.13M (2.63×) | 10.3K / **15.6K (1.52×)** / **1.40M (135.8×)** |

Both SQLite and libSQL stay strictly `O(1)` on `PRAGMA wal_checkpoint(TRUNCATE)` (`10.3K` and `15.6K` instructions across 1K–100K), whereas Turso scales linearly with total DB size (`135.8×` at 100K after only 100 dirty updates).

### 3. `IoBackend::IoUring` vs `IoBackend::Syscall` (Single-Threaded, 1M Rows)

| Workload @ 1M Rows | SQLite `3.55.0` | libSQL `0.10.0` | Turso `Syscall` | Turso `IoUring` | `IoUring` vs `Syscall` |
| --- | ---: | ---: | ---: | ---: | ---: |
| `timeline_rows` bulk insert (ins/row) | 47,662 | 61,621 (1.29×) | 236,842 | 236,965 | +0.05% (identical CPU work) |
| `message_receipts` bulk insert (ins/row) | 14,613 | 18,525 (1.27×) | 58,948 | 58,945 | −0.01% (identical CPU work) |

Switching Turso from syscall I/O to Linux `io_uring` does **not** close the 4×–5× instruction gap; the overhead sits in Turso's VDBE execution, B-tree traversal, and heap allocations rather than kernel I/O syscalls.

### 4. Six-Way JS Runtime Matrix & Real Paseo TS Stores

At `N = 100,000` (`timeline_rows` + `agents`, 500 mixed queries, identical checkpointed DB size `40.65 MB` for SQLite & libSQL):

| Runtime / Engine | Query CPU/op | Seed CPU/row | Total Process Instructions (`perf stat`) | Ratio vs Native Builtin |
| --- | ---: | ---: | ---: | ---: |
| `bun:sqlite` (Bun `1.5.0`) | **77.4 µs** | 6.1 µs | **3.29 G** | 1.00× (Bun) |
| `node:sqlite` (Node `26.15.1`) | 81.5 µs | **4.7 µs** | **3.67 G** | 1.00× (Node) |
| `libsql@0.5.29` (Bun `1.5.0`) | 93.9 µs | 7.4 µs | 5.74 G | **1.74×** vs `bun:sqlite` |
| `libsql@0.5.29` (Node `26.15.1`) | 142.4 µs | 7.7 µs | 8.36 G | **2.28×** vs `node:sqlite` |
| `@tursodatabase/database@0.8.4` (Bun `1.5.0`) | 155.3 µs | 18.5 µs | 14.07 G | **4.27×** vs `bun:sqlite` |
| `@tursodatabase/database@0.8.4` (Node `26.15.1`) | 202.5 µs | 13.6 µs | 16.74 G | **4.56×** vs `node:sqlite` |

Running Paseo's compiled TypeScript store classes (`WorkspaceRegistryTable`, `AgentStorageTable`, `SqliteTimelineBackend`, `AgentMessageQueueStore`, `AgentSubscriptionStore`, `CreationReceiptsTable`, `MessageReceiptsTable`, `InstanceSecrets`) simultaneously at `N = 10,000` rows per store took **6.85 G** instructions on `node:sqlite` vs **35.34 G** (**5.16×**) on `turso-adapted`, dominated by `timeline.fetchTail_50` (**62.0×** slower due to the `timeline_rows_type` join bug) and `agents.readByProviderSession` (**18.9×–83.1×** slower due to the `json_each` scan bug).

### 5. Cross-Engine On-Disk & Live WAL Interoperability

- **`libsql ↔ sqlite` (live uncheckpointed WAL + checkpointed):** Bidirectional reads and writes work even with **uncheckpointed active WAL transactions** (`-wal`/`-shm` shared directly between `node:sqlite` 3.55.0 and `libsql@0.5.29`, verified with `PRAGMA integrity_check = ok`).
- **`turso ↔ sqlite` (checkpointed only):** After `PRAGMA wal_checkpoint(TRUNCATE)`, **14/14 checks passed** (`sqlite → turso` and `turso → sqlite` across `workspaces`, `agents`, `timeline_rows`, `timeline_search_pages` `WITHOUT ROWID`, `agent_subscriptions`, `creation_receipts`, and TPUI `cached_timelines`/`usage`), with SQLite `PRAGMA integrity_check` succeeding on every Turso-created database. Live uncheckpointed WAL sharing is **not** interoperable because Turso's `multiprocess_wal` uses `-tshm` rather than SQLite's `-shm`.

---

## Recommendations

1. **Stay on upstream SQLite `3.55.0` (`node:sqlite` in Paseo daemon, `rusqlite` in TPUI).** It beats both alternatives on every axis relevant to local Paseo/TPUI storage: lowest instruction counts across all 13 object types, 12.5× higher 16-reader WAL throughput than Rust `libsql 0.10.0` (and 3.3× higher than `turso-syscall`), zero `SIGABRT` crashes across Paseo's 14 test suites, full support for Paseo's partial indexes / `WITHOUT ROWID` / `INDEXED BY` / `json_each` / `auto_vacuum = INCREMENTAL`, and strict `O(log N)` scaling through 1B physical rows.
2. **Only consider `libsql` if Paseo explicitly adds Turso Cloud / sqld embedded-replica sync—and treat its current JS/Rust wrappers as blockers first.** For pure local databases, `libsql` trades upstream SQLite `3.55.0` (10 minor releases of planner fixes), `rusqlite`'s multi-reader concurrency, and zero-copy Rust reads for no local performance gain, while introducing `libsql@0.5.29`'s `src/statement.rs:396` panic, unfinalized-statement commit errors, and `libsql-ffi` `sqlite3_*` linker conflicts.
3. **Design for >10B scale by sharding, not by swapping SQLite engines.** At 10B–100B rows, heavy Paseo tables (`agents` at 1.43 KB/row, `workspaces` at 944 B/row, `timeline_rows` at 343 B/row) require **3.4 TB–143 TB** per table—crossing SQLite's default 4 KiB-page `17.59 TB` single-file limit (and single-host NVMe capacity) long before B-tree lookup depth becomes a bottleneck. Shard cold/archived timelines per agent or time window and keep 64-bit integer cursors (verified cleanly through `100B`).
4. **Re-evaluation gate for future Turso releases (0.9+ / 1.0):** Verify upstream fixes for: (a) the `core/vdbe/execute.rs:17254` `DROP COLUMN` panic, (b) `PRAGMA auto_vacuum = INCREMENTAL`, (c) `WITHOUT ROWID` PK seeks + `UPSERT`/`REPLACE`/`DELETE`/`CREATE INDEX`, (d) `col = ?` partial-index implication + `json_each` index seeks + `timeline_text JOIN timeline_rows` index selection, (e) SQLite-compatible `-shm` WAL sidecar + `io_uring` multi-reader livelock, and (f) `O(dirty pages)` WAL checkpointing.

## Reproduction

Regenerate unified JSON and interactive 3-way HTML charts from saved scratch measurements (TypeScript on `bun`):

```sh
bun scripts/turso-vs-sqlite-report.ts
```

Scratch harnesses under `.scratch/turso-bench/` (gitignored):
- `rs/`: Rust `turso-vs-sqlite-bench` (`rusqlite 0.44` + `turso 0.8.4`)
- `rs-libsql/`: Standalone Rust `libsql-bench` (`libsql 0.10.0` `core` feature)
- `js/turso-node-sqlite-shim.mjs` & `js/libsql-node-sqlite-shim.mjs`: non-invasive `node:sqlite` preload shims
- `js/run-paseo-suite.ts` & `js/run-paseo-suite-libsql.ts`: 14-suite Paseo `vitest` runners
- `js/paseo-actual-queries-audit.ts`: 3-way 52-query Paseo/TPUI production SQL audit
- `js/paseo-js-scale.ts`: 6-way JS multi-runtime benchmark (`node`/`bun` × `sqlite`/`libsql`/`turso`)
- `js/paseo-real-stores-scale.ts`: compiled Paseo TypeScript store benchmark
