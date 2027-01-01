# Local history speed probe

Loopback test: confirmed-write delivery→2nd SDK conn & fresh-viewer snapshot load ([history](../history.md) pages conversations to avoid subscribing to all turns; see [Rust scale test](native/README.md) for larger snapshots/limits).

## Observations

1 Linux run (Ryzen 9 9950X, SpacetimeDB 2.19.0 standalone, TS SDK 2.19.0, Bun 1.4.5): disk-backed, 2 conns/1 process, confirmed reads, no WS compression. Synthetic rows: ID, indexed page, 1,024 ASCII B.

|Operation|Time|
|---|---:|
|Sequential single-row append→viewer callback (90 post-10 warmups)|p50 9.11 ms, p95 30.48 ms, p99 99.91 ms|
|9,900 rows (99 sequential ×100-row batches)|1,348.48 ms (~7,342 rows/s)|
|Fresh conn→sub applied, first 100 rows|16.45 ms|
|Fresh conn→sub applied, all 10,000 rows|63.36 ms|

Page 0 stayed 100 rows during bulk import; counts+text verified. Viewer subbed page 0 only (no 9,900 bulk updates delivered). Snapshot timings include warm-server connect, exclude assertions.

**Keep input/render independent of acks.** Max of 90≈100 ms (nearest-rank p99=max). Fresh snapshots ran once each, smaller first – not stable tail, SQLite comparison, or frame time. [module.ts](module.ts)=public synthetic table; [check.ts](check.ts) omits provider parsing, private views, dedup, blobs, correlations, WAN, Rust UI – test before picking prod batch/page sizes.

## Reproduce the probe

In a fresh lab root containing [verified Linux binaries & installed pinned SDK](../README.md#reproduce-locally), create a fresh `probe` subdir with `module.ts`+`check.ts` and run there (synthetic only – public module):

```sh
export HOME="$PWD"
bun build module.ts --target=browser --external 'spacetime:*' --outfile module.js
../spacetimedb-cli generate -j module.js -l typescript -o bindings -y
../spacetimedb-standalone start -l 127.0.0.1:19877 --data-dir "$PWD/data" \
  --jwt-pub-key-path "$PWD/pub.pem" --jwt-priv-key-path "$PWD/key.pem" \
  --non-interactive >log 2>&1 &
server=$!
```

Confirm running+`log` listens on 19877 (stop if occupied); fresh data dir/run (fixed PKs):

```sh
../spacetimedb-cli publish -j module.js -s http://127.0.0.1:19877 -y vellum-probe
timeout 45 bun check.ts
kill -TERM "$server"
```
