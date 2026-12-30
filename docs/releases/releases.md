# Releases

TurboPaseo ships on two independent release tracks so desktop UI updates can publish without waiting for a full Porffor daemon build, while keeping `/releases/latest` compatible with legacy installers.

[All documentation](../README.md) · [Local build and verification](../guides/porffor-port.md) · [Published releases](https://github.com/maci0/turbopaseo/releases)

## Release tracks

Each track owns its own tag pattern, version source, and GitHub Actions workflow.

| Track | Tag format | Version source | Workflow | `/releases/latest` |
| --- | --- | --- | --- | --- |
| TPUI (UI-only) | `tpui-v<major>.<minor>.<patch>` (optional `-N`) | `native/tpui/Cargo.toml` (starts at `1.0.0`) | [TPUI release](../../.github/workflows/tpui-release.yml) | Unchanged (`make_latest: false`) |
| Full / daemon | `v<paseo-version>[-tp][-N]` | `paseo/packages/server/package.json` | [Porffor release](../../.github/workflows/porffor-release.yml) | Updated (`--latest`) |

- **TPUI releases (`tpui-v*`)** build and verify only `tpui`: Linux x64 (`tpui-linux-x64`, `tpui-linux-x64.AppImage`, `tpui-linux-x64.flatpak`), Windows x64 (`tpui-windows-x64.exe`), and optional macOS universal (`tpui-macos.dmg`), with per-file `.sha256` files and a combined `SHA256SUMS`.
- **Full / daemon releases (`v*-tp-*`)** patch Porffor, build `tp`, `paseo-tp`, bundled plugins, and `tpui`, run installed-daemon and parity checks, and update `/releases/latest`.
- On both tracks, Linux x64 and Windows x64 gate publication. The macOS jobs have `continue-on-error: true`, and `publish-macos` attaches macOS files after they finish.

## How clients resolve updates

Installers and updaters resolve the UI and daemon tracks independently so users get the newest build of each component:

- **TPUI self-updater** (`native/tpui/src/releases.rs`) queries `/repos/maci0/turbopaseo/releases?per_page=20` for the newest non-draft, non-prerelease release containing the current platform's TPUI asset (supporting both `tpui-v*` and legacy `v*-tp-*`), falling back to `/releases/latest` if the API is unavailable. Dedicated `tpui-v*` tags sort ahead of legacy `v*-tp-*` tags (`v0.23.0-tp-12 -> tpui-v1.0.0 -> tpui-v1.0.1`).
- **`tp install` and `tp update`** resolve the latest daemon release (`v*-tp-*`) and latest TPUI release (`tpui-v*` or `v*-tp-*`) separately. Use `tp update --only ui` (or `tpui`) for UI-only updates, `tp update --only daemon` (or `paseo-tp`) for daemon-only updates, `tp update --check` to inspect both tracks, or `tp update` for both.
- **`install.sh`** installs `tp` and `paseo-tp` from `/releases/latest` and fetches the newest UI release from `/repos/maci0/turbopaseo/releases?per_page=20`, falling back cleanly to the daemon release tag when the API is unavailable.
- **Website** (`site/build.ts`) links TPUI downloads to the latest release with TPUI assets and `tp` downloads to the latest release with daemon assets, rebuilding automatically after either workflow completes.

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
