# Porffor patches reference

TurboPaseo pins upstream Porffor in [porffor-revision](../../porffor-revision) (`ec1cba0`, alpha 30) and applies two patch sets during builds: compiler and Node runtime patches in [patches/porffor](../../patches/porffor) (20 patches) and a Node dependency patch in [patches/porffor-node-modules](../../patches/porffor-node-modules) (1 patch). This document records what each patch changes, why TurboPaseo needs it, how to verify it, and what is required to submit upstreamable patches to `CanadaHonk/porffor`.

`make porffor-compiler` checks out the pinned revision into `.scratch/porffor/<key>`, applies `patches/porffor/*.patch` in lexical order, and runs `compiler/precompile.js`. `make patches` applies `patches/porffor-node-modules/*.patch` to `paseo/node_modules/`. Patch numbers keep gaps where earlier patches were dropped or folded on upgrade so historical references stay stable.

## Upstream PR rules (`CanadaHonk/porffor`)

Before opening an upstream PR against `CanadaHonk/porffor`, follow upstream's repository rules and checks:

- **AI disclosure and authorship (`AI_POLICY.md`):** Disclose all AI tool usage and its scope. Understand the entire change and take full responsibility for it. Write PR descriptions and comments in your own words: upstream closes PRs with LLM-generated prose without review, especially when multiple PRs are opened in a short period. Treat the notes below as engineering facts to write from, never as text to paste.
- **Code quality and size:** Upstream enforces a tight bar on code size and simplicity. Send minimal, focused diffs with one bugfix per PR and avoid bundling new features with bugfixes.
- **Formatting (`.editorconfig`):** 2-space indentation, LF line endings, UTF-8, trimmed trailing whitespace, and no forced final newline.
- **Commit and PR titles:** Use `<area>: <short lowercase imperative>` (for example `codegen: keep thenables returned by annotated async functions` or `builtins/regexp: read UTF-16 sources as UTF-16`).
- **Rebase and re-verify on upstream `main`:** Upstream has moved past `ec1cba0` with `1822edd` (`compiler: compile programs from whole-program types`), which moved `compiler/ada.js`, `compiler/uwebsockets.js`, `compiler/uwebsockets/porf_uws.cpp`, and `compiler/parse.js` under `compiler/deps/` and `compiler/syntax/` and heavily rewrote `compiler/codegen.js`, `compiler/render.js`, and `compiler/builtins/`. Rebase onto current `CanadaHonk/porffor` `main` and confirm the minimal reproducer still fails before the patch and passes after (`01`, `04`, and `36` may already be resolved or reshaped by `1822edd`).
- **Upstream checks:**
  - When editing `compiler/builtins/*.ts`, regenerate `compiler/builtins_precompiled.js` with `node --experimental-import-text compiler/precompile.js` (check whether upstream wants the generated file included or regenerated).
  - Run `./selfhost verify` to confirm the self-hosted compiler still builds and matches.
  - Run `node test262/selfhost.js harness --threads=4 --expect-passes=113` (or the relevant `test262` subset) when touching compiler or builtin semantics.

Earlier alpha 28 upstream branch notes and benchmarks live in [porffor-upstream.md](../research/porffor-upstream.md).

## Summary

The table below lists every active patch in apply order with its upstream readiness.

