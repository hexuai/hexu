# Porting Paseo to Porffor

Method, from Rust Anything's whole-application [workflow](https://github.com/erkamyaman/rust-anything/tree/9dde0cbec5d146f7d902fc3a61b66f96f15b92a1#how-it-works):
record Paseo's observable behavior, replay it against the Porffor AOT build of the same pinned TypeScript tree, fix differences (`app record`, `app replay`, `app lift`).

## Upstream Paseo test suite

The upstream Paseo local CLI test suite (`paseo/packages/cli/tests/run-all.ts`) runs against the installed native Porffor `paseo-tp` executable via [upstream-paseo-tests.ts](../../scripts/upstream-paseo-tests.ts) and populates the README badge from [upstream-paseo-tests.json](../badges/upstream-paseo-tests.json). The [paseo-upstream-tests.yml](../../.github/workflows/paseo-upstream-tests.yml) workflow runs the same suite in CI.

Latest measured Linux x64 run on a 4-core Sortie VM (pinned `paseo` commit `7894c54ff`, Paseo `0.23.0`, TurboPaseo `af4acb8`, `concurrency=2`):

| Metric | Result |
| --- | --- |
| Passed | 36 of 38 test files (94.7%) |
| Failed | 2 (`15-provider`, `44-usage`) |
| Runner-reported skipped | 0 (see platform notes below) |
| Wall time | 496.9 s |

Failing and platform-skipped cases:

- `15-provider`: tests 1 to 7 (`--help`, `provider ls`, disabled providers, `claude` and `codex` model listings) pass; test 8 (`paseo provider models opencode --json`) times out at 60 s while OpenCode downloads its packages in a fresh temporary `HOME`.
- `44-usage`: installs an external directory plugin whose server code Porffor compiles ahead of time with `clang`; on a 4-core VM with a cold plugin cache, the first compile exceeds the 300 s `plugin.directory.install.request` timeout.
- `36-daemon-status-windows-process-lookup`: Windows-only regression; prints a skip notice on Linux and exits 0 (counted as passed by `run-all.ts`).
- `46-daemon-terminal-worker-upgrade`: passes on Linux; skips its `zsh` shell-integration sub-check when `zsh` is absent.

To reproduce from a built native release (requires `clang` plus `libuv`, OpenSSL, brotli, zstd, and zlib headers for external plugin compilation, and the upstream agent CLIs `@anthropic-ai/claude-code`, `@openai/codex@0.105.0`, and `opencode-ai` on `PATH`):

```sh
make porffor-deps
make dist UI= CC=clang CXX=clang++
TP_PREFIX=/tmp/paseo-install ./dist/tp-linux-x64 install dist/paseo-tp-linux-x64
bun scripts/upstream-paseo-tests.ts \
  --cli "$(readlink -f /tmp/paseo-install/bin/paseo-tp)" \
  --concurrency 2 \
  --badge-out docs/badges/upstream-paseo-tests.json \
  --summary-out /tmp/upstream-paseo-summary.json
```

## Porffor alpha 30

2026-12-28. The pin moved from alpha 28 to alpha 30 (`ec1cba0`). Checked against unpatched alpha 30, 8 of 23 patches stayed and 3 are new (4,101 lines before, about 760 now).

| Patch | Verdict on alpha 30 |
| --- | --- |
| `01`, `04`, `05`, `06`, `10` | Kept: their checks fail without them. |
| `08` | Kept for release builds: OpenSSL 3.0 and libuv 1.48, which alpha 30 lacks. |
| `11` | Kept, rewritten: the alpha 28 version crashed `http.createServer` through an import cycle. |
| `13` | Kept, two lines: Porffor now watches files through libuv but does not wake for unreferenced watchers. |
| `26` | New: `node:ffi` used the BigInt layout from before alpha 30. BigInts in calls with five or more arguments became `0`, which broke SQLite. |
| `27` | New: Porffor now enforces `maxBuffer` but rejected an explicit `undefined` (no limit in Node). Paseo's short commands failed, so OpenCode 2 was taken for version 1. |
| `28` | New, also needed on alpha 28: the collector freed values held only by the closure of an unstarted generator. While writing state files the daemon crashed or could save another object's data. v0.22.4-10 and older have this fault. |
| `02`, `07`, `09`, `24` | Dropped: their checks pass without them. |
| `14` | Dropped: about 379,000 concurrent WebSocket upgrades without a failure. |
| `03` | Dropped: a build that aborts on the out-of-bounds scan it guarded against ran the browser suite. |
| `12`, `15` to `22` | Dropped: no measurable loss below except CLI startup. Alpha 30 has its own call table, lazy root certificates and single-pass `JSON.stringify`. |

v0.22.4-10 against alpha 30 before patch `27`, alternating, best of three rounds, busy
machine:

| Metric | v0.22.4-10 | Alpha 30 |
| --- | --- | --- |
| Daemon start, CPU | 510 ms | 310 ms |
| Daemon start, wall | 629 ms | 511 ms |
| Idle CPU over 4 s | 30 ms | 10 ms |
| `daemon status` with no daemon, CPU | 25 ms | 18 ms |
| `--version`, CPU | 3.1 ms | 5.2 ms |
| `--help`, CPU | 5.4 ms | 7.4 ms |
| Idle worker, private memory | 88 MB | 81 MB |
| Process tree, resident | 156 MB | 181 MB (the difference is mapped program code) |
| CPU per request round, 5,000 agents | 81 ms | 83 ms |

