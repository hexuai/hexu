# Porffor experiment roadmap

Written 2026-12-24 for Paseo v0.22.4. Porffor tracks its latest release (`make porffor-latest`); experiments may not require an older one.

**Rules:** change one variable at a time (same Paseo commit, compiler, host, web assets, `scripts/porffor-bench.py` args); compare median CPU (CI release figures on shared hosts); require `make porffor-parity-check`; record results (incl. negatives) in [performance](../performance/performance.md) or the [port log](../guides/porffor-port.md); build serially or use separate `HOME`s (concurrent builds of one entry share cache).

## Done on 2026-12-24

| Experiment | Outcome |
| --- | --- |
| Native baseline | v0.22.4 links and passes native checks, CLI suite, and 37 browser specs locally (excl. external plugins); release workflow passes. |
| Optimisation level | `-O2 -s` default; `-O3` had no measurable gain on Paseo. |
| Slow paths | `daemon status` 3.5 s → 40 ms CPU (mostly from v0.22.4: `-O0` already took 42–47 ms); start/stop beat Node. |
| Latest Porffor | Alpha 30 with 11 patches ([verdicts](../guides/porffor-port.md#porffor-alpha-30)). |
| Binary size / build time | 5 executables 483 → 144 MB; one quadratic compile removed. |
| External plugins (2026-12-28) | Compiled by daemon without Node.js; needs `clang` ([port log](../guides/porffor-port.md#external-plugins-without-nodejs)). |

## Active experiments (in order)

- **E8 (Send compiler patches upstream):** [Drafts](porffor-upstream.md) target alpha 28 (several fixed in alpha 30); human-written PRs with AI disclosure cut rebase overhead.
- **E2 (Idle CPU & small responses):** Idle CPU came from 20 Hz `fs.watch` polling (fixed by patch 13, drafted for [upstream](porffor-upstream.md)). Open: why 100 small HTML responses take 60 ms CPU vs 40 ms on Node. Compare Express with bare `http.createServer`; done with a named cause + fix/upstream report.
- **E4 (GC & heap soak):** Passed 2026-12-25 with patch 13 (0 failed reqs in 3 h, idle CPU ≤ Node, flat heap without turns: [results](../performance/performance.md#three-hour-soak)). Alpha 28 grew on real state; alpha 30 stayed flat for 2.5 h ([results](../guides/porffor-port.md#porffor-alpha-30)). Open: behavior near the 2 GiB cap, multi-day/real-provider runs.
- **E5 (Profile-guided build):** Use `--pgo-gen` and `--pgo-use` separately (the daemon worker starts via supervisor IPC; needs clang + `llvm-profdata`; try the smaller CLI first). Train on CLI/HTTP, evaluate on untrained workloads; adopt only if ≥10% faster than `-O2` (doubles build time).
- **E6 (More binary size):** Trim the 87 MB daemon worker via `-Oz` on cold units (e.g., protocol validators) and pruning unused runtime modules ([#506](https://github.com/CanadaHonk/porffor/issues/506)); adopt steps costing <3% CPU.
- **E9 (Other platforms):** Linux arm64 first on a native runner (`porf c` + `zig cc` needs target libuv/OpenSSL/SQLite); then macOS (PTY + signals). Windows needs WSL (out of scope).

## Not planned

- `--march=native` (portability risk on older CPUs), LTO (~1% gain for slow links), Wasm (Paseo needs processes, PTYs, sockets).
