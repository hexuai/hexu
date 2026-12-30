# Porffor research

Checked 2026-12-24 ("source" = commit; "measured" = local). See [roadmap](porffor-roadmap.md).

[All documentation](../README.md) · [Port guide](../guides/porffor-port.md) · [Compiler](#how-it-compiles) · [Runtime](#runtime) · [Measurements](#measured-here)

## Project status

Tracks latest [release](https://github.com/CanadaHonk/porffor/releases) in `porffor-revision` (alpha 27 `09fd45a0` until 2026-12-24; latest `ec1cba0` [alpha 30](https://github.com/CanadaHonk/porffor/releases/tag/alpha-30) on 2026-12-28). MIT, single maintainer (CanadaHonk authored last 100 `main` commits; [repo](https://github.com/CanadaHonk/porffor)). Alpha status ([porffor.dev](https://porffor.dev/)) requires exact pinning + local patches; `AI_POLICY.md` requires AI disclosure and human-written PR descriptions/comments. Wasm-first/no-GC descriptions predate July 2026 rewrite.

## How it compiles

Lowers JS/TS (no type-check; Jan 2024 [types post](https://honk.foo/porffor-types/) predates rewrite) → IR → C → `clang`/`cc`, no JIT/interpreter ([README](https://github.com/CanadaHonk/porffor), [alpha post, 2026-07-16](https://honk.foo/porffor-alpha/)).
- **Split builds:** 1 C unit/module cached in `~/.cache/porffor/build/` by entry; flag/header changes recompile all (`compiler/index.js`). Concurrent builds of 1 entry collide ([#507](https://github.com/CanadaHonk/porffor/issues/507)); adding 1 string can dirty later units ([#502](https://github.com/CanadaHonk/porffor/issues/502)). Defaults `-O3`, no LTO (~1% gain / slow links).
- **Flags ([docs](https://porffor.dev/docs)):** `-O0`..`-O3`, `-s`, `-d`, `--march=native`, `--no-flto`, `-j=N`, `--compiler=`, `--musl` (static Linux x64 via Zig), `--compress-data`, `--safe`, `--pgo` (experimental; `--pgo-gen`/`--pgo-use`). Cross-compile via `porf c` + `zig cc`; Windows needs WSL.

## Runtime

- **GC/heap:** Nursery + conservative scan (July 2026; May 2026 [GC post](https://honk.foo/porffor-gc/) outdated). 4 GiB virtual arena; alpha 28 adds 2 GiB cap (`PORF_HEAP_LIMIT` in `compiler/render.js`, absent in alpha 27).
- **Limits:** Per-call closure env ([closures, 2026-05-08](https://honk.foo/porffor-closures/)); `eval`/`new Function`/`node:vm` compile-time constants only; `Error.stack` = message only; infinite recursion exits ([docs](https://porffor.dev/docs)); `.node` addons throw `ERR_DLOPEN_FAILED` (`runtime/node/module.js`; port uses `node:ffi` for PTY/Sherpa/SQLite).
- **Coverage ([docs](https://porffor.dev/docs)):** Works: `fs` 98%, `stream`/`child_process`/`https`/`ffi` 100%, `net` 88%, `http` 75%. Partial: `events` 76%, `buffer` 86%, `process` 74%, `crypto` 61%, `zlib` 51%, `vm` 50%, `worker_threads` 38%. Missing: `sqlite`, `cluster`, `http2`, `inspector` (stub), global `WebSocket`. Test262: classes 99.1%, async 91.5%, Proxy 85.2% (no current overall figure); claims 76.8% of 1,295 unnamed npm packages match Node.

## Published benchmarks

Tiny programs only: 12.9 KB hello world in 0.63 ms ([Lambda, 2025-08-14](https://honk.foo/lambda/)), hello-world server 1/10th Node/Bun/Deno RAM ("unrealistic", [alpha post](https://honk.foo/porffor-alpha/)).

## Measured here

### Paseo v0.20.1 in CI

[Run 47966734234](https://github.com/maci0/turbopaseo/actions/runs/47966734234) (2026-12-08, Linux x64, `-O0` vs npm, `Node → Porffor`, CPU unless noted): `--version` `52→32`, `ls` `114→42`, `status` stop/run `901→3,505`/`916→3,524 ms`; start `5.72→9.54 s`, stop (wall) `0.68→3.60 s`, 10 s idle `40→70 ms`, RSS `758→506 MB`; 100 HTML `40→350`, 100 Brotli `2,410→1,460 ms`. `-O0` units/time/size: CLI 756/2m52s/121.6 MB, Supervisor 185/25s/14.3, Terminal 234/1m1s/17.3, Speech 226/1m2s/16.1, Daemon 2,229/15m15s/313.6 MB. Wins low-JS/RAM/C Brotli; loses heavy JS.

### Optimisation level

Porffor `bench/` (median CPU of 3, load ~170, compare ratios; `-O0/-O2/-O3/Node 26`, size `-O0/-O2`): `richards` `674/103/105/75 ms` (`650/332 KB`), `object_get` `2,851/292/294/97` (`372/194`), `json_stringify` `26/5/5/48` (`511/280`), `string_methods` `7/2/2/41` (`825/498`). `-O2` cut CPU 3.5-10× & halved size; `-O3` flat (Node includes ~40 ms startup). Paseo: [performance](../performance/performance.md).

### Paseo v0.22.4 to C & moving to alpha 28

Alpha 27 `-O0` (8 GiB Node heap; time / generated C size): CLI 50 s/122.9 MB (2.7 GB peak), Supervisor 9 s/20.5, Terminal 10 s/24.4, Speech 14 s/22.2, Daemon 3m29s/311.9 MB (6.4 GB peak). Alpha 28 fixed `mkdtemp`/`os.uptime` (-2 patches), changed inline C vars to `${name}` (old syntax miscompiles silently), regressed named `Readable.toWeb` ([details](porffor-upstream.md#stream-web-adapters)), still ignores emitted `http.Server` `connection` events. Remaining patches have smoke checks except GC scan bound, `fetch` agent, member-expression walk, OpenSSL 3.0.

## Open questions

Multi-day stability under 2 GiB heap cap (alpha 30 held 2.5 h); why idle daemon uses >2× Node CPU.
