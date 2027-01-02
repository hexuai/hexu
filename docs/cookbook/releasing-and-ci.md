# Recipe: Releasing and CI

Use each component's own repository and release workflow. See [release tracks](../releases/releases.md#release-tracks) for tag families and assets, and follow the [release notes standard](../release-notes-standard.md) when writing release notes.

## 1. Prepare the release

| Track | Preparation | Workflow |
| --- | --- | --- |
| CLI | Set the three-part version in [`VERSION`](https://github.com/hexuai/hexu-cli/blob/main/VERSION) and verify the CLI. | [`hexu-cli` release](https://github.com/hexuai/hexu-cli/blob/main/.github/workflows/release.yml) |
| Desktop app | Bump `hexu-ui` in the root [`Cargo.toml`](https://github.com/hexuai/hexu-ui/blob/main/Cargo.toml) and `Cargo.lock`. Keep other locked dependencies unchanged. | [`hexu-ui` release](https://github.com/hexuai/hexu-ui/blob/main/.github/workflows/release.yml) |
| Unified desktop release | Publish the matching UI release first. Verify the Linux binary and license file. Verify the installer crate and bump its version in [Cargo.toml](../../installer/Cargo.toml) when it changes. The DMG job needs both macOS binaries. | [Desktop release](../../.github/workflows/packages-release.yml) |
| Gateway bundle | Select the server release version and verify the pinned backend and plugin revisions in the workflow. | [`hexu-server` release](https://github.com/hexuai/hexu-server/blob/main/.github/workflows/release.yml) |

The former `hexu-installer-v*` tag trigger is retired. Use `hexu-packages-v*` for all unified desktop releases (Linux static musl GUI installer, Windows GUI installer, AppImage, Flatpak, and universal macOS DMG).

## 2. Verify and publish

1. Run the repository's build and test checks. Where supported, dispatch the release workflow to verify platform packaging before tagging. The server workflow accepts explicit `paseo_ref` and `plugins_ref` inputs for trial builds.
2. Push a tag from the component's [release track](../releases/releases.md#release-tracks). Check the required jobs in that workflow. The unified desktop workflow tests the Windows installer and the static musl Linux installer (verifying zero `NEEDED` dynamic libraries via `readelf -d`) and verifies the AppImage and Flatpak before marking the release Latest. Dispatch from a branch for a build-only check or from an existing desktop tag to retry publishing.
3. Verify the published assets against `SHA256SUMS`. Check CLI identity with `hexu --version`. For the gateway, verify a clean install, startup on an isolated port, and a client connection through the gateway. Verify the paired backend version read from the installed bundle.

## 3. Recover optional macOS assets

The optional macOS jobs can attach assets after the Linux and Windows release. The desktop workflow adds `hexu-ui-macos.dmg` and its checksum to the same release and refreshes `SHA256SUMS`. If a macOS job stalls or skips, get its `databaseId` and rerun it:

```sh
gh run view <run-id> --json jobs
gh run rerun --job <databaseId>
```
