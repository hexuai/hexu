# Bounded Rust history reads

[main.rs](src/main.rs) adds **Scan** (ordinary rows, 1 conn, bounded cache) & **Unpack** (compressed archive, 100,000 logical/physical row; verified 1B synthetic records twice without subscribing to 1B rows).

## Why the first client peaked at 4.21 GiB

1M×1,024 B=976.56 MiB pre-overhead. [Original run](README.md) subbed all rows; SDK 2.19.0 applied full snapshot pre-ready. [client_cache.rs](https://docs.rs/crate/spacetimedb-sdk/2.19.0/source/src/client_cache.rs) keeps encoded keys, clones decoded rows into cache/unique indexes, overlapping wire/update buffers (PK+owned strings; split unmeasured). Iterator clones into `Vec`, but `VmHWM` sampled **before** iterating (doesn’t explain 4.21 GiB).

## One connection with bounded memory

[window.rs](src/window.rs) subs 1 half-open PK range, awaits apply, checks count, reads by ID, verifies page/body, unsubs, awaits end callback, asserts 0 local rows pre-next range (assumes isolated conn/static fixture; live needs stable cutoff+overlap handling).

### Ordinary rows

Unlike [single snapshot](README.md#single-subscription-measurements) (timed to apply on another VM), scan includes verify+release - compare peak RAM, not throughput. 20,000-row window verified 1,000,000 rows in 50 windows (1 conn): peak RSS 124,152 KiB (121.24 MiB, ~97.2%<4,417,928 KiB), 187.15 s incl. releases. Earlier fill timed out during server snapshot; partial scan caught missing rows, writer resumed at 519,900.

### Packed archive

[blocks.rs](src/blocks.rs): little-endian ID/page columns, first 9 body B, shared 1,015 B padding suffix once/block, Zstd level 1+Base64 in unchanged string field; keys 0-9,999→logical IDs 0-999,999,999. Verifies every ID, page, 9 B prefix, shared suffix once/block without expanding 1 TB (stored bodies: 179,126,544 B; fixture-specific, unsuitable for real chat; builds columns directly without ingesting 1 TB).

|Run|Rows/win|Win|Verified logical|Elapsed|Peak RSS|
|---|---:|---:|---:|---:|---:|
|First scan|100|100|1,000,000,000|45.14 s|24.51 MiB|
|Post-restart+last block|10|1,000|1,000,000,000|59.89 s|15.01 MiB|

Write 10,000 blocks: 35.53 s; data dir after first scan: 351,548 KiB; fresh post-restart last-block verify: 1.01 s (single obs on shared 4-vCPU VM, not prod latency distribution). Smaller windows trade sub churn for lower RAM; display should fetch only visible detail. Real history: size blocks by bytes, keep small index (IDs/timestamps/provenance), measure real content (blocks need index/decode for per-event SQL).

## Reproduce

[Setup](README.md#reproduction) (updated lockfile+bindings); unit tests in disposable build dir (first/last blocks, rejects swapped): `cargo test --locked --release --manifest-path native/Cargo.toml`.

Populated 1M ordinary fixture (same server):

```sh
"$probe" scan 0 1000000 20000
```

Packed fixture: start and publish on selected loopback port to **separate empty DB+data dir** (avoids key collisions; `PROBE_PORT` default 19877):

```sh
export PROBE_PORT=19878
"$probe" pack 0 10000
"$probe" unpack 0 10000 100
```

Restart with same keys/data dir:

```sh
"$probe" unpack 9999 1 1
"$probe" unpack 0 10000 10
```

Args: `pack <start_block> <count>`; `unpack <start_block> <count> <rows_per_window>` (`scan` last arg=required rows/window). Stop server afterward.