Without patch `16`, hosts with libuv older than 1.53 start child processes with `fork`,
not `posix_spawn`. Large chunked HTTP responses (patch `20`) were not measured.

Worker memory under one load (agents, plugins, Git requests at a fixed pace) on a copy of real state,
excluding the first five minutes. About 10% of operations return errors on all three:

| Build | Run | Operations | Mean RSS, first half | Second half | At the end |
| --- | --- | --- | --- | --- | --- |
| Alpha 28 | 148 min | 47,771 | 628 MB | 906 MB | 1,008 MB |
| Alpha 30 | 151 min | 54,115 | 333 MB | 301 MB | 322 MB |
| Node.js | 151 min | 63,866 | 420 MB | 413 MB | 453 MB |

Browser suite: all eight shards ran without a crash; 70 of about 1,480 tests failed.
Rerun with OpenCode 1 and longer limits, these still failed:

- Six, as on Node.js: `agent-consecutive-turns` (three), `composer-autocomplete:956`,
  `new-workspace-isolation-memory:49` and `plugin-theme:98`.
- `plugin-management:424` expects the "Allow plugin" dialog after a second install. A
  compiled plugin starts sooner, so the dialog covers the button.
- Tests that install a plugin with server code: the first compile exceeds their 10 s assertion limit.

## External plugins without Node.js

2026-12-28. The package ships Paseo's plugin compiler and Porffor, both compiled by Porffor,
with `esbuild` and the plugin SDK sources (`plugin-runtime/`, 73 MB). The daemon bundles a
plugin's server code and compiles it to an executable in `<PASEO_HOME>/native-plugins`, keyed
by bundle and compiler revision, one build at a time. This needs `clang` and the headers of the libraries Porffor
links. Client-only plugins need no compile.

At startup the daemon waits 15 s for optional plugins, then accepts clients;
`paseo-tp plugin ls` shows the rest as failed with "Plugin is still starting" until they run.
Required plugins, schedules and resumed agents still wait. With an empty cache and seven
plugins the first client connected after 15.9 s.

Seven real plugins, with `node`, `npm`, `bun` and `deno` blocked:

| Metric | Result |
| --- | --- |
| Loaded and running | 7 of 7; calls to four of them returned valid results |
| First load of a plugin with server code | 55 to 63 s with 16 jobs, longer on a busy machine |
| Restart with cached plugins | 1 to 3 s |
| Memory per plugin process | 22 to 58 MB (about 115 MB in Node.js) |
| Peak compiler memory | 1.35 GB |

A compiled plugin cannot start a worker from a string (`new Worker(code, { eval: true })`) or
import a module by a run-time path. `better-paseo` does both: it loads, but shows code
without highlighting and cannot mark agents read.

Local-folder installs share the 5-minute client timeout of other sources (was 60 s); the daemon finishes even if older clients time out. `plugin enable` keeps 60 s: it
compiles only if Paseo or the plugin changed while disabled.

## v0.22.4-5–v0.22.4-8 performance updates

