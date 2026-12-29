# Porffor releases

[porffor-release.yml](../../.github/workflows/porffor-release.yml) builds, verifies and publishes standalone releases for Linux x64, macOS arm64/x64 and Windows x64 from pinned Paseo and Porffor sources. Linux and Windows checks gate publication; macOS packaging is optional and attaches its assets when done.

## Verification and packaging

Pull requests touching the native build run the same verification jobs without publishing.

- **Native toolchain and daemon:** Applies compiler patches, builds `tp` and `paseo-tp` (static on Linux), verifies SHA-256 checksums, installs `paseo-tp` via `tp`, and checks the installed daemon, browser assets, speech worker, and standalone SQLite migration and persistent reopen.
- **TPUI client:** On Linux, `tp` also installs `tpui`, checked by tests and startup. A separate job packages an AppImage, Flatpak, macOS DMG and Windows executable, starts each and tests self-update.
- **Manual dispatch options:**
  - `tpui_only`: only the TPUI packaging and verification job.
  - `compare_performance`: benchmarks the installed release against npm Paseo with identical web assets; saves JSON and a job summary.

## Publish a release

1. Push a tag matching the pinned Paseo version (`v0.22.4`, or `v0.22.4-1` for a re-release; `paseo-tp --version` keeps the Paseo version). Manage existing tags explicitly.
2. Wait for the Linux and Windows jobs, including the installed-daemon gate. The write-scoped `publish` job then creates the GitHub release with `.sha256` files.
3. `publish-macos` attaches macOS assets as those jobs pass. Until then `tp update` fails on macOS (files missing) and `tpui` retries every 30 minutes.
4. If GitHub had no macOS runner, rerun the skipped job after the workflow finishes; this also reruns `publish-macos`:

```sh
gh run rerun --job <id>
```
