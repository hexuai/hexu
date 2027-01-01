# Releases

The CLI, desktop app, and gateway publish from separate repositories. The gateway tag versions the bundle independently of its pinned `hexu-paseo` backend.

## Release tracks

| Track | Tag | Release assets |
| --- | --- | --- |
| [CLI and Windows installer](https://github.com/hexuai/hexu-cli/releases) | `hexu-v*` | Standalone CLI, Windows GUI installer, and checksums |
| [Desktop app](https://github.com/hexuai/hexu-ui/releases) | `hexu-ui-v*` | Platform binaries, Linux AppImage and Flatpak, optional macOS DMG, and checksums |
| [Gateway bundle](https://github.com/hexuai/hexu-server/releases) | `hexu-server-v*` | Self-extracting `hexu-server-<host>` assets, checksums, a pinned backend, and bundled plugins |

The 1.0 Tokio gateway bundle uses `hexu-server-v1.0.0`. The version of the embedded Paseo backend is recorded in the bundle's `package.json`. Its upstream-based revision is selected independently. See [architecture](../architecture.md#repositories-and-release-ownership) for repository ownership.

## How clients resolve updates

The shell installer, Windows installer, and `hexu update` resolve the three release tracks independently. The CLI [update selector](https://github.com/hexuai/hexu-cli/blob/main/src/updates.rs) filters drafts and prereleases and selects compatible assets for the host. Preview availability with `hexu update --check --json`.

The `hexu-ui` [update selector](https://github.com/hexuai/hexu-ui/blob/main/src/releases.rs) checks the dedicated UI repository for compatible platform assets. A [failed-start app release](../guides/hexu-ui.md#when-a-new-version-does-not-start) can be skipped until a user retries it. Publish fixes under a new tag.

Installers that only query the former combined repository no longer find releases there. Use the [current installer](../user/getting-started.md) to upgrade. See [updates and rollback](../guides/daemon.md#updates-and-rollback) for operator commands and [Releasing and CI](../cookbook/releasing-and-ci.md) for publishing procedures.
