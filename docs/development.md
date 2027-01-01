# Development

Use this repository for documentation, plugins, skills, and examples. Build and test executables from their owning repositories. See [component ownership](architecture.md#repositories-and-release-ownership) and [contributor rules](../AGENTS.md).

## Work in this repository

Use Bun for docs and plugin checks. Run these commands from the umbrella repository root.

```sh
bun scripts/check-doc-links.ts README.md docs/architecture.md
bun test plugins/cua-driver scripts/bundled-plugins.test.ts
gust cargo test --locked -j 64 --manifest-path plugins/parquet/writer/Cargo.toml
```

Pass the Markdown paths you edited to the link checker. Use `bun scripts/perf-charts.ts` to regenerate benchmark charts from recorded JSON.

See [adding a plugin](cookbook/adding-a-plugin.md) for development and packaging, and [adding a backend](cookbook/adding-a-backend.md) for gateway or client integration.

## Build and test component repositories

Open each checkout beside this repository. Run `gust cargo test --locked -j 64` from the relevant crate root. Use `gust workers list` to inspect enrolled builders or pass `gust --local` to keep source local.

| Component | Build and test entry point |
| --- | --- |
| CLI and installer | [`maci0/hexu-cli` development](https://github.com/maci0/hexu-cli/blob/main/docs/development.md). The `installer/` crate has a separate lockfile and test run. |
| Desktop, mobile, and web | [`maci0/hexu-ui` development](https://github.com/maci0/hexu-ui/blob/main/docs/development.md). The UI checkout owns Ghostty, platform packaging, and the TP wire fixtures. |
| Gateway and native backend bundle | [`maci0/hexu-server` development](https://github.com/maci0/hexu-server/blob/main/docs/development.md). Use a sibling `hexu-paseo` checkout at the pinned backend revision or set `HEXU_PASEO_DIR`. |
| Paseo backend | [`maci0/hexu-paseo` branch `0.23.2-tp`](https://github.com/maci0/hexu-paseo/tree/0.23.2-tp). Run its Node.js tests from that checkout. See [Porffor port](guides/porffor-port.md) for the native build and parity loop. |

Use a disposable Sortie VM for expensive benchmarks or Porffor builds. Sync into a fresh directory or touch changed sources before building because `sortie sync` preserves existing mtimes and leaves removed files on the destination.

## Testing invariants

- Preserve the running daemon on port 6767 unless authorized to restart it. Use isolated `PASEO_HOME`, `HEXU_HOME`, and a spare port for live daemon tests. XDG settings alone do not relocate `~/.hexu`.
- Gate features on advertised capabilities, keep new reply fields optional with defaults, and include `#[serde(other)]` for new tagged wire enums.
- Keep the UI thread within its 1 ms p50/p95 frame budget and free from file, socket, and process I/O between input and frame presentation. See [performance](performance/performance.md).
- Under `cfg!(test)`, disable real audio and route writes to temporary paths. Report platform coverage based on the checks that ran.

See [release tracks](releases/releases.md) and the [publishing recipe](cookbook/releasing-and-ci.md) for CI and release verification.
