# Porffor patches reference

Pins [porffor-revision](../../porffor-revision) (`ec1cba0`, alpha 30). Sets: [patches/porffor](../../patches/porffor) (20) and [patches/porffor-node-modules](../../patches/porffor-node-modules) (1).

`make porffor-compiler` checks out `.scratch/porffor/<key>`, applies `patches/porffor/*.patch` lexically, runs `compiler/precompile.js`. `make patches` applies `patches/porffor-node-modules/*.patch` to `paseo/node_modules/`. Gaps mark dropped/folded patches.

## Upstream PR rules (`CanadaHonk/porffor`)

- **AI (`AI_POLICY.md`):** Disclose tool use/scope, own the diff, write PR prose yourself (LLM prose gets closed, esp. in batches). Use notes below as facts, never paste.
- **Scope/style (`.editorconfig`):** Minimal single-bugfix diffs (no bundled features). 2-space, LF, UTF-8, no trailing whitespace, no forced final newline.
- **Titles:** `<area>: <short lowercase imperative>` (e.g. `codegen: keep thenables returned by annotated async functions`, `builtins/regexp: read UTF-16 sources as UTF-16`).
- **Rebase:** `1822edd` (`compiler: compile programs from whole-program types`) moved `compiler/{ada,uwebsockets,parse}.js` and `compiler/uwebsockets/porf_uws.cpp` under `compiler/deps/` & `compiler/syntax/`, rewriting `codegen.js`, `render.js`, `builtins/`. Rebase on `main`; confirm repro fails before / passes after (`01`, `04`, `36` may be resolved/reshaped).
- **Checks:** After `compiler/builtins/*.ts` edits, run `node --experimental-import-text compiler/precompile.js` (confirm whether upstream commits `compiler/builtins_precompiled.js`). Run `./selfhost verify` and `node test262/selfhost.js harness --threads=4 --expect-passes=113` (or relevant subset) for compiler/builtin semantics.

Alpha 28 notes/benchmarks: [porffor-upstream.md](../research/porffor-upstream.md).

## Summary

