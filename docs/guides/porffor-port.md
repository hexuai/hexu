# Porting Paseo to Porffor

Build the native CLI and daemon from pinned sources and compare their behavior with Node.js. Run these commands from the repository root.

[All documentation](../README.md) · [Porffor patches](porffor-patches.md) · [Record and replay](#record-and-replay) · [Upstream tests](#upstream-paseo-test-suite) · [Other checks](#verification-targets) · [Plugins](#external-plugins-without-nodejs) · [Linux builds](#static-linux-builds) · [Port history](../research/porffor-history.md)

## Build from source

Use a C/C++ toolchain, `pkg-config`, Node.js 24 or newer and the libuv and OpenSSL development headers. Packaging also needs Zig and zstd. For packages with TPUI, install the [desktop build prerequisites](tpui.md#install-or-build).

```sh
git submodule sync
git submodule update --init
make porffor-deps
make porffor-cli
make daemon
make dist
```

Find the release files in `dist/`. Use `make dist UI=` to omit TPUI.

The first build applies [compiler patches](../../patches/porffor/) to the pinned compiler in `.scratch/porffor/`. Set `PORF` to use another compiler, `PORFFOR_OPT` for compiler flags or `PORFFOR_JOBS` for parallelism (default 4). `make porffor-latest` updates the pin and runs the same smoke checks as the [daily workflow](../../.github/workflows/porffor-latest.yml).

## Record and replay

The [Rust Anything workflow](https://github.com/erkamyaman/rust-anything/tree/9dde0cbec5d146f7d902fc3a61b66f96f15b92a1#how-it-works) records, replays and fixes divergences (`app record`, `app replay`, `app lift`). For Paseo, use the same commit and lockfile for both builds. The [replay script](../../scripts/porffor-replay.py) runs each CLI in an empty temporary home.

```sh
set -e
make porffor-deps
make porffor-cli
(cd paseo && npm run build --workspace=@getpaseo/cli)
recording=$(mktemp); trap 'rm -f "$recording"' EXIT
python3 scripts/porffor-replay.py record "$recording" paseo/packages/cli/bin/paseo
python3 scripts/porffor-replay.py replay "$recording" builds/porffor/paseo-tp
```

Replay fails if any exit code, stdout or stderr bytes, or `config.json` differ after normalizing only the home path. Record again only when the baseline changes. Review the differences before accepting them.

Extend recordings with local fixtures for external side effects, covering successes and intentional errors, linking each behavior to its recorded case or upstream test. Require clean replay, the full pinned suite and end-to-end tests on shipped artifacts with no Node.js or scriptc fallbacks or stubs.

## Upstream Paseo test suite

[The test runner](../../scripts/upstream-paseo-tests.ts) runs `paseo/packages/cli/tests/run-all.ts` against an installed `paseo-tp`. Compare the [README badge](../badges/upstream-paseo-tests.json) with the [recorded results and failures](../research/porffor-history.md#paseo-v0230-upstream-tests). The [CI workflow](../../.github/workflows/paseo-upstream-tests.yml) uploads its badge and summary as artifacts.

To run the suite on Linux x64, install `clang` and the libuv, OpenSSL, Brotli, zstd and zlib headers. Put the CLIs from `@anthropic-ai/claude-code`, `@openai/codex@0.105.0` and `opencode-ai` on `PATH`. The following commands install into a temporary prefix and **overwrite the repository badge**.

```sh
make porffor-deps && make dist UI= CC=clang CXX=clang++
prefix=$(mktemp -d)
PASEO_HOME="$prefix/home" TP_PREFIX="$prefix" ./dist/tp-linux-x64 install dist/paseo-tp-linux-x64
bun scripts/upstream-paseo-tests.ts --cli "$(readlink -f "$prefix/bin/paseo-tp")" \
  --concurrency 2 --badge-out docs/badges/upstream-paseo-tests.json --summary-out "$prefix/summary.json"
```

Inspect `$prefix/summary.json` for individual failures and skips.

## Verification targets

Choose the [Makefile](../../Makefile) target for the component you changed.

| Target | Coverage |
| --- | --- |
| `make porffor-parity-check` | CLI replay, daemon lifecycle, standard client and focused CLI checks. Set `PORFFOR_TEST_CLI` to test an installed binary. |
| `make porffor-cli-suite` | Passes `PORFFOR_TEST_CLI` to the upstream suite as `PASEO_TEST_CLI`. For the Node baseline, run `npm run test:local --workspace=@getpaseo/cli` in `paseo/` without `PASEO_TEST_CLI`. |
| `make porffor-speech-check` | Silero IPC. Set `PORFFOR_SPEECH_MODELS` to add Piper Alba to Whisper Tiny EN. |
| `make porffor-sqlite-check` | SQLite bindings, transactions and reopen. |
| `make porffor-web-ui` | Builds the daemon web UI and checks for `index.html`. To build separately, run `npm run build:daemon-web-ui` in `paseo/`. The default `PORFFOR_WEB_UI_DIR` is `paseo/packages/server/dist/server/web-ui` under the repository root. |

For a focused daemon check, run `python3 scripts/porffor-daemon-check.py /path/to/installed/paseo-tp`. Add `--terminal-restart` to exercise terminal survival.

## External plugins without Node.js

The release bundles the native plugin compiler, Porffor, `esbuild` and the SDK in `plugin-runtime/`. Install `clang` and the Porffor link headers on the daemon host. The daemon compiles server plugins serially and skips client-only plugins. It caches results in `<PASEO_HOME>/native-plugins` by bundle and compiler revision.

See [plugin test results](../research/porffor-history.md#external-plugin-tests) for cold and cached startup times and compatibility limits.

## Static Linux builds

[static-libs.sh](../../scripts/static-libs.sh) builds [pinned sources](../../native/static/sources.sha256) linked via Zig+musl (except glibc speech worker). Patch `32` exposes `node:ffi` symbols in [native/static](../../native/static/) (SQLite, PTY, speech; add new FFI there; sync `node:sqlite` uses it on Linux, system elsewhere). [libuv-spawn-chdir.patch](../../native/static/libuv-spawn-chdir.patch) avoids `fork` on `chdir`. Patch `35` forks large-heap marks on Linux (macOS/Windows stop-the-world; [figures](../performance/performance.md#daemon-latency-with-a-large-heap)).
