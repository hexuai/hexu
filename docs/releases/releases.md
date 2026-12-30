# Porffor releases

[porffor-release.yml](../../.github/workflows/porffor-release.yml) builds, verifies (both in [native-build.yml](../../.github/workflows/native-build.yml)), and publishes Linux x64, macOS arm64/x64, and Windows x64 standalone releases from pinned Paseo/Porffor sources. Linux + Windows gate publication; macOS is optional and attaches later.

## Verification and packaging

PRs and pushes to `main` touching native builds run verification without publishing, on quick builds:

| | PR and `main` | Tag |
| --- | --- | --- |
| TPUI | unoptimized (dependencies `opt-level=1`), no LTO or recorded profile | release profile; recorded profile on Linux |
| TPUI tests | debug build ([tpui-check.yml](../../.github/workflows/tpui-check.yml)) | also the optimized build |
| Jobs whose files passed before, on `main` or in the PR | skipped (TPUI and Paseo separately) | run |
| macOS | PRs only ([native-build-macos.yml](../../.github/workflows/native-build-macos.yml)) | same run, optional |

Only `main`, tags, and manual dispatches save build caches; PRs read those of `main`. To verify a branch with optimized builds, dispatch the workflow on it without `quick`.

- **Toolchain & daemon:** patches compiler, builds `tp` and `paseo-tp` (static Linux), verifies SHA-256, installs via `tp`, verifies daemon, browser assets, speech worker, and standalone SQLite migration/reopen.
- **TPUI:** separate job checks what `tp` asks of `tpui` on Linux, packages, launches, and tests self-update for AppImage, Flatpak, macOS DMG, Windows `.exe`.
- **Manual dispatch:** `quick` (verifies like a PR); `tpui_only` (TPUI job only); `compare_performance` (benchmarks vs npm Paseo with identical web assets; saves JSON + summary).

## Publish a release

1. Push tag matching pinned Paseo version (`v0.22.4` or `v0.22.4-1` re-release; `paseo-tp --version` keeps Paseo version); manage existing tags explicitly.
2. Wait for Linux, Windows, and installed-daemon gate; write-scoped `publish` creates release + `.sha256` assets.
3. `publish-macos` attaches macOS assets once passed (until then macOS `tp update` fails and `tpui` retries every 30 min).
4. If no macOS runner was available, rerun the skipped job after the workflow finishes (also reruns `publish-macos`): `gh run rerun --job <id>`.