| Patch | Area | Upstream status | Verification |
| --- | --- | --- | --- |
| [01](#01-codegen-keep-thenables-returned-by-annotated-async-functions) | Codegen | Ready (refer to `#377`) | `make porffor-async-return-check` |
| [04](#04-codegen-walk-nested-member-expressions-once) | Codegen | Ready (add small repro) | `make porffor-cli`, `make porffor-worker` |
| [05](#05-builtins-regexp-read-utf-16-sources-as-utf-16) | Builtins | Ready | `make porffor-regexp-check` |
| [06](#06-runtimenode-add-nodesqlite-through-nodeffi) | `node:sqlite` | Open issue first | `make porffor-sqlite-check` |
| [08](#08-runtimenode-build-with-openssl-30-and-libuv-148) | TLS / Crypto / libuv | Open issue first | [porffor-latest.yml](../../.github/workflows/porffor-latest.yml) (Ubuntu 24.04) |
| [10](#10-runtimenodeperf_hooks-add-monitoreventloopdelay) | `node:perf_hooks` | Open issue first | `make porffor-event-loop-delay-check` |
| [11](#11-runtimenodestream-keep-web-stream-adapters-on-named-import) | `node:stream` | Split first | `make porffor-web-stream-check` |
| [13](#13-runtimenode-wake-for-unreferenced-file-watchers) | `node:fs` / libuv | Ready | `make porffor-fs-watch-check` |
| [26](#26-runtimenodeffi-read-32-bit-bigint-limbs) | `node:ffi` | Ready | `make porffor-sqlite-check` |
| [27](#27-runtimenodechild_process-accept-undefined-maxbuffer) | `node:child_process` | Ready | `make porffor-child-process-check` |
| [28](#28-gc-keep-the-closure-of-an-unstarted-generator) | GC | Ready | `make porffor-generator-gc-check` |
| [29](#29-windows-support) | Windows x64 | Split first | [porffor-release.yml](../../.github/workflows/porffor-release.yml) (Windows x64) |
| [30](#30-runtimenodebuffer-bufferconcat-empty-list) | `node:buffer` | Ready | `make porffor-node-parity-check` |
| [32](#32-runtimenodeffi-use-statically-linked-libraries) | `node:ffi` (static) | Downstream only | Linux static builds, `make porffor-smoke`, `make porffor-pty-check` |
| [33](#33-gc-report-span-allocation-details-on-oom) | GC diagnostics | Ready | [porffor-span-oom-check.ts](../../scripts/porffor-span-oom-check.ts) |
| [34](#34-gc-scan-across-run-cursor-when-wrapping-in-porf_gc_pool_run) | GC allocator | Ready | [porffor-span-oom-check.ts](../../scripts/porffor-span-oom-check.ts), `make porffor-gc-pause-check` |
| [35](#35-gc-mark-large-heaps-in-a-forked-snapshot) | GC latency (Linux) | Open issue first | `make porffor-gc-pause-check` |
| [36](#36-codegen-do-not-resolve-shadowed-or-unscoped-call-return-types) | Codegen | Ready | `make porffor-call-return-type-check`, `make porffor-standard-client-check` |
| [37](#37-builtins-hash-bigint-keys-by-value-in-collections) | Builtins | Ready | `make porffor-node-parity-check`, `make porffor-standard-client-check` |
| [38](#38-gc-throw-rangeerror-on-span-exhaustion) | GC OOM | Open issue first | [porffor-span-oom-check.ts](../../scripts/porffor-span-oom-check.ts) |
| [bcryptjs-cipher](#bcryptjs-cipher-dependency-patch) | `bcryptjs` | Downstream only | `make porffor-bcrypt-check` |

## Compiler and runtime patches (`patches/porffor/`)

Each entry below covers one patch file in [patches/porffor](../../patches/porffor).

### `01`: codegen: keep thenables returned by annotated async functions

- **File:** [01-codegen-keep-thenables-returned-by-annotated-async-functions.patch](../../patches/porffor/01-codegen-keep-thenables-returned-by-annotated-async-functions.patch) (`compiler/codegen.js`)
- **What it does:** Stops `generateFunc` from applying TypeScript return-type annotations to non-generator `async` functions and removes the `unwrapPromise` parameter from `extractTypeAnnotation`.
- **Why TurboPaseo needs it:** An `async` function annotated `Promise<T>` can return another `Promise<T>` or thenable directly. Unwrapping `Promise<T>` to `T` typed the returned thenable as the resolved value (such as an array), corrupting forwarded promises in Paseo (for example async wrappers returning query promises).
- **Repro and verification:** `async function f(p: Promise<string[]>): Promise<string[]> { return p; } console.log((await f(Promise.resolve(['ok'])))[0]);` (prints `undefined` unpatched, `ok` patched). Check: `make porffor-async-return-check` ([porffor-async-return-check.ts](../../scripts/porffor-async-return-check.ts)).
- **Upstream PR notes:** Ready. Reference upstream PR `#377` (closed after `6398dff6` with a note to follow up if a case still fails) and run `./selfhost verify`.

### `04`: codegen: walk nested member expressions once

- **File:** [04-codegen-walk-nested-member-expressions-once.patch](../../patches/porffor/04-codegen-walk-nested-member-expressions-once.patch) (`compiler/codegen.js`)
- **What it does:** Hoists `objectOut` in `objectHack` so the fallback rewrite reuses the already-rewritten `node.object` instead of recursively calling `objectHack(node.object)` a second time on every nested `MemberExpression`.
- **Why TurboPaseo needs it:** Deep property chains in Paseo server and validator modules triggered exponential AST traversal (`O(2^depth)`) during codegen, stalling native compilation.
- **Repro and verification:** Compile a script with a deep chain such as `a.b.c...` (25+ nested member accesses) and compare compile time. Check: `make porffor-cli`, `make porffor-worker`.
- **Upstream PR notes:** Ready once paired with a small synthetic deep-chain reproducer and compile-time comparison. Verify `./selfhost verify`.

### `05`: builtins: RegExp read UTF-16 sources as UTF-16

- **File:** [05-builtins-regexp-read-utf-16-sources-as-utf-16.patch](../../patches/porffor/05-builtins-regexp-read-utf-16-sources-as-utf-16.patch) (`compiler/builtins/regexp.ts`)
- **What it does:** Adds `__Porffor_regex_escapeWide` and routes UTF-16 (`TYPES.string`) regex patterns in `RegExp.prototype.source` to read and write 16-bit code units while leaving the Latin-1 (`bytestring`) path unchanged.
- **Why TurboPaseo needs it:** Upstream `RegExp.prototype.source` escapes `/` and line terminators one byte at a time, corrupting UTF-16 patterns (for example full-width punctuation recombined by LinkifyIt during daemon startup).
- **Repro and verification:** `console.log(new RegExp('\u4e2d/').source === '\u4e2d\\/');` (`false` unpatched, `true` patched). Check: `make porffor-regexp-check` ([regexp-smoke.mjs](../../native/porffor/regexp-smoke.mjs)).
- **Upstream PR notes:** Ready after rebasing past `1822edd`. For an upstream PR, consider unifying `source$get` to parameterize by string width instead of keeping a separate `__Porffor_regex_escapeWide` helper (kept separate downstream to minimize diff against `ec1cba0`). Regenerate `compiler/builtins_precompiled.js` via `compiler/precompile.js` and verify `test262` `built-ins/RegExp/prototype/source`.

### `06`: runtime/node: add `node:sqlite` through `node:ffi`

- **File:** [06-runtime-node-add-node-sqlite-through-node-ffi.patch](../../patches/porffor/06-runtime-node-add-node-sqlite-through-node-ffi.patch) (`runtime/node/sources.js`, `runtime/node/sqlite.js`)
- **What it does:** Registers `node:sqlite` and implements `DatabaseSync` over `node:ffi` (`libsqlite3.so.0` on Linux, `/usr/lib/libsqlite3.dylib` on macOS, `libsqlite3-0.dll` with `sqlite3.dll` fallback on Windows). Maintains a 128-entry per-database LRU cache of compiled `sqlite3_stmt` handles and column names, compiling uncached overflow statements when the same SQL is iterated concurrently and finalizing all handles on eviction or `close()`.
- **Why TurboPaseo needs it:** Porffor alpha 30 does not include `node:sqlite`, which Paseo uses for daemon storage (agents, timelines, workspaces, and state). Statement and column-name caching avoids repeated `sqlite3_prepare_v2` and column-name decoding on hot daemon queries without relying on GC finalizers.
- **Repro and verification:** `make porffor-sqlite-check` ([porffor-sqlite-check.mjs](../../scripts/porffor-sqlite-check.mjs)).
- **Upstream PR notes:** Open an issue first. This adds a new Node builtin subset (no named parameters, custom functions, or session API yet) and uses `node:ffi` rather than linking `sqlite3` directly.

### `08`: runtime/node: build with OpenSSL 3.0 and libuv 1.48

- **File:** [08-runtime-node-build-with-openssl-3.0-and-libuv-1.48.patch](../../patches/porffor/08-runtime-node-build-with-openssl-3.0-and-libuv-1.48.patch) (`runtime/node/crypto.js`, `runtime/node/internal/uv.js`, `runtime/node/tls.js`)
- **What it does:** Replaces OpenSSL 3.3 `EVP_MD_CTX_dup` with `EVP_MD_CTX_new` and `EVP_MD_CTX_copy_ex`, gates `X509_STORE_get1_objects` and `sk_X509_OBJECT_pop_free` on `OPENSSL_VERSION_NUMBER >= 0x30300000L` (falling back to `X509_STORE_get0_objects`), and gates `UV_TCP_REUSEPORT` and `UV_UDP_REUSEPORT` on `UV_VERSION_HEX >= 0x013100` (returning `UV_ENOTSUP` when requested on older libuv).
- **Why TurboPaseo needs it:** Ubuntu 24.04 ships OpenSSL 3.0.13 and libuv 1.48.0. Both the daily `porffor-latest` check and native compilation of external plugins on Ubuntu 24.04 compile against system headers and fail without these compatibility guards.
- **Repro and verification:** Compile any `node:crypto`/`node:tls`/`node:net` script against Ubuntu 24.04 system `libssl-dev` and `libuv1-dev`. Check: [porffor-latest.yml](../../.github/workflows/porffor-latest.yml).
- **Upstream PR notes:** Open an issue first to confirm whether upstream wants to support Ubuntu 24.04 system headers (upstream CI pins newer libuv and OpenSSL). If accepted, split OpenSSL 3.0 and libuv 1.48 compatibility into separate PRs.

### `10`: runtime/node/perf_hooks: add `monitorEventLoopDelay`

- **File:** [10-runtime-node-perf_hooks-add-monitoreventloopdelay.patch](../../patches/porffor/10-runtime-node-perf_hooks-add-monitoreventloopdelay.patch) (`runtime/node/perf_hooks.js`)
- **What it does:** Implements `monitorEventLoopDelay({ resolution = 10 })` using an unreferenced `setInterval` timer and a bounded logarithmic-bucket histogram exposing `enable()`, `disable()`, `reset()`, `min`, `max`, `count`, and `percentile(p)`.
- **Why TurboPaseo needs it:** Paseo's daemon WebSocket health monitoring (`paseo/packages/server/src/server/websocket/event-loop-delay.ts`) imports and calls `monitorEventLoopDelay` from `node:perf_hooks`.
- **Repro and verification:** `make porffor-event-loop-delay-check` ([event-loop-delay-smoke.mjs](../../native/porffor/event-loop-delay-smoke.mjs)).
- **Upstream PR notes:** Open an issue first. This is a new API addition and implements a subset of Node's `IntervalHistogram` (omitting `mean`, `stddev`, `exceeds`, and `percentiles` map).

### `11`: runtime/node/stream: keep web stream adapters on named import

- **File:** [11-runtime-node-stream-keep-web-stream-adapters-on-named-import.patch](../../patches/porffor/11-runtime-node-stream-keep-web-stream-adapters-on-named-import.patch) (`runtime/node/internal/webstreams/adapters.js`, `runtime/node/stream.js`)
- **What it does:** Adds `newWritableStreamFromStreamWritable` (`Writable.toWeb`) and attaches `Readable.fromWeb`, `Readable.toWeb`, and `Writable.toWeb` inside `/* @__PURE__ */` export initializers in `runtime/node/stream.js` instead of top-level side-effect assignments.
- **Why TurboPaseo needs it:** Porffor's linker skips unrelated top-level statements when callers import named exports (`import { Readable, Writable } from 'node:stream'`), leaving `Readable.toWeb` undefined. Paseo also needs `Writable.toWeb` for child-process and streaming bridges, which upstream alpha 30 does not provide.
- **Repro and verification:** `import { Readable } from 'node:stream'; console.log(typeof Readable.toWeb);` (`undefined` unpatched, `function` patched). Check: `make porffor-web-stream-check` ([porffor-web-stream-check.mjs](../../scripts/porffor-web-stream-check.mjs)).
- **Upstream PR notes:** Split into two PRs before upstreaming: (1) the `Readable.fromWeb`/`Readable.toWeb` named-import bugfix (ready immediately), and (2) the new `Writable.toWeb` feature.

### `13`: runtime/node: wake for unreferenced file watchers

- **File:** [13-runtime-node-wake-for-unreferenced-file-watchers.patch](../../patches/porffor/13-runtime-node-wake-for-unreferenced-file-watchers.patch) (`runtime/node/internal/fs/watchers.js`, `runtime/node/internal/uv.js`)
- **What it does:** Increments `porf_uv_signals` when initializing a `uv_fs_event_t` handle and decrements it when closing `UV_FS_EVENT`.
- **Why TurboPaseo needs it:** When only a JavaScript timer keeps the event loop alive, Porffor sleeps instead of polling libuv unless `porf_uv_signals > 0`. Counting `UV_FS_EVENT` handles ensures unreferenced `fs.watch` watchers wake the loop when watched files change.
- **Repro and verification:** Start `fs.watch(path, cb).unref()`, keep the process alive with a `setTimeout`, modify `path`, and verify `cb` fires before the timer expires. Check: `make porffor-fs-watch-check` ([fs-watch-smoke.mjs](../../native/porffor/fs-watch-smoke.mjs)).
- **Upstream PR notes:** Ready. Small 2-file bugfix; check whether upstream prefers renaming `porf_uv_signals` to a more general wake counter or keeping the existing counter name.

### `26`: runtime/node/ffi: read 32-bit BigInt limbs

- **File:** [26-runtime-node-ffi-read-32-bit-bigint-limbs.patch](../../patches/porffor/26-runtime-node-ffi-read-32-bit-bigint-limbs.patch) (`runtime/node/ffi.js`)
- **What it does:** Updates `porf_ffi_u64` to read alpha 30's 32-bit little-endian BigInt layout (`limbs[0]` sign, `limbs[1]` count, `limbs[2..3]` low 64 bits) and delegates heap BigInt allocation in `porf_ffi_bigint` to `porf_bigint_alloc64`.
- **Why TurboPaseo needs it:** Upstream `node:ffi` still decoded the pre-alpha-30 BigInt layout, turning 64-bit pointer and integer BigInts passed through the generic FFI path (including 5+ argument `node:sqlite` calls) into `0`.
- **Repro and verification:** Pass a `>= 2n ** 51n` BigInt (for example a 64-bit pointer or `-1n` / `0x1_0000_0000_0000_0001n`) through an `int64`/`pointer` FFI call with >4 arguments (or non-specialized `dlopen`) and check the round-tripped value. Check: `make porffor-sqlite-check` ([porffor-sqlite-check.mjs](../../scripts/porffor-sqlite-check.mjs)).
- **Upstream PR notes:** Ready. Clean bugfix that deletes more lines than it adds and reuses `porf_bigint_alloc64`.

### `27`: runtime/node/child_process: accept `undefined` `maxBuffer`

- **File:** [27-runtime-node-child_process-accept-undefined-maxbuffer.patch](../../patches/porffor/27-runtime-node-child_process-accept-undefined-maxbuffer.patch) (`runtime/node/child_process.js`)
- **What it does:** Replaces explicit `undefined` (or `null` in `spawnSync`) `options.maxBuffer` with `Infinity` before validating `options.maxBuffer` in `spawnSync` and `execFile`.
- **Why TurboPaseo needs it:** Node.js treats explicit `{ maxBuffer: undefined }` as unlimited output rather than throwing `ERR_INVALID_ARG_TYPE`. Paseo passes explicit `undefined` options in CLI probes (such as OpenCode version detection).
- **Repro and verification:** `spawnSync('echo', ['hi'], { maxBuffer: undefined })` and `execFile('echo', ['hi'], { maxBuffer: undefined }, cb)`. Check: `make porffor-child-process-check` ([child-process-smoke.mjs](../../native/porffor/child-process-smoke.mjs)).
- **Upstream PR notes:** Ready. Confirm Node's exact behavior for `null` vs `undefined` in both `spawnSync` and `execFile` before submitting (Node throws `ERR_INVALID_ARG_TYPE` for `null` in `execFile`, matching the patch).

### `28`: gc: keep the closure of an unstarted generator

- **File:** [28-gc-keep-the-closure-of-an-unstarted-generator.patch](../../patches/porffor/28-gc-keep-the-closure-of-an-unstarted-generator.patch) (`compiler/render.js`)
- **What it does:** Marks `call->env` as a `TYPES.__porffor_closureenv` root inside `porf_coro_gc_scan`.
- **Why TurboPaseo needs it:** Direct coroutine calls carry no `callee` reference, so before a generator or async function runs its first step, `call->env` is the only pointer keeping its captured closure alive. Without marking it, GC reclaimed live closure environments, causing crashes or corrupted state-file writes.
- **Repro and verification:** Create a generator capturing a heap object, force GC before calling `.next()`, then read the captured value on `.next()`. Check: `make porffor-generator-gc-check` ([generator-gc-smoke.mjs](../../native/porffor/generator-gc-smoke.mjs)).
- **Upstream PR notes:** Ready. Two-line GC root fix with a tiny deterministic reproducer; test with `./selfhost verify`.

### `29`: Windows support

- **File:** [29-windows-support.patch](../../patches/porffor/29-windows-support.patch) (30 files across `compiler/` and `runtime/`)
- **What it does:** Adds Windows x64 (`win32`, MinGW-w64 CLANG64) compilation and runtime support across four areas:
  - **Compiler and module resolution** (`compiler/{ada,index,modules,parse,precompile,uwebsockets}.js`, `runtime/index.js`): drive-letter and backslash normalization, `file:///` URLs, `USERPROFILE` build cache, `TEMP`/`TMP` scratch dir fallback, COFF alignment cap, 64 MB stack link flag, Windows system libraries, `spawnSync('xargs', ...)` without shell-quoting conflicts, and `core.autocrlf=false` for uSockets.
  - **C runtime shims** (`compiler/render.js`): `_WIN32` shims in `RUNTIME_HEAD` for `_setjmp`/`_longjmp`, `VirtualAlloc`/`VirtualFree`-backed `mmap`/`munmap`/`mprotect`/`madvise`, `BCryptGenRandom` `getentropy`, `_fullpath` `realpath`, `GetModuleFileNameA` `readlink`, `sysconf`, `fpurge`/`fcntl` stubs, missing `O_*` flags and Winsock errno constants, `localtime_s`/`_mkgmtime`, `Sleep(ceil)` in `porf_idle_sleep`, UTF-8 UCRT locale, and vectored crash diagnostics.
  - **Win64 FFI and native sockets** (`runtime/node/ffi.js`, `compiler/uwebsockets/porf_uws.cpp`, `runtime/node/internal/uv.js`): Win64 ABI float/int register dispatch (`porf_ffi_win64_invoke`), `LoadLibraryA`/`GetProcAddress` `dlopen` shims, `WSADuplicateSocketW` for HTTP-to-WebSocket socket detach, Win32 `SOCKET` detection in `guessHandle`, and `uv_os_sock_t` casts in `setTypeOfService`.
  - **Node runtime APIs** (`runtime/node/{c-helpers,child_process,fs,module,os,path,process,tls,url,worker_threads}.js`, `runtime/node/internal/{bytes,fetch,file-url,glob,host,loop,stdin}.js`, `runtime/node/internal/fs/{binding,watchers}.js`): complete `path.win32` (`resolve`, `relative`, `toNamespacedPath`, `matchesGlob`) selected on `win32`; Win32 `process` shims (`ioctl` console size, `getrusage`/process memory counters, `uv_kill`, `_putenv_s`, binary stdio); Windows `ROOT` certificate store loading (`CertOpenSystemStoreA`); libuv `-UV_*` error constants and error formatting in `fs/binding.js` and `spawnSync`; `cmd.exe` shell spawning; Windows `tmpdir`/`EOL`/`devNull` and missing-errno guards; `file://` URL conversion; and file-stdin fallback.
- **Why TurboPaseo needs it:** Upstream Porffor alpha 30 targets Linux and macOS only. TurboPaseo builds and ships native Windows x64 binaries (`paseo-tp-windows-x64.exe` and `tp-windows-x64.exe`).
- **Repro and verification:** Windows x64 build, smoke suite, and daemon verification in [porffor-release.yml](../../.github/workflows/porffor-release.yml).
- **Upstream PR notes:** Split before upstreaming and open a tracking issue first. Natural upstream PR sequence: (1) compiler path/URL/link/precompile portability, (2) `RUNTIME_HEAD` Win32 C shims, (3) `path.win32` completion, (4) Win64 FFI ABI + `LoadLibraryA` shims, (5) Node runtime APIs (`process`, `fs`, `tls`, `os`, `child_process`, `uv`, `porf_uws.cpp`). Decide with upstream whether to keep or omit `porf_win_crash`.

### `30`: runtime/node/buffer: `Buffer.concat` empty list

- **File:** [30-runtime-node-buffer-concat-empty.patch](../../patches/porffor/30-runtime-node-buffer-concat-empty.patch) (`runtime/node/buffer.js`)
- **What it does:** Returns `Buffer.alloc(0)` immediately when `Buffer.concat` receives an empty list (`list.length === 0`).
- **Why TurboPaseo needs it:** Matches Node.js behavior when an explicit `totalLength` is passed alongside an empty list (`Buffer.concat([], 3)` must return a 0-byte buffer, not a 3-byte buffer).
- **Repro and verification:** `console.log(Buffer.concat([], 3).length);` (`3` unpatched, `0` patched). Check: `make porffor-node-parity-check` ([bytes.mjs](../../native/porffor/node-parity/bytes.mjs)).
- **Upstream PR notes:** Ready. One-line Node parity bugfix.

### `32`: runtime/node/ffi: use statically linked libraries

- **File:** [32-runtime-node-ffi-use-linked-libraries.patch](../../patches/porffor/32-runtime-node-ffi-use-linked-libraries.patch) (`runtime/node/ffi.js`)
- **What it does:** Under `-DPORF_FFI_LINKED`, replaces `dlopen`, `dlsym`, `dlclose`, and `dlerror` with lookups over the statically linked `porf_ffi_linked[]` symbol table provided by [programs.c](../../native/static/programs.c) and [speech.c](../../native/static/speech.c).
- **Why TurboPaseo needs it:** Linux release executables are statically linked with musl and cannot load shared libraries with `dlopen(3)`. Static table lookup lets `node:sqlite`, `node-pty`, and the Sherpa speech worker call statically linked C libraries through the standard `node:ffi` API.
- **Repro and verification:** Linux static builds (`make porffor-smoke`, `make porffor-pty-check`, `make porffor-speech-check`, and the `readelf` static check in [porffor-release.yml](../../.github/workflows/porffor-release.yml)).
- **Upstream PR notes:** Downstream only (coupled to TurboPaseo's static link tables `porf_ffi_linked[]`).

### `33`: gc: report span allocation details on OOM

- **File:** [33-gc-report-span-allocation-details.patch](../../patches/porffor/33-gc-report-span-allocation-details.patch) (`compiler/render.js`)
- **What it does:** When `porf_gc_alloc_span` cannot claim contiguous free pages, scans the free-page bitmap for the largest contiguous run and prints `req`, `type`, `live_bytes`, `free_pages`, and `largest_free_run` to `stderr` before calling `abort()`.
- **Why TurboPaseo needs it:** Distinguishes free-page fragmentation from true memory exhaustion when diagnosing large-heap daemon failures.
- **Repro and verification:** [porffor-span-oom-check.ts](../../scripts/porffor-span-oom-check.ts).
- **Upstream PR notes:** Ready. Pure OOM-path diagnostic (zero hot-path cost); pairs naturally with patch `34` or stands alone.

### `34`: gc: scan across run cursor when wrapping in `porf_gc_pool_run`

- **File:** [34-gc-pool-run-wrap-across-cursor.patch](../../patches/porffor/34-gc-pool-run-wrap-across-cursor.patch) (`compiler/render.js`)
- **What it does:** Extends the wrap-around second pass of `porf_gc_pool_run` to `min(top, resume + npg - 1)` instead of stopping at `resume`, and skips the second pass when `resume == base`.
- **Why TurboPaseo needs it:** A contiguous free run of `npg` pages straddling `porf_gc_run_cursor` was split across both passes so neither pass found all `npg` pages, causing premature heap growth or false span OOM aborts.
- **Repro and verification:** [porffor-span-oom-check.ts](../../scripts/porffor-span-oom-check.ts) and `make porffor-gc-pause-check`.
- **Upstream PR notes:** Ready. Tiny 3-line allocator bugfix with clear mathematical justification; verify `./selfhost verify`.

### `35`: gc: mark large heaps in a forked snapshot

- **File:** [35-gc-mark-large-heaps-in-a-forked-snapshot.patch](../../patches/porffor/35-gc-mark-large-heaps-in-a-forked-snapshot.patch) (`compiler/render.js`)
- **What it does:** On Linux when live heap bytes reach 32 MB, forks a child to mark a copy-on-write snapshot of the heap into shared memory while the parent keeps running. Tracks blocks promoted during marking in the 4th metadata bit plane (`PORF_GC_B_BORN`), discards the cycle if a `WeakRef.deref()` reads an object dead in the snapshot, sweeps weak structures against the snapshot, and sweeps dead pages in ~0.5 ms slices.
- **Why TurboPaseo needs it:** Stop-the-world full collections on large daemon heaps (tens to hundreds of megabytes of live agent and timeline state) introduced long stalls on WebSocket pings and UI requests. Forked marking keeps daemon response latency low on Linux. See [performance.md](../performance/performance.md#daemon-latency-with-a-large-heap) for measurements and limits.
- **Repro and verification:** `make porffor-gc-pause-check` ([gc-pause-smoke.mjs](../../native/porffor/gc-pause-smoke.mjs)).
- **Upstream PR notes:** Open an issue first. Significant Linux-only GC architecture addition (`fork` + CoW + shared memory); share pause benchmarks from [performance.md](../performance/performance.md#daemon-latency-with-a-large-heap) and confirm interaction with worker threads before proposing upstream.

### `36`: codegen: do not resolve shadowed or unscoped call return types

- **File:** [36-codegen-do-not-resolve-shadowed-or-unscoped-call-return-types.patch](../../patches/porffor/36-codegen-do-not-resolve-shadowed-or-unscoped-call-return-types.patch) (`compiler/codegen.js`)
- **What it does:** Prevents `getNodeType` from inferring a call's (or `fn.call(...)`'s) return type from an unrelated named function when the callee identifier is shadowed by a local variable, parameter, or closure capture, or when the matched target is an unscoped function expression.
- **Why TurboPaseo needs it:** In `@noble/curves` (used for standard and mobile E2EE), a closure-captured `swap` variable collided with an unrelated `: void` function or method name in the bundle; Porffor inferred `undefined` for `swap(...)`, breaking destructuring assignment (`({ x_2, x_3 } = swap(...))`) during E2EE handshakes.
- **Repro and verification:** Define a top-level `function swap(): void {}` and a closure-captured `const swap = () => ({ a: 1 })`, call `swap()`, and assert the result is not `undefined`. Check: `make porffor-call-return-type-check` ([porffor-call-return-type-check.ts](../../scripts/porffor-call-return-type-check.ts)) and `make porffor-standard-client-check`.
- **Upstream PR notes:** Ready. Re-check against upstream commit `1822edd` (`compiler: compile programs from whole-program types`), which touched type inference right after `ec1cba0`.

### `37`: builtins: hash BigInt keys by value in collections

- **File:** [37-builtins-hash-bigint-keys-by-value-in-collections.patch](../../patches/porffor/37-builtins-hash-bigint-keys-by-value-in-collections.patch) (`compiler/builtins/_internal_hashtable.ts`)
- **What it does:** Adds `__Porffor_hashBigInt` and dispatches `TYPES.bigint` keys in `__Porffor_hashSvz` to hash canonical `(sign, limb count, limbs)` identically for both inline (`< 2^51`) and heap BigInts.
- **Why TurboPaseo needs it:** Upstream hashed heap BigInts by pointer identity (`__Porffor_hashIdentity`), so two equal `>= 2^51` BigInts in a `Map` or `Set` (such as cryptographic scalars in E2EE) mapped to different buckets and failed lookups.
- **Repro and verification:** `const a = 1n << 80n, b = (1n << 80n) + 0n; console.log(new Map([[a, 1]]).get(b));` (`undefined` unpatched, `1` patched). Check: `make porffor-node-parity-check` ([values.mjs](../../native/porffor/node-parity/values.mjs)) and `make porffor-standard-client-check`.
- **Upstream PR notes:** Ready after rebasing past `1822edd` (which rewrote `compiler/builtins/_internal_hashtable.ts`). Regenerate `compiler/builtins_precompiled.js` via `compiler/precompile.js` and verify `test262` `built-ins/Map` and `built-ins/Set` BigInt key tests.

### `38`: gc: throw `RangeError` on span exhaustion

- **File:** [38-gc-throw-rangeerror-on-span-exhaustion.patch](../../patches/porffor/38-gc-throw-rangeerror-on-span-exhaustion.patch) (`compiler/render.js`)
- **What it does:** Changes `porf_gc_span_alloc` to throw `RangeError` (`porf_throw_new(TYPES.rangeerror, 0)`) instead of calling `abort()` when a large span allocation fails, and changes `porf_alloc_slow` small-object OOM from `abort()` to `exit(1)` so throwing `RangeError` cannot recurse into another small-object OOM abort.
- **Why TurboPaseo needs it:** Lets JavaScript catch and recover from oversized buffer/span allocations instead of terminating the whole daemon with `SIGABRT`, while still exiting cleanly if small-object pools are also exhausted.
- **Repro and verification:** Allocate `ArrayBuffer` spans inside `try { ... } catch (e)` past `PORF_HEAP_LIMIT` and verify a `RangeError` is caught. Check: [porffor-span-oom-check.ts](../../scripts/porffor-span-oom-check.ts).
- **Upstream PR notes:** Open an issue first and rebase past `1822edd` without depending on patch `33`. Upstream will need an audit of native C callers of `porf_alloc` that hold native resources across large allocations (where `longjmp` skips cleanup), a non-empty error message instead of `msgId = 0`, and agreement on `porf_alloc_slow` `exit(1)` vs `abort()` and `stderr` logging on caught `RangeError`.

## Dependency patches (`patches/porffor-node-modules/`)

`make patches` applies these patches to `paseo/node_modules/` after `make porffor-deps`.

### `bcryptjs-cipher` (dependency patch)

- **File:** [bcryptjs-cipher.patch](../../patches/porffor-node-modules/bcryptjs-cipher.patch) (`paseo/node_modules/bcryptjs/index.js`)
- **What it does:** Runs bcryptjs's inner Blowfish `_encipher` Feistel rounds in inline unsigned 32-bit C (`Porffor.c`) when executing under Porffor (`process.versions?.v8 === "0.0.0"`), leaving salt generation, work factor, password handling, and verification in JavaScript.
- **Why TurboPaseo needs it:** Pure-JS cost-12 bcrypt hashing under Porffor took 8 to 35 seconds per hash, exceeding the CLI authentication handshake deadline for password-protected daemons.
- **Repro and verification:** `make porffor-bcrypt-check` ([bcrypt-smoke.mjs](../../native/porffor/bcrypt-smoke.mjs)).
- **Upstream PR notes:** Downstream only (patches the third-party `bcryptjs` npm package using Porffor's `Porffor.c` intrinsic).
