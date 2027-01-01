# Releases

`hexu`, `hexu-ui`, and Porffor daemon release independently; GitHub `/releases/latest` stays on daemon track for older installers.

[Docs](../README.md) · [Local build](../guides/porffor-port.md) · [Releases](https://github.com/maci0/hexu/releases)

## Release tracks

| Track | Tag | Version source | Workflow | Assets | `/releases/latest` |
| --- | --- | --- | --- | --- | --- |
| CLI (`hexu-v*`) | `hexu-v<major>.<minor>.<patch>[-N]` | [`hexu/VERSION`](https://github.com/maci0/hexu-cli/blob/main/VERSION) (`1.0.0`+) | [hexu](https://github.com/maci0/hexu-cli/blob/main/.github/workflows/release.yml) | [Rust `hexu`](https://github.com/maci0/hexu-cli) (Linux/Windows x64, opt. macOS arm64/x64), `.sha256`, `SHA256SUMS` | `--latest=false` |
| `hexu-ui` (`hexu-ui-v*`) | `hexu-ui-v<major>.<minor>.<patch>[-N]` | `native/hexu-ui/Cargo.toml` (`1.0.0`+) | [`hexu-ui`](https://github.com/maci0/hexu-ui/blob/main/.github/workflows/release.yml) | `hexu-ui-linux-x64`, `hexu-ui-linux-x64.AppImage`, `hexu-ui-linux-x64.flatpak`, `hexu-ui-windows-x64.exe`, opt. `hexu-ui-macos.dmg` (universal), `.sha256`, `SHA256SUMS` | `--latest=false` |
| Full / daemon | `v<backend-version>[-hexu][-N]` | `hexu-paseo/packages/server/package.json` | [Porffor](https://github.com/maci0/hexu-server/blob/main/.github/workflows/release.yml) | Rust `hexu`, patched Porffor `hexud`, bundled plugins, `hexu-ui` (installed-daemon + parity checks) | `--latest` |

Linux/Windows x64 gate publish; macOS jobs set `continue-on-error: true` and `publish-macos` attaches assets later. Dedicated Windows CLI/hexu-ui cross-compile via `cargo-xwin` on Linux Sortie; dedicated Windows `hexu-ui` omits built-in terminal (pinned Ghostty needs native Windows toolchain).

## How clients resolve updates

- **`hexu-ui` updater** (`native/hexu-ui/src/releases.rs`): queries `/repos/maci0/hexu/releases?per_page=20` for newest non-draft, non-prerelease with platform asset (`hexu-ui-v*` before `v*-hexu-*`); falls back to `/releases/latest` if the API fails. A [failed-start release](../guides/hexu-ui.md#when-a-new-version-does-not-start) is skipped until clicked, so ship fixes under a new tag.
- **[Launcher updates](../guides/daemon.md#updates-and-rollback)** ([selector](https://github.com/maci0/hexu-cli/blob/main/src/updates.rs)): skip drafts/prereleases. CLI uses standalone releases (missing asset never downgrades to bundled), daemon uses full releases, `hexu-ui` uses dedicated or full.
- **`install.sh`:** prefers standalone CLI/UI; falls back to bundled on API failure or missing asset.
- **Website** ([maci0/hexu.ai](https://github.com/maci0/hexu.ai)): built and published from its own repository.

## Publish a CLI release

Only a matching tag push publishes; manual dispatch verifies only.

1. Set 3-part version in [`hexu/VERSION`](https://github.com/maci0/hexu-cli/blob/main/VERSION).
2. Push `hexu-v<version>` (rebuild: append positive integer `-N`, e.g. `hexu-v1.0.0-2`).
3. Verify `hexu --version` prints full tag (plain version elsewhere), Linux/Windows sums; `publish-macos` updates `SHA256SUMS`.

## Publish a `hexu-ui` release

Tag push `hexu-ui-v*` publishes via `.github/workflows/hexu-ui-release.yml`.

1. Bump `version` in `native/hexu-ui/Cargo.toml` and `hexu-ui` in `native/hexu-ui/Cargo.lock` (deps unchanged for `--locked`).
2. Push `hexu-ui-v<version>` (opt. `-N`).
3. Linux/Windows pass → `publish` checks sums, writes `SHA256SUMS`, publishes (`--latest=false`); `publish-macos` adds `hexu-ui-macos.dmg`, `.sha256`, updated `SHA256SUMS`.

## Publish a full / daemon release

Tag push `v*` publishes via `.github/workflows/porffor-release.yml`. Check `hexu-paseo/packages/server/package.json` first.

1. Push `v<backend-version>` (opt. `-hexu`, `-N`, e.g. `v0.23.2-hexu-1`); `hexud --version` keeps the backend version.
2. Linux/Windows `build`/`hexu-ui` (incl. installed-daemon check) pass → `publish` checks sums, publishes `--latest`. Check published assets; `publish-macos` attaches macOS files.
3. Missing macOS runner: post-run, get skipped job `databaseId` via `gh run view <run-id> --json jobs`, rerun via `gh run rerun --job <databaseId>`.

## Verification runs

PRs/`main` touching native builds run `porffor-release.yml` without publishing ([native-build.yml](https://github.com/maci0/hexu-server/blob/main/.github/workflows/release.yml)):

| | PR / `main` | `v*` tag |
| --- | --- | --- |
| `hexu-ui` | unoptimized (deps `opt-level=1`), no LTO/PGO | release; Linux PGO |
| `hexu-ui` tests | debug ([hexu-ui-check.yml](https://github.com/maci0/hexu-ui/blob/main/.github/workflows/ci.yml)) | + optimized |
| Passed jobs | skipped (`main`/PR, hexu-ui/Paseo separately) | run |
| macOS | PRs only ([native-build-macos.yml](https://github.com/maci0/hexu-server/blob/main/.github/workflows/release.yml)) | same run, opt. |

Only `main`, tags, and dispatches save caches; PRs read `main`’s.
- Dispatch `hexu-ui release`: checks packaging/self-update, no publish.
- Dispatch `Porffor release`: optimized branch check; flags `quick` (PR-like), `hexu_ui_only` (skip daemon), `compare_performance` (vs npm Paseo).