2026-12-25. Alternating comparisons with `v0.22.4-3` and Node `v24.22.3`, p50 unless marked.
[performance.md](../performance/performance.md#paseo-v0224-8) has the quiet-host comparison of `v0.22.4-8`,
the 12-decade sweeps and the physical floor.

| Metric | `v0.22.4-3` | `-5` | `-6` | `-7` (quiet host) | Node |
| --- | ---: | ---: | ---: | ---: | ---: |
| CLI `--version` | 55.8 ms | 27.3 ms | 28.0 ms | 12.20 ms | 112.6 ms (`-6` run) |
| `daemon status`, running | 164.6 ms | 78.6 ms | | | |
| Daemon cold start | 1,714 ms | 12,095 ms | 1,570 ms | 1,243.7 ms | 6,799 ms (`-6` run) |
| Idle CPU, 10 s | 30 ms | 10 ms | | | |
| End RSS (PSS) | | | 225 (218) MB | 191.3 MB | 605 (448) MB |
| `GET /` HTML | 1.82 ms | 0.52 ms | | | 0.95 ms |
| Brotli 2.52 MB | 8.57 ms | 1.74 ms | 4.75 ms | 1.51 ms | |
| Brotli, CPU per 100 requests | 910 ms | 90 ms | 160 ms | | 3,050 ms (`-6` run: 2,380 ms) |
| Git `checkoutDiff` (500 files, 50 modified) | 669.3 ms | 211.4 ms | 188.6 ms | 54.30 ms | 502 ms |
| `checkoutStatus` | 22.7 ms | 19.1 ms | 11.98 ms | 15.02 ms | |
| WS `getDaemonStatus` burst (c=16), p95 | 90.5 ms | 15.7 ms | 21.0 ms, 1,470 rps | 1,373 rps | |

**`v0.22.4-5`** has Porffor patches `15`–`18`, `--compress-data` and Paseo `f5a8be239`.

- HTML: 3.53× rps and 7.5× less CPU than `-3`.
- `DT_RELR` shrank `paseo-worker` `.rela.dyn` from `2.19 MB` to `288 B` (+ `12 KB`
  `.relr.dyn`, 178× smaller); `--compress-data` cut `.text` of `paseo` `35.30 → 32.47 MB`
  and `paseo-daemon` `7.09 → 6.37 MB`.
- Its cold-start regression left CPU unchanged. Reporting the real `process.versions.uv` (`1.48.0`, patch `16`) tripped the `uv >= 1.53.0`
  check in `packages/server/src/process-launcher/internal/platform-policy.ts`, switching the
  launcher from `"direct"` to `"proxy"` and recursively spawning `paseo-worker -e ...` until
  a 10 s `ETIMEDOUT`.

**`v0.22.4-6`** adds:

- **Cold-start fix (`931c6e936`)**: `resolveProcessLauncherMode` in `platform-policy.ts`
  returns `"direct"` when `process.versions.v8 === "0.0.0"`: native binaries
  use `posix_spawn` and cannot execute `process.execPath -e`. No recursive spawns or `ETIMEDOUT` remained.
- **Round-2 Paseo optimizations (`f5a952a45`)**: zero-Commander argv subcommand selection
  (7–14× faster `createCliForArgv`), request-scoped `git-metadata` deduplication and
  parallelism (`checkoutStatus` 1.19–1.83× faster), WS RPC fast paths (`getDaemonStatus`
  burst `+29.5%`, `fetchAgents` `+16.1%`, single-socket delivery, forwarded `frameBytes`).
- **Porffor patches `19`–`20`**: single-pass C `JSON.stringify` (`19`: 89 KB diff
  `2,533 → 373 µs`, 1.19× faster than Node 24, 3 parity fixes) and
  `sendmsg` scatter-gather for `>= 16 KB` chunked HTTP writes (`20`: `-46.4%`
  write syscalls).

Against Node, `-6` was `2.88×` faster on `checkoutStatus`, `2.92×` on `checkoutDiff` and `3.20×` on the WS burst.

**`v0.22.4-7`** adds:

- **Build flags & Porffor patch `21`** (`Makefile`,
  `patches/porffor/21-compiler-cold-unit-size-and-lazy-init.patch`): uncompressed `-Oz` for
  `paseo`, `paseo-terminal-worker`, `paseo-speech-worker` and `tp`,
  uncompressed `-Os` for `paseo-daemon`, `-O2 --compress-data` for `paseo-worker`.
  Patch `21` builds cold units at `-Oz`, decodes LZ4 straight into `MEM`
  (`porf_data_init()` `43.4 → 23.3 ms`, `-50%` minor faults) and drops `-631` CLI /
  `-825` worker declaration-only `#mod_*` stubs. The 5 binaries
  fell `141.75 → 131.93 MB` (`-6.9%`); CLI `--version` reached a `13.84 ms`
  median (`n=10`).
- **Daemon boot overlap & `checkoutDiff` pipeline (`744d20b2f`)**: the terminal worker launches
  during daemon assembly, HTTP listen and parallel loading of 21 plugins
  (deterministic publish order). `checkoutDiff` bundles tracked git queries into
  `--raw --numstat --no-abbrev -z --patch`, overlaps untracked/index work (`7 → 4`
  git spawns), preloads worktree highlights and keeps a parser-keyed LRU
  highlight cache (`256` entries / `2M` chars). On Node: daemon boot
  `2,867.3 → 2,049.0 ms` (`createPaseoDaemon` `648.1 → 207.0 ms`), `checkoutDiff`
  `144.5 → 48.2 ms`, byte-identical JSON.
- **Lazy-loaded daemon boot modules (`b2a4ba8d2`)**: `@getpaseo/highlight` (`69 → 0`),
  `@getpaseo/client` (`52 → 0`), `@modelcontextprotocol/*` (`97 → 0`) and
  `@agentclientprotocol/sdk` (`12 → 0`) load behind cached static-specifier dynamic imports. On
  Node, a cold `bootstrap.js` import fell `2,060 → 1,732` modules,
  `3,165.9 → 2,131.2 ms` and `270.8 → 201.6 MB` RSS (delta
  `227.1 → 158.2 MB`).

Quiet-host `-7` against Node: `--version` `8.13×`, `--help` `15.70 ms` (`6.06×`), `ls --json`
`26.97 ms` (`6.04×`); cold start `4.71×`, `6.41×` less CPU; idle RSS
`162.6 MB` (`2.92×` smaller), end RSS `3.14×` smaller; Brotli serial `5.92×`, `20.3×` less CPU, and
`c=8` `260.9 rps` (`627 MB/s`, `2.77×`); WS connect `8.19 ms` cold / `4.38 ms` warm
(`1.85×`/`1.68×`); `checkoutStatus` `1.45×`; `checkoutDiff` `8.89×` (`12.50×` `v0.22.4-3`).

**`v0.22.4-8`** adds:

- **Porffor patch `22` & patch `21` Zod v4 `-O2` fix (`d7bdb34`)**: defers `uv_default_loop()`,
  non-eager runtime globals and `Intl` (`I$init()`), and drops hoisted-const lazy module
  stubs (`--version` `9.29 ms` median / `8.15 ms` min, `--help` `12.32 ms`, `-29` syscalls,
  `0` `io_uring_setup` / `epoll_create1`). Patch `21` no longer builds hot
  `zod/v4/core` and `zod/v4/classic` at `-Oz`, keeping inbound WS validation at `-O2`.
- **Round-4 daemon boot & SQLite startup (`maci0/paseo@f148411b0`)**: defers `464` more
  boot modules (`1,732 → 1,268`: `undici`, `ajv`, `qrcode`, `markdown-it`, `node-pty`,
  `voice`, `terminal`); fresh `openDaemonDatabase` `-22.4%`, warm `Agent storage
  initialized` `-43.3%`; keeps SQLite's on-thread WAL checkpoint under Porffor (no
  doomed eval-worker spawn or CI-path warning); reuses one read buffer in
  `preparePorfforTerminalWorkerRuntime`, skips unchanged writes in `opencode/bridge`,
  and launches the terminal worker earlier, during daemon keypair loading.

