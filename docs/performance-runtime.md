# Native Porffor Runtime, Compiler Patches, and Subsystems Performance

This document consolidates the empirical benchmarks for the AOT-compiled native Paseo runtime
(`paseo`, `paseo-daemon`, `paseo-worker`, `paseo-terminal-worker`, `paseo-speech-worker`),
Porffor compiler patches, native PTY and xterm subsystems, local speech recognition, and embedded
storage evaluation. Chronological measurement logs are preserved in
[docs/performance.md](performance.md).

## 1. Native Porffor vs Node.js (Quiet-Host 3-Way Study)

Measured on a quiet Linux x64 host (4-core Intel Xeon @ 2.00 GHz, 15.64 GiB RAM, glibc 2.39,
load 0.04) with alternating runs of installed `v0.22.4-8`, `v0.22.4-3`, and Node `v24.22.3`
serving the same 2.52 MB Brotli asset and full 21-plugin daemon stack.

![Porffor native vs Node.js and runtime subsystem speedups](perf-runtime-comparison.svg)

| Metric | Porffor (`v0.22.4-8`) | Node (`v24.22.3`) | Speedup / Savings |
| --- | ---: | ---: | ---: |
| CLI `--version` (p50, n=10) | 9.17 ms | 93.10 ms | 10.15x faster |
| CLI `--help` (p50, n=10) | 12.26 ms | 101.31 ms | 8.26x faster |
| CLI `ls --json` (p50, n=5) | 24.56 ms | 169.39 ms | 6.90x faster |
| Daemon cold start, wall (p50, n=5) | 1,237.0 ms | 5,829.9 ms | 4.71x faster |
| Daemon cold start, CPU (p50, n=5) | 1,060 ms | 7,320 ms | 6.91x less CPU |
| Daemon cold start, minor faults | 28,262 | 143,942 | 5.09x fewer |
| Daemon idle RSS / PSS | 144.9 / 137.7 MB | 474.0 / 320.1 MB | 3.27x / 2.32x smaller |
| Post-workload RSS / PSS | 166.8 / 159.8 MB | 592.2 / 430.3 MB | 3.55x / 2.69x smaller |
| HTTP Brotli 2.52 MB, serial (p50 / CPU) | 1.60 ms / 90 ms | 10.25 ms / 2,790 ms | 6.99x faster, 31.0x less CPU |
| HTTP Brotli 2.52 MB, `c=8` (MB/s / CPU) | 699.9 MB/s / 70 ms | 287.6 MB/s / 1,540 ms | 2.43x throughput, 22.0x less CPU |
| WS `getDaemonStatus`, `c=16` (rps / p95) | 2,104.9 / 10.53 ms | 786.9 / 24.67 ms | 2.67x throughput |
| WS `fetchAgents`, `c=16` | 4,860.9 rps | 3,722.7 rps | 1.31x throughput |
| Git `checkoutStatus` (500f/50m/10u) | 14.03 ms | 24.69 ms | 1.76x faster |
| Git `checkoutDiff` (warm p50) | 46.23 ms | 490.36 ms | 10.61x faster |
| Total `.rela.dyn` across 5 ELF binaries | 1,344 B | (vs 3.53 MB in `v0.22.4-3`) | -99.96% relocations |

### Physical-Floor Limits

- **CLI `--version` (8.3-9.2 ms, 169 syscalls):** A minimal C `puts` binary linked against the same
  12 shared libraries takes 5.38 ms, placing the Porffor CLI within 2.9-3.8 ms of the `ld.so`
  constructor floor.
- **Daemon cold start (1.13-1.24 s):** Split between spawn (+56 ms), `paseo-worker` init (~744 ms),
  SQLite init (~106 ms), and starting all 21 built-in plugins plus `paseo-terminal-worker` (~309 ms).
