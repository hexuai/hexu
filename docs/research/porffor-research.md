# Porffor research

Checked 2026-12-24 ("source" = compiler code at named commit; "measured" = runs on this machine). See [experiment roadmap](porffor-roadmap.md).

## Project status

| Fact | Value | Basis |
| --- | --- | --- |
| Our pin | Latest release in `porffor-revision` (alpha 27 `09fd45a0` until 2026-12-24) | [releases](https://github.com/CanadaHonk/porffor/releases) |
| Latest | `ec1cba0`, alpha 30 (checked 2026-12-28) | [alpha 30](https://github.com/CanadaHonk/porffor/releases/tag/alpha-30), source |
| License / maintainers | MIT; last 100 `main` commits all by CanadaHonk | [repository](https://github.com/CanadaHonk/porffor), GitHub API |
| Status / contributions | "alpha and still has a lot to do"; disclose AI use, human-written PR descriptions/comments | [porffor.dev](https://porffor.dev/), `AI_POLICY.md` |

Single maintainer + alpha status requires exact pinning and local patches. Older descriptions of Porffor as Wasm-first without closures/GC predate the July 2026 rewrite.

## How it compiles

Lowers JS/TS (no type-checking; Jan 2024 [types post](https://honk.foo/porffor-types/) predates rewrite) to IR, emits C, and invokes `clang`/`cc` with no JIT or runtime interpreter ([README](https://github.com/CanadaHonk/porffor), [alpha post, 2026-07-16](https://honk.foo/porffor-alpha/)).

- **Split builds:** One C unit per module, content-cached in `~/.cache/porffor/build/` by entry path; all units recompile on flag or shared-header changes (`compiler/index.js`). Concurrent builds of the same entry collide ([#507](https://github.com/CanadaHonk/porffor/issues/507)); adding one string can dirty later units ([#502](https://github.com/CanadaHonk/porffor/issues/502)). Defaults to `-O3`; split builds skip LTO (~1% throughput for slow links).
- **Key flags ([docs](https://porffor.dev/docs), source):** `-O0`..`-O3`, `-s` (strip), `-d` (debug), `--march=native`, `--no-flto`, `-j=N`, `--compiler=`, `--musl` (static Linux x64 via Zig), `--compress-data`, `--safe`, `--pgo` (experimental: builds, trains via HTTP, rebuilds; `--pgo-gen`/`--pgo-use` split steps). Cross-compile via `porf c` + `zig cc`; Windows requires WSL.

## Runtime

- **GC & heap:** Nursery + conservative scan (default since July 2026; May 2026 [GC post](https://honk.foo/porffor-gc/) is outdated). 4 GiB virtual arena; alpha 28 adds 2 GiB hard cap (`PORF_HEAP_LIMIT` in `compiler/render.js`, absent in alpha 27 pin).
- **Closures & limits:** Closures copy captured vars into a per-call env ([closures](https://honk.foo/porffor-closures/), 2026-05-08). `eval`, `new Function`, and `node:vm` accept build-time-constant strings only; `Error.stack` holds message only; infinite recursion exits instead of throwing ([docs](https://porffor.dev/docs)). `.node` addons throw `ERR_DLOPEN_FAILED` (`runtime/node/module.js`); this port uses `node:ffi` for PTY, Sherpa, and SQLite.
- **Node API coverage ([docs](https://porffor.dev/docs)):** Works: `fs` 98%, `stream` 100%, `child_process` 100%, `https` 100%, `net` 88%, `http` 75%, `ffi` 100%. Partial: `events` 76%, `buffer` 86%, `process` 74%, `crypto` 61%, `zlib` 51%, `vm` 50%, `worker_threads` 38%. Missing: `sqlite`, `cluster`, `http2`, `inspector` (stub), global `WebSocket`. Test262 feature figures: classes 99.1%, async 91.5%, Proxy 85.2% (no current overall figure); claims 76.8% of 1,295 unnamed npm packages match Node.

## Published benchmarks

Author numbers cover tiny programs only: 12.9 KB hello world in 0.63 ms ([Lambda post](https://honk.foo/lambda/), 2025-08-14) and a hello-world server using 1/10th the RAM of Node/Bun/Deno, called "unrealistic" ([alpha post](https://honk.foo/porffor-alpha/)). None covers Paseo's scale.

## Measured here

### Paseo v0.20.1 in CI

[Run 47966734234](https://github.com/maci0/turbopaseo/actions/runs/47966734234), 2026-12-08, GitHub Linux x64 runner, installed `-O0` archive vs npm Paseo, same web assets:

| Workload | Node | Porffor | Porffor / Node |
| --- | ---: | ---: | ---: |
| `--version`, CPU | 52 ms | 32 ms | 0.62× |
| `ls`, CPU | 114 ms | 42 ms | 0.37× |
| `daemon status`, stopped / running, CPU | 901 / 916 ms | 3,505 / 3,524 ms | 3.9× / 3.8× |
| Daemon start (CPU) / stop (wall) | 5.72 s / 0.68 s | 9.54 s / 3.60 s | 1.7× / 5.3× |
| Idle daemon (10 s CPU) / RSS | 40 ms / 758 MB | 70 ms / 506 MB | 1.8× / 0.67× |
| HTML / Brotli, CPU per 100 req | 40 / 2,410 ms | 350 / 1,460 ms | 8.8× / 0.61× |

`-O0` sizes/builds: CLI 756 units / 2m52s / 121.6 MB; Supervisor 185 / 25s / 14.3 MB; Terminal worker 234 / 1m1s / 17.3 MB; Speech worker 226 / 1m2s / 16.1 MB; Daemon worker 2,229 / 15m15s / 313.6 MB. Native wins where little JS runs (short CLI, memory, C Brotli) and loses where much JS runs.

### Optimisation level

Porffor's `bench/` programs, patched pin + clang, median CPU of 3 runs (shared host load ~170; compare ratios):

| Program | `-O0` | `-O2` | `-O3` | Node 26 | Size `-O0` / `-O2` |
| --- | ---: | ---: | ---: | ---: | ---: |
| `richards` | 674 ms | 103 ms | 105 ms | 75 ms | 650 / 332 KB |
| `object_get` | 2,851 ms | 292 ms | 294 ms | 97 ms | 372 / 194 KB |
| `json_stringify` | 26 ms | 5 ms | 5 ms | 48 ms | 511 / 280 KB |
| `string_methods` | 7 ms | 2 ms | 2 ms | 41 ms | 825 / 498 KB |

`-O2` cut CPU 3.5–10× and halved size vs `-O0`; `-O3` added nothing (Node includes ~40 ms startup; [performance](../performance/performance.md) has Paseo numbers).

### Paseo v0.22.4 to C & moving to alpha 28

Alpha 27 + patches (`-O0`, Node compiler 8 GiB heap): CLI 50 s / 122.9 MB C (2.7 GB peak); Supervisor 9 s / 20.5 MB; Terminal worker 10 s / 24.4 MB; Speech worker 14 s / 22.2 MB; Daemon worker 3m29s / 311.9 MB (6.4 GB peak).

Alpha 28 fixed `mkdtemp` and `os.uptime` (-2 patches) and changed inline C var syntax to `${name}` (old patches apply silently but miscompile). Remaining patches have smoke checks except GC scan bound, `fetch` agent, member-expression walk, and OpenSSL 3.0. Alpha 28 regressed named `Readable.toWeb` ([details](porffor-upstream.md#stream-web-adapters)). `http.Server` ignores emitted `connection` events on both alpha 27 and 28.

## Open questions

- Multi-day stability under the 2 GiB heap cap (alpha 30 held for 2.5 h).
- Why the idle daemon uses >2× Node's CPU.
