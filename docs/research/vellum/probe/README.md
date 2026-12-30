# Local history speed probe

A small loopback test measured how long a confirmed write took to reach a second SDK connection and how much data a fresh viewer loaded. The [history design](../history.md) uses bounded pages so the UI can open a conversation without subscribing to every prior turn.

See the [native Rust scale test](native/README.md) for larger snapshots and capacity limits.

## Observations

One run on Linux with an AMD Ryzen 9 9950X, SpacetimeDB standalone 2.19.0, TypeScript SDK 2.19.0 and Bun 1.4.5 used a disk-backed instance, two connections in one process, confirmed reads and no WebSocket compression. Each synthetic row contained an ID, indexed page number and 1,024 ASCII bytes of text.

| Operation | Observed time |
| --- | ---: |
| Sequential single-row append to viewer insert callback, 90 samples after 10 warmups | p50 9.11 ms, p95 30.48 ms, p99 99.91 ms |
| 9,900 additional rows in 99 sequential batches of 100 | 1,348.48 ms, approximately 7,342 rows/s |
| Fresh connection through subscription applied, first 100 rows | 16.45 ms |
| Fresh connection through subscription applied, all 10,000 rows | 63.36 ms |

The first page stayed at 100 rows during the bulk import. The check verified both snapshot counts and all returned text. The viewer subscribed to page zero, so the bulk phase measured writes outside its visible range. It did not deliver 9,900 updates to the viewer. Snapshot timings include opening a new connection to a warm server and exclude subsequent content assertions.

**Keep input and rendering independent of acknowledgments.** The slowest of the 90 measured deliveries took about 100 ms. At this sample size the nearest-rank p99 is the maximum. The two fresh snapshots were each timed once, smaller first. These numbers do not establish a stable tail, a speedup over SQLite or a rendered frame time.

The [module](module.ts) deliberately uses a public table with synthetic data. The [client](check.ts) omits provider parsing, private views, deduplication, blob reads, correlation rules, wide-area networking and Rust UI work. Test those separately before selecting a production batch or page size.

## Reproduce the probe

Use the [verified Linux binaries and pinned SDK](../README.md#reproduce-locally) from the deferral experiment. In a fresh lab root containing the two binaries and installed SDK, create a fresh `probe` subdirectory containing this directory’s `module.ts` and `check.ts`. Start there. The module accepts arbitrary synthetic writes from local clients. Never put real history in it.

```sh
export HOME="$PWD"
bun build module.ts --target=browser --external 'spacetime:*' --outfile module.js
../spacetimedb-cli generate -j module.js -l typescript -o bindings -y
../spacetimedb-standalone start -l 127.0.0.1:19877 --data-dir "$PWD/data" \
  --jwt-pub-key-path "$PWD/pub.pem" --jwt-priv-key-path "$PWD/key.pem" \
  --non-interactive >log 2>&1 &
server=$!
```

Check that this process is running and that `log` reports the listener on port 19877. Stop if the port was already occupied. Use a fresh data directory for each run because the test inserts fixed primary keys.

```sh
../spacetimedb-cli publish -j module.js -s http://127.0.0.1:19877 -y vellum-probe
timeout 45 bun check.ts
kill -TERM "$server"
```
