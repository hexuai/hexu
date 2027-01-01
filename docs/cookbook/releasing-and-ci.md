# Recipe: Releasing and CI

Publish hexu across its three independent release tracks and run CI verification builds. For complete workflow details and update resolution rules, see [Releases](../releases/releases.md).

## Release tracks at a glance

| Track | Tag format | Version file | Workflow | Updates `/releases/latest` |
| --- | --- | --- | --- | --- |
| CLI + Windows installer | `hexu-v<M.m.p>[-N]` | [`hexu/VERSION`](https://github.com/maci0/hexu-cli/blob/main/VERSION) | [`hexu-release.yml`](https://github.com/maci0/hexu-cli/blob/main/.github/workflows/release.yml) | No |
| Desktop app (`hexu-ui`) | `hexu-ui-v<M.m.p>[-N]` | [`native/hexu-ui/Cargo.toml`](https://github.com/maci0/hexu-ui/blob/main/Cargo.toml) | [`hexu-ui-release.yml`](https://github.com/maci0/hexu-ui/blob/main/.github/workflows/release.yml) | No |
| Full / `hexud` bundle | `v<backend-ver>[-hexu][-N]` | `hexu-paseo/packages/server/package.json` | [`porffor-release.yml`](https://github.com/maci0/hexu-server/blob/main/.github/workflows/release.yml) | Yes |

## 1. Cut a release

### CLI and Windows `hexu-installer.exe`

1. Update [`hexu/VERSION`](https://github.com/maci0/hexu-cli/blob/main/VERSION) to the 3-part semver.
2. Push an annotated tag matching `hexu-v<version>` (append `-N` for rebuilds, e.g. `hexu-v1.1.8-1`).
3. Verify `hexu --version`, Linux/Windows `hexu` binaries, `hexu-installer.exe` (`IMAGE_SUBSYSTEM_WINDOWS_GUI`), and `SHA256SUMS`.

### Desktop app (`hexu-ui`)

1. Bump `version` in `native/hexu-ui/Cargo.toml` and update `hexu-ui` in `native/hexu-ui/Cargo.lock` (keep dependencies unchanged for `--locked`).
2. Push `hexu-ui-v<version>` (optional `-N`).
3. Heavy Linux compilation (Ghostty + Rust + PGO + AppImage) runs on `sortie`; Flatpak packaging and runtime verification run in `hexu-ui-flatpak` on `ubuntu-24.04`. Once Linux and Windows pass, `publish` verifies sums and publishes the release.

### Full / daemon bundle (`hexud`)

1. Check the version in `hexu-paseo/packages/server/package.json`.
2. Push `v<backend-version>-hexu-<N>` (e.g. `v0.23.2-hexu-4`).
3. Wait for Linux and Windows build, installed-daemon, and parity checks to pass before `publish` updates `/releases/latest`.

## 2. Recover optional macOS assets

Linux and Windows x64 gate publishing; macOS jobs set `continue-on-error: true` and attach `hexu-ui-macos.dmg` / macOS CLI binaries via `publish-macos` once a runner completes. If a macOS job is skipped or stalls:

```sh
gh run view <run-id> --json jobs
gh run rerun --job <databaseId>
```

## 3. Manual verification without publishing

Trigger `workflow_dispatch` on `hexu-ui release` (checks packaging and self-update) or `Porffor release` (supports `quick`, `hexu_ui_only`, and `compare_performance` inputs). Only tag pushes publish releases.
