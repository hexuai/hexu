# SQLite and SpacetimeDB on the same 10× history workload

**Keep SQLite for local conversation reads.** On the measured workstation, the latest 100 events were ready in 0.37 ms with SQLite and 3.20 ms with a new SpacetimeDB subscription. Both paths decoded the same amount of JSON. The practical question for a shared service is whether it can keep views current across devices and reduce the synchronization code TPUI maintains.

## What the user waits for

The Rust clients used the [calibrated workload](workload.md#calibrated-local-run) on the same Linux workstation in separate runs. These times include fetching, Base64 decoding, Zstandard decompression, JSON parsing and checking the requested IDs. Each timeline case visited 50 scopes.

| Request | SQLite median | SpacetimeDB median | SQLite p95 | SpacetimeDB p95 |
| --- | ---: | ---: | ---: | ---: |
| Latest 100 events | 0.371 ms | 3.197 ms | 0.573 ms | 8.635 ms |
| Warm 200 events | 0.635 ms | 4.219 ms | 0.864 ms | 7.177 ms |
| Previous 100 events | 0.478 ms | 3.630 ms | 0.607 ms | 11.758 ms |

For the latest 100 events, median time to obtain the encoded pages was 0.052 ms with SQLite and 1.651 ms through subscription application. Those endpoints differ. SQLite returns the requested body columns to the caller. SpacetimeDB delivers entire rows over loopback, registers for future changes and populates the SDK cache.

### Larger views

SQLite used a prepared primary-key range query. SpacetimeDB used the faster [indexed bucket strategy](workload.md#workload-design) from the earlier test. Each figure is the median of five reads, so treat the differences as directional.

| View | SQLite | SpacetimeDB |
| --- | ---: | ---: |
| Active catalog, 2,740 records consumed | 1.30 ms | 42.26 ms |
| Recent graph, 2,000 records | 0.88 ms | 23.67 ms |
| Decode and sum 1,076,940 usage entries | 15.23 ms | 167.52 ms |

The catalog and graph checks consume record bodies and verify counts. They omit full object parsing, graph layout and rendering. The SpacetimeDB catalog subscription also transfers 60 records outside the requested slice due to bucket boundaries. Neither path should recompute a full statistics scan on every frame.

### Writes, loading and memory

- SQLite 3.55.0 with WAL and `synchronous=FULL` took 4.26 ms median and 7.94 ms p95 to commit a single 4,348-byte insert. The SpacetimeDB 2.19.0 writer saw its own confirmed callback at 15.66 ms median and 32.06 ms p95. Each ran 100 sequential inserts. SQLite would need a separate mechanism to notify other clients.
- Generating and writing the base fixture in batches of up to 100 took 43.05 seconds for SQLite and 74.67 seconds for SpacetimeDB. These totals include fixture generation and compression. They exclude the subsequent interactive sample calibration.
- SQLite process peak RSS was 44.93 MiB for seed and access together. SpacetimeDB used separate processes, with 173.47 MiB peak for the access client and 958.05 MiB peak for the server. These peaks cover different lifetimes. They do not include all filesystem caching and should not be added to estimate simultaneous memory demand.

## What this comparison can decide

The [SQLite driver](src/workload/sqlite.rs) and [SpacetimeDB driver](src/workload.rs) share fixture generation, page calibration, scope selection and decoding. The SpacetimeDB results come from the prior local run before the shared helpers were factored out. The two runs matched on 260,720 base pages, 301,798,032 encoded bytes and 150 calibrated pages. Both parsed 18,368,425 bytes for latest, 37,178,644 for warmup and 18,810,219 for older events. SQLite also passed `PRAGMA quick_check`.

Both start with open connections and warm data. Each SQLite timeline read starts a read transaction. Each SpacetimeDB read starts a new subscription. Timers end before read-transaction closure or unsubscription. The test does not measure an already subscribed SDK cache hit, a remote SQLite service, the shipped TPUI schema, concurrent writers or a cold application launch. It cannot establish a general database speed ratio.

For TPUI, use direct local reads when opening historical content. Keep small shared views subscribed while visible. See the [live delivery experiment](../../sync.md) for relay costs and limits. Retention after provider cleanup still depends on [capture and storage](../../history.md#capture-and-storage).

## Reproduction

Use the [native build](README.md#reproduction) and the same [two input histograms](workload.md#reproduction) for both runs. The SQLite driver requires SQLite development files for rusqlite. It creates a private `history-probe.db` and refuses to overwrite an existing file. Only synthetic records go into this database.

From a fresh test directory with the histograms, run the release executable by its actual path.

```sh
probe=./native/target/release/history-probe
"$probe" sqlite
sqlite3 -readonly history-probe.db 'PRAGMA quick_check;'
```

For SpacetimeDB, follow the [workload instructions](workload.md#reproduction) against an empty test instance. Match the printed page and decoded byte totals before comparing times. Preserve both profile files between runs because the source database can change during collection.
