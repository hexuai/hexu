# Native Porffor Runtime, Compiler Patches, and Subsystems Performance

Summary for AOT-compiled native Paseo (`paseo`, `paseo-daemon`, `paseo-worker`, `paseo-terminal-worker`, `paseo-speech-worker`), PTY/xterm, local STT and storage. Full logs: [performance.md](performance.md).

## Paseo v0.23.0: Native Porffor vs Node.js (`sortie` VM)

2026-12-29, quiet 4-core Intel Xeon `sortie` VM (Linux `6.12`): `@getpaseo/cli@0.23.0` (Node `v24.22.3`) vs TurboPaseo `v0.23.0-tp-6` (Porffor alpha 30), with identical `web-ui` assets (2.69 MB Brotli) and 21 built-in plugins. Ranges across 2 alternating reversed rounds, 5 runs/round, 100 HTTP requests, 10 s idle:

| Metric | Node Paseo `0.23.0` | TurboPaseo `v0.23.0-tp-6` |
| --- | ---: | ---: |
| CLI `--version` (wall / CPU) | 57.6–68.6 / 65.9–78.7 ms | **8.36–8.89 / 8.14–8.51 ms** |
| CLI `--help` (wall / CPU) | 53.8–73.0 / 60.4–83.3 ms | **10.86–11.93 / 10.46–11.56 ms** |
| CLI `daemon status`, stopped (wall / CPU) | 178.6–247.0 / 235.4–317.7 ms | **35.47–38.06 / 35.38–37.97 ms** |
| CLI `daemon status`, running (wall / CPU) | 215.5–267.4 / 285.7–349.4 ms | **41.01–47.28 / 38.23–44.73 ms** |
| CLI `ls` / `workspace ls` / `terminal ls` | 108.7–128.4 ms | **21.99–27.02 ms** |
| Daemon cold start (wall / CPU) | 2,309–2,593 / 2,830–3,050 ms | **633–635 / 720–790 ms** |
| Daemon stop (wall) | 282.8–337.2 ms | **129.2–131.8 ms** |
| Daemon idle RSS | 485.6–491.9 MB | **192.1–192.4 MB** |
| Daemon idle CPU (10 s) | 70–110 ms | **10–20 ms** |
| HTTP HTML 5.7 KB (p50 / 100-req CPU) | 0.56–0.78 ms / 170–320 ms | **0.16–0.17 ms / 30–40 ms** |
| HTTP Brotli 2.69 MB (p50 / 100-req CPU) | 5.10–6.84 ms / 2,390–2,400 ms | **0.78–1.23 ms / 60–90 ms** |
| WS `readFile` / `fetchAgents` (serial p50) | 0.81–0.89 / 0.40–0.53 ms | **0.55–0.69 / 0.26–0.49 ms** |
| WS `fetchAgents` burst (`c=16`, rps / p95) | **6,296–8,189 rps / 4.29–4.54 ms** | 3,799–6,081 rps / 7.54–9.14 ms |
| Git `checkoutStatus` (500f/50m/10u, p50) | **11.11–11.58 ms** | 13.62–14.67 ms |
| Git `checkoutDiff` (500f/50m/10u, warm p50) | 436.7–438.8 ms (p95 526–528 ms) | **43.25–43.31 ms (p95 53.5–57.3 ms)** |

Node leads on burst `fetchAgents` (JIT) and slightly on `checkoutStatus` (libuv <1.53).

Subsystems on the same VM (median of 3 alternating runs):

- **Native PTY (`make porffor-pty-bench`):** 1 MB burst **68.9 ms** (13.1 ms CPU, 26 events, 12 MB RSS); 10 MB burst **541.7 ms** (110.4 ms CPU); echo **0.317 ms** median / **0.396 ms** p95; idle CPU **0.042 ms/s**.
- **`node:sqlite` (Node vs Porffor):** `.all()` 50K rows **68.4 vs 51.9 ms**; `.get()` 5K lookups **14.3 vs 15.2 ms**; `.run()` 5K inserts **4.75 vs 13.02 ms** (FFI-heavy single-row inserts).
- **JSON (135.8 KB realistic 40-file diff, Node vs Porffor):** `JSON.stringify` **251 vs 258 µs**; `JSON.parse` **192 vs 620 µs** (V8 JIT).

## 1. Native Porffor vs Node.js (Quiet-Host 3-Way Study)

`v0.22.4-8`, `v0.22.4-3` and Node `v24.22.3`: [29 metrics, ELF sizes, scaling sweeps and physical floor](performance.md#paseo-v0224-8).

![Porffor native vs Node.js and runtime subsystem speedups](../images/charts/perf-runtime-comparison.svg)

Against Node, `v0.22.4-8` is 10.15x faster on CLI `--version`, 4.71x on daemon cold start (6.91x less CPU), 10.61x on Git `checkoutDiff`, 6.99x on serial Brotli (31.0x less CPU) and 1.31-2.67x on WS `c=16` rps, with 3.27x less idle RSS. Node leads on `fs.readFileSync` at >=10 MB and CPU-heavy 3-hour soaks (V8 JIT).

## 2. Porffor Compiler Patches and Differential Daemon Flamegraph

Patches 24-26 and the zero-copy terminal codec cut daemon worker instructions by 24.4% under `scripts/porffor-load.mjs` (2,000 stored agents, 40-file highlighted diff, 2,000 terminal lines, 10 s mock turn). [Requests, primitives and rejected experiments](performance.md#porffor-patches-2426-and-the-terminal-codec).

![Porffor native daemon worker differential CPU flamegraph](../images/charts/perf-flamegraph-porffor.svg)

[Zoomable flamegraph](benchmarks/porffor-flamegraph.html) ([JSON](benchmarks/porffor-flamegraph.json)) ·
[12-decade primitive sweep](benchmarks/porffor-primitive-sweep.html) ([JSON](benchmarks/porffor-primitive-sweep.json))

## 3. Native PTY, SQLite Statement Cache, and Native xterm

[Before and after](performance.md#native-porffor-xterm-and-cli-improvements) · [PTY JSON](benchmarks/porffor-pty-bench.json)

From [timer polling](performance.md#native-terminal-readiness) to readiness pipe and 256 KiB adaptive coalescing, a 1 MB PTY burst fell `2,570 -> 415.8 -> 115.4 ms` (22.3x), idle CPU `6.59 -> 0.034 ms/s` (194x) and median echo `6.33 -> 0.36 ms` (17.6x).

## 4. Subsystem Lab Studies: Speech Recognition and Embedded Storage

![Local speech recognition and embedded storage benchmark summary](../images/charts/perf-speech-and-storage.svg)

- **Local STT ([benchmark](../research/transcription-benchmark.md)):** `transcribe.cpp` leads on a GPU, `sherpa-onnx` on CPU-only hosts.
- **Embedded storage ([study](../research/turso-vs-sqlite.md)):** SQLite 3.55.0 won every local metric against Turso 0.8.4 and libSQL. **Decision:** keep upstream SQLite 3.55.0 (`node:sqlite` + `rusqlite`).

## Reproduction

```sh
bun scripts/perf-charts.ts                                  # regenerate static SVGs
node scripts/porffor-load.mjs <paseo> <web-ui-dir> --perf out.data
python3 scripts/porffor-flamegraph.py --before before.data --after after.data --out-json docs/performance/benchmarks/porffor-flamegraph.json --out-html docs/performance/benchmarks/porffor-flamegraph.html
make -s porffor-pty-bench
python3 scripts/porffor-bench.py <paseo> <web-ui-dir>
```