- **12-decade scaling sweeps (`R^2_log >= 0.92`):** `json_stringify` reaches 436 MB/s at 100 MB
  (1.50x faster than Node's 290 MB/s), and `/api/health` (`c=8`, 10K sweep) sustains 8,318 req/s
  vs Node's 7,753 req/s. Node remains ahead on `fs.readFileSync` at >=10 MB and on sustained
  CPU-heavy 3-hour soak workloads where V8's JIT compiles inner loops.

## 2. Porffor Compiler Patches and Differential Daemon Flamegraph

Porffor patches 24-26 plus the zero-copy terminal worker codec cut total daemon worker retired
instructions by 24.4% under `scripts/porffor-load.mjs` (2,000 stored agents, 40-file highlighted
diff, 2,000 lines of terminal output, 10 s mock agent turn) on Ryzen 9 9950X:

![Porffor native daemon worker differential CPU flamegraph](perf-flamegraph-porffor.svg)

[Interactive zoomable flamegraph](porffor-flamegraph.html) ([JSON](porffor-flamegraph.json)) ·
[Interactive 12-decade primitive sweep](porffor-primitive-sweep.html) ([JSON](porffor-primitive-sweep.json))

| Hot path / request | Before | After | Change |
| --- | ---: | ---: | ---: |
| 2,000 lines of terminal output (worker M ins) | 298.6 M | 75.0 M | -75% |
| Read a timeline (worker M ins) | 6.5 M | 4.7 M | -27% |
| List workspaces (worker M ins) | 214.4 M | 159.1 M | -26% |
| List 100 of 2,000 agents (worker M ins) | 187.3 M | 140.3 M | -25% |
| `Buffer.equals` / `compare` (`memcmp`) | 3,818 ins | 5 ins | 763.6x |
| `localeCompare` ASCII sort fast path | 708,737 ins | 32,182 ins | 22.0x |
| UTF-8 file to string (32-byte ASCII runs) | 1,183 ins/item | 120 ins/item | 9.9x |
| `crypto.randomUUID` (128-entry pool) | 19,618 ins | 2,483 ins | 7.9x |
| `JSON.parse` shape-predicted keys | 11,058 ins | 4,017 ins | 2.8x |
| Peak heap on 300K parsed records | 453 MB | 217 MB | -52% peak RAM |

## 3. Native PTY, SQLite Statement Cache, and Native xterm

| Subsystem | Workload | Before -> After | Gain |
| --- | --- | ---: | ---: |
| `native/pty/pty.c` (readiness pipe + 256 KiB adaptive coalesce) | 1 MB burst elapsed / worker CPU | 2,570 ms (timer) -> 415.8 ms -> 115.4 ms; CPU 37.2 -> 8.27 ms | 22.3x vs timer, 3.60x vs v1 pipe |
| `native/pty/pty.c` | Echo latency median / p95 (100 RTT) | 6.33 -> 0.36 ms / 10.57 -> 1.88 ms | 17.6x median |
| `native/pty/pty.c` | Idle worker CPU | 6.59 ms/s -> 0.034 ms/s | 194x less idle CPU |
| Porffor `node:sqlite` patch 31 (128-entry LRU stmt cache) | `.run()` / `.get()` (N=5,000) / `.all()` (50K rows) | 25.2 -> 10.9 ms / 28.3 -> 13.0 ms / 48.0 -> 36.5 ms | 2.31x / 2.17x / 1.31x |
| `native/xterm` `SerializeAddon` (Porffor native) | 2,000 / 5,000 rows (hash-identical output) | 233.8 -> 74.8 ms / 612.4 -> 179.9 ms | 3.13x / 3.40x |

Saved PTY benchmark samples live in [docs/porffor-pty-bench.json](porffor-pty-bench.json).

## 4. Subsystem Lab Studies: Speech Recognition and Embedded Storage

![Local speech recognition and embedded storage benchmark summary](perf-speech-and-storage.svg)

### Local Speech-to-Text (`sherpa-onnx` v2.0.4 vs `transcribe.cpp` v0.6.0)

Full report: [docs/transcription-benchmark.md](transcription-benchmark.md).

- On an AMD Radeon RX 7900 XTX (Vulkan), `transcribe.cpp` ran Parakeet v2 Q8 in **45 ms** for 11 s
  of speech (**245x real-time**, 346 MB peak RSS) and Cohere Transcribe 2.0 Nano Q8 in **49 ms**
  (**225x real-time**, 405 MB peak RSS, 14 languages including CJK), both holding **0.0% WER** down
  to -5 dB pink noise, 2.25x speech speed, and 4-way acoustic torture.
- Compared with `sherpa-onnx` CPU (4 threads) on Parakeet v2 (763 ms, 1,617 MB RSS, 2,989 ms cold
  load), `transcribe.cpp` Vulkan is **17x faster**, uses **4.7x less host RAM**, and loads **10x
  faster** (288 ms). On CPU-only hosts, `sherpa-onnx` remains 2.5-3x faster than `transcribe.cpp`
  CPU on Parakeet v2/v3, while `transcribe.cpp` Moonshine Streaming Medium gives the fastest cold
  start (31 ms mmap).

### Embedded Storage (`SQLite 3.55.0` vs `libSQL 0.10.0` vs `Turso 0.8.4`)

Full report: [docs/turso-vs-sqlite.md](turso-vs-sqlite.md) ·
[Interactive 1 -> 100B row charts](turso-vs-sqlite.html) ·
[Unified JSON](turso-vs-sqlite.json).

- Across 13 Paseo/TPUI schemas swept up to 1B physical rows (modeled to 100B), a 52-query audit of
  production SQL, 14 Paseo `vitest` suites (505 tests), and 16-reader WAL contention:
  - **SQLite 3.55.0** passed 52/52 SQL queries, achieved **986,803 reads / 4 s** (37.6 us p50) under
    1 writer + 16 readers, held O(1) WAL checkpoints (10.3K instructions at 259 MB), and allocated
    1 buffer (160 B) per 50-row query.
  - **Turso 0.8.4** failed 26/52 audited queries (up to 4,064x slower), crashed 3 test suites with
    a Rust VDBE `SIGABRT` on `ALTER TABLE DROP COLUMN`, scaled WAL checkpoints linearly (135.8x),
    and livelocked under `io_uring`.
  - **libSQL 0.10.0 / 0.5.29** (SQLite 3.45.1 fork) dropped 16-reader WAL throughput 12.5x below
    `rusqlite` (79,029 reads, 712.4 us p50), allocated 308 objects / 13.3 KB per 50-row query,
    triggered a `SIGABRT` panic in `libsql@0.5.29`, and collided on `sqlite3_*` linker symbols.
- **Decision:** Keep upstream SQLite 3.55.0 (`node:sqlite` + `rusqlite`).

## Reproduction

```sh
# Regenerate all static SVG charts and flamegraphs
bun scripts/perf-charts.ts

# Daemon load and differential flamegraph
node scripts/porffor-load.mjs <paseo> <web-ui-dir> --perf out.data
python3 scripts/porffor-flamegraph.py --before before.data --after after.data \
  --out-json docs/porffor-flamegraph.json --out-html docs/porffor-flamegraph.html

# Native PTY benchmark and Porffor CLI/HTTP/WS comparison
make -s porffor-pty-bench
python3 scripts/porffor-bench.py <paseo> <web-ui-dir>
```
