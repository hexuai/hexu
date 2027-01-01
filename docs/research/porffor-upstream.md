# Porffor fixes to send upstream

Prepared 2026-12-24 vs Porffor `728a70c` (alpha 28); unsent. `AI_POLICY.md` requires AI tool/scope disclosure, full diff understanding, and human-written PR descriptions/comments (notes below, not paste text).

1 commit/branch in `.scratch/porf-up/` (`fs-watch` stacks on `process-signals`); repros in `.scratch/porf-up/repro/` ran on `728a70c` & branch. At alpha 30 review, only patches `01`,`04`,`05`,`06`,`08`,`10`,`11`,`13`,`26`,`27`,`28`,`29` remained in [`porffor/patches/`](https://github.com/hexuai/hexu-server/tree/main/porffor/patches) ([verdicts](porffor-history.md#porffor-alpha-30)); others in git history. Send `stream-web-adapters` first (no existing issues for first 4). [Docs](../README.md) · [Port history](porffor-history.md) · [Streams](#stream-web-adapters) · [File watchers](#fs-watch) · [Garbage collection](#gc-idle-nursery) · [Compiler](#compiler-cold-unit-size-and-lazy-init) · [Submission questions](#ask-before-sending)

## `stream-web-adapters`

`stream.mjs` (`import { Readable } from 'node:stream'; console.log(typeof Readable.toWeb);`): Node `function`, `728a70c` `undefined`, branch `function`. Named re-exports bypass `runtime/node/stream.js` (default works). Fix: define `toWeb`/`fromWeb` in `readable.js` (consider splitting added `Writable.toWeb`).

## `process-signals`

`signal.js` (`process.once('SIGTERM', ...); setTimeout(() => process.kill(process.pid, 'SIGTERM'), 20); setTimeout(() => {}, 1000);`): Node `handled`, `728a70c` killed(143), branch `handled`. Fix: unreferenced `uv_signal_t` per listened signal; wait in libuv (not sleep) on JS timers so signals interrupt. Untested: macOS, 2 workers on 1 signal.

## `regexp-source-utf16`

`regexp.js` (`new RegExp('\u4e2d/').source === '\u4e2d\\/'`): Node `true`, `728a70c` `false`, branch `true`. `source` getter read/escaped UTF-16 as bytes; fix uses pattern width.

## `stdio-write-errors`

`stdio.js` (closed stdout, `process.stdout.on('error', ...)` + `write('x\n')`): Node `EPIPE`, `728a70c` silent, branch `EPIPE`. `writeFd` ignored errors and glibc `_IOLBF` `fwrite` hid `EPIPE`. Fix (patch `07`): flush `stdout`/`stderr`, use `write(2)`, return `errno`, pass to callback, emit `'error'`.

## `async-annotated-thenables`

`async.ts` (`async function forward(p: Promise<string[]>): Promise<string[]> { return p; }`): Node `ok`, `728a70c` `undefined`, branch `ok`. Array return annotation unwrapped `Promise<T>` onto possibly-Promise return; fix ignores annotation on async functions. Cite closed [#377](https://github.com/CanadaHonk/porffor/pull/377) (2026-09-07; maintainer thought `6398dff6` fixed it and asked to be told if not; still fails).

## `fs-watch`

`watch.js` (300×10-file dirs/2s): Node 3ms, `728a70c` 675ms, branch 1ms CPU (1,063 Paseo dirs×10s: `9.98→0.01s` vs `0.02s` Node). Replaced 50ms main-thread dir polling with `uv_fs_event_t` for non-recursive watchers (recursive still polls). Untested: macOS.

## `uws-detach-close`

`verify.py` (30×10×6 modes): <=41/300 failed (`tcp/rst`)→1800/1800 passed. `compiler/uwebsockets/porf_uws.cpp`: `porf_uws_detach` called `dup(orig_fd)`+`us_socket_close`+early `free_conns` push, leaving zombie epoll entries that closed reused fds (`1006`/`EPIPE`/`EOF_HANDSHAKE`). Fix: on `__linux__`, `epoll_ctl(uv_backend_fd(loop), EPOLL_CTL_DEL, orig_fd, nullptr)` before `us_socket_close`, push `conn` after. Untested: macOS `kqueue`.

## `lazy-tls-root-certificates`

Patch `15` (`runtime/node/tls.js`): `node:tls` import (med 10) `42.96→6.41ms`. `rootCertificates` becomes `Proxy` over lazily loaded frozen array (`loadRootCertificates`), avoiding eager `/etc/ssl/certs/ca-certificates.crt` parse while preserving `===`, `Array.isArray`, `Object.isFrozen`, immutability, `getCACertificates(...)`.

## `uv-posix-spawn`

Patch `16` (`runtime/node/internal/uv.js`, `runtime/node/process.js`): libuv `<1.53` Linux spawns via `fork()` (scales w/ parent RSS); 210MB RSS 50× PATH `8.52→2.72ms` (`clone` `4,689→37µs`; 50× abs `8.79→2.70ms`). Reports `uv_version_string()` (was hardcoded); Linux glibc w/ `SYS_pidfd_open` uses `posix_spawn`/`posix_spawnp` (`POSIX_SPAWN_USEVFORK`/`SETSID`, `posix_spawn_file_actions_addchdir_np`, custom `env.PATH`, `socketpair`)+`pidfd_open`/`uv_poll_t` reaping (fallback `uv_spawn` for `uid`/`gid`, inherited handles, `ENOEXEC`). Untested: macOS, musl.

## `gc-idle-nursery`

Patch `17` (`compiler/render.js`): 30MB live/1.5s pause `5→2 madvise`. `porf_gc_idle_due` `1000→5000ms`; `min_nursery>=8MB` when `porf_gc_last_live_bytes>16MB` (`porf_gc_cycle`/`idle`); `porf_gc_discard_free_runs` `min_run` `1u→128u` (>16MB) or `32u`.

## `gc-background-mark`

Patch `35` (`compiler/render.js`, Linux): >=32MB live marks in forked COW child sharing mark bits; parent sweeps ~0.5ms slices; 4th bit plane protects newly promoted blocks; reading snapshot-dead `WeakRef` discards cycle. Check: `make porffor-gc-pause-check`; [figures](../performance/performance.md#daemon-latency-with-a-large-heap).

## `gc-span-exhaustion`

Patch `38` (`compiler/render.js`): preserves heap diagnostics, throws `RangeError` when span cannot fit post-collection. Failed small alloc exits 1 (constructing error needs small alloc). Check both @ 32MiB: `bun ../hexu-server/scripts/porffor-span-oom-check.ts <prepared Porffor checkout>`.

## `http-fs-readfile-fastpath`

Patch `18` (`runtime/node/http.js`, `runtime/node/internal/{uws,fs/binding}.js`, `compiler/index.js`): 5.7KB `readFileSync` `16.41→10.73µs` (8→4 syscalls, -49.6%), `.rela.dyn` `2.19MB→288B+12KB .relr.dyn`. Moves `REQ_STATE`/`RES_STATE` to `I`/`R` prototypes; parses `host` only for `bufferBodies`; `U.end` skips `nextTick` without `prefinish`/`finish`/`close` listeners or unread body (`c=8,n=4000` `5,727→5,965`, peak `6,215 rps`); `PORF_FS_READFILE` uses `fstat`+`malloc`+`read()` (growing fallback for `st_size==0`/non-regular, no `fcntl`); `-fvisibility=hidden`+Linux non-musl `-Wl,-z,pack-relative-relocs`.

## `json-stringify-fastpath`

Patch `19` (`compiler/builtins/{_internal_object,json}.ts`, `compiler/render.js`): 89KB diff Node `444`/`728a70c` `2,533`→`373µs`. Single-pass `porf_json_buf` (4KB stack pool, Latin-1→UTF-16 widening, dynamic cycle stack, exception-safe `porf_json_pop`), zero-alloc `porf_num_to_buf`, LUT+`memcpy` escape, direct C walk w/ `__Porffor_json_serializeSlow` fallback (`toJSON`, getters, custom prototypes, index keys, `Proxy`, `JSON.rawJSON`, boxed primitives, replacers). Fixes vs Node 24: single `toJSON` >4KB, wide Unicode & boxed `new String(...)` `space` (60+ cases).

## `uws-chunked-sendmsg`

Patch `20` (`compiler/uwebsockets/porf_uws.cpp`): 40×64KB (2.56MB) `1,745→935` writes (-46.4%; `821 sendmsg+114 sendto`), `3.81→3.55ms/req`. Coalesces >=16KB plain-TCP chunked writes (`<hex>\r\n`, payload, `\r\n`) via `sendmsg(..., MSG_NOSIGNAL)` (`write_chunk_vec`), tails to `AsyncSocket::write`, mirrors `HTTP_HEAD_ENDED` in `Slot`.

## `compiler-cold-unit-size-and-lazy-init`

Patch `21` (`compiler/{index,render,modules,codegen}.js`): `porf_data_init` (11.06MB) `43.4→23.3ms`, minflt `+5,460→+2,733` (-50%); `-631` CLI/`-825` worker stubs. Paseo-specific cold `-Oz` (`Prefs.O!=='0'`) for `ws-outbound`, `claude-agent-sdk`, `packages_highlight_dist_*`, `lezer`, `codemirror`, `modelcontextprotocol`, `agentclientprotocol`, `node_modules_zod_v3_*`, `node_modules_zod_v4_{locales,mini}_*`, `node_modules_zod_v4-mini_*`, `node_modules_zod_*json-schema*`, `node_modules_ajv*`, `node_modules_openai_*`, `node_modules_parse5*` (`zod/v4/{core,classic}` stays `-O2`; upstream needs heuristic/flag); direct LZ4 decode into `MEM+off`+`memcpy` for `off>=len`; `.bss` `#state#m<id>`+`isNoopModuleInit` elision (`-2.17ms`, `-161` minflt on `-Oz` `--version`).

## `runtime-node-lazy-globals-and-uv`

Patch `22` (`compiler/{codegen,modules,semantic}.js`, `runtime/node/{fs,perf_hooks,process,sources}.js`, `runtime/node/internal/{host,stdin,uv,uws,web}.js`): `--version`/`--help` (n=20 vs `v0.22.4-7`) `12.84/15.83→9.29(min 8.15)/12.32ms`, syscalls `198→169`, 0 `io_uring_setup`/`epoll_create1`. Lazy `uv_default_loop()` via `porf_uv_ensure()` (`poll`/`alive` handle NULL, timers `porf_idle_sleep`); self-replacing `#eval#m<id>()` getters for non-eager globals (`fetch`/Web APIs, `crypto`, `URL*`, `TextEncoder`/`Decoder`, `Abort*`, `Event*`, `Blob`/`File`, Web Streams, `CompressionStream*`, `MessageChannel`, `structuredClone`, `queueMicrotask`, timers, `Error.captureStackTrace`, `process.stdin`, `navigator.hardwareConcurrency`), re-running `visitPost(entryMod)`, deferring `readline`/`blob` in `fs.js` & `internal/web.js` in `perf_hooks.js`; lazy `Intl` (`I$init()` when Temporal unused & `Intl` undeclared)+hoisted pure `const` `_noTdz`+empty `__mod_*` elision (CLI `170→53`).

## `runtime-node`: `readline` import cycle

Patch `24` (`runtime/node/readline{,/promises}.js`): defines promises `Interface` in `readline.js` to fix lazy-load cycle (`Class extends value is not a constructor or null`); check `make porffor-readline-check` (`daemon pair`, `set-password`, onboarding, `hub`).

## `render`: large dispatch switch

Patch `12` trades 1 reloc/entry for compile time (open issue first; 55,893 thunks, clang 23 `-O2`, `LiveRange::isLiveAtIndexes`, startup unmeasured): switch `>11min` (`11.1/0.09MB` `.text`/`.data`), no-inline `4m46s` (`12.5/0.09`), fn-ptr table `<2min` (`9.1/0.73`).

## Ask before sending

`process.memoryUsage().rss` returns peak (`ru_maxrss`, unpatched); `node:sqlite` and `perf_hooks.monitorEventLoopDelay` are features (open issue first); `fetch` agent, GC scan bound, member-expression walk, OpenSSL 3.0 lack small repros.
