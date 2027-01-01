# Porting `hexu-paseo` to Porffor

Build the native `hexu-paseo` backend from pinned sources in [`hexuai/hexu-server`](https://github.com/hexuai/hexu-server). The server bundle wraps the compiled backend in the self-extracting launcher and Tokio gateway. See [Architecture](../architecture.md#managed-host) for the runtime boundary.

[Docs](../README.md) · [Patches](porffor-patches.md) · [Replay](#record-and-replay) · [Upstream tests](#upstream-paseo-test-suite) · [Targets](#verification-targets) · [Plugins](#external-plugins-without-nodejs) · [Static](#static-linux-builds) · [History](../research/porffor-history.md)

## Build from source

Follow [server development](https://github.com/hexuai/hexu-server/blob/main/docs/development.md) for the toolchain and companion checkouts. Run the following commands from the `hexu-server` repository root with sibling umbrella and `0.23.3-hexu` backend checkouts.

```sh
make porffor-deps
make porffor-cli
make daemon
make dist
```

The output is `dist/hexu-server-<host>` (with `.exe` on Windows) and its checksum. The build applies [Porffor patches](https://github.com/hexuai/hexu-server/tree/main/porffor/patches). Override the compiler with `PORF`, flags with `PORFFOR_OPT`, and parallelism with `PORFFOR_JOBS` (default 4). `make porffor-latest` bumps pin and runs [daily smoke checks](https://github.com/hexuai/hexu-server/blob/main/.github/workflows/porffor-latest.yml).

## Record and replay

Follows [Rust Anything](https://github.com/erkamyaman/rust-anything/tree/9dde0cbec5d146f7d902fc3a61b66f96f15b92a1#how-it-works) (`record`/`replay`/`lift`); match commit/lockfile across builds. [porffor-replay.py](https://github.com/hexuai/hexu-server/blob/main/scripts/porffor-replay.py) runs each CLI in an empty temp home:

```sh
set -e
make porffor-deps
make porffor-cli
(cd "${HEXU_PASEO_DIR:-../hexu-paseo}" && npm run build --workspace=@getpaseo/cli)
recording=$(mktemp); trap 'rm -f "$recording"' EXIT
python3 scripts/porffor-replay.py record "$recording" "${HEXU_PASEO_DIR:-../hexu-paseo}/packages/cli/bin/paseo"
python3 scripts/porffor-replay.py replay "$recording" builds/porffor/hexu-paseo
```

Fails on any exit code, stdout/stderr, or `config.json` diff (only home path normalized). Re-record only on baseline change; review diffs. Add local side-effect fixtures (success+error) mapped to recorded cases/upstream tests. Require clean replay, full pinned suite, and e2e tests on shipped artifacts (no Node.js/scriptc fallbacks or stubs).

## Upstream Paseo test suite

[upstream-paseo-tests.ts](https://github.com/hexuai/hexu-server/blob/main/scripts/upstream-paseo-tests.ts) runs `packages/cli/tests/run-all.ts` from `HEXU_PASEO_DIR` (default `../hexu-paseo`) against the native server bundle. See [recorded failures](../research/porffor-history.md#paseo-v0230-upstream-tests) for historical results. The backend's CI and release workflows live in [hexuai/hexu-paseo](https://github.com/hexuai/hexu-paseo).

Linux x64 needs `clang`, libuv/OpenSSL/Brotli/zstd/zlib headers, and the test suite's coding tools on `PATH`. Use an isolated home and pass the bundle directly to the test runner. Write verification output into the temporary directory.

```sh
make porffor-deps
make dist CC=clang CXX=clang++
check_home=$(mktemp -d)
PASEO_HOME="$check_home/home" HEXU_HOME="$check_home/hexu" \
  bun scripts/upstream-paseo-tests.ts --cli "$PWD/dist/hexu-server-linux-x64" \
  --concurrency 2 --badge-out "$check_home/badge.json" --summary-out "$check_home/summary.json"
```

The summary lists failures and skipped cases.

## Verification targets

The [server Makefile](https://github.com/hexuai/hexu-server/blob/main/Makefile) owns the native compiler and parity targets.

- `make porffor-smoke` runs the native compatibility checks, including event loop, signals, and Node parity.
- [Standard client check](https://github.com/hexuai/hexu-server/blob/main/scripts/porffor-standard-client-check.ts) exercises the native daemon with stock clients. See the [switch scenario](../research/daemon-adapters.md).
- `node scripts/porffor-speech-check.mjs builds/porffor/hexu-paseo-speech-worker` checks speech IPC. Pass a models directory as the second argument to include Piper and Whisper.
- `make porffor-sqlite-check` verifies SQLite bindings, transactions, and reopen behavior.
- `make porffor-web-ui` builds the backend's bundled web assets and verifies `index.html`.
- `python3 scripts/porffor-daemon-check.py /path/to/hexu-server-linux-x64` exercises daemon lifecycle. Pass `--terminal-restart` to check terminal survival.

## External plugins without Node.js

`plugin-runtime/` bundles compiler, Porffor, `esbuild`, SDK. Host needs `clang` + Porffor link headers. Server plugins compile serially (client-only skipped); cache: `<PASEO_HOME>/native-plugins` (bundle+compiler rev). See [results](../research/porffor-history.md#external-plugin-tests).

## Static Linux builds

[static-libs.sh](https://github.com/hexuai/hexu-server/blob/main/scripts/static-libs.sh) builds [pinned sources](https://github.com/hexuai/hexu-server/blob/main/deps/static/sources.sha256) via Zig+musl (glibc speech worker excepted). Patch `32` maps `node:ffi` in [`deps/static`](https://github.com/hexuai/hexu-server/tree/main/deps/static) (SQLite, PTY, speech; add new FFI there; `node:sqlite` uses it on Linux, system elsewhere). [libuv-spawn-chdir.patch](https://github.com/hexuai/hexu-server/blob/main/deps/static/libuv-spawn-chdir.patch) avoids `fork` on `chdir`. Patch `35` forks large-heap marks on Linux (stop-the-world elsewhere; [figures](../performance/performance.md#daemon-latency-with-a-large-heap)).
