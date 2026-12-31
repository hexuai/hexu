# Releases

`tp`, TPUI, and Porffor daemon release independently; GitHub `/releases/latest` stays on daemon track for older installers.

[Docs](../README.md) · [Local build](../guides/porffor-port.md) · [Releases](https://github.com/maci0/turbopaseo/releases)

## Release tracks

| Track | Tag | Version source | Workflow | Assets | `/releases/latest` |
| --- | --- | --- | --- | --- | --- |
| CLI (`tp-v*`) | `tp-v<major>.<minor>.<patch>[-N]` | [`tp/VERSION`](../../tp/VERSION) (`1.0.0`+) | [TP](../../.github/workflows/tp-release.yml) | [Rust `tp`](../../src/tp) (Linux/Windows x64, opt. macOS arm64/x64), `.sha256`, `SHA256SUMS` | `--latest=false` |
| TPUI (`tpui-v*`) | `tpui-v<major>.<minor>.<patch>[-N]` | `native/tpui/Cargo.toml` (`1.0.0`+) | [TPUI](../../.github/workflows/tpui-release.yml) | `tpui-linux-x64`, `tpui-linux-x64.AppImage`, `tpui-linux-x64.flatpak`, `tpui-windows-x64.exe`, opt. `tpui-macos.dmg` (universal), `.sha256`, `SHA256SUMS` | `--latest=false` |
| Full / daemon | `v<paseo-version>[-tp][-N]` | `paseo/packages/server/package.json` | [Porffor](../../.github/workflows/porffor-release.yml) | Rust `tp`, patched Porffor `paseo-tp`, bundled plugins, `tpui` (installed-daemon + parity checks) | `--latest` |

Linux/Windows x64 gate publish; macOS jobs set `continue-on-error: true` and `publish-macos` attaches assets later. Dedicated Windows CLI/TPUI cross-compile via `cargo-xwin` on Linux Sortie; dedicated Windows TPUI omits built-in terminal (pinned Ghostty needs native Windows toolchain).

## How clients resolve updates

- **TPUI updater** (`native/tpui/src/releases.rs`): queries `/repos/maci0/turbopaseo/releases?per_page=20` for newest non-draft, non-prerelease with platform asset (`tpui-v*` > legacy `v*-tp-*`, e.g. `v0.23.0-tp-12 -> tpui-v1.0.0 -> tpui-v1.0.1`); falls back to `/releases/latest` if the API fails. A [failed-start release](../guides/tpui.md#when-a-new-version-does-not-start) is skipped until clicked, so ship fixes under a new tag.
- **[Launcher updates](../guides/daemon.md#updates-and-rollback)** ([selector](../../src/tp/src/updates.rs)): skip drafts/prereleases. CLI uses standalone releases (missing asset never downgrades to bundled), daemon uses full releases, TPUI uses dedicated or full.
- **`install.sh`:** prefers standalone CLI/UI; falls back to bundled on API failure or missing asset.
- **Website** (`site/build.ts`): updates post-release; CLI links pick newest release with that host’s binary.

## Publish a CLI release

Only a matching tag push publishes; manual dispatch verifies only.

1. Set 3-part version in [`tp/VERSION`](../../tp/VERSION).
2. Push `tp-v<version>` (rebuild: append positive integer `-N`, e.g. `tp-v1.0.0-2`).
3. Verify `tp --version` prints full tag (plain version elsewhere), Linux/Windows sums; `publish-macos` updates `SHA256SUMS`.

## Publish a TPUI release

Tag push `tpui-v*` publishes via `.github/workflows/tpui-release.yml`.

1. Bump `version` in `native/tpui/Cargo.toml` and `tpui` in `native/tpui/Cargo.lock` (deps unchanged for `--locked`).
2. Push `tpui-v<version>` (opt. `-N`).
3. Linux/Windows pass → `publish` checks sums, writes `SHA256SUMS`, publishes (`--latest=false`); `publish-macos` adds `tpui-macos.dmg`, `.sha256`, updated `SHA256SUMS`.

## Publish a full / daemon release

Tag push `v*` publishes via `.github/workflows/porffor-release.yml`. Check `paseo/packages/server/package.json` first.

1. Push `v<paseo-version>` (opt. `-tp`, `-N`, e.g. `v0.23.0-tp-12`); `paseo-tp --version` keeps Paseo version.
2. Linux/Windows `build`/`tpui` (incl. installed-daemon check) pass → `publish` checks sums, publishes `--latest`. Check published assets; `publish-macos` attaches macOS files.
3. Missing macOS runner: post-run, get skipped job `databaseId` via `gh run view <run-id> --json jobs`, rerun via `gh run rerun --job <databaseId>`.

## Verification runs

PRs/`main` touching native builds run `porffor-release.yml` without publishing ([native-build.yml](../../.github/workflows/native-build.yml)):

| | PR / `main` | `v*` tag |
| --- | --- | --- |
| TPUI | unoptimized (deps `opt-level=1`), no LTO/PGO | release; Linux PGO |
| TPUI tests | debug ([tpui-check.yml](../../.github/workflows/tpui-check.yml)) | + optimized |
| Passed jobs | skipped (`main`/PR, TPUI/Paseo separately) | run |
| macOS | PRs only ([native-build-macos.yml](../../.github/workflows/native-build-macos.yml)) | same run, opt. |

Only `main`, tags, and dispatches save caches; PRs read `main`’s.
- Dispatch `TPUI release`: checks packaging/self-update, no publish.
- Dispatch `Porffor release`: optimized branch check; flags `quick` (PR-like), `tpui_only` (skip daemon), `compare_performance` (vs npm Paseo).
