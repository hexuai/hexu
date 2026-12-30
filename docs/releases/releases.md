# Releases

The `tp` management CLI, TPUI and the Porffor daemon release independently. GitHub’s Latest release stays on the daemon track for compatibility with older installers.

[All documentation](../README.md) · [Local build and verification](../guides/porffor-port.md) · [Published releases](https://github.com/maci0/turbopaseo/releases)

## Release tracks

Each track owns its own tag pattern, version source, and GitHub Actions workflow.

| Track | Tag format | Version source | Workflow | `/releases/latest` |
| --- | --- | --- | --- | --- |
| Management CLI | `tp-v<major>.<minor>.<patch>` (optional `-N`) | [`tp/VERSION`](../../tp/VERSION) (starts at `1.0.0`) | [TP release](../../.github/workflows/tp-release.yml) | Unchanged (`--latest=false`) |
| TPUI (UI-only) | `tpui-v<major>.<minor>.<patch>` (optional `-N`) | `native/tpui/Cargo.toml` (starts at `1.0.0`) | [TPUI release](../../.github/workflows/tpui-release.yml) | Unchanged (`--latest=false`) |
| Full / daemon | `v<paseo-version>[-tp][-N]` | `paseo/packages/server/package.json` | [Porffor release](../../.github/workflows/porffor-release.yml) | Updated (`--latest`) |

- **CLI releases (`tp-v*`)** build only `tp` with Porffor for Linux x64, Windows x64 and optionally macOS arm64 and x64. Each binary has a `.sha256` file and an entry in `SHA256SUMS`.
- **TPUI releases (`tpui-v*`)** build and verify only `tpui`: Linux x64 (`tpui-linux-x64`, `tpui-linux-x64.AppImage`, `tpui-linux-x64.flatpak`), Windows x64 (`tpui-windows-x64.exe`), and optional macOS universal (`tpui-macos.dmg`), with per-file `.sha256` files and a combined `SHA256SUMS`.
- **Full / daemon releases (`v*-tp-*`)** patch Porffor, build `tp`, `paseo-tp`, bundled plugins, and `tpui`, run installed-daemon and parity checks, and update `/releases/latest`.
- On all three tracks, Linux x64 and Windows x64 gate publication. The macOS jobs have `continue-on-error: true`, and `publish-macos` attaches macOS files after they finish.

## How clients resolve updates

Installers and updaters select releases by component and platform.

- **TPUI self-updater** (`native/tpui/src/releases.rs`) queries `/repos/maci0/turbopaseo/releases?per_page=20` for the newest non-draft, non-prerelease release containing the current platform's TPUI asset (supporting both `tpui-v*` and legacy `v*-tp-*`), falling back to `/releases/latest` if the API is unavailable. Dedicated `tpui-v*` tags sort ahead of legacy `v*-tp-*` tags (`v0.23.0-tp-12 -> tpui-v1.0.0 -> tpui-v1.0.1`).
- **[Launcher updates](../guides/daemon.md#updates-and-rollback)** select a newer standalone CLI for the host, the daemon from full releases and TPUI from dedicated or full releases. The [selector](../../tp/updates.ts) skips drafts and prereleases. A missing CLI release never triggers a downgrade to a bundled launcher.
- **`install.sh`** prefers standalone CLI and UI assets for the host. It falls back to bundled assets when the releases API is unavailable or no dedicated release has the file.
- **Website** (`site/build.ts`) refreshes download links after each release workflow. Each CLI link uses the newest release with that host’s binary.

## Publish a CLI release

Only a matching tag push publishes a release. Manual dispatch verifies the build without publishing.

1. Set the three-part version in [`tp/VERSION`](../../tp/VERSION).
2. Push a matching tag such as `tp-v1.0.0`. For a rebuild, append a positive integer such as `-2`.
3. Check that `tp --version` reports the full tag on the published binaries. Other builds report the plain version.
4. Verify the checksums for Linux and Windows. The `publish-macos` job adds available macOS binaries and refreshes `SHA256SUMS`.

## Publish a TPUI release

Only a `tpui-v*` tag push triggers publication in `.github/workflows/tpui-release.yml`.

1. Bump `version` in `native/tpui/Cargo.toml` and the `tpui` package entry in `native/tpui/Cargo.lock` (keep dependencies unchanged so `--locked` builds pass).
2. Push a tag matching `tpui-v<version>` (for example, `tpui-v1.0.0`). An optional `-N` rebuild suffix is accepted.
3. Wait for the Linux x64 and Windows x64 `tpui` jobs. The `publish` job verifies all checksums, writes `SHA256SUMS`, and creates the GitHub release with `--latest=false`.
4. `publish-macos` uploads `tpui-macos.dmg`, its `.sha256`, and the updated `SHA256SUMS` once the macOS job completes.

## Publish a full / daemon release

Only a `v*` tag push triggers publication in `.github/workflows/porffor-release.yml`. Check the version in `paseo/packages/server/package.json` before tagging.

1. Push a tag with `v` and the Paseo version, plus optional `-tp` and `-N` suffixes (for example, `v0.23.0-tp-12`). `paseo-tp --version` keeps the Paseo version.
2. Wait for the Linux x64 and Windows x64 `build` and `tpui` jobs, including installed-daemon verification. The `publish` job checks the sums and creates the GitHub release as `--latest`.
3. Check the release for the expected assets. `publish-macos` attaches the available macOS files after the macOS jobs finish.
4. If a macOS runner was unavailable, wait for the workflow to finish, find the skipped job's `databaseId` with `gh run view <run-id> --json jobs`, and rerun it with `gh run rerun --job <databaseId>`.

## Verification runs

Pull requests and pushes to `main` that touch native builds run verification in `porffor-release.yml` without publishing. Its jobs live in [native-build.yml](../../.github/workflows/native-build.yml) and use quick builds outside of tags:

| | PR and `main` | `v*` tag |
| --- | --- | --- |
| TPUI | unoptimized (dependencies `opt-level=1`), no LTO or recorded profile | release profile; recorded profile on Linux |
| TPUI tests | debug build ([tpui-check.yml](../../.github/workflows/tpui-check.yml)) | also the optimized build |
| Jobs whose files passed before, on `main` or in the PR | skipped (TPUI and Paseo separately) | run |
| macOS | PRs only ([native-build-macos.yml](../../.github/workflows/native-build-macos.yml)) | same run, optional |

In these workflows only `main`, tags, and manual dispatches save build caches; PRs read those of `main`.

- Dispatch `TPUI release` manually to verify TPUI packaging and self-update checks without creating a release.
- Dispatch `Porffor release` on a branch to verify it with optimized builds. Add `quick` to build like a PR, `tpui_only` to skip daemon builds, or `compare_performance` to benchmark against npm Paseo.