Isolated release checks, all passed:

- All of `-6` to `-8`: 8/8 CLI replay, daemon/builtins/terminal restart, 100/100 `10×10` CLI bursts, 600/600 TCP+Unix WS bursts.
- `-6` and `-8`: headless Chrome/Playwright web UI (`GET /` 200, 0 page/console/HTTP errors, persistent `/ws`,
  live terminal prompt), for `-6` in parity with Node.
- `-7` and `-8`: web UI, `/mcp` and `/_internal/mcp/agents` parity, 15/15 `agent logs
  --follow` `EPIPE`, `GIT_LITERAL_PATHSPECS=1` diffs (`-7`: 6/6), interrupted terminal-worker copy recovery.
- `-7`: 3/3 concurrent terminals across restart, 0 launcher/import warnings.
- `-8`: archive and `tp-linux-x64` SHA-256 and install, `strace`, daemon log audit (5 files / 4,288 lines without
  WAL-checkpointer, `/home/runner/work/`, launcher or lazy-import errors).

## Single-submodule unification

2026-12-25. One `paseo` submodule tracks `maci0/paseo`
(`0.22.4-bun`, pinned at `c0eccaaa281b7118cf1e9e1b74e6c5603a8a390c`), the branch
of `maci0/paseo-bun`. Porffor runtime changes live there,
gated on `process.versions.v8 === "0.0.0"`, replacing `work/paseo` and
`patches/porffor-paseo/`. Only `patches/porffor/` and `patches/porffor-node-modules/`
remain here.

## Paseo v0.22.4 rebase

2026-12-24. The earlier dual-submodule layout pinned `c0accf5796c054f3c5a7efb20db2e85ea9af049e`, 647
upstream commits after v0.20.1. The source patch had two layers:

- **Porffor changes** (36 files), merged by hand.
- **Shared performance changes** from Paseo Bun `0.22.4-bun.2` at
  `99b3d4dbbea09e858c3a67832aebf849bd9c7e87`, for the files the v0.20.1 patch
  changed plus helpers they now import. Newer Bun optimisations in these files grew the patch from 16,000 to about 43,000 added lines.
  Bun AOT, desktop packaging, latency probes, and newer file explorer and
  session store changes stayed out.

The release needed:

- `mistral-vibe-provider` in the native plugin registry (21 built-ins).
- Upstream's validator generator now deduplicates and initialises lazily. It runs once
  per batch of 24, giving 13 modules of at most 608 KB without run-time code
  generation, and exports the type the index module has to name.
- `make porffor-deps` passes `--allow-remote=root`, since npm 12 refuses upstream's `zod-aot` tarball URL by
  default. The lockfile hash still applies.
- Edits to seven files gone upstream were dropped: the old sidebar, agent list and sessions screens, with tests.

Verified under Node 26 against untouched v0.22.4 on the same host: typecheck of every patched package, lint and format of all
353 changed source files, and the unit tests beside them. Client and app tests pass. On the server, 49 of 65 files
passed at first; the other 16 were rerun on both trees. Nothing fails only here. The same four tests fail on both: one in `bootstrap.smoke`, two in
`plugins/builtin`, one in `workspace-directory`. Four files (`plugins/compiler`,
`plugins/runtime`, `checkout-git`, `directory-suggestions`) hit the 15-minute limit
on both, with every completed test passing (one case on a longer
retry). One protocol test running `tsc` exceeds its fixed 30 s limit on both on
this loaded host.

### Native verification

Porffor moved to alpha 28 (`728a70c`) the same day. Linux x64 `-O2` binaries passed, without Node on the daemon's path:

- the eight recorded CLI cases;
- `porffor-daemon-check.py --builtins --terminal-restart`, twice: start, status, agent
  and provider listing, all built-in plugins, a terminal kept across a restart,
  shutdown;
- PTY, bcrypt, terminal wire, SQLite, signal, stream, regular expression and Silero
  VAD checks;
- Paseo's stale-lock, ephemeral-port and Cursor tests through the native CLI.

Smoke checks also pass on Ubuntu 24.04 with OpenSSL 3.0.13 and libuv 1.48.

Paseo v0.22 connects the local CLI through a private Unix socket and hands accepted
sockets to its HTTP server with `emit("connection")`. Porffor's uWebSockets-based server
ignores that, so every local command timed out. On Porffor the socket
now has its own HTTP server, which forwards requests and upgrades; directory and
socket permissions and the readiness check are unchanged.

