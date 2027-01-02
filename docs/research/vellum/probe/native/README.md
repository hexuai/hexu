# Native Rust history subscription at scale

**1B individual rows didn’t fit.** [bounded.md](bounded.md) verified 1B logical records in compressed blocks separately. Largest verified single sub: 1,000,000 rows in 20.57 s, 4.21 GiB client peak; first 100 rows in 19.30 ms (separate fresh conn). See [workload.md](workload.md) for size distributions/access patterns.

## Single-subscription measurements

[main.rs](src/main.rs): Rust SDK 2.19.0 (release), disk-backed standalone 2.19.0, same [module.ts](../module.ts) as [probe](../README.md) (separate Rust writer/viewer).

|Rows|First 100|All rows|Client peak|Server RSS|Data dir|
|---:|---:|---:|---:|---:|---:|
|100,000|18.43 ms|1.816 s|442,080 KiB|257,780 KiB|203,724 KiB|
|500,000|17.45 ms|11.055 s|2,215,056 KiB|936,944 KiB|1,010,468 KiB|
|1,000,000|19.30 ms|20.571 s|4,417,928 KiB|1,744,680 KiB|4,216,732 KiB|

1 fresh loopback process/cell vs warm server; confirmed reads on, WS compression off. Rows: unique `u32` ID, indexed page, 1,024 ASCII B. Writer awaited 100-row reducers (first 100k: 4.994 s; next 400k: 23.623 s). Timing: pre-connect→sub-applied callback; `VmHWM` post-apply pre-verify of every ID range/page/body (excl. verify/render/teardown). Server RSS/data dir sampled post-fill pre-viewer (not peaks).

### Capacity boundary

4-vCPU Linux VM: 15.6 GiB RAM (~4.9 GiB initial avail), no swap, 246 GiB free disk. Pass 1 stopped pre-1M at 4,218,316 KiB avail (<experiment precaution guard `4 KiB/row+300,000 KiB`). Pass 2 added 500k rows in 74.55 s (DB snapshot mid-fill). At 1M (warm page 0 in table): ten 100k PK ranges verified all 1M bodies (connect→apply summed to 25.02 s, peak RAM through apply <432 MiB/process, excl. verify/startup). Post-restart first conn: 17.21 s for 100 rows (incl. pending init - separate from warm); avail RAM rose to 11,686,524 KiB; full 1M verified; server peak RSS=3,740,096 KiB. 1B bodies=1,024,000,000,000 B (~954 GiB uncompressed)>VM (proves neither 1B load time nor max capacity). Earlier Bun client failed at 150,000 rows (WS message-length error); Rust finished 1M.

### Implications for hexu-ui

Use indexed bounded subs for open conversations; drop old pages on scroll (retaining all grows cache). Run analyses in bounded off-UI batches. Real 1B-row test needs provisioned space for indexes/logs/recovery, separating page fetch from full transfer.

## Reproduction

Disposable Linux dir with pinned binaries/`module.js` ([setup](../README.md#reproduce-the-probe)); copy this dir beside `module.js` as `native`. Needs SQLite dev files+lockfile-compatible Rust (recorded: `rustc 1.101.0`); compile for target system libraries:

```sh
./spacetimedb-cli generate -j module.js -l rust -o native/src/bindings -y
cargo build --locked --release --manifest-path native/Cargo.toml
export HOME="$PWD"
./spacetimedb-standalone start -l 127.0.0.1:19877 --data-dir "$PWD/data" \
  --jwt-pub-key-path "$PWD/pub.pem" --jwt-priv-key-path "$PWD/key.pem" \
  --non-interactive >log 2>&1 &
server=$!
```

Confirm running+listener in `log` (synthetic only; check RAM/disk pre-scaling):

```sh
./spacetimedb-cli publish -j module.js -s http://127.0.0.1:19877 -y vellum-probe
probe=./native/target/release/history-probe
"$probe" fill 0 100000
"$probe" page 0 100
"$probe" all 0 100000
"$probe" fill 100000 400000
"$probe" page 0 100
"$probe" all 0 500000
kill -TERM "$server"
```

Args: `<mode> <first_id> <count>` (`all`=whole table, `range`=PK interval, `page`=page 0; `fill` needs unused IDs). For 1M: restart with same data/keys (no republish), keep same client path, check listener, run if RAM suffices:

```sh
"$probe" fill 500000 500000
"$probe" page 0 100
for first in $(seq 0 100000 900000); do
  "$probe" range "$first" 100000
done
```

Stop (`kill -TERM "$server"`), restart with same data/keys, check listener, run `"$probe" page 0 100` then `"$probe" all 0 1000000`, stop.
