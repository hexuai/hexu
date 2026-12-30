# Porffor releases

Use the [release workflow](../../.github/workflows/porffor-release.yml) to verify and publish standalone builds from the pinned Paseo and Porffor sources. Linux x64 and Windows x64 gate publication. macOS arm64 and x64 builds can arrive later.

[All documentation](../README.md) · [Local build and verification](../guides/porffor-port.md) · [Published releases](https://github.com/maci0/turbopaseo/releases)

## Verification and packaging

Pull requests that touch native builds run verification without publishing.

- The daemon jobs patch the compiler, build `tp` and `paseo-tp` (static on Linux), verify SHA-256 checksums and install with `tp`. They check the installed daemon, browser assets, speech worker and standalone SQLite migration and reopen.
- The Linux installation also tests `tpui`. Separate TPUI jobs package, launch and test self-updates for AppImage, Flatpak, macOS DMG and Windows `.exe` builds.

For a manual run, select `tpui_only` to skip the daemon builds. Select `compare_performance` with daemon builds to compare against npm Paseo with identical web assets and save the JSON and summary.

## Publish a release

Only a tag push triggers publication. Check the version in the pinned `paseo/packages/server/package.json` before tagging.

1. Push a new tag with `v` and the Paseo version. The workflow accepts an optional `-tp` and an optional positive revision suffix, for example `v0.23.0-tp-6`. Manage existing tags explicitly. `paseo-tp --version` keeps the Paseo version.
2. Wait for the Linux and Windows `build` and `tpui` jobs, including installed-daemon verification. The `publish` job has write access. It checks the sums and creates the GitHub release with its `.sha256` files.
3. Check the release for the expected assets. `publish-macos` attaches the available macOS files after the macOS jobs finish. Until those files arrive, macOS `tp update` can fail and TPUI retries every 30 minutes.
4. If a macOS runner was unavailable, wait for the workflow to finish. Find the skipped job’s `databaseId` with `gh run view <run-id> --json jobs`. Run `gh run rerun --job <databaseId>` to rerun it and `publish-macos`.