Known gap: SQLite's checkpoint worker runs from a source string, which Porffor cannot
do, so Paseo checkpoints on the daemon thread (logging a warning until `v0.22.4-8`).

The installed release archive on the development host:

| Check | Result |
| --- | --- |
| Full CLI suite | 50 of 52 pass. `44-usage` installs an external plugin; `46-daemon-terminal-worker-upgrade` cannot find `node-pty` in its own npm install. Both also fail on Node here, `44-usage` for a different reason. |
| Browser app, 37 Playwright spec files | 352 tests pass, most run before the last two fixes below (validator, Claude command); five files were rerun after. Four fail because they install an external plugin. One redraw-rate test fails about one run in three, on Node too. Two skip; three did not run after a failure. |
| Claude (Haiku) | Run, follow-up, tool use, permission allow and deny, stop, resume after a restart, `--output-schema`, a `["node", "cli.js"]` command. |
| OpenCode | Run and follow-up. |
| Codex | Starts and reports provider errors. No completed turn: account at its usage limit. |
| Relay | Paseo's end-to-end test against a local relay, 2 of 2. |
| Speech | Piper to Whisper round trip. |

They found five native faults, fixed in the Paseo patch:

- File and folder search returned nothing: its worker runs from a source string.
  The daemon's own thread pool now does it; each stuck call holds one thread.
- `paseo run --output-schema` failed: ajv generates code. Porffor builds use an
  interpreting validator, tested against ajv. OpenCode structured output and MCP clients
  use it too, not run natively.
- `agent logs --follow` and `agent attach` did not stop when their reader closed stdout.
- A Claude command of `node` or `bun` made the worker launch itself.
- Installing an external plugin started a second daemon in the same home. It then failed
  with an error that only built-in plugins are supported.

