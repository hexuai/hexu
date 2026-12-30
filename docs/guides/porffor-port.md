# Porting Paseo to Porffor

Follows Rust Anything's [workflow](https://github.com/erkamyaman/rust-anything/tree/9dde0cbec5d146f7d902fc3a61b66f96f15b92a1#how-it-works): record Paseo behavior, replay against Porffor AOT of the same pinned TypeScript tree, fix divergences (`app record`, `app replay`, `app lift`).

## Upstream Paseo test suite

[upstream-paseo-tests.ts](../../scripts/upstream-paseo-tests.ts) runs `paseo/packages/cli/tests/run-all.ts` against installed `paseo-tp` and updates the README badge ([upstream-paseo-tests.json](../badges/upstream-paseo-tests.json)); [paseo-upstream-tests.yml](../../.github/workflows/paseo-upstream-tests.yml) runs in CI.

Latest Linux x64 4-core Sortie VM (`paseo` `7894c54ff`, Paseo `0.23.0`, TurboPaseo `af4acb8`, `concurrency=2`): **36/38 pass (94.7%)**, **2 fail** (`15-provider`, `44-usage`), **0 runner-skipped**, **496.9 s**:
- `15-provider`: 1-7 pass; test 8 (`paseo provider models opencode --json`) times out @ 60 s downloading OpenCode packages in fresh `HOME`.
- `44-usage`: cold AOT `clang` server-plugin compile exceeds 300 s `plugin.directory.install.request` timeout on 4 cores.
- `36-daemon-status-windows-process-lookup`: Windows-only; prints skip and exits 0 on Linux (counted pass). `46-daemon-terminal-worker-upgrade`: skips `zsh` sub-check if absent.

Reproduce (`clang`, `libuv`/OpenSSL/brotli/zstd/zlib headers, `@anthropic-ai/claude-code`, `@openai/codex@0.105.0`, `opencode-ai` on `PATH`):

```sh
make porffor-deps && make dist UI= CC=clang CXX=clang++
TP_PREFIX=/tmp/paseo-install ./dist/tp-linux-x64 install dist/paseo-tp-linux-x64
bun scripts/upstream-paseo-tests.ts --cli "$(readlink -f /tmp/paseo-install/bin/paseo-tp)" \
  --concurrency 2 --badge-out docs/badges/upstream-paseo-tests.json --summary-out /tmp/upstream-paseo-summary.json
```

## Porffor alpha 30

