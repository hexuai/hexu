# Native Rust history subscription at scale

**One billion individual rows did not fit.** A [bounded Rust reader](bounded.md) verified one billion logical records in compressed blocks in a separate test. The largest verified single subscription contained 1,000,000 rows. At that size the native Rust SDK took 20.57 seconds to apply the snapshot and reached 4.21 GiB of client memory. The first 100 rows arrived in 19.30 ms on a separate fresh connection.

For event-size distributions and application access patterns, see the [10× local workload](workload.md).

## Single-subscription measurements

The [Rust driver](src/main.rs) used SpacetimeDB SDK 2.19.0 in release mode, a disk-backed standalone 2.19.0 server and the existing [synthetic module](../module.ts). Both the writer and viewer were Rust processes. The server module remained identical to the [earlier probe](../README.md) to keep the schema and reducer constant.

| Rows stored | First 100 | All rows | Client peak for all rows | Server RSS after fill | Data directory after fill |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 100,000 | 18.43 ms | 1.816 s | 442,080 KiB | 257,780 KiB | 203,724 KiB |
| 500,000 | 17.45 ms | 11.055 s | 2,215,056 KiB | 936,944 KiB | 1,010,468 KiB |
| 1,000,000 | 19.30 ms | 20.571 s | 4,417,928 KiB | 1,744,680 KiB | 4,216,732 KiB |

Each observation is one fresh process connecting over loopback to a warm server. Confirmed reads were enabled and WebSocket compression was disabled. Each row had a unique u32 ID, an indexed page and 1,024 ASCII bytes. The writer waited for each 100-row reducer call. The first 100,000 writes took 4.994 seconds and the next 400,000 took 23.623 seconds.

Timing starts before connection construction and ends in the subscription-applied callback. Linux `VmHWM` was read after application and before verifying every ID range, page and body. Verification, rendering and process teardown are outside the timing. Server RSS and disk usage were sampled before the viewer connected. They are not server peaks.

### Capacity boundary

The dedicated four-vCPU Linux VM had 15.6 GiB of total memory, about 4.9 GiB initially available, no swap and 246 GiB free disk. The first pass stopped before one million rows when available memory fell to 4,218,316 KiB, below the test guard of four KiB per target row plus 300,000 KiB. The guard is a precaution for this experiment.

On a second pass the writer added another 500,000 rows in 74.55 seconds. The server logged a database snapshot during this fill. With one million stored rows, the warm first page took 19.30 ms. Ten independent primary-key ranges of 100,000 rows verified all one million bodies. Their connection-to-apply intervals summed to 25.02 seconds and peak client memory through application stayed below 432 MiB per process. That sum excludes verification and process startup.

After a server restart, the first connection took 17.21 seconds to receive just 100 rows. That observation includes any initialization still pending at connection time. Keep it separate from warm page measurements. Available memory had increased to 11,686,524 KiB, so the full million-row test could proceed. It verified every row after the restart. Server peak RSS reached 3,740,096 KiB in that process.

One billion bodies alone contain 1,024,000,000,000 bytes, about 954 GiB uncompressed. The test could not store that population on this VM with the measured layout. It establishes neither a billion-row load time nor a maximum SpacetimeDB capacity. An earlier Bun client failed at 150,000 rows with a WebSocket message-length error. Rust completed even the million-row subscription.

### Implications for TPUI

Use an indexed, bounded subscription for the open conversation. Release older pages as the visible range changes. Loading sequential pages and retaining every page would still grow the client cache. Process historical analyses in bounded batches independent of the UI. A real billion-row test needs a separately provisioned database with measured space for indexes, log and recovery files. Test page retrieval from that full population separately from transferring the full population into one client.

## Reproduction

Use a disposable Linux directory with the pinned server binaries and compiled `module.js` from the [module setup](../README.md#reproduce-the-probe). Copy this directory beside `module.js` as `native`. Generate bindings inside the disposable copy. Install the SQLite development files for the comparison driver. Use a Rust toolchain compatible with the lockfile. The recorded build used rustc 1.101.0. Compile for the target machine’s system libraries.

```sh
./spacetimedb-cli generate -j module.js -l rust -o native/src/bindings -y
cargo build --locked --release --manifest-path native/Cargo.toml
export HOME="$PWD"
./spacetimedb-standalone start -l 127.0.0.1:19877 --data-dir "$PWD/data" \
  --jwt-pub-key-path "$PWD/pub.pem" --jwt-priv-key-path "$PWD/key.pem" \
  --non-interactive >log 2>&1 &
server=$!
```

Check the listener in `log` and confirm the process is still running before publishing. Use only synthetic data in this public test module. Check free memory and disk before each increase.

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

Arguments are mode, first ID and count. `all` subscribes to the entire table regardless of the expected count. `range` restricts the primary key interval, and `page` selects the first indexed page. Each fill needs previously unused IDs.

For the million-row pass, restart the same server with its existing data directory and keys. Keep the same client path. Repeat the listener check. Do not republish. Run the following only with sufficient available memory.

```sh
"$probe" fill 500000 500000
"$probe" page 0 100
for first in $(seq 0 100000 900000); do
  "$probe" range "$first" 100000
done
```

Stop the test server with `kill -TERM "$server"`. Restart it again with the same data and keys, check the listener and run `"$probe" page 0 100` before `"$probe" all 0 1000000`. Stop that instance after the last measurement.
