# Porting Paseo to Porffor

Build the native CLI/daemon from pinned sources and compare with Node.js (repo root).

[Docs](../README.md) · [Patches](porffor-patches.md) · [Replay](#record-and-replay) · [Upstream tests](#upstream-paseo-test-suite) · [Targets](#verification-targets) · [Plugins](#external-plugins-without-nodejs) · [Static](#static-linux-builds) · [History](../research/porffor-history.md)

## Build from source

Needs C/C++ toolchain, `pkg-config`, Node.js >=24, libuv/OpenSSL headers; packaging adds Zig+zstd; TPUI adds [desktop prereqs](tpui.md#install-or-build).

```sh
git submodule sync
git submodule update --init
make porffor-deps
make porffor-cli
make daemon
make dist
```

Outputs: `dist/` (`UI=` omits TPUI). First build patches `.scratch/porffor/` from [patches/porffor](../../patches/porffor/). Override compiler with `PORF`, compiler flags with `PORFFOR_OPT`, or parallelism with `PORFFOR_JOBS` (default 4). `make porffor-latest` bumps the pin and runs [daily smoke checks](../../.github/workflows/porffor-latest.yml).

## Record and replay

Follows [Rust Anything](https://github.com/erkamyaman/rust-anything/tree/9dde0cbec5d146f7d902fc3a61b66f96f15b92a1#how-it-works) (`record`/`replay`/`lift`). Match commit/lockfile across builds. [porffor-replay.py](../../scripts/porffor-replay.py) runs each CLI in an empty temp home.

```sh
set -e
make porffor-deps
make porffor-cli
(cd paseo && npm run build --workspace=@getpaseo/cli)
recording=$(mktemp); trap 'rm -f "$recording"' EXIT
python3 scripts/porffor-replay.py record "$recording" paseo/packages/cli/bin/paseo
python3 scripts/porffor-replay.py replay "$recording" builds/porffor/paseo-tp
```

Fails on any exit code, stdout/stderr, or `config.json` diff (home path normalized only). Re-record only on baseline change; review diffs. Add local side-effect fixtures (success+error), mapped to recorded cases/upstream tests. Require clean replay, full pinned suite, and e2e tests on shipped artifacts (no Node.js/scriptc fallbacks or stubs).

## Upstream Paseo test suite

[upstream-paseo-tests.ts](../../scripts/upstream-paseo-tests.ts) runs `paseo/packages/cli/tests/run-all.ts` against `paseo-tp`. Compare [badge](../badges/upstream-paseo-tests.json) vs [recorded failures](../research/porffor-history.md#paseo-v0230-upstream-tests); [CI](../../.github/workflows/paseo-upstream-tests.yml) uploads badge+summary.

Linux x64 needs `clang`, libuv/OpenSSL/Brotli/zstd/zlib headers, and `@anthropic-ai/claude-code`, `@openai/codex@0.105.0`, `opencode-ai` on `PATH`. Installs to temp prefix; **overwrites repo badge**:

```sh
make porffor-deps && make dist UI= CC=clang CXX=clang++
prefix=$(mktemp -d)
PASEO_HOME="$prefix/home" TP_PREFIX="$prefix" ./dist/tp-linux-x64 install dist/paseo-tp-linux-x64
bun scripts/upstream-paseo-tests.ts --cli "$(readlink -f "$prefix/bin/paseo-tp")" \
  --concurrency 2 --badge-out docs/badges/upstream-paseo-tests.json --summary-out "$prefix/summary.json"
```

Failures/skips: `$prefix/summary.json`.

## Verification targets

[Makefile](../../Makefile):
- `make porffor-parity-check`: replay, daemon lifecycle, standard client, focused CLI (`PORFFOR_TEST_CLI` overrides binary).
- `make porffor-cli-suite`: upstream suite with `PORFFOR_TEST_CLI` as `PASEO_TEST_CLI` (Node baseline: `npm run test:local --workspace=@getpaseo/cli` in `paseo/` without `PASEO_TEST_CLI`).
- `make porffor-speech-check`: Silero IPC (`PORFFOR_SPEECH_MODELS` adds Piper Alba to Whisper Tiny EN).
- `make porffor-sqlite-check`: SQLite bindings, transactions, reopen.
- `make porffor-web-ui`: builds UI, checks `index.html` (standalone: `npm run build:daemon-web-ui` in `paseo/`; default `PORFFOR_WEB_UI_DIR`: `paseo/packages/server/dist/server/web-ui`).

Daemon check: `python3 scripts/porffor-daemon-check.py /path/to/installed/paseo-tp` (`--terminal-restart` checks survival).

## External plugins without Node.js

`plugin-runtime/` bundles compiler, Porffor, `esbuild`, SDK. Host needs `clang` + Porffor link headers. Server plugins compile serially (client-only skipped); cache: `<PASEO_HOME>/native-plugins` (bundle+compiler rev). See [results](../research/porffor-history.md#external-plugin-tests).

## Static Linux builds

[static-libs.sh](../../scripts/static-libs.sh) builds [pinned sources](../../native/static/sources.sha256) with Zig+musl (glibc speech worker excepted). Patch `32` maps `node:ffi` in [native/static](../../native/static/) (SQLite, PTY, speech; add new FFI there; `node:sqlite` uses it on Linux, system elsewhere). [libuv-spawn-chdir.patch](../../native/static/libuv-spawn-chdir.patch) avoids `fork` on `chdir`. Patch `35` forks large-heap marks on Linux (stop-the-world elsewhere; [figures](../performance/performance.md#daemon-latency-with-a-large-heap)).
