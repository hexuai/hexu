# Releases

`tp`, TPUI and the Porffor daemon release independently; GitHub’s Latest release stays on the daemon track for older installers.

[Docs](../README.md) · [Local build](../guides/porffor-port.md) · [Releases](https://github.com/maci0/turbopaseo/releases)

## Release tracks

| Track | Tag | Version source | Workflow | Assets | `/releases/latest` |
| --- | --- | --- | --- | --- | --- |
| CLI (`tp-v*`) | `tp-v<major>.<minor>.<patch>[-N]` | [`tp/VERSION`](../../tp/VERSION) (`1.0.0`+) | [TP](../../.github/workflows/tp-release.yml) | [Rust `tp`](../../src/tp) (Linux x64, Windows x64, opt. macOS arm64/x64), `.sha256` + `SHA256SUMS` | `--latest=false` |
| TPUI (`tpui-v*`) | `tpui-v<major>.<minor>.<patch>[-N]` | `native/tpui/Cargo.toml` (`1.0.0`+) | [TPUI](../../.github/workflows/tpui-release.yml) | `tpui-linux-x64`, `tpui-linux-x64.AppImage`, `tpui-linux-x64.flatpak`, `tpui-windows-x64.exe`, opt. `tpui-macos.dmg` (universal), `.sha256` + `SHA256SUMS` | `--latest=false` |
| Full / daemon | `v<paseo-version>[-tp][-N]` | `paseo/packages/server/package.json` | [Porffor](../../.github/workflows/porffor-release.yml) | Rust `tp`, patched Porffor `paseo-tp`, bundled plugins and `tpui` with installed-daemon and parity checks | `--latest` |

Linux x64 and Windows x64 gate publish. macOS jobs set `continue-on-error: true`; `publish-macos` attaches macOS files afterward.
Dedicated Windows CLI and TPUI releases cross-compile with cargo-xwin on Linux Sortie. The dedicated Windows TPUI executable omits the built-in terminal while the pinned Ghostty build requires a native Windows toolchain.

## How clients resolve updates

- **TPUI updater** (`native/tpui/src/releases.rs`): queries `/repos/maci0/turbopaseo/releases?per_page=20` for newest non-draft, non-prerelease with platform TPUI asset (`tpui-v*` or legacy `v*-tp-*`); falls back to `/releases/latest` if API fails. `tpui-v*` sorts ahead (`v0.23.0-tp-12 -> tpui-v1.0.0 -> tpui-v1.0.1`). A release that [did not start on a computer](../guides/tpui.md#when-a-new-version-does-not-start) is not installed there again without a click, so ship a fix under a new tag.
- **[Launcher updates](../guides/daemon.md#updates-and-rollback)** use the [release selector](../../src/tp/src/updates.rs) to skip drafts and prereleases. The CLI uses standalone releases, the daemon uses full releases and TPUI uses dedicated or full releases. Missing standalone CLI assets never trigger a downgrade to the bundled CLI.
- **`install.sh`:** prefers standalone CLI/UI for host; falls back to bundled if API fails or asset missing.
- **Website** (`site/build.ts`): updates links post-release; CLI links use newest release with that host’s binary.

## Publish a CLI release

Only a matching tag push publishes; manual dispatch only verifies.

1. Set the three-part version in [`tp/VERSION`](../../tp/VERSION).
2. Push e.g. `tp-v1.0.0` (rebuild: append positive integer like `-2`).
3. Confirm `tp --version` prints the full tag on published binaries (plain version elsewhere).
4. Verify Linux/Windows sums; `publish-macos` adds macOS binaries, updates `SHA256SUMS`.

## Publish a TPUI release

`tpui-v*` tag push publishes via `.github/workflows/tpui-release.yml`.

1. Bump `version` in `native/tpui/Cargo.toml` and `tpui` in `native/tpui/Cargo.lock` (deps unchanged for `--locked`).
2. Push `tpui-v<version>` (e.g. `tpui-v1.0.0`; opt. `-N`).
3. Linux/Windows `tpui` pass → `publish` checks sums, writes `SHA256SUMS`, publishes (`--latest=false`).
4. `publish-macos` adds `tpui-macos.dmg`, `.sha256`, updated `SHA256SUMS`.

## Publish a full / daemon release

`v*` tag push publishes via `.github/workflows/porffor-release.yml`. Check `paseo/packages/server/package.json` first.

1. Push `v<paseo-version>` (opt. `-tp`, `-N`; e.g. `v0.23.0-tp-12`); `paseo-tp --version` keeps Paseo version.
2. Linux/Windows `build`/`tpui` (incl. installed-daemon check) pass → `publish` checks sums, publishes `--latest`.
3. Check assets; `publish-macos` attaches macOS files.
4. Missing macOS runner: after run ends, read skipped job `databaseId` via `gh run view <run-id> --json jobs`, rerun via `gh run rerun --job <databaseId>`.

## Verification runs

PRs/`main` touching native builds run `porffor-release.yml` without publishing ([native-build.yml](../../.github/workflows/native-build.yml)):

| | PR / `main` | `v*` tag |
| --- | --- | --- |
| TPUI | unoptimized (deps `opt-level=1`), no LTO/profile | release profile; Linux recorded profile |
| TPUI tests | debug ([tpui-check.yml](../../.github/workflows/tpui-check.yml)) | + optimized |
| Passed jobs (`main`/PR) | skipped (TPUI/Paseo separately) | run |
| macOS | PRs only ([native-build-macos.yml](../../.github/workflows/native-build-macos.yml)) | same run, opt. |

Only `main`, tags, and manual dispatches save caches; PRs read `main`’s.

- Dispatch `TPUI release`: verifies packaging/self-update, no release.
- Dispatch `Porffor release`: optimized branch check; flags `quick` (PR-like), `tpui_only` (skip daemon), `compare_performance` (vs npm Paseo).
