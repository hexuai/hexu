# Porffor fixes to send upstream

Prepared 2026-12-24 against Porffor `728a70c` (alpha 28); unsent. `AI_POLICY.md` requires disclosing AI tool/scope, understanding the whole change, and human-written PR descriptions/comments (notes below are facts to write from, not paste-ready text; code/reproductions were written with Claude Code and must be disclosed).

Each fix is one commit on its branch in `.scratch/porf-up/` (`fs-watch` stacks on `process-signals`); each reproduction in `.scratch/porf-up/repro/` ran on untouched `728a70c` vs its branch. On alpha 30 only patches `01`, `04`, `05`, `06`, `08`, `10`, `11`, `13`, `26`, `27`, `28`, and `29` remain in `patches/porffor/` ([verdicts](../guides/porffor-port.md#porffor-alpha-30)); others are in git history.

| Branch | Reproduction | Node | `728a70c` | Branch |
| --- | --- | --- | --- | --- |
| `stream-web-adapters` | `stream.mjs` | `function` | `undefined` | `function` |
| `process-signals` | `signal.js` | `handled` | killed, exit 143 | `handled` |
| `regexp-source-utf16` | `regexp.js` | `true` | `false` | `true` |
| `stdio-write-errors` | `stdio.js`, stdout closed | `EPIPE` | nothing reported | `EPIPE` |
| `async-annotated-thenables` | `async.ts` | `ok` | `undefined` | `ok` |
| `fs-watch` | `watch.js` | 3 ms CPU | 675 ms CPU | 1 ms CPU |
| `uws-detach-close` | `verify.py` (30×10 bursts, 6 modes) | - | up to 41/300 failed (`tcp/rst`) | 1800/1800 passed |
| `lazy-tls-root-certificates` | `node:tls` import (median of 10) | - | 42.96 ms | 6.41 ms |
| `uv-posix-spawn` | 210 MB RSS spawn (50× PATH) | - | 8.52 ms (`clone` 4,689 µs) | 2.72 ms (`clone` 37 µs) |
| `gc-idle-nursery` | 30 MB live, 1.5 s pause | - | 5 `madvise` calls | 2 `madvise` calls |
| `http-fs-readfile-fastpath` | `readFileSync` 5.7 KB; `paseo-worker` `.rela.dyn` | - | 16.41 µs (8 syscalls); 2.19 MB | 10.73 µs (4 syscalls); 288 B + 12 KB `.relr.dyn` |
| `json-stringify-fastpath` | 89 KB diff payload | 444 µs | 2,533 µs | 373 µs |
| `uws-chunked-sendmsg` | 2.56 MB (40×64 KB chunks) | - | 1,745 writes, 3.81 ms/req | 935 writes (-46.4%), 3.55 ms/req |
| `compiler-cold-unit-size-and-lazy-init` | `porf_data_init` (11.06 MB); lazy `#mod_*` stubs | - | 43.4 ms (+5,460 minflt) | 23.3 ms (+2,733 minflt, -50%); -631 CLI / -825 worker |
| `runtime-node-lazy-globals-and-uv` | `paseo --version` / `--help` (n=20 vs `v0.22.4-7`) | - | 12.84 / 15.83 ms (198 syscalls) | 9.29 (min 8.15) / 12.32 ms (169 syscalls, 0 `io_uring_setup` / `epoll_create1`) |

Send `stream-web-adapters` first (easiest regression to verify); no existing issues found for the first four.

## `stream-web-adapters`

```js
import { Readable } from 'node:stream';
console.log(typeof Readable.toWeb);
```

- `import stream from 'node:stream'` works; only named imports lose the adapters.
- Cause: named imports of re-exports now load from their source module, so
  `runtime/node/stream.js`, which assigns `Readable.toWeb` and `fromWeb`, never runs.
- Fix: define them in `readable.js`, next to the class.
- The commit also adds `Writable.toWeb`, which is a feature. Consider splitting it out.

## `process-signals`

```js
process.once('SIGTERM', () => { console.log('handled'); process.exit(0); });
setTimeout(() => process.kill(process.pid, 'SIGTERM'), 20);
setTimeout(() => {}, 1000);
```

- Cause: `process.on('SIGTERM')` has no signal handler integration.
- Fix: a `uv_signal_t` per signal name while it has listeners, unreferenced so that it
  does not keep the process alive. The loop waits in libuv instead of sleeping when
  only a JavaScript timer is pending, so a signal can interrupt it.
- Not tested: macOS, and two workers listening for one signal.

## `regexp-source-utf16`

```js
console.log(new RegExp('\u4e2d/').source === '\u4e2d\\/');
```

- Cause: the `source` getter assumes one byte per character when reading and escaping patterns, failing only when a two-byte pattern needs escaping.
- Fix: read and append with the pattern's own width.

## `stdio-write-errors`

```js
process.stdout.on('error', e => console.error(e.code));
process.stdout.write('x\n');
```

- Cause: `writeFd` ignored errors, and under glibc `_IOLBF`, `fwrite` can return `n` when
  `write(1)` fails with `EPIPE` while `fflush` returns `0` (dropping errors on writes after
  prior output).
- Fix (patch `07`): flush `stdout`/`stderr` first to preserve ordering, write via `write(2)`,
  return `errno` from `writeFd`, pass the error to the callback, and emit `'error'`.

## `async-annotated-thenables`

```ts
async function forward(p: Promise<string[]>): Promise<string[]> { return p; }
console.log((await forward(Promise.resolve(['ok'])))[0]);
```

- The array type triggers it: it works without the return annotation and with
  `Promise<string>`.
- Cause: the annotation, unwrapped from `Promise<T>`, is applied to the returned value,
  which may itself be a promise.
- Fix: ignore the annotation on async functions.
- A similar change, [#377](https://github.com/CanadaHonk/porffor/pull/377), was closed
  on 2026-09-07 because the maintainer thought `6398dff6` had already fixed it, and
  asked to be told if not. This array case still fails, so refer to that comment.

## `fs-watch`

- Cause: `fs.watch` runs a 50 ms timer that lists the folder and stats every entry, on the
  main thread. The reproduction watches 300 folders of 10 files for 2 s.
- Paseo's source has 1,063 folders. Watching them for 10 s took 9.98 s of CPU, against
  0.01 s with the fix and 0.02 s on Node.
- Fix: a `uv_fs_event_t` per non-recursive watcher. Recursive watches still poll.
- Not tested: macOS.

## `uws-detach-close`

`compiler/uwebsockets/porf_uws.cpp`: `porf_uws_detach` called `dup(orig_fd)` then `us_socket_close`, pushing `conn` to `free_conns` immediately. On Linux, `dup()` keeps the open file description alive so `close(orig_fd)` leaves a zombie epoll entry while libuv defers `EPOLL_CTL_DEL`; when `accept4()` reuses `orig_fd`, the old event closes the new connection (`1006`/`EPIPE`/`EOF_HANDSHAKE`). Fix: on `__linux__`, call `epoll_ctl(uv_backend_fd(loop), EPOLL_CTL_DEL, orig_fd, nullptr)` before `us_socket_close`, and push `conn` to `free_conns` after. Verified with concurrent TCP/Unix WS Upgrade+Ping+Close bursts; macOS (`kqueue`) untested.

## `lazy-tls-root-certificates`

Patch `15` (`runtime/node/tls.js`): importing `node:tls` eagerly parsed `/etc/ssl/certs/ca-certificates.crt`. Fix backs `rootCertificates` with a `Proxy` over a lazily populated frozen array (`loadRootCertificates`), keeping `tls.rootCertificates === namedRootCertificates`, `Array.isArray`, `Object.isFrozen`, immutability, and `getCACertificates(...)` parity. Measured: 6.7× faster import, 0 cert files opened on import.

## `uv-posix-spawn`

Patch `16` (`runtime/node/internal/uv.js`, `runtime/node/process.js`): libuv `< 1.53` on Linux spawns via `fork()` (scales with parent RSS) and `process.versions.uv` was hardcoded. Fix reports `uv_version_string()` and on Linux glibc with `SYS_pidfd_open` uses `posix_spawn`/`posix_spawnp` (`POSIX_SPAWN_USEVFORK`, `POSIX_SPAWN_SETSID`, `posix_spawn_file_actions_addchdir_np`, custom `env.PATH`, `socketpair` pipes) + `pidfd_open`/`uv_poll_t` reaping (falling back to `uv_spawn` for `uid`/`gid`, inherited stream handles, or `ENOEXEC`). At 210 MB RSS (50× PATH / 50× abs): PATH 3.1× faster, abs `8.79 → 2.70 ms`, `clone`/`clone3` 126× faster. Untested: macOS, musl.

## `gc-idle-nursery`

Patch `17` (`compiler/render.js`): raised `porf_gc_idle_due` 1000 → 5000 ms, enforced `min_nursery >= 8 MB` when `porf_gc_last_live_bytes > 16 MB` in `porf_gc_cycle` and `porf_gc_idle`, and raised `porf_gc_discard_free_runs` `min_run` from `1u` to `128u` (`>16 MB` live) or `32u` otherwise.

## `gc-background-mark`

Patch `35` (`compiler/render.js`), Linux only: when 32 MB or more is live, a forked child marks a copy-on-write snapshot and shares its mark bits. The parent sweeps in slices of about 0.5 ms. Blocks promoted since the snapshot are kept through the fourth bit plane. If a `WeakRef` target read during marking is dead in the snapshot, the cycle is discarded. Check: `make porffor-gc-pause-check`; [figures](../performance/performance.md#daemon-latency-with-a-large-heap).

## `http-fs-readfile-fastpath`

Patch `18` (`runtime/node/http.js`, `runtime/node/internal/uws.js`, `runtime/node/internal/fs/binding.js`, `compiler/index.js`):
- HTTP: moved `REQ_STATE`/`RES_STATE` defaults onto `I`/`R` prototypes (skipping 50-prop `Object.assign`), gated `host` extraction in `uws.js` to `bufferBodies`, and skipped `nextTick` in `U.end` without `prefinish`/`finish`/`close` listeners or unread body (`c=8, n=4000` median `5,727 → 5,965 rps`, peak `6,215`).
- `fs.readFileSync`: replaced `fdopen`+`fread` in `PORF_FS_READFILE` with `fstat` + `malloc` + `read()` loop (growing-buffer fallback for `st_size == 0`/non-regular fds): 5,747 B file `16.41 → 10.73 µs` (1.53×), `8 → 4` syscalls (`-49.6%`, `0 fcntl`).
- Relocations: `-fvisibility=hidden` + Linux `-Wl,-z,pack-relative-relocs` (`DT_RELR`, non-musl); `paseo-worker` `.rela.dyn` fell `2.19 MB → 288 B` + `12 KB` `.relr.dyn` (178× smaller).

## `json-stringify-fastpath`

Patch `19` (`compiler/builtins/_internal_object.ts`, `compiler/builtins/json.ts`, `compiler/render.js`): replaced two-pass `JSON.stringify` (`>4 KB` double traversal, per-node `Object.keys`/number allocs, char-by-char escaping) with single-pass growable `porf_json_buf` (4 KB inline stack pool, Latin-1→UTF-16 widening, dynamic cycle stack, exception-safe `porf_json_pop`), zero-alloc `porf_num_to_buf`, LUT+`memcpy` escaping, and direct C traversal with `__Porffor_json_serializeSlow` fallback (`toJSON`, getters, custom prototypes, index keys, `Proxy`, `JSON.rawJSON`, boxed primitives, replacers). Parity fixes vs Node 24: single `toJSON` on `>4 KB`, wide Unicode `space`, boxed `new String(...)` `space` (60+ byte-identical cases). 89.2 KB diff: 6.8× faster (1.19× Node 24).

## `uws-chunked-sendmsg`

Patch `20` (`compiler/uwebsockets/porf_uws.cpp`): coalesced `>= 16 KB` plain-TCP chunked writes (`<hex>\r\n`, payload, `\r\n`) into one `sendmsg(..., MSG_NOSIGNAL)` (`write_chunk_vec`), handing partial/backpressure tails to `AsyncSocket::write`, and mirrored `HTTP_HEAD_ENDED` in `Slot`. 2.56 MB (40×64 KB): `-46.4%` write syscalls (`1,745 sendto → 821 sendmsg + 114 sendto = 935`), `3.81 → 3.55 ms/req` (`-6.7%`).

## `compiler-cold-unit-size-and-lazy-init`

Patch `21` (`compiler/{index,render,modules,codegen}.js`):
- Cold-unit `-Oz` (`Prefs.O !== '0'`): compiles cold third-party/AOT units (`ws-outbound`, `claude-agent-sdk`, `packages_highlight_dist_*`, `lezer`, `codemirror`, `modelcontextprotocol`, `agentclientprotocol`, `node_modules_zod_v3_*`, `node_modules_zod_v4_locales_*`, `node_modules_zod_v4_mini_*`, `node_modules_zod_v4-mini_*`, `node_modules_zod_*json-schema*`, `node_modules_ajv*`, `node_modules_openai_*`, `node_modules_parse5*`) at `-Oz`, keeping `zod/v4/core` and `zod/v4/classic` at `-O2` (Paseo-specific list; upstream needs heuristic/flag).
- Direct LZ4 decode (`--compress-data` single run): decodes straight into `MEM + off` (skipping scratch `mmap`/`memcpy`/`munmap`) + `memcpy` for non-overlapping matches (`off >= len`) in `porf_lz4_decode`; 11.06 MB `porf_data_init()` fell `43.4 → 23.3 ms` (1.86×), minor faults `+5,460 → +2,733` (`-50%`).
- Lazy `#mod_*` elision: leaves lazy `#state#m<id>` in `.bss` and elides declaration-only `var` `#mod_<unit>` stubs (`isNoopModuleInit`) from `p_main__main()` (`-631` CLI / `-825` worker stubs; `-2.17 ms` and `-161` minor faults on `-Oz` CLI `--version`).

## `runtime-node-lazy-globals-and-uv`

Patch `22` (`compiler/{codegen,modules,semantic}.js`, `runtime/node/{fs,perf_hooks,process,sources}.js`, `runtime/node/internal/{host,stdin,uv,uws,web}.js`):
- Lazy `uv_default_loop()`: defers loop/idle timer/64 KB buffer to `porf_uv_ensure()` on first handle/work call; `poll()`/`alive()` handle `porf_uv_loop == NULL` (timer waits use `porf_idle_sleep`).
- Lazy runtime globals: defers non-eager `runtimeGlobals` (`fetch`/Web APIs, `crypto`, `URL*`, `TextEncoder`/`Decoder`, `Abort*`, `Event*`, `Blob`/`File`, Web Streams, `CompressionStream*`, `MessageChannel`, `structuredClone`, `queueMicrotask`, timers, `Error.captureStackTrace`, `process.stdin`, `navigator.hardwareConcurrency`) behind self-replacing getters calling `#eval#m<id>()`; adds eager-imported globals to `globalsMod.deps` + re-runs `visitPost(entryMod)`; defers `readline`/`blob` in `fs.js` and `internal/web.js` in `perf_hooks.js`.
- Lazy `Intl` (`I$init()` when Temporal unused and `Intl` not user-declared, no `I$*` leak) + hoisted pure `const` `_noTdz` in lazy modules + empty lazy `__mod_*` elision (CLI `__mod_` `170 → 53`). Measured (`n=20` vs `v0.22.4-7`): `--version` `12.84 → 9.29 ms` (min `8.15`, `1.38×`), `--help` `15.83 → 12.32 ms` (`1.28×`), `-29` syscalls (`198 → 169`), `0` `io_uring_setup`/`epoll_create1`.

## `runtime-node`: `readline` import cycle

Patch `24` (`runtime/node/readline.js`, `runtime/node/readline/promises.js`): circular import caused `Class extends value is not a constructor or null` under lazy loading; defines promises `Interface` in `readline.js`. Check: `make porffor-readline-check` (hit in `daemon pair`, `set-password`, onboarding, `hub`).

## `render`: large dispatch switch

Patch 12 trades one relocation/entry for compile time (open issue first). Paseo daemon (55,893 thunks, clang 23 `-O2`; time spent in `LiveRange::isLiveAtIndexes`; relocation startup unmeasured):

| `porf_thk` | CPU (`porf_main.c`) | `.text` | `.data` |
| --- | ---: | ---: | ---: |
| switch (current) | >11 min | 11.1 MB | 0.09 MB |
| switch, thunks not inlined | 4 min 46 s | 12.5 MB | 0.09 MB |
| table of function pointers | <2 min | 9.1 MB | 0.73 MB |

## Ask before sending

`process.memoryUsage().rss` returns peak (`ru_maxrss`, unpatched). `node:sqlite` and `perf_hooks.monitorEventLoopDelay` are new features (open issue first). Remaining patches (`fetch` agent, GC scan bound, member-expression walk, OpenSSL 3.0) lack small reproducers.
