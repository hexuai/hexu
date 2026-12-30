# Bounded Rust history reads

The native [driver](src/main.rs) now supports two additional workloads. **Scan** reads ordinary SpacetimeDB rows over one connection with a bounded client cache. **Unpack** reads a separate compressed archive with 100,000 logical records per physical row. The latter verified one billion synthetic records twice. It never subscribed to one billion individual database rows.

## Why the first client peaked at 4.21 GiB

One million unique 1,024-byte text values already contain 976.56 MiB before keys or allocator overhead. In [the original run](README.md) the subscription requested every row. SpacetimeDB SDK 2.19.0 applied the entire snapshot before reporting it ready.

The [Rust SDK cache source](https://docs.rs/crate/spacetimedb-sdk/2.19.0/source/src/client_cache.rs) retains encoded row keys, clones decoded rows into the cache and clones rows for unique indexes. Incoming data and the decoded update can overlap those allocations. The fixture has a primary key and owned strings. The measurements do not allocate a precise fraction of memory to each structure.

The table iterator also collects cloned rows into a vector. The original measurement sampled the high-water mark **before** iterating, so that later copy cannot explain the recorded 4.21 GiB.

## One connection with bounded memory

[The reader](src/window.rs) subscribes to one half-open primary-key range. It waits for application, checks the row count and retrieves one row at a time by ID. It verifies the page and body, unsubscribes and waits for the end callback. It asserts the local table has zero rows before requesting the next range. The check assumes an isolated connection and a static fixture. A live implementation needs a stable cutoff and separate handling of overlapping subscriptions.

### Ordinary rows

The original [single snapshot](README.md#single-subscription-measurements) timed through application. The new reader times the entire scan including verification and cache release. The two runs used different isolated VMs. Compare peak memory, not the times as a throughput benchmark.

The 20,000-row window verified all 1,000,000 ordinary records in 50 windows over one connection. Peak RSS was 124,152 KiB (121.24 MiB), about 97.2% lower than 4,417,928 KiB for the single subscription. The scan took 187.15 seconds including all releases. A prior fill timed out during a server snapshot. The partial scan detected the missing rows, and the writer resumed at the verified count of 519,900 before the full test.

### Packed archive

[The fixture codec](src/blocks.rs) stores every ID and page as little-endian integers and the first nine bytes of each body in separate byte columns. Every body in this synthetic dataset ends in the same 1,015 padding bytes. Each block stores that suffix once. The writer compresses the columns with Zstandard level 1 and Base64 encodes them for the unchanged string field. Block keys 0 through 9,999 cover logical IDs 0 through 999,999,999.

Verification reads every stored ID, page and text prefix and checks the shared suffix once per block. It never materializes or transfers a terabyte of expanded strings. The stored body fields total 179,126,544 bytes. This is a fixture-specific layout, unsuitable for arbitrary chat text. The writer constructs the columns directly and never ingests a terabyte of raw input.

| Run | Physical rows per window | Windows | Verified logical records | Elapsed | Peak client RSS |
| --- | ---: | ---: | ---: | ---: | ---: |
| First scan | 100 | 100 | 1,000,000,000 | 45.14 s | 24.51 MiB |
| After restart and a last-block read | 10 | 1,000 | 1,000,000,000 | 59.89 s | 15.01 MiB |

Writing 10,000 blocks took 35.53 seconds. The data directory occupied 351,548 KiB after the first scan. A fresh connection after restart retrieved and verified the last block in 1.01 seconds. Each figure is one observation on a four-vCPU VM running other probe work. It cannot establish a production latency distribution.

The smaller window limits client memory at the cost of more subscription changes. A display should fetch only visible details. For real history, build blocks by byte size, retain a small searchable index for event IDs, timestamps and provenance, and measure representative content. A block cannot answer an arbitrary per-event SQL predicate without an auxiliary index or decoding.

## Reproduce

Follow the [native build and server steps](README.md#reproduction) with the updated lockfile and generated bindings. Run the unit tests in the disposable build directory with `cargo test --locked --release --manifest-path native/Cargo.toml`. The tests cover the first and last blocks and reject a swapped block.

For a populated one-million-row ordinary fixture, use the same server and run:

```sh
"$probe" scan 0 1000000 20000
```

For the packed fixture, publish the same module to a **separate empty database instance** with its own data directory. Reusing the ordinary table would collide with existing keys. The driver accepts a loopback port through `PROBE_PORT` and uses 19877 by default. Start and publish on the selected port before running these commands.

```sh
export PROBE_PORT=19878
"$probe" pack 0 10000
"$probe" unpack 0 10000 100
```

Restart the packed server using the same keys and data directory, then check the last block and scan again.

```sh
"$probe" unpack 9999 1 1
"$probe" unpack 0 10000 10
```

For `pack` and `unpack` the first two numbers are the starting block ID and block count. The last argument of `unpack` and `scan` bounds physical rows per window. Stop the test instance after verification.
