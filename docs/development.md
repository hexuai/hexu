# Development guide

Local checkout setup, builds, and verification for contributors. Separates one-time setup from the daily contributor reference.

## Setup tutorial

### Prerequisites

- **Scripts & site:** [Bun](https://bun.sh/) (write new scripts in TypeScript/`bun`, not Python).
- **TPUI (`native/tpui`):** Rust 1.98+ (`edition = "2024"`), Zig 0.17+ (`libghostty-vt` + glibc-targeted Linux builds), plus Linux Vulkan/OpenGL and Wayland/X11 headers.
- **`tp` CLI (`src/tp`):** Rust 1.89+ (`edition = "2024"`).
- **Porffor daemon (`paseo-tp`):** C/C++ toolchain (`clang`/`clang++`), `pkg-config`, Node.js >=24, `npm` (only inside `paseo/`), and `libuv`/OpenSSL/Brotli/zstd/zlib headers.
- **TPUI Web (`native/tpui/web`):** `wasm32-unknown-unknown` target, `wasm-bindgen` matching [native/tpui/Cargo.lock](../native/tpui/Cargo.lock) (opt. `wasm-opt`).
- **Packaging:** `mksquashfs` (AppImage), `flatpak-builder` + `org.freedesktop.Sdk//26.08` (Flatpak), Xcode (macOS DMG / iOS).

### First-time setup

1. Initialize submodules:

   ```sh
   git submodule sync
   git submodule update --init
   ```

2. Run fast doc and site checks:

   ```sh
   make docs-check
   ```

3. Build and test your target component:
   - **TPUI:** `make tpui && make tpui-check`
   - **`tp` CLI:** `make tp && make tp-check`
   - **Porffor daemon:** [porffor-port.md](guides/porffor-port.md#build-from-source)
4. Test live daemons on an isolated `PASEO_HOME` and port. **Never stop or restart the port-6767 daemon without permission.**

## Contributor reference

### Repository layout

```text
native/tpui/        Rust desktop app, retained panes, mobile/, web/, vendor/
native/tp3-napi/    C N-API TP3 codec addon for Node/Paseo
native/xterm/       Porffor xterm.js sources (edit local.patch, never upstream/)
native/single/      Rust self-extracting standalone paseo-tp launcher
native/pty/         Native PTY helper for Porffor workers
native/sherpa/      Porffor speech IPC shims (sherpa-onnx)
native/transcribe/  Native speech transcription worker
native/static/      Pinned static C library sources/patches for Linux builds
src/tp/             Shipped Rust `tp` CLI launcher and service/migration manager
tp/                 TS CLI reference, VERSION file, update/migration tests
paseo/              Upstream Paseo submodule (maci0/paseo; npm + package-lock.json)
patches/            Porffor compiler (`patches/porffor/`) and dependency patches
plugins/            Bundled plugins (in-repo: cua-driver, manager, parquet, sortie, visual-ask;
                    submodules: alias, cleanup, daybreak, subscriptions, yolo)
examples/plugins/   Reference plugins for tpui, Paseo, and DSH adapters
scripts/            Bun verification, benchmark, wire-fixture, and packaging scripts
site/               GitHub Pages landing page, tour, and Bun tests
docs/               Documentation tree (docs/AGENTS.md)
```

Use short feature names for plugin source directories. The [release staging script](../scripts/stage-bundled-plugins.ts) uses the manifest ID for the [installed directory](guides/daemon.md#bundled-plugins). For example, [Manager](../plugins/manager/README.md) lives in `plugins/manager` and installs as `paseo-manager`. Set [installation defaults](reference/plugin-interface.md#manifest) in the manifest. Keep one directory per plugin even when its components span [several layers](research/daemon-adapters.md#where-plugins-run).

### Daily commands

Run from repo root (`make help` lists all targets):

| Task | Command |
| --- | --- |
| Docs, links, indexes, budgets, site tests | `make docs-check` |
| Show doc word-count budgets | `bun scripts/verify-docs.ts --list` |
| Build TPUI (`--locked`) | `make tpui` (`TPUI_PGO=1` for two-pass PGO) |
| Test Hexu commands and skills | `bun test hexu/api` |
| Check stock mobile clients, Hermes and Hexu against a test daemon (Linux x64, after `make paseo-deps`) | `CHECK_HEXU=1 make porffor-mobile-plugins-check` |
| Test TPUI desktop + mobile | `make tpui-check` |
| Test TPUI mobile crate | `cargo test --manifest-path native/tpui/mobile/Cargo.toml --locked` |
| Verify TP1/TP3 wire format vs `paseo/` | `make tpui-wire-check` |
| Test & build TPUI Web (WASM) | `make tpui-web-check && make tpui-web` |
| Test & build website | `bun test site/build.test.ts` · `make site` |
| Build & test Rust `tp` CLI | `make tp && make tp-check` |
| Build Porffor CLI and daemon | `make porffor-deps && make porffor-cli && make daemon` |
| Porffor native smoke checks | `make porffor-smoke` |
| Paseo submodule Node baseline check | `make paseo-check` |
| Package release artifacts (`dist/`) | `make dist` (`UI=` omits TPUI) |

Build Rust `--locked`. Distributed binaries MUST NOT target host CPU (`build-tpui-pgo.ts` always does; `build-tp3-native.mjs` unless `--portable`).

### Heavy builds on `sortie` VMs

Offload heavy compiles/benchmarks (`cargo build/test`, Porffor, multi-run benches) to `sortie` VMs:

```sh
sortie run -d --keep --no-hold shell
sortie sync <vm> . /work/turbopaseo
sortie exec <vm> -- touch native/tpui/src/lib.rs && sortie exec <vm> -- make tpui-check
sortie cp <vm>:/work/turbopaseo/dist ./dist
sortie rm <vm>
```

`sortie sync` preserves old mtimes and never deletes; sync into a fresh dir or `touch` edited sources and confirm `cargo` logs `Compiling tpui`.

### CI and platform test matrix

| Platform | Automated CI scope | Notes |
| --- | --- | --- |
| Linux x64 | Full `tpui` tests, `tp` checks, Porffor daemon/parity, site + WASM + docs | Required release gate |
| Windows x64 | Compiles `tpui`, runs test subset; dedicated releases cross-compile via `cargo-xwin` | Required release gate |
| macOS | Compiles `tpui` + GPU sampler; SDK-free Linux cross-build produces universal DMG | Optional (`continue-on-error: true`); report unchecked until passed |

Report unrun platforms as untested.

### Before pushing

- Push `paseo` submodule commits to `maci0/paseo` before committing the submodule pin.
- Run checks matching changed surfaces (`make docs-check`, `make tpui-check`, `make tpui-wire-check` + mobile tests, `make tp-check`).
- Follow [guidelines/README.md](guidelines/README.md) for review checks and [releases/releases.md](releases/releases.md) for releases.