- [01](#01-codegen-keep-thenables-returned-by-annotated-async-functions) · Codegen · Ready (`#377`) · `make porffor-async-return-check`
- [04](#04-codegen-walk-nested-member-expressions-once) · Codegen · Ready (add repro) · `make porffor-cli`, `make porffor-worker`
- [05](#05-builtins-regexp-read-utf-16-sources-as-utf-16) · Builtins · Ready · `make porffor-regexp-check`
- [06](#06-runtimenode-add-nodesqlite-through-nodeffi) · `node:sqlite` · Open issue · `make porffor-sqlite-check`
- [08](#08-runtimenode-build-with-openssl-30-and-libuv-148) · TLS/Crypto/libuv · Open issue · [porffor-latest.yml](../../.github/workflows/porffor-latest.yml) (Ubuntu 24.04)
- [10](#10-runtimenodeperf_hooks-add-monitoreventloopdelay) · `node:perf_hooks` · Open issue · `make porffor-event-loop-delay-check`
- [11](#11-runtimenodestream-keep-web-stream-adapters-on-named-import) · `node:stream` · Split first · `make porffor-web-stream-check`
- [13](#13-runtimenode-wake-for-unreferenced-file-watchers) · `node:fs`/libuv · Ready · `make porffor-fs-watch-check`
- [26](#26-runtimenodeffi-read-32-bit-bigint-limbs) · `node:ffi` · Ready · `make porffor-sqlite-check`
- [27](#27-runtimenodechild_process-accept-undefined-maxbuffer) · `node:child_process` · Ready · `make porffor-child-process-check`
- [28](#28-gc-keep-the-closure-of-an-unstarted-generator) · GC · Ready · `make porffor-generator-gc-check`
- [29](#29-windows-support) · Windows x64 · Split first · [porffor-release.yml](../../.github/workflows/porffor-release.yml) (Windows x64)
- [30](#30-runtimenodebuffer-bufferconcat-empty-list) · `node:buffer` · Ready · `make porffor-node-parity-check`
- [32](#32-runtimenodeffi-use-statically-linked-libraries) · `node:ffi` (static) · Downstream · Linux static, `make porffor-smoke`, `make porffor-pty-check`
- [33](#33-gc-report-span-allocation-details-on-oom) · GC diagnostics · Ready · [porffor-span-oom-check.ts](../../scripts/porffor-span-oom-check.ts)
- [34](#34-gc-scan-across-run-cursor-when-wrapping-in-porf_gc_pool_run) · GC allocator · Ready · [porffor-span-oom-check.ts](../../scripts/porffor-span-oom-check.ts), `make porffor-gc-pause-check`
- [35](#35-gc-mark-large-heaps-in-a-forked-snapshot) · GC latency (Linux) · Open issue · `make porffor-gc-pause-check`
- [36](#36-codegen-do-not-resolve-shadowed-or-unscoped-call-return-types) · Codegen · Ready · `make porffor-call-return-type-check`, `make porffor-standard-client-check`
- [37](#37-builtins-hash-bigint-keys-by-value-in-collections) · Builtins · Ready · `make porffor-node-parity-check`, `make porffor-standard-client-check`
- [38](#38-gc-throw-rangeerror-on-span-exhaustion) · GC OOM · Open issue · [porffor-span-oom-check.ts](../../scripts/porffor-span-oom-check.ts)
- [bcryptjs-cipher](#bcryptjs-cipher-dependency-patch) · `bcryptjs` · Downstream · `make porffor-bcrypt-check`

## Compiler and runtime patches (`patches/porffor/`)

### `01`: codegen: keep thenables returned by annotated async functions

- **File:** [01](../../patches/porffor/01-codegen-keep-thenables-returned-by-annotated-async-functions.patch) (`compiler/codegen.js`)
- **What:** Stops `generateFunc` applying TS return annotations to non-generator `async` functions; drops `unwrapPromise` from `extractTypeAnnotation`.
- **Why:** Unwrapping `Promise<T>` mistyped forwarded thenables (e.g. query wrappers) as `T`.
- **Check:** Repro: `async function f(p: Promise<string[]>): Promise<string[]> { return p; } console.log((await f(Promise.resolve(['ok'])))[0]);` (`undefined`→`ok`). `make porffor-async-return-check` ([script](../../scripts/porffor-async-return-check.ts)).
- **Upstream:** Ready. Ref `#377` (closed post-`6398dff6`; maintainer asked for follow-up if a case still fails); run `./selfhost verify`.

### `04`: codegen: walk nested member expressions once

- **File:** [04](../../patches/porffor/04-codegen-walk-nested-member-expressions-once.patch) (`compiler/codegen.js`)
- **What:** Hoists `objectOut` in `objectHack` so fallback reuses `node.object` instead of recursing twice per nested `MemberExpression`.
- **Why:** Ends `O(2^depth)` stalls on deep Paseo server/validator chains.
- **Check:** Repro: compile 25+ nested accesses (`a.b.c...`), compare time. `make porffor-cli`, `make porffor-worker`.
- **Upstream:** Ready w/ synthetic repro/timing; `./selfhost verify`.

### `05`: builtins: RegExp read UTF-16 sources as UTF-16

- **File:** [05](../../patches/porffor/05-builtins-regexp-read-utf-16-sources-as-utf-16.patch) (`compiler/builtins/regexp.ts`)
- **What:** Adds `__Porffor_regex_escapeWide` so UTF-16 (`TYPES.string`) `RegExp.prototype.source` handles 16-bit units (Latin-1 `bytestring` unchanged).
- **Why:** Byte-wise escaping of `/` and line terminators broke UTF-16 patterns (e.g. LinkifyIt full-width punctuation at startup).
- **Check:** Repro: `console.log(new RegExp('\u4e2d/').source === '\u4e2d\\/');` (`false`→`true`). `make porffor-regexp-check` ([smoke](../../native/porffor/regexp-smoke.mjs)).
- **Upstream:** Ready post-`1822edd`; consider parameterizing `source$get` by width (kept separate to shrink `ec1cba0` diff), regenerate `builtins_precompiled.js`, run `test262` `built-ins/RegExp/prototype/source`.

### `06`: runtime/node: add `node:sqlite` through `node:ffi`

- **File:** [06](../../patches/porffor/06-runtime-node-add-node-sqlite-through-node-ffi.patch) (`runtime/node/{sources,sqlite}.js`)
- **What:** Adds `node:sqlite` (`DatabaseSync`) over `node:ffi` (Linux `libsqlite3.so.0`, macOS `/usr/lib/libsqlite3.dylib`, Windows `libsqlite3-0.dll` w/ `sqlite3.dll` fallback) with 128-entry per-DB LRU cache of `sqlite3_stmt` handles + column names (uncached overflow on concurrent same-SQL iteration; finalized on eviction/`close()`, no GC finalizers).
- **Why:** Alpha 30 lacks `node:sqlite` (daemon agents/timelines/workspaces/state); caching avoids repeated `sqlite3_prepare_v2`/decoding.
- **Check:** `make porffor-sqlite-check` ([script](../../scripts/porffor-sqlite-check.mjs)).
- **Upstream:** Open issue (subset: no named params, custom funcs, session API; uses `node:ffi`, not direct link).

### `08`: runtime/node: build with OpenSSL 3.0 and libuv 1.48

- **File:** [08](../../patches/porffor/08-runtime-node-build-with-openssl-3.0-and-libuv-1.48.patch) (`runtime/node/{crypto,tls}.js`, `runtime/node/internal/uv.js`)
- **What:** Replaces OpenSSL 3.3 `EVP_MD_CTX_dup` with `EVP_MD_CTX_new`+`EVP_MD_CTX_copy_ex`; guards `X509_STORE_get1_objects`/`sk_X509_OBJECT_pop_free` on `OPENSSL_VERSION_NUMBER >= 0x30300000L` (fallback `X509_STORE_get0_objects`); guards `UV_TCP_REUSEPORT`/`UV_UDP_REUSEPORT` on `UV_VERSION_HEX >= 0x013100` (`UV_ENOTSUP`).
- **Why:** Needed for Ubuntu 24.04 OpenSSL 3.0.13 / libuv 1.48.0 (`porffor-latest` + plugins).
- **Check:** Build `node:crypto`/`tls`/`net` vs Ubuntu 24.04 `libssl-dev` + `libuv1-dev`; [porffor-latest.yml](../../.github/workflows/porffor-latest.yml).
- **Upstream:** Open issue (CI pins newer deps); split OpenSSL/libuv PRs.

### `10`: runtime/node/perf_hooks: add `monitorEventLoopDelay`

- **File:** [10](../../patches/porffor/10-runtime-node-perf_hooks-add-monitoreventloopdelay.patch) (`runtime/node/perf_hooks.js`)
- **What:** `monitorEventLoopDelay({ resolution = 10 })`: unreferenced `setInterval`, bounded log-bucket histogram (`enable()`, `disable()`, `reset()`, `min`, `max`, `count`, `percentile(p)`).
- **Why:** Used by `paseo/packages/server/src/server/websocket/event-loop-delay.ts`.
- **Check:** `make porffor-event-loop-delay-check` ([smoke](../../native/porffor/event-loop-delay-smoke.mjs)).
- **Upstream:** Open issue (`IntervalHistogram` subset; omits `mean`, `stddev`, `exceeds`, `percentiles`).

### `11`: runtime/node/stream: keep web stream adapters on named import

- **File:** [11](../../patches/porffor/11-runtime-node-stream-keep-web-stream-adapters-on-named-import.patch) (`runtime/node/internal/webstreams/adapters.js`, `runtime/node/stream.js`)
- **What:** Adds `newWritableStreamFromStreamWritable` (`Writable.toWeb`); attaches `Readable.{from,to}Web` + `Writable.toWeb` inside `/* @__PURE__ */` export initializers.
- **Why:** Linker drops top-level side effects on named imports (`Readable.toWeb` undefined); child-process/stream bridges also need `Writable.toWeb`.
- **Check:** Repro: `import { Readable } from 'node:stream'; console.log(typeof Readable.toWeb);` (`undefined`→`function`). `make porffor-web-stream-check` ([script](../../scripts/porffor-web-stream-check.mjs)).
- **Upstream:** Split (1) `Readable.{from,to}Web` fix (ready), (2) `Writable.toWeb`.

### `13`: runtime/node: wake for unreferenced file watchers

- **File:** [13](../../patches/porffor/13-runtime-node-wake-for-unreferenced-file-watchers.patch) (`runtime/node/internal/fs/watchers.js`, `runtime/node/internal/uv.js`)
- **What:** Increments `porf_uv_signals` on `uv_fs_event_t` init, decrements on `UV_FS_EVENT` close.
- **Why:** `porf_uv_signals > 0` polls libuv instead of sleeping under JS timers alone.
- **Check:** Repro: `fs.watch(path, cb).unref()` + `setTimeout`, modify `path`, verify `cb` runs first. `make porffor-fs-watch-check` ([smoke](../../native/porffor/fs-watch-smoke.mjs)).
- **Upstream:** Ready (2 files; ask about renaming `porf_uv_signals`).

### `26`: runtime/node/ffi: read 32-bit BigInt limbs

- **File:** [26](../../patches/porffor/26-runtime-node-ffi-read-32-bit-bigint-limbs.patch) (`runtime/node/ffi.js`)
- **What:** Updates `porf_ffi_u64` for alpha 30 32-bit LE limbs (`limbs[0]` sign, `limbs[1]` count, `limbs[2..3]` low 64 bits); `porf_ffi_bigint` uses `porf_bigint_alloc64`.
- **Why:** Old layout zeroed 64-bit pointers/ints in generic FFI (incl. 5+ arg `node:sqlite`).
- **Check:** Repro: round-trip `>= 2n ** 51n` (`-1n`, `0x1_0000_0000_0000_0001n`) via `int64`/`pointer` FFI (>4 args or non-specialized `dlopen`). `make porffor-sqlite-check` ([script](../../scripts/porffor-sqlite-check.mjs)).
- **Upstream:** Ready (net deletion).

### `27`: runtime/node/child_process: accept `undefined` `maxBuffer`

- **File:** [27](../../patches/porffor/27-runtime-node-child_process-accept-undefined-maxbuffer.patch) (`runtime/node/child_process.js`)
- **What:** Maps explicit `undefined` (and `null` in `spawnSync`) `options.maxBuffer` to `Infinity` before validation (`spawnSync`/`execFile`).
- **Why:** Matches Node; CLI probes like OpenCode version detection pass `undefined`.
- **Check:** Repro: `spawnSync('echo', ['hi'], { maxBuffer: undefined })`, `execFile('echo', ['hi'], { maxBuffer: undefined }, cb)`. `make porffor-child-process-check` ([smoke](../../native/porffor/child-process-smoke.mjs)).
- **Upstream:** Ready; verify `null` parity (Node throws `ERR_INVALID_ARG_TYPE` in `execFile`).

### `28`: gc: keep the closure of an unstarted generator

- **File:** [28](../../patches/porffor/28-gc-keep-the-closure-of-an-unstarted-generator.patch) (`compiler/render.js`)
- **What:** Marks `call->env` (`TYPES.__porffor_closureenv`) in `porf_coro_gc_scan`.
- **Why:** Direct coroutine calls lack `callee`, so `call->env` is the sole root before first step; GC freed live closures (crashes/corrupt state writes).
- **Check:** Repro: capture heap object in generator, GC before `.next()`, read value. `make porffor-generator-gc-check` ([smoke](../../native/porffor/generator-gc-smoke.mjs)).
- **Upstream:** Ready (2 lines); `./selfhost verify`.

### `29`: Windows support

- **File:** [29](../../patches/porffor/29-windows-support.patch) (30 files, `compiler/` & `runtime/`)
- **What:** Windows x64 (`win32`, MinGW-w64 CLANG64) support:
  - **Compiler/modules** (`compiler/{ada,index,modules,parse,precompile,uwebsockets}.js`, `runtime/index.js`): drive/backslash norm, `file:///`, `USERPROFILE` cache, `TEMP`/`TMP` scratch, COFF align cap, 64 MB stack, Win libs, unquoted `spawnSync('xargs', ...)`, `core.autocrlf=false` (uSockets).
  - **C shims** (`compiler/render.js` `RUNTIME_HEAD`): `_WIN32` `_setjmp`/`_longjmp`, `VirtualAlloc`/`VirtualFree` `mmap`/`munmap`/`mprotect`/`madvise`, `BCryptGenRandom` `getentropy`, `_fullpath` `realpath`, `GetModuleFileNameA` `readlink`, `sysconf`, `fpurge`/`fcntl` stubs, `O_*`/Winsock errnos, `localtime_s`/`_mkgmtime`, `Sleep(ceil)` `porf_idle_sleep`, UTF-8 UCRT locale, vectored crash diagnostics.
  - **Win64 FFI/sockets** (`runtime/node/ffi.js`, `compiler/uwebsockets/porf_uws.cpp`, `runtime/node/internal/uv.js`): `porf_ffi_win64_invoke` float/int dispatch, `LoadLibraryA`/`GetProcAddress`, `WSADuplicateSocketW` HTTP→WS detach, Win32 `SOCKET` in `guessHandle`, `uv_os_sock_t` casts in `setTypeOfService`.
  - **Node APIs** (`runtime/node/{c-helpers,child_process,fs,module,os,path,process,tls,url,worker_threads}.js`, `runtime/node/internal/{bytes,fetch,file-url,glob,host,loop,stdin}.js`, `runtime/node/internal/fs/{binding,watchers}.js`): `path.win32` (`resolve`, `relative`, `toNamespacedPath`, `matchesGlob`); Win32 `process` (`ioctl` size, `getrusage`/memory, `uv_kill`, `_putenv_s`, binary stdio); `ROOT` cert store (`CertOpenSystemStoreA`); `-UV_*` errors (`fs/binding.js`, `spawnSync`); `cmd.exe` spawn; `tmpdir`/`EOL`/`devNull`/errno guards; `file://`; file-stdin fallback.
- **Why:** Upstream targets Linux/macOS only; ships `paseo-tp-windows-x64.exe` and `tp-windows-x64.exe`.
- **Check:** [porffor-release.yml](../../.github/workflows/porffor-release.yml) (Windows x64).
- **Upstream:** Open issue; split (1) compiler portability, (2) `RUNTIME_HEAD`, (3) `path.win32`, (4) Win64 FFI/`LoadLibraryA`, (5) Node APIs (`process`, `fs`, `tls`, `os`, `child_process`, `uv`, `porf_uws.cpp`). Decide whether to keep or omit `porf_win_crash`.

### `30`: runtime/node/buffer: `Buffer.concat` empty list

- **File:** [30](../../patches/porffor/30-runtime-node-buffer-concat-empty.patch) (`runtime/node/buffer.js`)
- **What:** Returns `Buffer.alloc(0)` when `list.length === 0`.
- **Why:** Matches Node even with explicit `totalLength`.
- **Check:** Repro: `console.log(Buffer.concat([], 3).length);` (`3`→`0`). `make porffor-node-parity-check` ([bytes.mjs](../../native/porffor/node-parity/bytes.mjs)).
- **Upstream:** Ready (1 line).

### `32`: runtime/node/ffi: use statically linked libraries

- **File:** [32](../../patches/porffor/32-runtime-node-ffi-use-linked-libraries.patch) (`runtime/node/ffi.js`)
- **What:** Under `-DPORF_FFI_LINKED`, replaces `dlopen`/`dlsym`/`dlclose`/`dlerror` with `porf_ffi_linked[]` ([programs.c](../../native/static/programs.c), [speech.c](../../native/static/speech.c)).
- **Why:** Static musl Linux lacks `dlopen(3)`; enables `node:sqlite`, `node-pty`, Sherpa speech via `node:ffi`.
- **Check:** Linux static builds, `make porffor-smoke`, `make porffor-pty-check`, `make porffor-speech-check`, `readelf` in [porffor-release.yml](../../.github/workflows/porffor-release.yml).
- **Upstream:** Downstream only.

### `33`: gc: report span allocation details on OOM

- **File:** [33](../../patches/porffor/33-gc-report-span-allocation-details.patch) (`compiler/render.js`)
- **What:** On `porf_gc_alloc_span` failure, scans free-page bitmap and prints `req`, `type`, `live_bytes`, `free_pages`, `largest_free_run` to `stderr` before `abort()`.
- **Why:** Separates fragmentation from exhaustion.
- **Check:** [porffor-span-oom-check.ts](../../scripts/porffor-span-oom-check.ts).
- **Upstream:** Ready (OOM-path only, zero hot-path cost; standalone or w/ `34`).

### `34`: gc: scan across run cursor when wrapping in `porf_gc_pool_run`

- **File:** [34](../../patches/porffor/34-gc-pool-run-wrap-across-cursor.patch) (`compiler/render.js`)
- **What:** Extends wrap pass of `porf_gc_pool_run` to `min(top, resume + npg - 1)` (skipped if `resume == base`).
- **Why:** Runs straddling `porf_gc_run_cursor` were split across passes (premature growth/false OOM).
- **Check:** [porffor-span-oom-check.ts](../../scripts/porffor-span-oom-check.ts), `make porffor-gc-pause-check`.
- **Upstream:** Ready (3 lines); `./selfhost verify`.

### `35`: gc: mark large heaps in a forked snapshot

- **File:** [35](../../patches/porffor/35-gc-mark-large-heaps-in-a-forked-snapshot.patch) (`compiler/render.js`)
- **What:** Linux, live heap >= 32 MB: forks child to mark CoW snapshot into shm while parent runs. Tracks promoted blocks via `PORF_GC_B_BORN` (4th bit plane), discards cycle if `WeakRef.deref()` sees snapshot-dead object, sweeps weak structures vs snapshot, sweeps dead pages in ~0.5 ms slices.
- **Why:** Cuts WS/UI stalls ([measurements](../performance/performance.md#daemon-latency-with-a-large-heap)).
- **Check:** `make porffor-gc-pause-check` ([smoke](../../native/porffor/gc-pause-smoke.mjs)).
- **Upstream:** Open issue (`fork`+CoW+shm; share benchmarks + worker-thread interaction).

### `36`: codegen: do not resolve shadowed or unscoped call return types

- **File:** [36](../../patches/porffor/36-codegen-do-not-resolve-shadowed-or-unscoped-call-return-types.patch) (`compiler/codegen.js`)
- **What:** Stops `getNodeType` resolving call/`fn.call(...)` return types from unrelated named functions when callee is shadowed (local/param/closure) or target is unscoped function expression.
- **Why:** `@noble/curves` E2EE: closure `swap` hit `: void` function, breaking `({ x_2, x_3 } = swap(...))`.
- **Check:** Repro: top-level `function swap(): void {}`, closure `const swap = () => ({ a: 1 })`, assert `swap()` != `undefined`. `make porffor-call-return-type-check` ([script](../../scripts/porffor-call-return-type-check.ts)), `make porffor-standard-client-check`.
- **Upstream:** Ready; re-check post-`1822edd`.

### `37`: builtins: hash BigInt keys by value in collections

- **File:** [37](../../patches/porffor/37-builtins-hash-bigint-keys-by-value-in-collections.patch) (`compiler/builtins/_internal_hashtable.ts`)
- **What:** Adds `__Porffor_hashBigInt`; `TYPES.bigint` in `__Porffor_hashSvz` hashes canonical `(sign, limb count, limbs)` identically for inline (`< 2^51`) and heap BigInts.
- **Why:** Identity hashing (`__Porffor_hashIdentity`) broke `Map`/`Set` lookups of equal `>= 2^51` E2EE scalars.
- **Check:** Repro: `const a = 1n << 80n, b = (1n << 80n) + 0n; console.log(new Map([[a, 1]]).get(b));` (`undefined`→`1`). `make porffor-node-parity-check` ([values.mjs](../../native/porffor/node-parity/values.mjs)), `make porffor-standard-client-check`.
- **Upstream:** Ready post-`1822edd`; regen `builtins_precompiled.js`, run `test262` `built-ins/Map` & `built-ins/Set` BigInt tests.

### `38`: gc: throw `RangeError` on span exhaustion

- **File:** [38](../../patches/porffor/38-gc-throw-rangeerror-on-span-exhaustion.patch) (`compiler/render.js`)
- **What:** `porf_gc_span_alloc` throws `RangeError` (`porf_throw_new(TYPES.rangeerror, 0)`) vs `abort()`; `porf_alloc_slow` small-object OOM calls `exit(1)` (avoids recursive abort).
- **Why:** Lets JS catch oversized buffers without `SIGABRT`; exits cleanly if small pools exhaust.
- **Check:** Repro: allocate `ArrayBuffer` spans in `try/catch` past `PORF_HEAP_LIMIT`. [porffor-span-oom-check.ts](../../scripts/porffor-span-oom-check.ts).
- **Upstream:** Open issue, rebase past `1822edd` w/o `33`; audit C `porf_alloc` callers across `longjmp`, replace `msgId = 0`, align on `exit(1)` vs `abort()` + `stderr` logging.

## Dependency patches (`patches/porffor-node-modules/`)

Applied to `paseo/node_modules/` by `make patches` after `make porffor-deps`.

### `bcryptjs-cipher` (dependency patch)

- **File:** [bcryptjs-cipher.patch](../../patches/porffor-node-modules/bcryptjs-cipher.patch) (`paseo/node_modules/bcryptjs/index.js`)
- **What:** Blowfish `_encipher` Feistel rounds in inline u32 C (`Porffor.c`) under Porffor (`process.versions?.v8 === "0.0.0"`); salt/cost/password/verify stay JS.
- **Why:** Pure-JS cost-12 bcrypt took 8–35 s, missing CLI auth deadlines.
- **Check:** `make porffor-bcrypt-check` ([smoke](../../native/porffor/bcrypt-smoke.mjs)).
- **Upstream:** Downstream only.
