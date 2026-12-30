# Native Porffor Runtime, Compiler Patches, and Subsystems Performance

Compare Node.js with the native Paseo CLI, daemon and workers. The subsystem studies cover terminals, local speech recognition and storage.

[All documentation](../README.md) · [Measurement log](performance.md#measurement-log) · [Compiler patches](#2-porffor-compiler-patches-and-differential-daemon-flamegraph) · [Terminals](#3-native-pty-sqlite-statement-cache-and-native-xterm) · [Speech and storage](#4-subsystem-lab-studies-speech-recognition-and-embedded-storage) · [Reproduction](#reproduction)

## Paseo v0.23.0: Native Porffor vs Node.js (`sortie` VM)

2026-12-29, quiet 4-core Xeon `sortie` VM (Linux `6.12`): `@getpaseo/cli@0.23.0` (Node `v24.22.3`) vs TurboPaseo `v0.23.0-tp-6` (Porffor alpha 30), identical 2.69 MB Brotli `web-ui`, 21 built-ins. Ranges across 2 alternating reversed rounds (5 runs/round, 100 HTTP reqs, 10 s idle; `Node → Native`):
- CLI wall / CPU (ms): `--version` `57.6-68.6 / 65.9-78.7 → 8.36-8.89 / 8.14-8.51`; `--help` `53.8-73.0 / 60.4-83.3 → 10.86-11.93 / 10.46-11.56`; `status` stopped `178.6-247.0 / 235.4-317.7 → 35.47-38.06 / 35.38-37.97`, running `215.5-267.4 / 285.7-349.4 → 41.01-47.28 / 38.23-44.73`; `ls`/`workspace ls`/`terminal ls` `108.7-128.4 → 21.99-27.02`.
- Daemon: cold start `2,309-2,593 / 2,830-3,050 → 633-635 / 720-790 ms`; stop `282.8-337.2 → 129.2-131.8 ms`; idle RSS `485.6-491.9 → 192.1-192.4 MB`; 10 s idle CPU `70-110 → 10-20 ms`.
- HTTP (p50 / 100-req CPU): 5.7 KB HTML `0.56-0.78 / 170-320 → 0.16-0.17 / 30-40 ms`; 2.69 MB Brotli `5.10-6.84 / 2,390-2,400 → 0.78-1.23 / 60-90 ms`.
- WS & Git: serial `readFile` `0.81-0.89 → 0.55-0.69`, `fetchAgents` `0.40-0.53 → 0.26-0.49 ms`; burst `fetchAgents c=16` `6,296-8,189 rps (4.29-4.54 p95) → 3,799-6,081 (7.54-9.14)` (Node JIT leads); `checkoutStatus` (500f/50m/10u) `11.11-11.58 → 13.62-14.67 ms` (libuv <1.53); warm `checkoutDiff` `436.7-438.8 (526-528 p95) → 43.25-43.31 (53.5-57.3) ms`.

Same-VM subsystems (med 3 alternating): **PTY (`make porffor-pty-bench`):** 1 MB `68.9 ms` (13.1 CPU, 26 events, 12 MB RSS), 10 MB `541.7 ms` (110.4 CPU), echo `0.317/0.396 ms` p50/p95, idle `0.042 ms/s`; **`node:sqlite` (Node vs Porffor):** 50K `.all()` `68.4 vs 51.9`, 5K `.get()` `14.3 vs 15.2`, 5K `.run()` `4.75 vs 13.02 ms` (FFI-heavy single-row inserts); **JSON (135.8 KB 40-file diff):** `stringify` `251 vs 258 µs`, `parse` `192 vs 620 µs` (V8 JIT).

## 1. Native Porffor vs Node.js (Quiet-Host 3-Way Study)

`v0.22.4-8` vs `v0.22.4-3` vs Node `v24.22.3` ([29 metrics, ELF, sweeps, floor](performance.md#paseo-v0224-8)): vs Node, `-8` is 10.15× `--version`, 4.71× start (6.91× CPU), 10.61× `checkoutDiff`, 6.99× serial Brotli (31.0× CPU), 1.31-2.67× WS `c=16`, 3.27× less idle RSS; Node leads `fs.readFileSync` >=10 MB and 3 h soaks (JIT).

![Porffor native vs Node.js and runtime subsystem speedups](../images/charts/perf-runtime-comparison.svg)

## 2. Porffor Compiler Patches and Differential Daemon Flamegraph

Patches 24-26 + zero-copy terminal codec cut daemon worker ins 24.4% under `scripts/porffor-load.mjs` (2K agents, 40-file diff, 2K term lines, 10 s turn; [details](performance.md#porffor-patches-2426-and-the-terminal-codec)).

![Porffor native daemon worker differential CPU flamegraph](../images/charts/perf-flamegraph-porffor.svg)

[Flamegraph](benchmarks/porffor-flamegraph.html) ([JSON](benchmarks/porffor-flamegraph.json)) · [Primitive sweep](benchmarks/porffor-primitive-sweep.html) ([JSON](benchmarks/porffor-primitive-sweep.json))

## 3. Native PTY, SQLite Statement Cache, and Native xterm

[Before/after](performance.md#native-porffor-xterm-and-cli-improvements) · [PTY JSON](benchmarks/porffor-pty-bench.json). [Timer polling](performance.md#native-terminal-readiness) → readiness pipe + 256 KiB coalescing: 1 MB `2,570→415.8→115.4 ms` (22.3×), idle `6.59→0.034 ms/s` (194×), median echo `6.33→0.36 ms` (17.6×).

## 4. Subsystem Lab Studies: Speech Recognition and Embedded Storage

![Local speech recognition and embedded storage benchmark summary](../images/charts/perf-speech-and-storage.svg)

- **Local STT ([benchmark](../research/transcription-benchmark.md)):** `transcribe.cpp` leads on GPU; `sherpa-onnx` on CPU-only.
- **Storage ([study](../research/turso-vs-sqlite.md)):** SQLite 3.55.0 beat Turso 0.8.4 and libSQL on every local metric; keep SQLite 3.55.0 (`node:sqlite` + `rusqlite`).

## Reproduction

Run from the repository root with the Paseo executable and web UI directory for each build. Save the two `--perf` recordings as `before.data` and `after.data` for the flamegraph.

```sh
bun scripts/perf-charts.ts
node scripts/porffor-load.mjs <paseo> <web-ui-dir> --perf before.data
node scripts/porffor-load.mjs <new-paseo> <web-ui-dir> --perf after.data
python3 scripts/porffor-flamegraph.py --before before.data --after after.data --out-json docs/performance/benchmarks/porffor-flamegraph.json --out-html docs/performance/benchmarks/porffor-flamegraph.html
make -s porffor-pty-bench
python3 scripts/porffor-bench.py <paseo> <web-ui-dir>
```