The [release workflow](https://github.com/maci0/turbopaseo/actions/runs/51597967634)
passes on Ubuntu 24.04, after compiler patch 08 covered OpenSSL 3.0 and libuv 1.48 (Porffor's TLS and UDP code needed
OpenSSL 3.3 and libuv 1.49).

Three faults of the published v0.22.4 archive, fixed in v0.22.4-1:

- `fs.watch` re-read every watched folder 20 times a second: about a full core with a 693-folder
  repository open. With 1,063 folders, watcher setup
  timed out and Paseo fell back to slower polling. Patch 13 uses libuv;
  recursive watches (Paseo on macOS and Windows) still poll.
- The Paseo patch had dropped the removal of an interrupted terminal-worker copy, which
  could stop new terminals from starting.
- With `GIT_LITERAL_PATHSPECS` in the daemon's environment, diffs of committed
  files were empty.

Side-by-side checks of `v0.22.4-1` and `@getpaseo/cli@0.22.4` confirmed those
fixes and matched on CLI help (35 top-level, 28 subcommands), replay cases, config,
daemon lifecycle/signals, password auth, owner Unix socket HTTP/WS, built-in plugins
(21/21), external-plugin rejection, `EPIPE`, git status/diff/commit/branch, `fs.watch`
(0.00% idle CPU on 930 dirs), terminals across restart, HTTP/WS/Brotli assets,
`directory_suggestions_request`, SQLite persistence, speech worker shutdown and `tp`.
`v0.22.4-2` fixes subschema `$id`, `$anchor` and relative `$ref` resolution in `json-schema-validator.ts`
(79/79 assertions match `ajv`). Deeper parity tests (git
binary/large/rename/delete/empty repo, WS multi-client/ping/128 KB payload, HTTP methods
and path traversal, 20× malformed HTTP FD-leak check, 12-level/unicode/1050-file search,
speech VAD PCM frames, 40× soak, projects, `worktree-include`, schedules, scripts,
file download tokens, MCP endpoints, mock agent lifecycle, concurrent CLI bursts,
headless Chrome web UI) found two Porffor bugs, fixed for `v0.22.4-3`:

- Concurrent HTTP→WS upgrades could close newly accepted sockets with `1006`/`EPIPE`:
  `porf_uws_detach` called `dup()` and closed `orig_fd` while libuv deferred
  `EPOLL_CTL_DEL`, leaving a zombie epoll entry. Patch 14 deletes `orig_fd` from epoll
  before closing and recycles `conn` after `us_socket_close` (`1800/1800` TCP and Unix bursts
  pass).
- `agent logs --follow` hung when stdout closed after prior output: under glibc `_IOLBF`,
  `fwrite` could return `n` after `write(1, ...)` failed with `EPIPE` while `fflush`
  returned `0`. Patch 07 flushes stdio, then uses `write(2)`, so `EPIPE` always
  reaches `'error'` listeners (`20/20` first and subsequent writes).

Remaining differences: malformed HTTP requests hang under uWebSockets instead
of returning `400 Bad Request` (no FD leak); CLI errors lack JS stack traces and have
shorter `JSON.parse` text.

[ugit](https://github.com/maci0/ugit) 0.5.0 cannot replace git under Paseo yet. Commits can
silently omit edits ([#1](https://github.com/maci0/ugit/issues/1)) or remove submodules
([#15](https://github.com/maci0/ugit/issues/15)). Its issues 1 to 27 cover
differences its docs do not list.

Not checked: Copilot, Pi and Gemini (not installed here) and the scheduled
Porffor update workflow.

To run Paseo's browser tests against a native daemon, set `PASEO_TEST_DAEMON` to the
absolute path of `paseo-daemon`.

### Suite and real-state verification

2026-12-27 and 28: Paseo's suites against `paseo-daemon` and `paseo` on the
development host. The CLI and lifecycle suites, browser shard 8 and the last reruns
used the final binaries; shards 1 to 7 predate the last plugin SDK fixes
(ACP JSON values, usage above 100%).

| Check | Result |
| --- | --- |
| Browser app, all 8 shards | 1,498 tests: 1,481 pass (29 on a rerun), 15 skip, 2 fail. |
| CLI suite | 51 of 52 pass. |
| Daemon lifecycle suite | 19 pass, 1 skips. |
| Copy of a real state folder, 190 active agents | Same plugins, agents, history, workspaces, timelines and search results as Node. Startup 4.6 s (Node: 22.8 s), memory 1.3 to 1.6 GB (Node: 1.6 to 1.8 GB). Eight agents resumed; the daemon stopped cleanly. No network, own process namespace, rest of the disk read-only. |

The two browser failures are frame-timing tests (`running-indicators`,
`agent-timeline-scroll-smoothness`) that also fail here with unmodified Paseo on Node. The CLI
failure, `15-provider`, passes once OpenCode has downloaded its plugin packages, which in a new home exceeds
the test's 60 s limit on Node too.

Faults found in the fork, fixed in `0.22.4-bun`:

- The daemon exited when Git failed in a deleted workspace, or when a Claude query was
  returned from an async function.
- Workspace tabs painted a frame after the chat, the composer missed some caret moves, hovered
  timestamps had the wrong color, and usage above a quota showed as 100%.
- `daemon pair`, `daemon set-password`, onboarding and `hub` failed on a `readline` import
  cycle (compiler patch 24).

External plugins ran in a Node.js 22+ process from `PATH` until [alpha 30](#external-plugins-without-nodejs).

Not covered natively: unit tests and helpers that run the daemon in their own process,
22 specs needing provider accounts, and the desktop, mobile, Windows and macOS suites.

To repeat the browser tests, use a temporary `HOME`, a short `TMPDIR` outside any Git
repository, `opencode-ai` 1.x and both Playwright Chromium builds.

## Paseo v0.20.1 rebase

Both submodules pin `ccec0727196aa4790a681349656ac01bdd51100e`.
The Porffor and performance patches apply cleanly, including shared changes from
[Paseo Bun revision 27](https://github.com/maci0/paseo-bun/tree/f256a32) at
`fcf43fb0787ef0f3ff2a0d39d7afc39a280f021f`. The terminal frame decoder buffers
incrementally with the V8-compatible codec.

## Paseo v0.20.0 rebase

The port pinned `9859141ab5edeee07ab516303b527d9da64e7d6a`. Its patch
keeps the new upstream provider, authentication and daemon APIs and drops the
scriptc fork's compatibility edits. The native registry covers all 20
built-ins.

Verified: the patch applies to a pristine checkout; server and CLI
typechecks and 40 focused protocol, authentication and terminal runtime
tests; the native CLI and supervisor link, and the CLI matches all
eight recorded Node cases; Porffor generates C for the complete daemon
worker; twelve tests of the V8 binary codec, which the terminal worker uses on Porffor, against Node's serializer.
The v0.20.0 Node client authenticated with the native terminal worker, created
a shell, captured its output and shut it down. A full native daemon
lifecycle and suite run remained open.

Checks, after building the installed binaries:

- `make porffor-parity-check` compares CLI transcripts with Node, exercises terminal retention and
  shutdown without Node on the daemon's path, and runs the
  upstream ephemeral-port and Cursor ACP fixtures through the native CLI.
  `PORFFOR_TEST_CLI` selects another installed candidate.
- `make porffor-cli-suite` runs the upstream local CLI suite, forwarding the installed executable to the shared CLI and
  daemon helpers. Tests that build their own installation or process
  fixture still use it. For the Node baseline, run the suite without
  `PASEO_TEST_CLI`.
- `make porffor-speech-check`, after the worker build, creates a Silero
  session, sends PCM over IPC, closes it and checks worker shutdown.
  With `PORFFOR_SPEECH_MODELS` set to the installed models directory, it also synthesizes
  speech with Piper Alba and transcribes it with Whisper Tiny English. Both
  passed with test process and staged Linux speech worker native, and exposed
  `mkdtemp` returning NUL bytes instead of the directory (fixed by a compiler patch).
- `make porffor-sqlite-check` verifies bindings,
  transactions, iteration and persistent read-only reopen. Paseo's
  database layer also passed a real migration, write, close and reopen.

On Linux, the build links a Porffor speech worker, packages the Sherpa C
API and ONNX Runtime beside it, and reuses Paseo's speech worker messages.

The Linux archive uses the Web UI of the checksum-pinned upstream
v0.20.0 server release, extracted beside the daemon by `make porffor-web-ui`.
For a local build, run Paseo's
`npm run build:daemon-web-ui` and set `PORFFOR_WEB_UI_DIR` to its
`packages/server/dist/server/web-ui`.

Linux programs are static: [static-libs.sh](../../scripts/static-libs.sh) builds their libraries from
[pinned sources](../../native/static/sources.sha256) and Zig links them with musl. The speech worker
links glibc, the only target of the sherpa-onnx and ONNX Runtime archives.
Static programs cannot load libraries, so patch `32` lets `node:ffi` call the functions listed in
[native/static](../../native/static): SQLite, PTY and speech. Add any new
`node:ffi` function there. Porffor's synchronous `node:sqlite` uses that SQLite on Linux and the system's
elsewhere.

libuv is patched for the same reason: without
[libuv-spawn-chdir.patch](../../native/static/libuv-spawn-chdir.patch), child processes with a working directory start
with `fork`.

Patch `35` marks large heaps in a forked child on Linux; macOS and Windows still stop for it.
[Figures and limits](../performance/performance.md#daemon-latency-with-a-large-heap).

## Record and replay

Use the same Paseo commit and lockfile for the Node baseline and
the Porffor build ([build instructions](../../README.md#porffor-port)). Record with the
built Node CLI, replay with the Porffor binary itself.

```sh
set -e
make porffor-deps
make porffor-cli
(cd paseo && npm run build --workspace=@getpaseo/cli)
recording=$(mktemp)
trap 'rm -f "$recording"' EXIT
python3 scripts/porffor-replay.py record "$recording" paseo/packages/cli/bin/paseo
python3 scripts/porffor-replay.py replay "$recording" builds/porffor/paseo-tp
```

Each run starts with an empty temporary home. The replay compares exit
status, stdout and stderr bytes, and presence and contents of
`config.json` after each case, normalizing only the home path, and fails if
any case differs. Record again only when the pinned baseline changes, and review
differences before accepting them.

## v0.15.4 evidence and completion

| Behavior | Evidence |
| --- | --- |
| CLI startup and discovery | Passed Paseo's foundation test; matched recorded version, help, daemon help and unknown-command cases. |
| Local config and daemon absence | Matched recorded daemon status and config set, get and unset, including config writes. |
| Installer | Native `tp` passed an isolated local archive install, status, launch and removal. |
| Daemon lifecycle | Native CLI and supervisor started the real worker, served status and listing requests, restarted the worker and shut down cleanly. A rebuilt CLI with a worker selectively relinked with the bcrypt fix passed upstream password-protected status. |
| Terminals and built-in plugins | A terminal kept real shell output across a worker restart. All 13 built-in plugins loaded in the installed daemon check. |
| Provider execution, external plugins, relay and speech | Native parity was open. |

Extend the recordings as components become usable: CLI
results, protocol responses and persisted state from isolated daemon sessions.
Use local fixtures for external side effects and capture what they receive.
Cover successes and intentional errors, and link each covered
behavior to its recorded case or upstream test.

The completion gate:

- a clean replay, the full pinned Paseo suite, and
  end-to-end tests of the shipped native CLI and daemon that verify they use those artifacts;
- zero runtime fallbacks to Node or scriptc, and zero stubs.

`npm test` in `paseo` gives the baseline. For a focused check, run
`python3 scripts/porffor-daemon-check.py /path/to/installed/paseo-tp`: in
an isolated home it checks readiness, status, agent and provider
listing, and shutdown. `--terminal-restart` also verifies that a shell's
output survives a worker restart. The
default-built CLI matched the eight initial recordings, and a changed
recording made the replay exit with status 1. The full suite had not
passed with Porffor.

The first Node CLI unit run on the pinned tree gave 358 passes, 18
failures and one skip. Fixes to command classification and endpoint description
brought their two suites to 26/26. Daemon lifecycle timeouts and plugin scaffold failures in the CLI-only
dependency install still needed a full workspace rerun.

## Native build and packaging constraints

Log of the v0.15.4 port, in order. Later sections above supersede its open points.

**Validators.** The first worker build was killed at the 16 GiB memory
limit while compiling C. The validator generator now emits batches of 24, keeping export names and dispatch table; in the
CLI C output the largest validator unit fell from roughly 70 MiB to
16 MiB (translation-unit size, not worker memory). They passed all 879 protocol tests under Node with
`npm test --workspace=@getpaseo/protocol -- --maxWorkers=1 --testTimeout=15000`, serial because of cold imports beside the native
compiler.

**Layout.** Worker launch, executable-relative assets and isolated archive tests follow
[paseo-bun](https://github.com/maci0/paseo-bun/blob/main/docs/bun.md) and the public
[dsh-bun](https://github.com/evinelias/dsh-bun), which replaces
incompatible addons at the FFI boundary and keeps Node-compatible APIs. This port uses separate executables.
Porffor's pinned runtime lacks Node-API addon loading and accepts only
compile-time-known code in `node:vm`, so parity needs
explicit coverage of PTY I/O, resize, shutdown and the installed
plugin lifecycle.

**First link.** The split worker linked on Linux x64 in 17 minutes 14 seconds
(`-O0 --compress-data`, one to four C compiler processes). From a fresh directory and isolated home, `paseo daemon
run` saved the listen setting and started supervisor and worker, which exited
with status 1 because its computed `require("undici")`
targets an unlinked package.

**Undici.** Porffor's built-in compatibility module stores dispatcher options without applying them to fetch. The
real package, imported by entry path, linked but
failed with `ReferenceError: MessagePort is not defined`. The
network patch removes the computed load: on Porffor the
fetch hook uses Paseo's CONNECT proxy agent and bypass
rules; Node keeps the Undici dispatcher. A
native probe passed a loopback fetch and saw the expected CONNECT
at a local proxy. All 22 Paseo network tests (Node) and
the daemon typecheck passed.

**Terminals.** A sibling executable uses the existing
`forkpty` shim through Porffor FFI and Paseo's authenticated socket and frame protocol. On Unix a native thread wakes the event
loop through a pipe; the JavaScript thread reads
batches 10 ms apart while output continues. Windows polls every 10 ms.
Vendored xterm sources replace the browser-oriented npm bundles,
one of which crashed during native initialization.
`make porffor-pty-check` exercises shell, input, output,
resize and exit. The detached worker also passed an
authenticated wire probe (create shell, capture output, shut down).
The launcher stages a versioned copy of the executable,
PTY library and shell integration under the Paseo home, with the
copy and pruning logic of the Node worker. Its eight copy
tests passed with the standard umask, and the wire
check passed from a staged copy with the original distribution moved aside.

**Initialization faults.** The collector read a closure environment past the allocation bounds,
and `RegExp.source` read and escaped UTF-16 patterns as bytes before
LinkifyIt recombined them. A closure scanner bounds guard
and a Unicode regex source fix passed the native LinkifyIt reproducer and a
Unicode regex round trip with regenerated builtins.

**Archive.** `make dist` builds a candidate with CLI,
supervisor, daemon worker, terminal worker, PTY library and runtime
assets. Generation, SHA-256 and the extracted CLI version passed; the version resolves
from metadata beside the executable.

**Startup.** The OpenCode bridge was looked up under the compiler checkout; the
port resolves it and its v2 files beside the
executable and routes built-in plugins to the static registry. Bootstrap then
initialized agent storage, registered the MCP route and bound the HTTP socket, but a TypeError after listening
prevented readiness: `node:perf_hooks` lacked `monitorEventLoopDelay`.
The compiler patch adds an unreferenced timer and a bounded delay histogram;
`make porffor-event-loop-delay-check` captures a deliberate
stall and verifies disable, reset and `process.uptime()`, which was also missing and now uses the monotonic clock.
A diagnostic relink without the metrics loaded all
13 plugins and served CLI status, agent and provider
listing.

**Signals.** POSIX `SIGTERM` killed the
supervisor because Porffor dispatched no process signal events.
The runtime patch queues libuv signal events for JavaScript. A
native probe confirmed SIGTERM delivery, removal of a once listener, and
natural exit when only a signal listener remains.

**Node baseline.** `npm test` hit its 15-minute limit in
the server unit suite, after reporting missing Expo
dependencies, SDK boundary failures and other client, protocol
and server failures.

**Installed checks.** The signal-aware supervisor with the diagnostic worker passed
startup, status, agent and provider listing
and clean shutdown; a separate CLI run wrote a marker
in a real PTY, restarted the worker and captured the marker from
the same terminal. The next full worker, with both metrics APIs and the versioned
launcher, passed the extended check with Node, Bun and scriptc absent from
`PATH`; its Linux x64 archive passed
checksum and contents checks.

**Lifecycle harness.** `PASEO_TEST_CLI` takes the absolute path of the native CLI. From `paseo/packages/cli`:

```sh
PASEO_TEST_CLI=/path/to/paseo-tp ../../node_modules/.bin/vitest run --maxWorkers=1 \
  src/commands/daemon/lifecycle.e2e.test.ts \
  -t 'removed flags|empty explicit selectors|local status uses the credential'
```

In the first run, removed flags and empty selectors passed; authenticated
local status hit its 60-second timeout
during a native worker build.

**bcrypt.** Porffor's numeric-salt overload
throws, so Paseo generates the salt explicitly at its
cost of 12 (all 13 Node authentication tests passed). The native probe verified a Node-generated low-cost hash, but
a cost-12 hash took over 35 seconds, or about eight per operation in a standalone `-O2` build; optimizing only
the bcrypt unit did not bring the
status test within its deadline. The hot loop now runs its Feistel rounds as native
32-bit operations; salt generation, work factor, password handling and
verification stay with bcryptjs. `make porffor-bcrypt-check`
passes cost-12 Node vectors for ASCII, Unicode and
embedded NUL, plus asynchronous verification of a generated hash.
Authentication then finished just after the CLI's 1.5-second handshake deadline, so
the Porffor status command allows five seconds for a password
handshake and keeps 1.5 seconds for the status RPC. The
upstream password-protected case passed; the worker accepted a correct and rejected an incorrect
password in a native agent-list request. Server and CLI typechecks passed.

**Final candidate.** It passed all three selected lifecycle
cases in one run and the extended terminal
restart and shutdown check with no Node, Bun or scriptc on `PATH`.
The Linux x64 archive, with the selectively relinked bcrypt worker, passed its checksum, and its extracted CLI reported
Paseo 0.15.4.
