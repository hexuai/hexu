# Porffor experiment roadmap

Written 2026-12-24 (Paseo v0.22.4). Porffor tracks latest (`make porffor-latest`); experiments cannot pin older versions.

**Rules:** vary 1 variable (same Paseo commit, compiler, host, web assets, `scripts/porffor-bench.py` args); compare median CPU (CI release figures on shared hosts); require `make porffor-parity-check`; record results/negatives in [performance](../performance/performance.md) or [port log](porffor-history.md); serialize builds or isolate `HOME` (cache collides).

[All documentation](../README.md) · [Port guide](../guides/porffor-port.md) · [Compiler research](porffor-research.md) · [Active experiments](#active-experiments-in-order)

## Done on 2026-12-24

Native v0.22.4 links & passes checks/CLI/37 browser specs (excl. external plugins) + release CI; `-O2 -s` default (`-O3` flat); `daemon status` 3.5 s → 40 ms CPU (mostly from v0.22.4, where `-O0` already took 42-47 ms), start/stop beat Node; alpha 30 w/ 11 patches ([verdicts](porffor-history.md#porffor-alpha-30)); 5 binaries 483→144 MB (-1 quadratic compile); external plugins compiled without Node (2026-12-28, `clang`, [port log](porffor-history.md#external-plugin-tests)).

## Active experiments (in order)

- **E8 (Upstream patches):** [Drafts](porffor-upstream.md) target alpha 28 (some fixed in alpha 30); human-written PRs + AI disclosure cut rebase cost.
- **E2 (Idle CPU & small HTTP):** Patch 13 fixed 20 Hz `fs.watch` polling ([upstream](porffor-upstream.md)). Open: 100 small HTML reqs take 60 vs 40 ms CPU on Node (compare Express vs bare `http.createServer`). Done: named cause + fix or upstream report.
- **E4 (GC/heap soak):** Passed 2026-12-25 w/ patch 13 (0 fails/3 h, idle CPU <=Node, flat `--no-turns` heap: [results](../performance/performance.md#three-hour-soak)); alpha 28 grew on real state, alpha 30 flat 2.5 h ([verdicts](porffor-history.md#porffor-alpha-30)). Open: near 2 GiB cap, multi-day/real providers.
- **E5 (PGO):** Split `--pgo-gen`/`--pgo-use` (worker uses supervisor IPC; clang + `llvm-profdata`; try CLI first); train CLI/HTTP, evaluate untrained; adopt only if >=10% faster than `-O2` (2× build time).
- **E6 (Size):** Trim 87 MB daemon worker via `-Oz` cold units (validators) + unused runtime pruning ([#506](https://github.com/CanadaHonk/porffor/issues/506)); adopt if <3% CPU cost.
- **E9 (Platforms):** Native Linux arm64 (`porf c` + `zig cc` needs target libuv/OpenSSL/SQLite), then macOS (PTY + signals); Windows needs WSL (out of scope).

## Not planned

`--march=native` (portability), LTO (~1% / slow links), Wasm (needs processes/PTYs/sockets).
