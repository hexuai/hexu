# TPUI as an AppImage and a Flatpak

`make tpui-appimage` and `make tpui-flatpak` (repo root) write both to `dist/` (no daemon). Needs Rust 1.98+, Zig 0.17+, plus `mksquashfs` (AppImage) or `flatpak-builder` + `org.freedesktop.Sdk//26.08` (Flatpak).

`zig cc` links glibc 2.28 (runs on 2018+ distros) and bundles X11 keyboard libs loaded if the system has none; [parts.sha256](parts.sha256) pins them and the AppImage runtime.

## AppImage

Needs FUSE (or `APPIMAGE_EXTRACT_AND_RUN=1`). Folder must be writable for updates; restarts after manual replacement.

Self-updater verifies `tpui-linux-x64.AppImage.sha256`, probes, swaps atomically, and clears `APPIMAGE`, `APPDIR`, `ARGV0`, `OWD` before exec. `.upd_info` is omitted (no `.zsync` published).

## Flatpak

[Manifest](io.github.maci0.tpui.yml) grants full file/exec access (no real sandbox). Host needs `git`, `gh`, `systemctl`, `skills`, `wl-paste`, and Chromium for browser tabs.

Differences:
- State/history live in `~/.var/app/io.github.maci0.tpui`.
- Resources spawns an unsandboxed TPUI (falls back to daemon report, e.g. non-glibc).
- Cannot change process priority.
- **Scratch files** lists host folders even when the daemon mounts its own `/tmp`, `/var/tmp`, or `~/.cache`.
- Self-update runs `flatpak install --user`; system installs only notify (`sudo flatpak install --system <file>`). Manual updates restart within 30 min.

## The `tpui` command

Neither package puts `tpui` on PATH (needed by [tabbar skill](../skills/tpui-tabbar/SKILL.md)). Symlink AppImage to `~/.local/bin/tpui`, or create executable wrapper:

```sh
#!/bin/sh
exec flatpak run io.github.maci0.tpui "$@"
```