2026-12-28. Alpha 28 → alpha 30 (`ec1cba0`): 8/23 patches kept + 3 new (~760 vs 4,101 lines):
- **Kept:** `01`, `04`, `05`, `06`, `10` (checks fail without); `08` (release builds: OpenSSL 3.0 / libuv 1.48); `11` (rewritten: the patch's alpha 28 version crashed `http.createServer` via import cycle); `13` (2 lines: Porffor now watches files via libuv but misses unreferenced watchers).
- **New:** `26` (fixes `node:ffi` BigInt layout breaking >=5-arg SQLite calls → 0); `27` (fixes rejecting explicit `maxBuffer: undefined`, which broke short cmds & misdetected OpenCode 2 as 1); `28` (also alpha 28: fixes GC freeing values held only by unstarted generator closures, crashing/corrupting state writes; affects <=v0.22.4-10).
- **Dropped:** `02`, `07`, `09`, `24` (checks pass); `14` (~379K concurrent WS upgrades, 0 fails); `03` (abort-on-OOB passed browser suite); `12`, `15`-`22` (alpha 30 includes own call table, lazy root certs, single-pass `JSON.stringify`; only CLI startup regressed; libuv <1.53 falls back to `fork` without `16`; chunked HTTP `20` unmeasured).

Alternating best-of-3, busy host (`v0.22.4-10` → alpha 30 pre-`27`, CPU unless marked): daemon start `510→310 ms` (wall `629→511 ms`); 4 s idle `30→10 ms`; stopped `status` `25→18 ms`; `--version` `3.1→5.2 ms`; `--help` `5.4→7.4 ms`; idle worker private `88→81 MB`; tree RSS `156→181 MB` (mapped code); 5K-agent round `81→83 ms`.

Real-state worker soak (fixed pace, ~10% error rate all, excl. 1st 5 min; run / ops / mean RSS 1st / 2nd half / end): Alpha 28 `148 min / 47,771 / 628 / 906 / 1,008 MB`; Alpha 30 `151 min / 54,115 / 333 / 301 / 322 MB`; Node `151 min / 63,866 / 420 / 413 / 453 MB`.

Browser suite (8 shards, 0 crashes): 70/~1,480 failed initially; rerun w/ OpenCode 1 & higher limits: 6 match Node (`agent-consecutive-turns` ×3, `composer-autocomplete:956`, `new-workspace-isolation-memory:49`, `plugin-theme:98`); `plugin-management:424` faster compiled plugin covers button with "Allow plugin" dialog; server-plugin install tests fail because first compile exceeds their 10 s limit.

## External plugins without Node.js

2026-12-28. Bundles Porffor-compiled plugin compiler + Porffor, `esbuild`, SDK (`plugin-runtime/`, 73 MB). Daemon compiles server plugins serially into `<PASEO_HOME>/native-plugins` keyed by bundle+compiler rev (needs `clang` + Porffor link headers; client-only skipped). Startup waits 15 s for optional plugins before accepting clients (`plugin ls` shows "Plugin is still starting"; required plugins/schedules/resumed agents still wait; with 7 uncached plugins the first client connected after 15.9 s).

7 real plugins (`node`/`npm`/`bun`/`deno` blocked): 7/7 loaded (4 queried valid), cold compile 55-63 s @ 16 jobs, cached restart 1-3 s, 22-58 MB/plugin (~115 MB Node), 1.35 GB peak compiler RAM. No `new Worker(code, { eval: true })` or runtime dynamic imports (`better-paseo` lacks highlighting & mark-read). Local-folder installs use 5-min client timeout (was 60 s; daemon finishes anyway); `plugin enable` keeps 60 s (recompiles only on Paseo/plugin changes).

## v0.22.4-5–v0.22.4-8 performance updates

2026-12-25. Alternating vs `v0.22.4-3` and Node `v24.22.3` (p50 unless noted). Full `-8` study: [performance.md](../performance/performance.md#paseo-v0224-8); patch details: [porffor-upstream.md](../research/porffor-upstream.md).

- **`-3` / `-5` / `-6` / `-7` (quiet) / Node:** `--version` `55.8 / 27.3 / 28.0 / 12.20 / 112.6 ms (-6)`; running `status` `164.6 / 78.6 ms`; cold start `1,714 / 12,095 / 1,570 / 1,243.7 / 6,799 ms (-6)`; 10 s idle `30 / 10 ms`; end RSS (PSS) `-6` `225 (218)`, `-7` `191.3`, Node `605 (448) MB`; HTML `1.82 / 0.52 / - / - / 0.95 ms`; Brotli 2.52 MB p50 `8.57 / 1.74 / 4.75 / 1.51 ms` & 100-req CPU `910 / 90 / 160 / - / 3,050 (-6: 2,380) ms`; `checkoutDiff` `669.3 / 211.4 / 188.6 / 54.30 / 502 ms`; `checkoutStatus` `22.7 / 19.1 / 11.98 / 15.02 ms`; WS `getDaemonStatus` `c=16` p95 `90.5 / 15.7 / 21.0 ms (1,470 rps) / 1,373 rps`.
- **`-5`** (patches `15`-`18`, `--compress-data`, `f5a8be239`): HTML 3.53× rps / 7.5× less CPU vs `-3`; `DT_RELR` cut worker `.rela.dyn` 178× (`2.19 MB→288 B` + `12 KB` `.relr.dyn`); `--compress-data` shrank `.text` (`paseo` `35.30→32.47`, `paseo-daemon` `7.09→6.37 MB`). Cold-start regression: real `uv 1.48.0` tripped `uv >= 1.53.0` in `platform-policy.ts`, switching `"direct"→"proxy"` and recursively spawning `paseo-worker -e` until 10 s `ETIMEDOUT`.
- **`-6`** (`931c6e936`, `f5a952a45`, patches `19`-`20`): `"direct"` when `v8 === "0.0.0"`; zero-Commander argv (7-14× `createCliForArgv`), request-scoped `git-metadata` dedup (`checkoutStatus` 1.19-1.83×), WS fast paths (`getDaemonStatus` +29.5%, `fetchAgents` +16.1%, single-socket, forwarded `frameBytes`); patches `19` (`1.19×` Node 24) & `20`. Vs Node: 2.88× `checkoutStatus`, 2.92× `checkoutDiff`, 3.20× WS burst.
- **`-7`** (patch `21`, `744d20b2f`, `b2a4ba8d2`): uncompressed `-Oz` (CLI/terminal/speech/`tp`), `-Os` (`paseo-daemon`), `-O2 --compress-data` (`paseo-worker`); 5 binaries `141.75→131.93 MB` (-6.9%), `--version` 13.84 ms (`n=10`); overlapped terminal launch + parallel 21-plugin load; bundled `checkoutDiff` (`--raw --numstat --no-abbrev -z --patch`, `7→4` git spawns, 256/2M-char highlight LRU; Node boot `2,867.3→2,049.0`, `createPaseoDaemon` `648.1→207.0`, `checkoutDiff` `144.5→48.2 ms`, byte-identical); lazy imports (`@getpaseo/highlight` 69, `client` 52, `@modelcontextprotocol/*` 97, `@agentclientprotocol/sdk` 12 → 0; Node `bootstrap.js` `2,060→1,732` mods, `3,165.9→2,131.2 ms`, `270.8→201.6 MB` RSS, delta `227.1→158.2 MB`). Quiet `-7` vs Node: `--version` 8.13×, `--help` 15.70 ms (6.06×), `ls --json` 26.97 ms (6.04×), start 4.71× (6.41× CPU), idle RSS 162.6 MB (2.92×), end RSS 3.14×, Brotli serial 5.92× (20.3× CPU) & `c=8` 260.9 rps (627 MB/s, 2.77×), WS connect 8.19/4.38 ms (1.85×/1.68×), `checkoutStatus` 1.45×, `checkoutDiff` 8.89× (12.50× `-3`).
- **`-8`** (`d7bdb34`, patch `22`, `maci0/paseo@f148411b0`): `zod/v4/{core,classic}` back at `-O2`; defers 464 boot mods (`1,732→1,268`: `undici`, `ajv`, `qrcode`, `markdown-it`, `node-pty`, `voice`, `terminal`); `openDaemonDatabase` -22.4%, warm `Agent storage initialized` -43.3%; on-thread SQLite WAL checkpoint; reused buffer in `preparePorfforTerminalWorkerRuntime`; skip unchanged `opencode/bridge` writes; terminal launch during keypair load.
- **Release checks (all passed):** `-6`..`-8`: 8/8 CLI replay, daemon/builtins/terminal restart, 100/100 `10×10` CLI bursts, 600/600 TCP+Unix WS; `-6`/`-8`: headless Chrome/Playwright web UI (0 errors, `/ws`, terminal; `-6` matched Node); `-7`/`-8`: `/mcp` + `/_internal/mcp/agents` parity, 15/15 `agent logs --follow` `EPIPE`, `GIT_LITERAL_PATHSPECS=1` (`-7`: 6/6), interrupted terminal copy recovery; `-7`: 3/3 concurrent terminals across restart; `-8`: SHA-256/install, `strace`, 5 log files (4,288 lines) clean.

## Single-submodule unification

2026-12-25. One `paseo` submodule tracks `maci0/paseo` (`0.22.4-bun`, pinned `c0eccaaa281b7118cf1e9e1b74e6c5603a8a390c`, from `maci0/paseo-bun`). Porffor edits live there gated on `process.versions.v8 === "0.0.0"`, replacing `work/paseo` and `patches/porffor-paseo/`; only `patches/porffor/` and `patches/porffor-node-modules/` stay here.

## Paseo v0.22.4 rebase

2026-12-24. Prior dual-submodule pin `c0accf5796c054f3c5a7efb20db2e85ea9af049e` (+647 commits over v0.20.1): 36 Porffor files + shared perf from Paseo Bun `0.22.4-bun.2` (`99b3d4dbbea09e858c3a67832aebf849bd9c7e87`; ~16K→~43K lines; Bun AOT/desktop/probes/newer explorer+store excluded). Added `mistral-vibe-provider` (21 built-ins); deduplicated lazy validator batches of 24 (13 mods <=608 KB); `--allow-remote=root` in `porffor-deps` for npm 12 `zod-aot` tarball (lockfile hash intact); dropped 7 removed upstream files. Node 26 parity vs untouched v0.22.4: typecheck, lint/format (353 files), client/app passed; server matched upstream on rerun (4 same fails: `bootstrap.smoke`, 2 `plugins/builtin`, `workspace-directory`; 4 hit 15-min cap on both with completed tests passing: `plugins/compiler`, `plugins/runtime`, `checkout-git`, `directory-suggestions`; 1 protocol `tsc` hit 30 s cap on both).

### Native verification

Alpha 28 (`728a70c`), Linux x64 `-O2` without Node on `PATH`: passed 8 CLI replays, `porffor-daemon-check.py --builtins --terminal-restart` (×2), PTY/bcrypt/terminal-wire/SQLite/signal/stream/regex/Silero-VAD, stale-lock/ephemeral-port/Cursor CLI tests, Ubuntu 24.04 OpenSSL 3.0.13 / libuv 1.48 via patch `08` ([run](https://github.com/maci0/turbopaseo/actions/runs/51597967634)). Local Unix socket uses own HTTP server forwarding requests/upgrades (uWebSockets ignores `emit("connection")`). SQLite checkpoints on the daemon thread (logged a warning until `v0.22.4-8`).

Installed v0.22.4 dev-host checks: CLI 50/52 (`44-usage`, `46-daemon-terminal-worker-upgrade` missing `node-pty`, both failed on Node); 37 Playwright specs: 352 pass (most predating the last 2 fixes; 5 files rerun after), 4 fail (external plugin), 1 redraw flaky ~1/3 on Node too, 2 skip, 3 unrun; Claude Haiku (run/follow-up/tools/allow-deny/stop/resume/`--output-schema`/`["node", "cli.js"]`), OpenCode (run/follow-up), Relay e2e 2/2, Piper→Whisper passed; Codex starts/reports quota error (no completed turn).

- **5 native fixes:** file/folder search moved to daemon thread pool (stuck calls hold thread); interpreting JSON Schema validator replaces ajv (`--output-schema`; also used by OpenCode/MCP, not run natively); `agent logs --follow`/`attach` stop on stdout close; `node`/`bun` Claude no longer self-spawns; external plugin install stops spawning 2nd daemon before erroring.
- **`-1`..`-3` fixes:** patch `13` replaced 20 Hz `fs.watch` polling (1 core on 693 dirs; timeout at 1,063; recursive macOS/Windows still poll); restored terminal-worker copy cleanup; fixed `GIT_LITERAL_PATHSPECS` empty diffs; matched `@getpaseo/cli@0.22.4` across 35 top-level / 28 subcommands, 21/21 built-ins, 0.00% idle CPU on 930 dirs, `directory_suggestions_request`, SQLite, speech, `tp`; `-2` fixed `$id`/`$anchor`/relative `$ref` in `json-schema-validator.ts` (79/79 vs `ajv`); `-3` patches `14` (1800/1800 WS bursts) & `07` (20/20 `EPIPE`). Remaining: malformed HTTP hangs under uWebSockets instead of `400 Bad Request` (no FD leak); CLI lacks JS stacks & shortens `JSON.parse` errors.
- **[ugit](https://github.com/maci0/ugit) 0.5.0:** not ready (omits edits [#1](https://github.com/maci0/ugit/issues/1), drops submodules [#15](https://github.com/maci0/ugit/issues/15); issues 1-27). Unchecked: Copilot, Pi, Gemini, scheduled Porffor workflow. Native browser tests: `PASEO_TEST_DAEMON=/abs/path/to/paseo-daemon`.

### Suite and real-state verification

2026-12-27/28 (shards 1-7 predate ACP JSON / >100% usage SDK fixes): Browser 8 shards 1,481/1,498 pass (29 rerun, 15 skip, 2 frame-timing fails matching Node: `running-indicators`, `agent-timeline-scroll-smoothness`); CLI 51/52 (`15-provider` 60 s OpenCode download on Node too); Lifecycle 19 pass, 1 skip; Real state (190 active agents, no net, PID ns, RO disk) matched Node, start 4.6 vs 22.8 s, RAM 1.3-1.6 vs 1.6-1.8 GB, 8 resumed. Fork fixes (`0.22.4-bun`): deleted-workspace Git / async Claude exits, tab paint lag, caret moves, hovered timestamp color, >100% clamping, patch `24` `readline` cycle. External plugins used Node 22+ until [alpha 30](#external-plugins-without-nodejs). Uncovered: in-process unit tests, 22 provider-account specs, desktop/mobile/Windows/macOS. Browser prereqs: temp `HOME`, short non-Git `TMPDIR`, `opencode-ai` 1.x, both Playwright Chromium builds.

## Paseo v0.20.1 rebase

Pinned `ccec0727196aa4790a681349656ac01bdd51100e` + [Paseo Bun r27](https://github.com/maci0/paseo-bun/tree/f256a32) (`fcf43fb0787ef0f3ff2a0d39d7afc39a280f021f`); incremental V8-compatible terminal frame decoder.

## Paseo v0.20.0 rebase

Pinned `9859141ab5edeee07ab516303b527d9da64e7d6a`; dropped scriptc edits; 20 built-ins. Verified clean apply, typechecks, 40 protocol/auth/terminal tests, 8 CLI replays, daemon C codegen, 12 V8 codec tests, Node client ↔ native terminal worker; a full native daemon lifecycle and suite run remained open.

Checks: `make porffor-parity-check` (`PORFFOR_TEST_CLI`), `make porffor-cli-suite` (`PASEO_TEST_CLI`; omit for Node baseline), `make porffor-speech-check` (Silero IPC; with `PORFFOR_SPEECH_MODELS`, Piper Alba → Whisper Tiny EN, caught `mkdtemp` NUL bug; Linux glibc speech worker for Sherpa/ONNX), `make porffor-sqlite-check` (bindings/tx/reopen). Web UI: `make porffor-web-ui` or `npm run build:daemon-web-ui` + `PORFFOR_WEB_UI_DIR=<paseo>/packages/server/dist/server/web-ui`.

Static Linux: [static-libs.sh](../../scripts/static-libs.sh) builds [pinned sources](../../native/static/sources.sha256) linked via Zig+musl (except glibc speech worker). Patch `32` exposes `node:ffi` symbols in [native/static](../../native/static/) (SQLite, PTY, speech; add new FFI there; sync `node:sqlite` uses it on Linux, system elsewhere). [libuv-spawn-chdir.patch](../../native/static/libuv-spawn-chdir.patch) avoids `fork` on `chdir`. Patch `35` forks large-heap marks on Linux (macOS/Windows stop-the-world; [figures](../performance/performance.md#daemon-latency-with-a-large-heap)).

## Record and replay

Same commit/lockfile ([build](../../README.md#porffor-port)); record Node CLI, replay Porffor in empty temp `HOME` (compares exit, stdout/stderr bytes, `config.json` normalizing home only; fails if any case differs; re-record only on baseline change and review diffs before accepting):

```sh
set -e
make porffor-deps
make porffor-cli
(cd paseo && npm run build --workspace=@getpaseo/cli)
recording=$(mktemp); trap 'rm -f "$recording"' EXIT
python3 scripts/porffor-replay.py record "$recording" paseo/packages/cli/bin/paseo
python3 scripts/porffor-replay.py replay "$recording" builds/porffor/paseo-tp
```

## v0.15.4 evidence and completion

Verified: CLI foundation/help/version/unknown-cmd, config get/set/unset, isolated `tp` lifecycle, daemon lifecycle + bcrypt password auth, PTY survival across restart, 13/13 built-ins (providers/external plugins/relay/speech open then; full suite had not passed with Porffor). Extend recordings with local fixtures for external side effects, covering successes and intentional errors, linking each behavior to its recorded case or upstream test. Gate: clean replay, full pinned suite, e2e on shipped artifacts, zero Node/scriptc fallbacks or stubs. Focused: `python3 scripts/porffor-daemon-check.py /path/to/installed/paseo-tp [--terminal-restart]`. Initial Node CLI baseline (`npm test`): 358 pass, 18 fail, 1 skip (classification/endpoint fixed 26/26).

## Native build and packaging constraints

Historical v0.15.4 log (superseded above):
- **Validators / layout:** C compile OOM @ 16 GiB fixed by 24/unit batching (CLI translation-unit size ~70→16 MiB, not worker memory; 879/879 `@getpaseo/protocol` tests w/ `--maxWorkers=1 --testTimeout=15000`). Follows [paseo-bun](https://github.com/maci0/paseo-bun/blob/main/docs/bun.md)/[dsh-bun](https://github.com/evinelias/dsh-bun) split binaries (no Node-API addons or runtime `node:vm`); first `-O0 --compress-data` build linked in 17m14s (1-4 jobs), then worker exited on computed `require("undici")`.
- **Undici / terminals:** Built-in stub ignored dispatcher, real pkg lacked `MessagePort`; Porffor uses Paseo CONNECT proxy/bypass (Node keeps Undici; 22/22 network tests). Sibling terminal uses `forkpty` FFI + authenticated frames (Unix pipe + 10 ms batch, Windows 10 ms poll) + vendored xterm (`make porffor-pty-check`, wire probe, 8 staging/pruning copy tests).
- **Init / archive / startup / signals:** Fixed closure scanner OOB & UTF-16 `RegExp.source` (LinkifyIt + Unicode); `make dist` bundles + SHA-256 + metadata version; resolved OpenCode bridge beside binary + static built-in registry; added `monitorEventLoopDelay` + monotonic `process.uptime()` (`make porffor-event-loop-delay-check`) & libuv `SIGTERM`; full worker passed extended checks without Node/Bun/scriptc on `PATH`.
- **Lifecycle & bcrypt:** `npm test` hit 15-min cap (missing Expo/SDK). Focused (from `paseo/packages/cli`): `PASEO_TEST_CLI=/path/to/paseo-tp ../../node_modules/.bin/vitest run --maxWorkers=1 src/commands/daemon/lifecycle.e2e.test.ts -t 'removed flags|empty explicit selectors|local status uses the credential'` (3/3 after bcrypt). Explicit cost-12 salt (13/13 auth tests; numeric overload throws); cost-12 hash took >35 s (~8 s in a standalone `-O2` build) before the native 32-bit Feistel loop (`make porffor-bcrypt-check`: ASCII/Unicode/NUL/async); 5 s password handshake (1.5 s status RPC); archive reported Paseo 0.15.4.
