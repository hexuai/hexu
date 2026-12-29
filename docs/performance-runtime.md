# Native Porffor Runtime, Compiler Patches, and Subsystems Performance

Visual summary of AOT-compiled native Paseo (`paseo`, `paseo-daemon`, `paseo-worker`, `paseo-terminal-worker`, `paseo-speech-worker`), Porffor patches, native PTY/xterm, local STT, and embedded storage. Full chronological logs: [docs/performance.md](performance.md).

## 1. Native Porffor vs Node.js (Quiet-Host 3-Way Study)

Quiet Linux x64 host (4-core Intel Xeon @ 2.00 GHz, 15.64 GiB RAM, glibc 2.39, load 0.04); alternating runs of `v0.22.4-8`, `v0.22.4-3`, and Node `v24.22.3` with the same 2.52 MB Brotli asset and 21-plugin daemon stack. Full 29-metric table, ELF sizes, 12-decade scaling sweeps (`R^2_log >= 0.92`), and physical-floor limits: [performance.md](performance.md#paseo-v0224-8).

![Porffor native vs Node.js and runtime subsystem speedups](perf-runtime-comparison.svg)

- **Startup & footprint:** CLI `--version` 10.15x faster (`9.17` vs `93.10 ms`; 2.9-3.8 ms above `ld.so`/12-`.so` floor), daemon cold start 4.71x faster (`1.24` vs `5.83 s`, 6.91x less CPU, 5.09x fewer minor faults), idle RSS/PSS 3.27x/2.32x smaller (`144.9/137.7` vs `474.0/320.1 MB`), and `.rela.dyn` -99.96% (`1,344 B` vs `3.53 MB` in `v0.22.4-3`).
- **HTTP, WS & Git:** Brotli 2.52 MB 6.99x faster serial (31.0x less CPU) and 2.43x throughput at `c=8` (`699.9` vs `287.6 MB/s`, 22.0x less CPU); WS `c=16` 1.31-2.67x higher rps; Git `checkoutDiff` 10.61x faster (`46.23` vs `490.36 ms`). Node leads on `fs.readFileSync` at >=10 MB and sustained CPU-heavy 3-hour soaks (V8 JIT).

## 2. Porffor Compiler Patches and Differential Daemon Flamegraph

Patches 24-26 + zero-copy terminal codec cut daemon worker retired instructions by 24.4% under `scripts/porffor-load.mjs` (2,000 stored agents, 40-file highlighted diff, 2,000 terminal lines, 10 s mock turn) on Ryzen 9 9950X. Full request/primitive tables and rejected experiments: [performance.md](performance.md#porffor-patches-2426-and-the-terminal-codec).

![Porffor native daemon worker differential CPU flamegraph](perf-flamegraph-porffor.svg)

[Interactive zoomable flamegraph](porffor-flamegraph.html) ([JSON](porffor-flamegraph.json)) ·
[Interactive 12-decade primitive sweep](porffor-primitive-sweep.html) ([JSON](porffor-primitive-sweep.json))

- **Highlights:** Terminal output -75%, timeline read -27%, list workspaces -26%, list 100/2K agents -25%; primitive speedups up to 763.6x (`Buffer.equals`/`compare`), 22.0x (`localeCompare` ASCII), 9.9x (UTF-8), 7.9x (`randomUUID`), 2.8x (`JSON.parse`); 300K-record peak heap -52% (`453 -> 217 MB`).

## 3. Native PTY, SQLite Statement Cache, and Native xterm

Full tables: [performance.md](performance.md#native-porffor-xterm-and-cli-improvements) and [docs/porffor-pty-bench.json](porffor-pty-bench.json).

- **`native/pty/pty.c` (readiness pipe + 256 KiB adaptive coalesce):** 1 MB burst 22.3x faster vs timer polling (`2,570 -> 415.8 -> 115.4 ms`, worker CPU `37.2 -> 8.27 ms`), echo median 17.6x faster (`6.33 -> 0.36 ms`), idle CPU 194x lower (`6.59 -> 0.034 ms/s`).
- **Porffor `node:sqlite` patch 31 (128-entry LRU stmt cache):** `.run()` 2.31x, `.get()` 2.17x, `.all()` (50K rows) 1.31x faster.
- **`native/xterm` `SerializeAddon` (Porffor native, hash-identical):** 3.13x faster @ 2K rows (`233.8 -> 74.8 ms`), 3.40x @ 5K rows (`612.4 -> 179.9 ms`).

## 4. Subsystem Lab Studies: Speech Recognition and Embedded Storage

![Local speech recognition and embedded storage benchmark summary](perf-speech-and-storage.svg)

- **Local STT ([docs/transcription-benchmark.md](transcription-benchmark.md)):** On RX 7900 XTX (Vulkan), `transcribe.cpp` ran Parakeet v2 Q8 in **45 ms** / 11 s (**245x RT**, 346 MB RSS) and Cohere 2.0 Nano Q8 in **49 ms** (**225x RT**, 405 MB RSS, 14 languages incl. CJK), both holding **0.0% WER** down to -5 dB noise, 2.25x speed, and 4-way torture (17x faster, 4.7x less RAM, 10x faster load vs `sherpa-onnx` 4t CPU). On CPU-only hosts, `sherpa-onnx` leads 2.5-3x on Parakeet v2/v3; Moonshine Streaming Med offers fastest cold start (31 ms mmap).
- **Embedded storage ([docs/turso-vs-sqlite.md](turso-vs-sqlite.md) · [1 -> 100B charts](turso-vs-sqlite.html) · [JSON](turso-vs-sqlite.json)):** Across 13 schemas (to 1B physical rows, modeled to 100B), 52 production queries, 14 `vitest` suites (505 tests), and 16-reader WAL contention, **SQLite 3.55.0** won every local metric (52/52 queries, 986,803 reads/4 s at 37.6 us p50, O(1) checkpoints, 1 alloc/50 rows) vs **Turso 0.8.4** (26/52 failed/degraded up to 4,064x, 3 `SIGABRT` crashes on `ALTER TABLE DROP COLUMN`, linear checkpoints 135.8x, `io_uring` livelock) and **libSQL 0.10.0/0.5.29** (12.5x lower 16-reader throughput, 308 allocs/50 rows, `SIGABRT` panic, `sqlite3_*` linker collision). **Decision:** keep upstream SQLite 3.55.0 (`node:sqlite` + `rusqlite`).

## Reproduction

```sh
bun scripts/perf-charts.ts                                  # regenerate static SVGs
node scripts/porffor-load.mjs <paseo> <web-ui-dir> --perf out.data
python3 scripts/porffor-flamegraph.py --before before.data --after after.data --out-json docs/porffor-flamegraph.json --out-html docs/porffor-flamegraph.html
make -s porffor-pty-bench
python3 scripts/porffor-bench.py <paseo> <web-ui-dir>
```
