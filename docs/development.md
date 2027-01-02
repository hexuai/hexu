# Development

Use this repository for documentation, bundled plugins, skills, examples, and the native Linux/Windows GUI installers (`installer/`). Build and test other executables from their owning repositories. See [component ownership](architecture.md#repositories-and-release-ownership) and [contributor rules](../AGENTS.md).

## Work in this repository

Run documentation verification and plugin helper tests from the umbrella repository root:

```sh
python3 scripts/check-docs.py
bun scripts/check-doc-links.ts
gust cargo test --locked -j 64 --manifest-path plugins/parquet/writer/Cargo.toml
gust cargo test --locked -j 64 --manifest-path installer/Cargo.toml
```

Pass specific Markdown paths to `python3 scripts/check-docs.py` to check just those files. Follow the [documentation standard](documentation-standard.md) for all Markdown edits. Use `bun scripts/perf-charts.ts` to regenerate benchmark charts from recorded JSON.

### Plugin and installer integration tests

Use sibling checkouts of `hexu-ui` (Manager parity), `hexu-server` (plugin staging and precompilation), `hexu-cli` (CLI installer), and `hexu-paseo` (plugin SDK and Zod). From this checkout on Linux or macOS, initialize the bundled plugins and prepare dependencies once:

```sh
git submodule update --init
(cd ../hexu-paseo && npm ci && npm run build:server-deps)
mkdir -p node_modules
ln -s ../../hexu-paseo/node_modules/@getpaseo node_modules/@getpaseo
ln -s ../../hexu-paseo/node_modules/zod node_modules/zod
(cd ../hexu-cli && gust cargo build --locked --bin hexu)
```

Run the tracked tests, excluding the submodules' own suites. Set `HEXU_UI_DIR`, `HEXU_SERVER_REPO_DIR`, or `HEXU_BINARY` to absolute paths for nonstandard locations:

```sh
bun test --timeout 120000 $(git ls-files 'plugins/*.test.ts' 'scripts/*.test.ts' | sed 's|^|./|')
```

The `Manager parity` workflow runs the Manager tests on every pull request and once a day against `hexu-ui` `main`, or its branch of the same name. After a change in `plugins/manager`, run `bun scripts/sync-manager.ts` to update the copy in `hexu-ui`, and open both pull requests from branches of the same name. See [Manager coverage](https://github.com/hexuai/hexu-ui/blob/main/docs/testing.md#manager-coverage) for the list of controls it checks.

See [adding a plugin](cookbook/adding-a-plugin.md) for development and packaging, and [adding a backend](cookbook/adding-a-backend.md) for gateway or client integration.

## Build and test component repositories

Open each checkout beside this repository. Run `gust cargo test --locked -j 64` from the relevant crate root. Use `gust workers list` to inspect enrolled builders or pass `gust --local` to keep source local.

| Component | Build and test entry point |
| --- | --- |
| GUI installers (Linux static musl & Windows) | [`installer/`](../installer/) in `hexuai/hexu` (has its own `Cargo.lock` and CI in [`.github/workflows/installer-ci.yml`](../.github/workflows/installer-ci.yml)). |
| CLI and shell installer | [`hexuai/hexu-cli` development](https://github.com/hexuai/hexu-cli/blob/main/docs/development.md). |
| Desktop, mobile-shared, and web UI | [`hexuai/hexu-ui` development](https://github.com/hexuai/hexu-ui/blob/main/docs/development.md). The UI checkout owns Ghostty, platform packaging hooks, and TP wire fixtures. |
| Gateway and native backend bundle | [`hexuai/hexu-server` development](https://github.com/hexuai/hexu-server/blob/main/docs/development.md). Use a sibling `hexu-paseo` checkout at the pinned backend revision or set `HEXU_PASEO_DIR`. |
| Shared Rust crates | [`hexuai/hexu-core`](https://github.com/hexuai/hexu-core) workspace (`cargo test --locked --workspace`). |
| Paseo backend | [`hexuai/hexu-paseo` branch `0.23.3-hexu`](https://github.com/hexuai/hexu-paseo/tree/0.23.3-hexu). Run its Node.js tests from that checkout. See [Porffor port](guides/porffor-port.md) for the native build and parity loop. |

Use a disposable Sortie VM for expensive benchmarks or Porffor builds. Sync into a fresh directory or touch changed sources before building because `sortie sync` preserves existing mtimes and leaves removed files on the destination.

## Testing invariants

- Preserve the running daemon on port 6767 unless authorized to restart it. Use isolated `PASEO_HOME`, `HEXU_HOME`, and a spare port for live daemon tests. XDG settings alone do not relocate `~/.hexu`.
- Gate features on advertised capabilities, keep new reply fields optional with defaults, and include `#[serde(other)]` for new tagged wire enums.
- Keep the UI thread within its 1 ms p50/p95 frame budget and free from file, socket, and process I/O between input and frame presentation. See [performance](performance/performance.md).
- Under `cfg!(test)`, disable real audio and route writes to temporary paths. Report platform coverage based on the checks that ran.

See [release tracks](releases/releases.md), the [release notes standard](release-notes-standard.md), and the [publishing recipe](cookbook/releasing-and-ci.md) for CI and release verification.
