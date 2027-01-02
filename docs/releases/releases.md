# Releases

The CLI, desktop app, and gateway publish from separate repositories. The main Hexu repository publishes unified desktop releases containing the Linux and Windows GUI installers and desktop packages together. The gateway tag versions the bundle independently of its pinned `hexu-paseo` backend.

Follow the [release notes standard](../release-notes-standard.md) when authoring or updating GitHub release notes.

## Release tracks

| Track | Tag | Release assets |
| --- | --- | --- |
| [CLI](https://github.com/hexuai/hexu-cli/releases) | `hexu-v*` | Standalone CLI binaries and checksums |
| [Desktop app](https://github.com/hexuai/hexu-ui/releases) | `hexu-ui-v*` | Raw platform binaries and checksums (releases through `1.1.17` also carried desktop packages) |
| [Unified desktop release](https://github.com/hexuai/hexu/releases) | `hexu-packages-v*` | Static musl Linux x64 GUI installer (`hexu-installer-linux-x64`), Windows x64 GUI installer (`hexu-installer-windows-x64.exe`), Linux AppImage, Linux Flatpak, universal macOS DMG, and checksums for the matching `hexu-ui-v*` release |
| [Gateway bundle](https://github.com/hexuai/hexu-server/releases) | `hexu-server-v*` | Self-extracting `hexu-server-<host>` assets, checksums, a pinned backend, and bundled plugins |

For a manual download, choose the newest release that contains the file for your platform. The [download page](https://hexu.ai/#install) shows the source version when it uses an earlier release for a specific file. Verify the download with the checksum from that file's release. The Latest unified desktop release can receive its macOS DMG after Windows and Linux publish. Until the DMG arrives, use the previous downloadable package.

Run `hexu status` to see the installed gateway release tag. Tagged gateway builds print the gateway release tag on `hexu-server --version` after verifying the bundled `hexu-paseo` executable runs (releases through `hexu-server-v1.0.5` printed the bundled Paseo version). The bundle's `package.json` also records that backend version. See [architecture](../architecture.md#repositories-and-release-ownership) for repository ownership.

## How clients resolve updates

The shell installer, Linux and Windows GUI installers, and `hexu update` resolve the CLI, app, and gateway versions independently. The CLI [update selector](https://github.com/hexuai/hexu-cli/blob/main/src/updates.rs) selects compatible assets for the host and ignores draft releases. The stable channel excludes prereleases. See [update channels](https://github.com/hexuai/hexu-cli/blob/main/docs/headless.md). For the AppImage and the macOS app, `hexu update` and `install.sh` take the newest version from `hexuai/hexu` or `hexuai/hexu-ui` and report it as `hexu-ui-v*`. Preview availability with `hexu update --check --json`.

Both GUI installers and `install.sh` keep a newer Hexu CLI in the selected installation folder. If no CLI download is available, an installed CLI can still be used to finish setup for the other components.

Gateway builds can arrive at different times by platform. `hexu update` looks for the newest release with a gateway build for the current host and keeps a newer gateway if one is already installed. When GitHub's release list is unavailable, the CLI can check the latest release directly. On macOS, `install.sh` can also check earlier releases and keeps an existing published gateway if it is at least as recent as the fallback build.

The GUI installers keep the installed gateway and its rollback target when they find only an older build or no compatible build. If a gateway build is pending, setup can still install the CLI and desktop app. Setup also keeps the installed desktop app when its available download is older or missing, even when upgrading the gateway.

The `hexu-ui` [update selector](https://github.com/hexuai/hexu-ui/blob/main/src/releases.rs) checks the desktop app track for programs and both tracks for desktop packages. When the same package version appears on both tracks, it uses the unified desktop release (`hexu-packages-v*`). A [failed-start app release](../guides/hexu-ui.md#when-a-new-version-does-not-start) can be skipped until a user retries it. Publish fixes under a new tag.

On macOS, rerunning the shell installer keeps a newer installed desktop app if the latest disk image is delayed. The installer can finish with the existing app when no disk image is available.

Installers that only query the former combined repository no longer find releases there. Use the [current installer](../user/getting-started.md) to upgrade. See [updates and rollback](../guides/daemon.md#updates-and-rollback) for operator commands and [Releasing and CI](../cookbook/releasing-and-ci.md) for publishing procedures.
