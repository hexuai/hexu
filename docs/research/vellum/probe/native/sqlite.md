# SQLite and SpacetimeDB on the same 10× history workload

**Keep SQLite for local conversation reads.** Latest 100: 0.37 ms (SQLite) vs 3.20 ms (new SpacetimeDB sub), same JSON decode. SpacetimeDB’s value is cross-device sync/cutting hexu-ui sync code.

## What the user waits for

Separate runs, same Linux workstation, [calibrated workload](workload.md#calibrated-local-run); covers fetch, Base64, Zstd, JSON parse, ID check across 50 scopes.

|Request|SQLite p50|SpacetimeDB p50|SQLite p95|SpacetimeDB p95|
|---|---:|---:|---:|---:|
|Latest 100|0.371 ms|3.197 ms|0.573 ms|8.635 ms|
|Warm 200|0.635 ms|4.219 ms|0.864 ms|7.177 ms|
|Previous 100|0.478 ms|3.630 ms|0.607 ms|11.758 ms|

Encoded-page fetch alone (latest 100 p50): 0.052 ms (SQLite) vs 1.651 ms (sub apply). Endpoints differ: SQLite returns columns; SpacetimeDB ships full rows over loopback, registers live updates, populates SDK cache.

### Larger views

SQLite: prepared PK range; SpacetimeDB: faster [indexed buckets](workload.md#workload-design). Medians of 5 (directional):

|View|SQLite|SpacetimeDB|
|---|---:|---:|
|Active catalog (2,740)|1.30 ms|42.26 ms|
|Recent graph (2,000)|0.88 ms|23.67 ms|
|Decode/sum 1,076,940 usage|15.23 ms|167.52 ms|

Catalog/graph consume bodies+check counts (no full parse/layout/render); SpacetimeDB catalog transfers 60 extra rows ([bucket boundaries](workload.md#workload-design)). Never rescan stats/frame.

### Writes, loading and memory

**4,348 B insert (100 seq):** SQLite 3.55.0 (WAL, `synchronous=FULL`) commit 4.26/7.94 ms vs SpacetimeDB 2.19.0 writer confirmed callback 15.66/32.06 ms (p50/p95; SQLite needs separate notifier for other clients). **Base gen+load (batches ≤100, incl. compression, excl. calibration):** 43.05 s (SQLite) vs 74.67 s (SpacetimeDB). **Peak RSS:** SQLite 44.93 MiB (seed+access); SpacetimeDB 173.47 MiB (access)+958.05 MiB (server), separate processes/lifetimes (do not include all filesystem caching; don’t sum).

## What this comparison can decide

[sqlite.rs](src/workload/sqlite.rs)+[workload.rs](src/workload.rs) share gen, calibration, scope pick, decode (SpacetimeDB predated extraction). Exact match: 260,720 base pages, 301,798,032 encoded B, 150 calibrated pages; parsed 18,368,425 B (latest), 37,178,644 B (warm), 18,810,219 B (older); SQLite passed `PRAGMA quick_check`. Warm open conns (SQLite: read tx/query; SpacetimeDB: new sub/query; stops pre-tx-close/unsub). Excludes subscribed cache hits, remote SQLite, shipped hexu-ui schema, concurrent writers, cold boot – not general speed ratio. hexu-ui: local reads for history, keep small shared views subscribed while visible ([sync.md](../../sync.md), [history.md](../../history.md#capture-and-storage)).

## Reproduction

[Build](README.md#reproduction) (SQLite dev files for `rusqlite`). From fresh test dir with same [histograms](workload.md#reproduction) (preserve between runs – source DB can change during collection), run release binary by path; writes private `history-probe.db` (synthetic only; refuses overwrite):

```sh
probe=./native/target/release/history-probe
"$probe" sqlite
sqlite3 -readonly history-probe.db 'PRAGMA quick_check;'
```

SpacetimeDB: run [workload reproduction](workload.md#reproduction) on empty instance, verify matching page/decoded-byte totals.
