# Development

Build, test, and verify hexu components locally or on distributed `gust` and `sortie` workers. Contributor invariants live in [AGENTS.md](../AGENTS.md).

## Prerequisites

| Requirement | Needed for | Notes |
| --- | --- | --- |
| Rust 1.98+ (`rustup`) | `hexu`, `hexu-ui`, `hexu-installer`, `parquet` writer | Always build with `--locked`. Only `Cargo.lock` pins `fastframe-*`. |
| Zig 0.17+ | `hexu-ui` (libghostty-vt + glibc 2.28 linking), static Linux `hexud` | Required by `make hexu-ui` and `make dist`. |
| Bun | Scripts, doc checks, plugin tests, `hexu-ui-web` | Prefer `bun` over `npm` everywhere in this repository. |
| `gust` + `sortie` | Fast parallel Rust/Zig builds and heavy benches | Wraps `cargo` / `zig` across enrolled Sortie workers with verified caching. |
| Node.js 24+, C/C++ toolchain, libuv/OpenSSL headers | Building `hexu-server` / `hexud` via Porffor | Requires a sibling checkout of [`maci0/hexu-paseo`](https://github.com/maci0/hexu-paseo) at `../hexu-paseo` (or `HEXU_PASEO_DIR`). |

## Fast builds and tests with `gust` and `sortie`

Wrap Cargo and Zig invocations with `gust` to saturate remote Sortie workers and reuse cached build artifacts:

```sh
# Check enrolled workers
gust workers list

# Run hexu CLI tests (maci0/hexu-cli)
cd ../hexu-cli && HOME=/home/maci gust cargo test --locked -j 64

# Run Windows installer crate tests (maci0/hexu-cli/installer)
cd ../hexu-cli/installer && HOME=/home/maci gust cargo test --locked -j 64

# Run desktop UI tests (maci0/hexu-ui)
cd ../hexu-ui && HOME=/home/maci gust cargo test --locked -j 64

# Run native server launcher tests (maci0/hexu-server)
cd ../hexu-server && HOME=/home/maci gust cargo test --locked -j 64
```

Pass `gust --local` when keeping source strictly local. For multi-run benchmarks or full Porffor daemon builds, offload to a disposable Sortie VM (`sortie run -d --keep --no-hold shell`, `sortie sync`, `sortie exec`, `sortie rm`). Note that `sortie sync` preserves old mtimes and does not delete removed files; sync into a fresh directory or `touch` edited files and verify Cargo logs `Compiling`.

## Command reference

### Make targets

| Command | Purpose |
| --- | --- |
| `make hexu` | Build the standalone Rust `hexu` CLI into `builds/hexu-<host>`. |
| `make hexu-check` | Run the CLI integration suite (`scripts/hexu-check.py`) against a mock release server. |
| `make hexu-ui` | Build `hexu-ui` (fetches and builds pinned `libghostty-vt` via Zig). Set `HEXU_UI_PGO=1` for two-pass PGO. |
| `make hexu-ui-check` | Run `cargo test --locked` in `native/hexu-ui` and `native/hexu-ui/mobile`. |
| `make hexu-ui-wire-check` | Verify TP1/TP3 wire fixtures in both directions against `HEXU_PASEO_DIR`. |
| `make hexu-ui-web` / `make hexu-ui-web-check` | Build or run host unit tests for the experimental WebAssembly client. |
| `make hexu-ui-appimage` / `hexu-ui-flatpak` / `hexu-ui-dmg` / `hexu-ui-exe` | Package platform installers into `dist/`. |
| `make porffor-compiler` / `make porffor-smoke` | Fetch and patch pinned Porffor and run native compiler smoke tests. |
| `make porffor-deps` / `make porffor-cli` / `make daemon` | Build the Porffor-compiled `hexud` (`hexu-paseo`) CLI, supervisor, worker, terminal, and speech workers. |
| `make dist` | Package release artifacts (`hexu`, `hexud`, and platform `hexu-ui`) into `dist/` with `.sha256` files. |

### Cargo and Bun checks

| Command | Scope |
| --- | --- |
| `bun scripts/check-doc-links.ts README.md docs/**/*.md` | Validate every relative Markdown link and heading anchor. |
| `bun test plugins/cua-driver scripts/bundled-plugins.test.ts` | Run CUA driver and bundled plugin staging tests. |
| `bun scripts/tp-wire-fixture.ts write native/hexu-ui/testdata` | Regenerate TP1/TP3 wire fixtures when changing wire formats. |
| `bun scripts/perf-charts.ts` | Redraw benchmark SVG charts under `docs/images/charts/` from JSON data. |
| `cargo test --locked --manifest-path plugins/parquet/writer/Cargo.toml` | Test the standalone Parquet writer binary. |
| `cargo test --locked --manifest-path native/hexu-ui/mobile/Cargo.toml` | Test the shared mobile Rust client (required after `protocol.rs` or `turbopaseo.rs` edits). |

## Testing invariants

- **Never stop or restart a port-6767 daemon** without permission. Always run live daemon tests against an isolated `PASEO_HOME`, `HEXU_HOME`, and port (`XDG_*` does not relocate `~/.hexu`).
- **Maintain wire compatibility:** Gate new daemon features behind `state.features()`, make new reply fields optional with defaults, and add `#[serde(other)]` on new tagged enums.
- **Respect the UI frame budget:** `hexu-ui` targets a 1 ms p50/p95 whole-frame UI-thread budget with zero file, socket, or process I/O between input and frame presentation. See [AGENTS.md](../AGENTS.md#frame-hot-path-and-cache-rules-nativehexu-ui) and [performance log](performance/performance.md).
- **Keep `cfg!(test)` isolated:** Unit tests MUST disable real audio and write only to temp paths.
- **Report platform coverage honestly:** Linux runs the full test suite locally and in CI; report Windows and macOS as untested locally unless actually run on those platforms.

## CI and release pipeline

hexu publishes three independent release tracks (detailed in [Releases](releases/releases.md) and [Releasing and CI](cookbook/releasing-and-ci.md)):

| Track | Tag pattern | Repository workflow | Highlights |
| --- | --- | --- | --- |
| CLI and Windows installer | `hexu-v*` | [`maci0/hexu-cli` `release.yml`](https://github.com/maci0/hexu-cli/blob/main/.github/workflows/release.yml) | Builds `hexu` (Linux/Windows/macOS) and `hexu-installer-windows-x64.exe` (`installer/`). |
| Desktop app | `hexu-ui-v*` | [`maci0/hexu-ui` `release.yml`](https://github.com/maci0/hexu-ui/blob/main/.github/workflows/release.yml) | Builds Linux (PGO + AppImage on `sortie`, Flatpak on `ubuntu-24.04`), Windows x64, and optional universal macOS DMG. |
| Native background service | `hexu-server-v*` / `v*-hexu-*` | [`maci0/hexu-server` `release.yml`](https://github.com/maci0/hexu-server/blob/main/.github/workflows/release.yml) | Builds `hexu-server` (`hexu-paseo` backend + bundled plugins) for Linux x64, Windows x64, and optional macOS. |

All GitHub Actions use commit-SHA pins. Linux and Windows x64 gate merges and releases; macOS jobs set `continue-on-error: true` and attach assets independently once complete.
