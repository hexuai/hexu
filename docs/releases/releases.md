# Porffor releases

[porffor-release.yml](../../.github/workflows/porffor-release.yml) builds, verifies, and publishes standalone TurboPaseo releases for Linux x64, macOS arm64/x64, and Windows x64 from pinned Paseo and Porffor sources. Linux and Windows checks gate publication; macOS packaging runs optionally and attaches its assets when it finishes.

## Verification and packaging

Pull requests that touch the native build run the same verification jobs as release builds, without publishing artifacts.

- **Native toolchain and daemon:** Applies compiler patches, builds `tp` and `paseo-tp` (static binaries on Linux), verifies SHA-256 checksums, installs `paseo-tp` via `tp`, and checks the installed daemon, browser assets, speech worker, and standalone SQLite migration and persistent reopen.
- **TPUI client:** On Linux, `tp` also installs `tpui` (verified with tests and startup checks). A separate job packages `tpui` as an AppImage, Flatpak, macOS DMG, and Windows executable, starts each package, and tests self-update.
- **Manual dispatch options:**
  - `tpui_only`: Runs only the TPUI packaging and verification job.
  - `compare_performance`: Benchmarks the installed release against npm Paseo with identical web assets and saves JSON results plus a job summary.

## Publish a release

1. Push a tag matching the pinned Paseo version (for example `v0.22.4`, or `v0.22.4-1` for a re-release; `paseo-tp --version` keeps the Paseo version). Manage existing tags explicitly.
2. Wait for the Linux and Windows jobs (including the installed-daemon gate) to pass. Once they pass, the write-scoped `publish` job creates the GitHub release with `.sha256` files.
3. Let `publish-macos` attach macOS assets as those optional jobs pass. Until macOS assets are published, `tp update` fails on macOS because the files are missing, and `tpui` retries every 30 minutes.
4. If GitHub had no macOS runner available, rerun the skipped job after the workflow finishes:

```sh
gh run rerun --job <id>
```

Rerunning a macOS build job also reruns `publish-macos` to upload the resulting assets.
