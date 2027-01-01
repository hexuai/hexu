# Porting `hexu-paseo` to Porffor

Build the native `hexud` (`hexu-paseo` backend) CLI and daemon from pinned sources and compare with Node.js (repo root).

[Docs](../README.md) · [Patches](porffor-patches.md) · [Replay](#record-and-replay) · [Upstream tests](#upstream-paseo-test-suite) · [Targets](#verification-targets) · [Plugins](#external-plugins-without-nodejs) · [Static](#static-linux-builds) · [History](../research/porffor-history.md)

## Build from source

Requires C/C++ toolchain, `pkg-config`, Node.js >=24, libuv/OpenSSL headers, and a sibling checkout of [maci0/hexu-paseo](https://github.com/maci0/hexu-paseo) (default `../hexu-paseo`, override with `HEXU_PASEO_DIR`); packaging adds Zig+zstd; `hexu-ui` adds [desktop prereqs](hexu-ui.md#install-or-build).

```sh
git clone -b 0.23.2-tp https://github.com/maci0/hexu-paseo.git ../hexu-paseo
git submodule sync
git submodule update --init
make porffor-deps
make porffor-cli
make daemon
make dist
```

Outputs `dist/` (`UI=` omits `hexu-ui`). First build patches `.scratch/porffor/` from [patches/porffor](https://github.com/maci0/hexu-server/tree/main/porffor/patches). Overrides: `PORF` (compiler), `PORFFOR_OPT` (flags), `PORFFOR_JOBS` (default 4). `make porffor-latest` bumps pin and runs [daily smoke checks](https://github.com/maci0/hexu-server/blob/main/.github/workflows/porffor-latest.yml).

## Record and replay

Follows [Rust Anything](https://github.com/erkamyaman/rust-anything/tree/9dde0cbec5d146f7d902fc3a61b66f96f15b92a1#how-it-works) (`record`/`replay`/`lift`); match commit/lockfile across builds. [porffor-replay.py](../../scripts/porffor-replay.py) runs each CLI in an empty temp home:

```sh
set -e
make porffor-deps
make porffor-cli
(cd "${HEXU_PASEO_DIR:-../hexu-paseo}" && npm run build --workspace=@getpaseo/cli)
recording=$(mktemp); trap 'rm -f "$recording"' EXIT
python3 scripts/porffor-replay.py record "$recording" "${HEXU_PASEO_DIR:-../hexu-paseo}/packages/cli/bin/paseo"
python3 scripts/porffor-replay.py replay "$recording" builds/porffor/hexud
```

Fails on any exit code, stdout/stderr, or `config.json` diff (only home path normalized). Re-record only on baseline change; review diffs. Add local side-effect fixtures (success+error) mapped to recorded cases/upstream tests. Require clean replay, full pinned suite, and e2e tests on shipped artifacts (no Node.js/scriptc fallbacks or stubs).

## Upstream Paseo test suite

[upstream-paseo-tests.ts](../../scripts/upstream-paseo-tests.ts) runs `packages/cli/tests/run-all.ts` from `HEXU_PASEO_DIR` (default `../hexu-paseo`) against `hexud`. Compare [badge](../badges/upstream-paseo-tests.json) vs [recorded failures](../research/porffor-history.md#paseo-v0230-upstream-tests); standalone CI/release workflows live in [maci0/hexu-paseo](https://github.com/maci0/hexu-paseo).

Linux x64 needs `clang`, libuv/OpenSSL/Brotli/zstd/zlib headers, and `@anthropic-ai/claude-code`, `@openai/codex@0.105.0`, `opencode-ai` on `PATH`. Installs to temp prefix (**overwrites repo badge**):

```sh
make porffor-deps && make dist UI= CC=clang CXX=clang++
prefix=$(mktemp -d)
PASEO_HOME="$prefix/home" HEXU_PREFIX="$prefix" ./dist/hexu-linux-x64 install dist/hexud-linux-x64
bun scripts/upstream-paseo-tests.ts --cli "$(readlink -f "$prefix/bin/hexud")" \
  --concurrency 2 --badge-out docs/badges/upstream-paseo-tests.json --summary-out "$prefix/summary.json"
```

Failures/skips: `$prefix/summary.json`.

## Verification targets

[Makefile](https://github.com/maci0/hexu-server/blob/main/Makefile):
- `make porffor-parity-check`: replay, daemon lifecycle, standard client, focused CLI (`PORFFOR_TEST_CLI` override).
- `make porffor-cli-suite`: upstream suite with `PORFFOR_TEST_CLI` as `PASEO_TEST_CLI` (Node baseline: `npm run test:local --workspace=@getpaseo/cli` in `HEXU_PASEO_DIR` / `../hexu-paseo` without `PASEO_TEST_CLI`).
- `make porffor-speech-check`: Silero IPC (`PORFFOR_SPEECH_MODELS` adds Piper Alba to Whisper Tiny EN).
- `make porffor-sqlite-check`: SQLite bindings, transactions, reopen.
- `make porffor-web-ui`: builds UI, verifies `index.html` (standalone: `npm run build:daemon-web-ui` in `HEXU_PASEO_DIR` / `../hexu-paseo`; default `PORFFOR_WEB_UI_DIR`: `$(PASEO)/packages/server/dist/server/web-ui`).

Daemon check: `python3 scripts/porffor-daemon-check.py /path/to/installed/hexud` (`--terminal-restart` checks survival).

## External plugins without Node.js

`plugin-runtime/` bundles compiler, Porffor, `esbuild`, SDK. Host needs `clang` + Porffor link headers. Server plugins compile serially (client-only skipped); cache: `<PASEO_HOME>/native-plugins` (bundle+compiler rev). See [results](../research/porffor-history.md#external-plugin-tests).

## Static Linux builds

[static-libs.sh](../../scripts/static-libs.sh) builds [pinned sources](https://github.com/maci0/hexu-server/blob/main/deps/static/sources.sha256) via Zig+musl (glibc speech worker excepted). Patch `32` maps `node:ffi` in [native/static](https://github.com/maci0/hexu-server/tree/main/deps/static) (SQLite, PTY, speech; add new FFI there; `node:sqlite` uses it on Linux, system elsewhere). [libuv-spawn-chdir.patch](https://github.com/maci0/hexu-server/blob/main/deps/static/libuv-spawn-chdir.patch) avoids `fork` on `chdir`. Patch `35` forks large-heap marks on Linux (stop-the-world elsewhere; [figures](../performance/performance.md#daemon-latency-with-a-large-heap)).
